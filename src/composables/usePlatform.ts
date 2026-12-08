// ═══ 优化方案 1b：并行化启动 IPC ═══
// 改动说明（相对原版，仅 [OPT] 标记处有变化）：
// 1. [OPT] onMounted 中 get_platform_types 和 list_platform_instances 从串行 await
//    改为并行发起（.then().catch() 链），两个 IPC 调用同时发出，各自独立处理错误
// 2. 所有其他逻辑（reloadInstances、publishNote、friendlyError 等）完全不变
// 3. 导出 API 完全不变
//
// 收益：消除 usePlatform 内部 1 次串行 IPC 等待（约 20-50ms）

import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { openUrl } from '@tauri-apps/plugin-opener'
import type { PlatformInstance, PlatformTypeInfo, PublishResult } from '../types/platform'
import { useToast } from './useToast'

// 本地兜底平台类型 key（默认目标回退用；与 Rust 侧 get_platform_types 的 "local" 对应）
const LOCAL_PLATFORM_TYPE = 'local'

/**
 * 平台实例管理 + 发送逻辑 composable
 */
export function usePlatform() {
  const { success: toastSuccess, error: toastError } = useToast()
  const instances = ref<PlatformInstance[]>([])
  const activeInstanceId = ref<string | null>(null)
  const platformTypes = ref<PlatformTypeInfo[]>([])
  const isSending = ref(false)

  // 目标失效待重选：activeInstanceId 是 null 时区分不出「从没设过目标」和
  // 「目标没了、正在等你重选」。没有这个标记，删目标后的「请重选」活不过下一次
  // 列表刷新——配置窗口删一个目标会连发两次 instances-updated，第二次看到
  // activeInstanceId 为 null 就静默回落本地文件夹，刚弹的提示自相矛盾。
  const needsReselect = ref(false)

  const activeInstance = computed(() => {
    return instances.value.find(i => i.id === activeInstanceId.value) || null
  })

  /** 选目标：唯一的写入口（@ 选中 / 发送成功都走这里），写状态 + 落盘 config.json */
  function selectTarget(id: string) {
    activeInstanceId.value = id
    needsReselect.value = false
    invoke('set_default_target', { targetId: id }).catch(e => {
      console.error('保存默认目标失败:', e)
    })
  }

  async function reloadInstances() {
    try {
      instances.value = await invoke<PlatformInstance[]>('list_platform_instances')
      if (instances.value.length > 0) {
        const currentStillExists = instances.value.find(i => i.id === activeInstanceId.value)
        if (currentStillExists) {
          needsReselect.value = false
        } else if (activeInstanceId.value) {
          // 之前有目标、现在没了 → 绝不静默改发到别处（通常是本地文件夹），
          // 否则「你以为发到 Notion，其实躺在本机」，且 toast 还报成功。
          // 置空 + 提示重选，并立起标记：此后任何一次列表刷新都不许再偷偷回落本地。
          activeInstanceId.value = null
          needsReselect.value = true
          useToast().warning('发送目标已被删除，请在正文打 @ 重选')
        } else if (!needsReselect.value) {
          // 从来没设过目标（新建实例后的首次初始化）→ 回落本地不违背上述原则
          const localInst = instances.value.find(i => i.platform_type === LOCAL_PLATFORM_TYPE)
          activeInstanceId.value = localInst?.id || null
        }
        // else：待重选状态，保持 null，等用户打 @ 或去配置页选
      } else {
        // 实例被全部删光：此前有目标也要立起「待重选」标记，否则之后新建一个
        // 本地文件夹实例时会被静默选中，绕开「绝不悄悄改发到别处」的约定
        if (activeInstanceId.value) needsReselect.value = true
        activeInstanceId.value = null
      }
    } catch (e) {
      console.error('刷新平台实例失败:', e)
    }
  }

  async function openConfigWindow() {
    try {
      await invoke('open_config_window')
    } catch (e: any) {
      toastError('打开配置窗口失败: ' + (e?.message || String(e)))
    }
  }

  /// 友好化错误信息——只保留网络兜底，其余直接透传后端消息
  function friendlyError(raw: string): string {
    if (/network|connect|refused|dns|ECONNREFUSED|fetch failed/i.test(raw)) return '网络连接失败，请检查网络'
    return raw
  }

  /// 打开发送结果：http(s) 用系统浏览器，其余（本地文件夹写入返回的是磁盘路径）
  /// 必须走 open_path。openUrl 只接受 URL，传磁盘路径会被 opener 的 scope 拒掉 → 点了没反应。
  function openResultUrl(url: string) {
    const fail = (e: unknown) => toastError('打开失败: ' + ((e as any)?.message || String(e)))
    if (/^https?:\/\//i.test(url)) {
      openUrl(url).catch(fail)
    } else {
      invoke('open_path', { path: url }).catch(fail)
    }
  }

  /// 发送笔记（overrideTargetId 由 App.vue 的 resolvedTarget 提供）
  /// 返回 true 表示发送成功
  async function publishNote(editorValue: any, overrideTargetId: string | null): Promise<boolean> {
    if (!editorValue) return false

    // 2026-12-08：原先把 `@xxx` 整词剔掉再判空，会误伤用户手打的「@张三」——
    // 目标已不进正文，这里不再需要剔，直接按纯文本判空。
    const text = editorValue.getText({ blockSeparator: '\n' }).trim()
    if (!text) {
      toastError('请先输入内容')
      return false
    }

    if (!navigator.onLine) {
      toastError('当前无网络连接，请检查网络后重试')
      return false
    }

    const targetId = overrideTargetId || activeInstanceId.value
    if (!targetId) {
      // 无目标不能静默。两种成因的下一步不同，不能混着办：
      //  · 一个实例都没有 → 只能去配置页添加，顺手把窗口打开
      //  · 实例在、只是没选（目标被删待重选）→ 该引导打 @。此时若弹配置窗会抢焦点，
      //    用户就没法打 @ 了 —— 等于提示他做一件自己刚挡住的事。
      if (instances.value.length === 0) {
        toastError('还没有配置发送目标，请先添加一个')
        openConfigWindow()
      } else {
        toastError('还没有选择发送目标，请在正文打 @ 选一个')
      }
      return false
    }

    // 兜底：正文已不再产生 mention，但粘贴旧版本复制出的 HTML 时仍可能带出节点。
    // 留着这一层，避免后端的「mention → @标签」分支把目标名当正文发出去。
    function stripMentions(node: any): any {
      const result: any = { type: node.type }
      if (node.attrs) result.attrs = node.attrs
      if (node.content) result.content = node.content.filter((n: any) => n.type !== 'mention').map(stripMentions)
      if (node.marks) result.marks = node.marks
      if (node.text) result.text = node.text
      return result
    }

    isSending.value = true
    try {
      const jsonTree = editorValue.getJSON()
      jsonTree.content = jsonTree.content?.map(stripMentions) ?? []

      const result = await invoke<PublishResult>('publish_note', {
        instanceId: targetId,
        content: jsonTree,
      })

      const url = result.url
      toastSuccess('发送成功', url ? { label: '查看 ↗', onClick: () => openResultUrl(url) } : undefined)

      // 记忆本次发送目标（同时清掉「待重选」标记）
      selectTarget(targetId)
      return true
    } catch (e: any) {
      const raw = e?.message || String(e)
      toastError(friendlyError(raw))
      return false
    } finally {
      isSending.value = false
    }
  }

  // ── 启动时加载 ──
  // [M-12] 卸载清理必须**同步**注册：onMounted 的 await 之后 Vue 已复位 currentInstance，
  // 在那里调 onBeforeUnmount 只会得到一条警告且钩子不生效 → 监听器泄漏。
  let unlisten: UnlistenFn | null = null
  let disposed = false
  onBeforeUnmount(() => {
    disposed = true
    unlisten?.()
    unlisten = null
  })

  onMounted(async () => {
    // [OPT] 并行发起两个独立 IPC 调用，不再串行等待
    // 两个 invoke 同时发出（Promise 立即执行），各自 .then() 独立处理结果
    invoke<PlatformTypeInfo[]>('get_platform_types')
      .then(types => { platformTypes.value = types })
      .catch(e => { console.error('加载平台类型失败:', e) })

    invoke<PlatformInstance[]>('list_platform_instances')
      .then(async (list) => {
        instances.value = list
        if (list.length > 0) {
          // 从后端 config.json 读取默认目标，localStorage 作为旧版迁移兜底
          let savedId: string | null = null
          try {
            savedId = await invoke<string | null>('get_default_target')
          } catch {
            savedId = null
          }
          // v0.3.0 之前目标只写 localStorage；后端「没有这个键」是正常返回 null、不会抛错，
          // 所以迁移兜底必须挂在「读到 null」上——只挂 catch 等于永远不生效，
          // 那批老用户升级后会被静默换成本地文件夹。
          if (savedId == null) {
            try { savedId = localStorage.getItem('sensend-default-target') } catch { savedId = null }
          }
          const savedExists = savedId && list.find(i => i.id === savedId)
          if (savedExists) {
            activeInstanceId.value = savedId
            needsReselect.value = false
          } else if (savedId != null) {
            // [D-02] 记过目标但现在没了（含配置窗口清空默认目标写下的空串）：
            // 绝不静默回落本地文件夹，置空 + 提示重选，并立起标记挡住后续刷新的偷偷回落。
            activeInstanceId.value = null
            needsReselect.value = true
            useToast().warning('上次默认发送目标已不存在，请在正文打 @ 重选')
          } else {
            // 从未设置过默认目标（新用户）：回落本地文件夹属首次初始化，不违背上述原则
            const localInst = list.find(i => i.platform_type === LOCAL_PLATFORM_TYPE)
            activeInstanceId.value = localInst?.id || null
          }
        }
      })
      .catch(e => { console.error('加载平台实例失败:', e) })

    // 监听配置窗口的实例更新事件
    const mainWindow = getCurrentWindow()
    const stop = await mainWindow.listen('instances-updated', () => {
      reloadInstances()
    })
    // 卸载发生在 await 期间：拿到句柄时已经没机会挂到 onBeforeUnmount 上了，就地销毁
    if (disposed) stop()
    else unlisten = stop
  })

  return {
    instances,
    activeInstanceId,
    platformTypes,
    isSending,
    activeInstance,
    openConfigWindow,
    publishNote,
    reloadInstances,
    selectTarget,
  }
}
