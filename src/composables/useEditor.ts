// ═══ onUpdate 瘦身 + 发送目标不进正文 ═══
// 改动说明（相对原版，用 [OPT] 标记所有改动点）：
// 1. [OPT] 字数统计从 onUpdate 同步调用改为独立防抖（300ms）
//    —— 打字过程中不需要实时字数，300ms 延迟无感但减少了每次按键的正则开销
// 2. [OPT] doSave 增加内容差异检测（lastSavedContent），内容未变则跳过写入
//    —— 用户编辑后撤销回原样时，不再做无意义的磁盘 I/O
// 3. 2026-12-08：发送目标不再落进正文（原 mention 节点 + onUpdate 里的全量遍历一起删除）。
//    打 @ 仍然弹列表，但选完只清掉触发字符、把目标交给 App.vue 落盘，正文不留任何东西。
//    详见 docs/SEND-TARGET-REDESIGN.md
//
// 所有其他逻辑（自动保存防抖、退出前保存、读取闸门）完全不变

import { ref, onMounted, onBeforeUnmount } from 'vue'
import { useEditor as useTiptapEditor } from '@tiptap/vue-3'
import StarterKit from '@tiptap/starter-kit'
import Placeholder from '@tiptap/extension-placeholder'
import Mention from '@tiptap/extension-mention'
import { SlashCommandExtension } from './useSlashCommand'
import { ListBackspaceGuard, ListEnterGuard } from './listGuards'
import { useToast } from './useToast'
import TaskList from '@tiptap/extension-task-list'
import TaskItemBase from '@tiptap/extension-task-item'
import { TableKit } from '@tiptap/extension-table'
import { Markdown } from '@tiptap/markdown'
import { VueRenderer } from '@tiptap/vue-3'
import tippy from 'tippy.js'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { Ref } from 'vue'
import type { PlatformInstance, PlatformTypeInfo } from '../types/platform'
import { toInstanceItem } from '../types/platform'
import { cssPx } from '../styles/cssToken'
import MentionList from '../components/MentionList.vue'
import { SentMarkExtension, markSent } from './useSentMark'

// [ZC-06] 零实例引导的会话级去重：一个会话只提示一次，不让每次按 @ 都弹 toast
let zeroInstanceTipShown = false

/**
 * 洗掉旧笔记里的 `mention` 节点（2026-12-08 起发送目标不再落进正文）。
 *
 * 纯数据处理，不碰编辑器：在 `setContent` **之前**调用，文档从头就是干净的——
 * 零事务、零撤销记录、不会误触发保存。清理后的结果随下次自然编辑落盘，幂等。
 *
 * 只删「原本只装着 @目标、剥完变空」的块；本来就空的段落原样保留（用户可能故意留空行）。
 * 否则旧笔记「首段只有 @目标」会在开头多出一个空行，还会被写进 note.json。
 * 旧版在药丸后面还跟了一个空格（选目标的副产品），块首要位置的那个空格一并删掉，
 * 否则首行会留一格缩进、而且首段永远剥不空。
 *
 * 防御性优先：数据来自文件，结构不受我们控制（旧版本格式、被别的工具写过、手工改坏）。
 * 任何异常都原样返回——宁可留着那个旧 `@`，也绝不能让整篇笔记打不开。
 *
 * 返回 null 表示「这个节点该整个删掉」。根节点（doc）即使被清空也必须保留，
 * 由调用方兜成空文档。
 */
function stripLegacyMentions(node: any): any {
  try {
    if (!node || typeof node !== 'object') return node
    if (node.type === 'mention') return null
    if (Array.isArray(node)) {
      const out: any[] = []
      let removed = false
      for (const child of node) {
        const cleaned = stripLegacyMentions(child)
        if (cleaned === null) removed = true
        else out.push(cleaned)
      }
      return removed && out.length === 0 ? null : out
    }
    if (Array.isArray(node.content)) {
      const content: any[] = []
      let removed = false
      // 旧版底栏选目标是在文档开头「插药丸 + 紧跟一个空格」；只删药丸会把这个
      // 空格留在首行，变成一格肉眼可见的缩进。仅当药丸位于块首要位置时，连带
      // 吃掉紧随其后的那一个空格；行中药丸后跟的空格属于用户自己的正文，不动。
      let eatOneSpace = false
      for (const child of node.content) {
        if (eatOneSpace) {
          eatOneSpace = false
          if (child?.type === 'text' && typeof child.text === 'string' && child.text.startsWith(' ')) {
            const trimmed = child.text.slice(1)
            if (trimmed) content.push({ ...child, text: trimmed })
            continue
          }
        }
        const cleaned = stripLegacyMentions(child)
        if (cleaned === null) {
          removed = true
          if (content.length === 0) eatOneSpace = true
          continue
        }
        content.push(cleaned)
      }
      if (removed && content.length === 0) return null
      return { ...node, content }
    }
    return node
  } catch {
    return node
  }
}

/**
 * 编辑器核心 composable
 * 职责：TipTap 初始化、自动保存、字数统计、@mention
 * 格式操作 → useEditorFormat
 */
export function useSensendEditor(
  instances: Ref<PlatformInstance[]>,
  platformTypes: Ref<PlatformTypeInfo[]>,
) {
  /**
   * 网页 checkbox 兼容：网页复制的待办是 <li><input type=checkbox>文本</li>，
   * 原生 parseHTML 只认 li[data-type="taskItem"]，会丢 checkbox 退化成普通列表。
   * 这里补两条 :has 规则（priority 52 高于 listItem 的 50），并把 input 的勾选态读进 attrs。
   */
  const TaskItem = TaskItemBase.extend({
    parseHTML() {
      return [
        { tag: 'li[data-type="taskItem"]', priority: 51 },
        { tag: 'li:has(> input[type="checkbox"])', priority: 52 },
        { tag: 'li:has(> label input[type="checkbox"])', priority: 52 },
      ]
    },
    addAttributes() {
      const parent = (TaskItemBase.config.addAttributes as () => Record<string, any>)()
      return {
        ...parent,
        checked: {
          ...parent.checked,
          parseHTML: (el: HTMLElement) =>
            el.getAttribute('data-checked') === '' ||
            el.getAttribute('data-checked') === 'true' ||
            (el.querySelector('input[type="checkbox"]') as HTMLInputElement | null)?.checked === true,
        },
      }
    },
  })

  type SaveStatus = 'idle' | 'saved' | 'saving' | 'unsaved'
  const saveStatus = ref<SaveStatus>('idle')
  const wordCount = ref(0)

  // ── [OPT] 差异检测状态 ──
  let wordCountTimer: ReturnType<typeof setTimeout> | null = null  // 字数防抖
  let lastSavedContent: string | null = null       // 保存差异检测

  // ── [C-01 修复] 笔记读取成功前禁止保存 ──
  // 读取失败/还没读完时，编辑器是空的、lastSavedContent 仍为 null，此时任何输入触发的
  // doSave 都会因差异检测恒成立而覆盖原笔记。用闸门拦住：默认关闭(noteLoadReady=false)，
  // 只有读到内容（含首用的空串）并把 lastSavedContent 初始化后才解锁；"加载中"和"读失败"
  // 两种状态一律不写盘——慢失败场景下也能堵住（若只在 catch 里拦，慢失败时会漏）。
  let noteLoadReady = false
  // 读取失败的可见状态：App.vue 据它渲染常驻提示条（含「重试」「打开数据目录」两个出口）。
  // 不用 toast —— toast 整条可点击关闭（ToastLayer.vue:16），点掉后既没有第二次触发入口，
  // 也会让用户误以为已经恢复，实际编辑器仍锁着，只能重启。
  const noteLoadFailed = ref(false)

  // ── 发送目标：只有「选目标」这一个事件，没有可读的文档状态 ──
  // （2026-12-08 起目标不再落进正文，所以这里没有 getMentionId 那类读取函数）

  /** 选目标时的回调（由外部 App.vue 设置：写 activeInstanceId + set_default_target 落盘） */
  let onTargetChange: ((instanceId: string) => void) | null = null

  /** 注册选目标回调 */
  function setOnTargetChange(cb: (instanceId: string) => void) {
    onTargetChange = cb
  }

  // ── [OPT] 字数统计（独立防抖 300ms）──
  // 从 onUpdate 同步调用改为防抖，减少每次按键的正则开销
  function scheduleWordCount(e: any) {
    if (wordCountTimer) clearTimeout(wordCountTimer)
    wordCountTimer = setTimeout(() => updateWordCount(e), 300)
  }

  function updateWordCount(e: any) {
    if (!e) return
    const text = e.getText()
    const chinese = text.match(/[\u4e00-\u9fa5]/g) || []
    const english = text.match(/[a-zA-Z]+/g) || []
    wordCount.value = chinese.length + english.length
  }

  // ── 编辑器 ──
  const editor = useTiptapEditor({
    content: '',
    extensions: [
      StarterKit,
      // 待办列表：taskList + taskItem，勾选状态存 attrs.checked（四个适配器均已支持）
      TaskList,
      TaskItem.configure({ nested: true }),
      // 表格支持：从网页/其他编辑器复制含表格的 HTML 时能正确解析
      TableKit,
      // 斜杠命令：行首 "/" 弹命令列表（插入表格等），与 @mention 同构
      SlashCommandExtension,
      // 列表结构守护：行首退格永不劈开列表 + 父项带子列表时回车新建同级项
      // （上游 liftOutOfList 劈列/吃子列表的真 bug，详见 listGuards.ts 头注释）
      ListBackspaceGuard,
      ListEnterGuard,
      // 发送成功视觉标记（ProseMirror decoration，不碰文档 JSON）
      SentMarkExtension,
      // Markdown 支持：提供 parse/serialize 能力，配合 handlePaste 处理纯文本 Markdown 粘贴
      Markdown,
      Placeholder.configure({
        placeholder: '开始记录，默认发送到上次位置，@可随时切换',
        emptyEditorClass: 'is-editor-empty',
      }),
      Mention.configure({
        HTMLAttributes: { class: 'platform-mention' },
        renderHTML(props) {
          return ['span', { class: 'platform-mention' }, `@${props.node.attrs.label || props.node.attrs.id}`]
        },
        suggestion: {
          // [ZC-06] 一个目标都没配时禁止弹出 @ 列表（allow 默认恒 true，会弹"无匹配平台"空壳），
          // 改为一次性引导用户去配置——allow=false 时按 @ 无反应，必须有这条 toast 才不像"按键坏了"
          allow: () => {
            if (instances.value.length > 0) {
              // 有目标就把"已提示过"复位：用户可能先删光（看过一次提示）、后来新建了
              // 目标又删光——这时必须再提示一次，否则按 @ 既不弹列表也不出提示，
              // 看起来就是"@ 键坏了"（零实例的唯一出路是这条 toast）
              zeroInstanceTipShown = false
              return true
            }
            if (!zeroInstanceTipShown) {
              zeroInstanceTipShown = true
              useToast().info('还没有配置发送目标，点底栏「去配置」添加一个')
            }
            return false
          },
          char: '@',
          // 选目标 = 一次输入手势：删掉「@ + 查询文本」，目标本身不落进正文。
          // 目标存在 config.json（App.vue 的 onTargetChange 回调负责落盘），
          // 正文里不再有这个节点 —— 收件人不是信的内容。
          command: ({ editor: e, range, props: mentionProps }) => {
            const { tr } = e.state

            // 正文本不该再有 mention；这一步只清「粘贴旧内容」带进来的残留
            const ranges: Array<[number, number]> = []
            e.state.doc.descendants((node: any, pos: number) => {
              if (node.type.name === 'mention') ranges.push([pos, pos + node.nodeSize])
            })
            for (let i = ranges.length - 1; i >= 0; i--) {
              tr.delete(ranges[i][0], ranges[i][1])
            }

            // 删除 @触发字符 + 查询文本；range 需映射到删除 mention 后的新位置
            let adjustedFrom = range.from
            let adjustedTo = range.to
            for (const [delFrom, delTo] of ranges) {
              if (delTo <= range.from) {
                const delta = delTo - delFrom
                adjustedFrom -= delta
                adjustedTo -= delta
              }
            }
            tr.delete(adjustedFrom, adjustedTo)

            // 不进撤销栈：删 @ 是选目标的副产品，不是用户的一次编辑。
            // 记进去的话按 Ctrl+Z 会在正文吐出一个孤零零的 @。
            tr.setMeta('addToHistory', false)
            e.view.dispatch(tr)

            // 交给上位（App.vue）写目标 + 落盘
            if (mentionProps.id) onTargetChange?.(mentionProps.id)
          },
          items: ({ query }: { query: string }) => {
            // [ZC-05] 先映射成 InstanceItem、再筛选：匹配实例名 / 类型中文显示名（"飞书""本地文件夹"）/
            // 平台 key。此前只拼 name + platform_type（lark/local），用户照屏幕上的字打永远 0 条。
            // 映射规则仍然只有 toInstanceItem 一份（types/platform.ts 的 SSOT），此处不做第二份映射
            const q = query.toLowerCase()
            return instances.value
              .map(inst => toInstanceItem(inst, platformTypes.value))
              .filter(item =>
                `${item.name} ${item.typeName} ${item.platform_type}`.toLowerCase().includes(q),
              )
          },
          render: () => {
            let component: any
            let popup: any

            return {
              onStart: (props: any) => {
                component = new VueRenderer(MentionList, {
                  props,
                  editor: props.editor,
                })
                if (!props.clientRect) return

                const windowH = window.innerHeight
                const rect = props.clientRect()
                // 几何值全部读取设计 token（单一来源 styles/base.css），此处不写字面量；
                // 兜底值必须与 base.css 的真值一致，否则等于只在异常时算错的暗坑
                const edgeGap = cssPx('--list-edge-gap', 12)
                // 实例列表行高（34）单列一个 token：命令类菜单仍 28，限高必须跟实例列表走，
                // 否则按 28 算会在 34 行高的列表上切掉半行末行
                const rowH = cssPx('--menu-row-h-lg', 34)
                const padY = cssPx('--menu-pad-y', 8) * 2
                const maxRows = cssPx('--mention-max-rows', 8)
                const flipMin = cssPx('--mention-flip-min', 80)
                const popGap = cssPx('--space-4', 4)
                const edgePad = cssPx('--space-8', 8)
                const groupH = cssPx('--menu-group-h', 30)
                const groupSep = cssPx('--menu-group-sep', 3)
                // 分组标题也吃高度：按"平台数 × 标题行高 + 组间发丝线"预扣；单平台不画标题就不扣
                const platformCount = new Set(
                  ((props.items ?? []) as Array<{ platform_type?: string }>).map(i => i.platform_type),
                ).size
                const headerH = platformCount > 1
                  ? platformCount * groupH + (platformCount - 1) * groupSep
                  : 0

                // [窄窗] 不再预留底栏高度：420 宽的初始窗口里，减掉标题栏和 46 的底栏后
                // 底部只剩几十像素，列表被压成一两条。弹层层级高于底栏，遮住它本就是常规做法
                const bottomSpace = windowH - rect.bottom - edgeGap
                const topSpace = rect.top - edgeGap

                const isFlipped = bottomSpace < flipMin && topSpace > bottomSpace
                const availablePx = isFlipped ? topSpace : bottomSpace

                // 高度按整行取整 + 上下内边距 + 分组标题：避免末行被切一半，同时上下都有留白
                const rows = Math.max(1, Math.min(maxRows,
                  Math.floor((availablePx - padY - headerH) / rowH)))
                const finalH = rows * rowH + padY + headerH
                document.documentElement.style.setProperty('--mention-list-max-h', `${finalH}px`)

                popup = tippy('body', {
                  getReferenceClientRect: props.clientRect,
                  appendTo: () => document.body,
                  content: component.element,
                  showOnCreate: true,
                  interactive: true,
                  trigger: 'manual',
                  placement: isFlipped ? 'top-start' : 'bottom-start',
                  arrow: false,
                  offset: [0, popGap],
                  // [窄窗] 光标靠近右边缘时，320 宽的列表会伸出窗口被裁掉（窄窗里等于"啥也看不见"）。
                  // 只在横向做位移，纵向高度由上面按行算好，别让 popper 再动一次。
                  // [2026-12-10 回归修复] Popper 的轴语义与直觉相反：上下弹层的 mainAxis 是**横向(x)**、
                  // altAxis 是纵向(y)（见 @popperjs/core getMainAxisFromPlacement）。
                  // 原写法 altAxis:true / mainAxis:false 恰好关掉了横向保护，弹层出窗后
                  // 列表的 scrollIntoView 会把整页滚走（界面"变形"）。横向开、纵向关才是本意。
                  popperOptions: {
                    modifiers: [
                      { name: 'preventOverflow', options: { mainAxis: true, altAxis: false, padding: edgePad } },
                    ],
                  },
                })
              },
              onUpdate(props: any) {
                component?.updateProps(props)
                popup?.setProps?.({
                  getReferenceClientRect: props.clientRect,
                })
              },
              onKeyDown(props: any) {
                if (props.event.key === 'Escape') {
                  popup?.hide?.()
                  return true
                }
                return component?.ref?.onKeyDown(props.event) ?? false
              },
              onExit() {
                document.documentElement.style.removeProperty('--mention-list-max-h')
                popup?.destroy?.()
                component?.destroy()
              },
            }
          },
        },
      }),
    ],
    editorProps: {
      attributes: { class: 'editor-content' },
      handlePaste: (_view, event: ClipboardEvent) => {
        const html = event.clipboardData?.getData('text/html')
        // 含 checkbox 的 HTML（网页复制的待办）：先改造成 TipTap 标准结构再插入。
        // 不处理的话：checkbox 被 parseHTML 丢弃 + 留下空 bulletList 壳（导出会多一个空列表项）
        if (html && /<input[^>]+type=["']?checkbox/i.test(html)) {
          const doc = new DOMParser().parseFromString(html, 'text/html')
          doc.querySelectorAll('ul').forEach(ul => {
            const lis = Array.from(ul.children).filter(el => el.tagName === 'LI')
            if (!lis.length || !lis.some(li => li.querySelector('input[type="checkbox"]'))) return
            ul.setAttribute('data-type', 'taskList')
            lis.forEach(li => {
              const cb = li.querySelector('input[type="checkbox"]') as HTMLInputElement | null
              if (!cb) return
              li.setAttribute('data-type', 'taskItem')
              li.setAttribute('data-checked', String(cb.checked))
              // 拆掉 label 包裹、删掉 checkbox 本体，只留纯文本/子结构
              li.querySelectorAll('label').forEach(l => l.replaceWith(...Array.from(l.childNodes)))
              li.querySelectorAll('input[type="checkbox"]').forEach(n => n.remove())
            })
          })
          editor.value?.commands.insertContent(doc.body.innerHTML)
          return true
        }
        // 其他 HTML：让默认处理（TableKit 已注册，能解析表格）
        if (html && html.trim()) return false

        // 纯文本：检测 Markdown 标记，用 Markdown 扩展解析
        const text = event.clipboardData?.getData('text/plain') || ''
        if (!text) return false

        const manager = (editor.value?.storage as any)?.markdown?.manager
        if (!manager) return false

        // 粗判是否含 Markdown 语法（标题/列表/引用/代码块/分隔线/粗体/行内代码/链接/表格分隔行）
        // 表格分支：形如 |---|---| 的分隔行（行内只含 |:-空格 且有连续两个以上 -），
        // 普通句子里的单竖线不会命中
        const looksLikeMarkdown = /(^|\n)(#{1,6}\s|[-*+]\s|\d+\.\s|>\s|```|---|\s*\|?[\s:|-]*-{2,}[\s:|-]*\|)|\*\*[^*]+\*\*|__[^_]+__|`[^`]+`|\[[^\]]+\]\([^)]+\)/.test(text)
        if (!looksLikeMarkdown) return false

        try {
          const json = manager.parse(text)
          if (!json?.content || json.content.length === 0) return false
          // 解析后仍是单段纯文本 → 当普通文本处理
          if (json.content.length === 1 && json.content[0].type === 'paragraph') {
            const inner = json.content[0].content
            if (!inner || inner.length <= 1) return false
          }
          editor.value?.commands.insertContent(json)
          return true
        } catch {
          return false
        }
      },
    },
    onUpdate: ({ editor: e }) => {
      saveStatus.value = 'unsaved'
      autoSave()

      // [OPT] 字数统计：防抖 300ms，不再每次按键同步执行正则
      scheduleWordCount(e)

      // 2026-12-08：原「mention 快路径」整段删除。
      // 它存在的唯一理由是「在正文里找 @ 节点」，而目标已不落文档。
      // 顺带把每次按键可能发生的 O(文档大小) 全量遍历一起去掉。
    },
  })

  // ── 自动保存（防抖 800ms）──
  let saveTimer: ReturnType<typeof setTimeout> | null = null
  function autoSave() {
    if (saveTimer) clearTimeout(saveTimer)
    saveTimer = setTimeout(() => doSave(), 800)
  }

  // 在途保存的 Promise：退出前必须等它完成，防止 app.exit 截断原子写丢数据
  let inFlightSave: Promise<void> | null = null

  async function doSave() {
    if (!editor.value) return
    // [C-01 修复] 读取笔记未成功确认前禁止保存（双保险）：加载中/读失败时编辑器已禁用，
    // 正常不会触发到这里；仍保留守卫拦截任何绕过路径（退出保存、快捷键、编程式改动），
    // 静默返回避免刷屏提示。
    if (!noteLoadReady) return
    // 防止并发保存（数据损坏级）：在途保存必须先串行等待落地。
    // 不能只看 saveStatus==='saving' 守卫——打字的 onUpdate 会把状态改回 'unsaved'，
    // 使下一次防抖到点绕过守卫；而 save_note 共用同一临时文件，并发写会交错损坏 note.json。
    if (inFlightSave) await inFlightSave.catch(() => {})

    // [OPT] 内容差异检测：序列化后与上次保存比较，相同则跳过磁盘 I/O
    const content = JSON.stringify(editor.value.getJSON())
    if (content === lastSavedContent) {
      saveStatus.value = 'idle'
      return
    }

    // 等待期间已有更晚触发的保存启动（多等待者排队），让位——最新内容由防抖链的后续保存兜底
    if (inFlightSave) return

    saveStatus.value = 'saving'
    inFlightSave = (async () => {
      try {
        await invoke('save_note', { content })
        lastSavedContent = content
        saveStatus.value = 'saved'
        setTimeout(() => { if (saveStatus.value === 'saved') saveStatus.value = 'idle' }, 2000)
      } catch (e) {
        console.error('保存失败:', e)
        saveStatus.value = 'unsaved'
      } finally {
        inFlightSave = null
      }
    })()
    await inFlightSave
  }

  // ── 退出前强制保存 ──
  let unlistenExit: any = null

  async function handleExitRequest() {
    if (saveTimer) { clearTimeout(saveTimer); saveTimer = null }
    if (wordCountTimer) { clearTimeout(wordCountTimer); wordCountTimer = null }
    // 无条件走 doSave：保存完成会无条件置 'saved'，可能顶掉在途期间打字置的 'unsaved'，
    // 若按状态判断会漏掉末次编辑（防抖定时器已被上面 clearTimeout 杀掉，再不存就永久丢）。
    // 差异检测使无变化时零成本跳过
    await doSave()
    // 等在途保存完成：saving 状态下退出，app.exit(0) 会截断原子写（tmp 未 rename），丢最后一次编辑
    if (inFlightSave) await inFlightSave
    await invoke('request_quit')
  }

  // ── 笔记加载（可重试）──
  // [C-01 修复] 加载一发起就锁编辑器+关保存闸门，只有读取成功才解锁。
  // 这样"加载中"和"读失败"两种状态都不写盘，慢失败场景也不会覆盖原笔记。
  let noteLoading = false   // 防重入：连点"重试"时只允许一个读取在途

  /** 读取笔记，带超时。invoke 若永不 settle，界面会卡在"编辑器锁死 + 没有任何提示"
   *  的状态里，重试也会被 noteLoading 吞掉——必须自己给一个上限。 */
  function readNoteWithTimeout(ms = 15_000): Promise<string> {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('读取笔记超时')), ms)
      invoke<string>('read_note').then(
        (v) => { clearTimeout(timer); resolve(v) },
        (e) => { clearTimeout(timer); reject(e) },
      )
    })
  }

  async function loadNote(): Promise<void> {
    if (noteLoading) return
    noteLoading = true
    // 发起读取前先锁死：加载中的窗口内用户打字也不会触发保存/被 setContent 覆盖
    if (editor.value) editor.value.setEditable(false, false)  // 第二参 false：不 emit 伪 update
    try {
      const content = await readNoteWithTimeout()
      if (content && editor.value) {
        try {
          const parsed = JSON.parse(content)
          // 整篇只有 @目标时清洗会把根节点也判成「该删」，兜成空文档
          const cleaned = stripLegacyMentions(parsed)
          editor.value.commands.setContent(cleaned ?? { type: 'doc', content: [{ type: 'paragraph' }] }, { emitUpdate: false })
        } catch {
          editor.value.commands.setContent(content, { emitUpdate: false })
        }
      }
      // 只有读取成功到这里才初始化基线并解锁保存（空串=首次使用，基线为空，属正常）
      if (editor.value) {
        lastSavedContent = JSON.stringify(editor.value.getJSON())
        updateWordCount(editor.value)
        editor.value.setEditable(true, false)   // 读成功才恢复可编辑，且不 emit 伪 update
        // 闸门必须与"基线已初始化"同时成立：原来写在 if 外面，editor 尚未就绪时会
        // 解锁保存但 lastSavedContent 仍是 null → 差异检测恒成立 → 又回到覆盖原笔记
        noteLoadReady = true
        noteLoadFailed.value = false
      } else {
        // editor 没就绪：保持闸门关闭，别假装加载成功（提示条与闸门必须同进同出）
        noteLoadReady = false
        noteLoadFailed.value = true
      }
    } catch (e) {
      // 读取失败：保持闸门关闭 + 编辑器禁用（杜绝"白写"和覆盖），由 App.vue 的提示条给重试出口
      noteLoadReady = false
      noteLoadFailed.value = true
      if (editor.value) editor.value.setEditable(false, false)
      console.error('加载笔记内容失败:', e)
    } finally {
      noteLoading = false
    }
  }

  // ── 生命周期 ──
  onMounted(async () => {
    await loadNote()
    unlistenExit = await getCurrentWindow().listen('app-exit-request', handleExitRequest)
  })

  onBeforeUnmount(() => {
    if (saveTimer) clearTimeout(saveTimer)
    if (wordCountTimer) clearTimeout(wordCountTimer)
    unlistenExit?.()
    editor.value?.destroy()
  })

  return {
    editor,
    saveStatus,
    wordCount,
    setOnTargetChange,
    markSent,
    // 读取失败的可见状态 + 重试入口（App.vue 常驻提示条使用）
    noteLoadFailed,
    retryLoadNote: () => { void loadNote() },
    // 供自动更新安装前善后调用（安装器会直接退出应用，不走 app-exit-request）
    saveNow: doSave,
    // 双保险 flush：等 doSave 落地并兜底等在途保存（与 handleExitRequest 同款模式），
    // 更新安装链的 beforeInstall 应使用本方法而非 saveNow
    flushSave: async () => {
      await doSave()
      if (inFlightSave) await inFlightSave
    },
  }
}
