<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onBeforeUnmount } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { listen } from '@tauri-apps/api/event'
import { useConfig } from './composables/useConfig'
import { toInstanceItem, modeShort, modeLabel } from './types/platform'
import TargetIcon from './components/TargetIcon.vue'
import ToastLayer from './components/ToastLayer.vue'

const {
  instances,
  platformTypes,
  showForm,
  editingInstanceId,
  configForm,
  isTesting,
  isSaving,
  testResult,
  testErrorMsg,
  showDeleteConfirm,
  showToken,
  currentPlatformFields,
  currentModes,
  canSave,
  isDirty,
  loaded,
  defaultTargetId,
  loadData,
  openAddModal,
  openEditModal,
  browseFolder,
  onPlatformTypeChange,
  testConnection,
  saveInstance,
  deleteInstance,
} = useConfig()

// 无边框窗口：顶栏作为拖拽区（交互区 .title-actions 排除），关闭走自绘按钮
const titlebarRef = ref<HTMLElement | null>(null)
const closeWindow = () => { getCurrentWindow().close() }

// [ZC-10] 当前默认目标的实例对象（null = 未设置 / 指向的实例已被删除）
const currentDefaultTarget = computed(() =>
  defaultTargetId.value
    ? instances.value.find(i => i.id === defaultTargetId.value) ?? null
    : null,
)
// [ZC-14] 列表行投影：平台名与写入方式文案都走单一真源（types/platform.ts），
// 模板里不再逐行 platformTypes.find、也不再写字面量「追加 / 子页面」
const rows = computed(() => instances.value.map(inst => ({
  inst,
  typeName: toInstanceItem(inst, platformTypes.value).typeName,
  mode: inst.publish_mode ? modeShort(inst.publish_mode) : '',
})))
// [ZC-14] 顶栏要有主语：列表态说这是什么窗口，编辑态说在改谁（此前永远只有「发送目标」）
const formTitle = computed(() => {
  if (!showForm.value) return '发送目标'
  if (!editingInstanceId.value) return '新增目标'
  return `编辑「${configForm.name.trim() || '未命名'}」`
})

// [ZC-12] 删除确认改"并列 + 取消"：确认/取消与编辑删除图标并排，用户自主决定，
// 不再 3 秒自动回退（自动回退会让手慢的用户没点完就丢掉确认态）
// [ZC-14] 确认态换成整行后，原删除钮从 DOM 消失 → 焦点会掉到 body。
// 这里只做两件事：确认行出现时聚焦「取消」；取消后把焦点还给那一行的删除钮。
let confirmCancelEl: HTMLButtonElement | null = null
const deleteBtnEls = new Map<string, HTMLButtonElement>()
function bindConfirmCancel(el: unknown) {
  confirmCancelEl = el instanceof HTMLButtonElement ? el : null
}
function bindDeleteBtn(id: string, el: unknown) {
  if (el instanceof HTMLButtonElement) deleteBtnEls.set(id, el)
  else deleteBtnEls.delete(id)
}
async function askDelete(id: string) {
  showDeleteConfirm.value = id
  await nextTick()
  confirmCancelEl?.focus()
}
async function cancelDelete() {
  const id = showDeleteConfirm.value
  showDeleteConfirm.value = null
  await nextTick()
  if (id) deleteBtnEls.get(id)?.focus()
}
// [ZC-12] 返回/关闭的 dirty 拦截：行内二次确认（同按钮变文案），不弹模态框
const exitConfirm = ref<'none' | 'back' | 'close'>('none')
let exitTimer: ReturnType<typeof setTimeout> | null = null
function doExit(kind: 'back' | 'close') {
  exitConfirm.value = 'none'
  if (exitTimer) { clearTimeout(exitTimer); exitTimer = null }
  if (kind === 'back') showForm.value = false
  else closeWindow()
}
function requestExit(kind: 'back' | 'close') {
  // 无改动直接走；第一次点进入确认态（3 秒不点自动回退是辅助，取消/再点是主路径）；
  // 第二次点同一按钮 = 确认。
  // 注意两者语义不同，文案必须跟着改：**返回**是真的离开表单（内容丢弃），
  // **关闭**只是隐藏窗口（组件不销毁，填了一半的内容还在，下次打开照样看得到）——
  // 所以关闭的提示不能写"放弃修改"，那是在说假话。
  if (!isDirty.value || exitConfirm.value === kind) { doExit(kind); return }
  exitConfirm.value = kind
  if (exitTimer) clearTimeout(exitTimer)
  exitTimer = setTimeout(() => { exitConfirm.value = 'none' }, 3000)
}
onBeforeUnmount(() => { if (exitTimer) clearTimeout(exitTimer) })

onMounted(() => {
  loadData()
  // [ZC-02] 后端建窗为隐藏态（.visible(false) + builder 阶段已上底色）：
  // 此刻骨架/列表首帧 DOM 已就绪，主动 show，全程无白窗、无假空态。
  // 浏览器直开（无 Tauri 宿主）时 IPC 会 reject，静默忽略。
  getCurrentWindow().show().catch(() => {})
  // [ZC-01 配套] 关闭=隐藏后窗口不重新挂载，每次重新显示时重拉一次数据，
  // 避免隐藏期间别处改动（主题/实例）导致管理窗展示旧状态
  void listen('config-window-shown', () => { loadData() }).catch(() => {})
  const bar = titlebarRef.value
  if (!bar) return
  const applyDrag = (el: HTMLElement) => {
    if (el.closest('.title-actions')) return
    el.setAttribute('data-tauri-drag-region', '')
    Array.from(el.children).forEach((child) => {
      if (child instanceof HTMLElement) applyDrag(child)
    })
  }
  applyDrag(bar)
})
</script>

<template>
  <div class="config-app">
    <!-- ═══ 顶栏 ═══ -->
    <header ref="titlebarRef" class="config-titlebar">
      <!-- [ZC-12] 窗口标题：此前顶栏没有一个字说明这是什么窗口
           [ZC-14] 编辑态标题带主语（编辑「xxx」/ 新增目标），长名截断不挤右侧按钮 -->
      <span class="config-title" :title="formTitle">{{ formTitle }}</span>
      <div class="title-actions">
        <!-- 返回：常态是 28 图标钮；dirty 确认态就地展开成文字（沿用原文案与红色危险底） -->
        <button v-if="showForm" class="tb-btn"
          :class="exitConfirm === 'back' && isDirty ? 'confirm-exit' : 'is-icon'"
          @click="requestExit('back')" :title="exitConfirm === 'back' && isDirty ? '再次点击放弃修改' : '返回列表'"
          :aria-label="exitConfirm === 'back' && isDirty ? '确认放弃修改并返回' : '返回列表'">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <polyline points="15 18 9 12 15 6"/>
          </svg>
          <span v-if="exitConfirm === 'back' && isDirty">确认放弃？</span>
        </button>
        <!-- 新增：带字的小按钮（此前只有一个 32 方绿加号，不悬停不知道是什么） -->
        <button v-else class="tb-btn add-new-btn" @click="openAddModal" title="新增目标" aria-label="新增目标">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
            <line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/>
          </svg>
          <span>新增目标</span>
        </button>
        <button class="close-win-btn" :class="{ 'confirm-exit': exitConfirm === 'close' && isDirty }"
          @click="requestExit('close')"
          :title="exitConfirm === 'close' && isDirty ? '再次点击关闭窗口（未保存的修改会保留）' : '关闭'"
          :aria-label="exitConfirm === 'close' && isDirty ? '确认关闭窗口，未保存的修改会保留' : '关闭'">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor"
            stroke-width="2.5" stroke-linecap="round">
            <line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>
          </svg>
        </button>
      </div>
    </header>

    <!-- ═══ 视图切换：编辑表单 / 页面列表（[ZC-12] 瞬时切换——原 out-in 交叉期有
         约 200ms "什么都没有"的空白帧，评审点名。v-if/v-else 互斥，无中间帧） ═══ -->
    <div v-if="showForm" key="form" class="edit-section">
      <!-- [ZC-14] 滚动收进内层，底部动作条固定在窗口级：测试结果不再把按钮顶下去 -->
      <div class="edit-scroll">
        <div class="edit-form">
          <div class="grp">
            <div class="grp-title">基础</div>
            <div class="form-row">
              <label class="form-label">名称</label>
              <input v-model="configForm.name" type="text" class="form-input"
                placeholder="如：工作 Notion、个人 FlowUs..." spellcheck="false" />
            </div>
            <div class="form-row">
              <label class="form-label">平台</label>
              <div class="platform-select">
                <select v-model="configForm.platform_type" @change="onPlatformTypeChange"
                  :disabled="!!editingInstanceId">
                  <option v-for="pt in platformTypes" :key="pt.key" :value="pt.key">{{ pt.name }}</option>
                </select>
              </div>
            </div>
          </div>

          <div class="grp">
            <div class="grp-title">连接凭证</div>
            <template v-for="field in currentPlatformFields" :key="field.key">
              <div v-if="!field.hidden" class="form-row">
                <label class="form-label">
                  {{ field.label }}
                  <button v-if="field.browse" class="browse-btn" @click="browseFolder" aria-label="浏览文件夹">浏览…</button>
                </label>
                <div class="input-with-toggle">
                  <input v-model="(configForm as any)[field.key]"
                    :type="field.secret && !showToken ? 'password' : 'text'" class="form-input"
                    :class="{ 'input-mono': ['token', 'token2', 'target_id'].includes(field.key) }"
                    placeholder="粘贴..." spellcheck="false" autocomplete="off" />
                  <button v-if="field.secret" class="toggle-visibility" @click="showToken = !showToken"
                    :title="showToken ? '隐藏' : '显示'" :aria-label="showToken ? '隐藏密钥' : '显示密钥'" tabindex="-1">
                    <svg v-if="!showToken" width="14" height="14" viewBox="0 0 24 24" fill="none"
                      stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/>
                    </svg>
                    <svg v-else width="14" height="14" viewBox="0 0 24 24" fill="none"
                      stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94"/>
                      <path d="M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19"/>
                      <line x1="1" y1="1" x2="23" y2="23"/>
                    </svg>
                  </button>
                </div>
                <div v-if="field.hint" class="field-hint">{{ field.hint }}</div>
              </div>
            </template>
          </div>

          <!-- 写入方式：平台是否支持多档由后端 supported_modes 下发（单档平台已在 useConfig 归一，无需选择）
               [ZC-14] 下拉改两段直选：两个选项都看得见；v-model 与取值不变，文案走 MODE_LABELS 单一真源 -->
          <div v-if="currentModes.length > 1" class="grp">
            <div class="grp-title">发送方式</div>
            <div class="seg">
              <template v-for="m in currentModes" :key="m">
                <input :id="`cfg-mode-${m}`" v-model="configForm.publish_mode" class="seg-input"
                  type="radio" :value="m" />
                <label :for="`cfg-mode-${m}`" class="seg-label">{{ modeLabel(m) }}</label>
              </template>
            </div>
          </div>
        </div>

        <!-- [ZC-14] 失败详情留在滚动区末尾（完整报错照旧可读，title 挂全文）；
             成功态只出底部那条状态点，不再顶掉按钮 -->
        <Transition name="fade">
          <div v-if="testResult === 'fail'" class="test-msg fail" :title="testErrorMsg">
            ✕ {{ testErrorMsg || '连接失败，请检查配置' }}
          </div>
        </Transition>
      </div>

      <div class="form-foot">
        <button class="action-btn test-btn" :disabled="!canSave || isTesting"
          @click="testConnection" aria-label="测试连接">
          <svg v-if="isTesting" class="spin-icon" width="14" height="14" viewBox="0 0 24 24" fill="none"
            stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 12a9 9 0 11-6.219-8.56"/>
          </svg>
          <span v-else>测试连接</span>
        </button>
        <Transition name="fade">
          <span v-if="testResult === 'ok'" class="foot-stat"><span class="foot-dot"></span>已连接</span>
        </Transition>
        <button class="action-btn save-btn" :disabled="!canSave || isSaving"
          @click="saveInstance" aria-label="保存">
          <!-- [ZC-12] 保存中反馈：落盘+加密+写记忆都在这一步，此前按钮一动不动 -->
          {{ isSaving ? '保存中…' : (editingInstanceId ? '更新' : '保存') }}
        </button>
      </div>
    </div>

    <!-- ═══ 已配置页面列表 ═══ -->
    <div v-else key="list" class="list-section">
      <!-- [ZC-10] 当前目标状态行：**只读状态**（2026-12-08 起不再提供「设为当前」按钮）。
           改目标的唯一入口是正文打 @，那一下既完成选择也把它记进 config.json；
           在这儿再放一个按钮就是同一个值开第二扇门——而且按钮改了主窗不跟着变，
           反而更糟。loaded 后才渲染，骨架期不出现（否则会先说一句假话）。 -->
      <div v-if="loaded" class="default-target-card" :class="{ 'is-unset': !currentDefaultTarget }">
        <template v-if="currentDefaultTarget">
          <!-- [ZC-13] 图标走 TargetIcon 单一渲染点；[ZC-14] 平台名从状态行撤下（列表次行已有） -->
          <TargetIcon :platform-type="currentDefaultTarget.platform_type" variant="mono" />
          <span class="dt-key">当前发往</span>
          <span class="dt-name">{{ currentDefaultTarget.name }}</span>
          <span class="dt-hint">正文打 @ 换</span>
        </template>
        <template v-else>
          <span class="dt-empty">还没选过发送目标 —— 在正文打 @ 选一个</span>
        </template>
      </div>
      <!-- [ZC-03] 加载中：骨架占位（卡片几何与真实条目一致，数据到来不跳动）；不许在数据未落地前说"还没有配置" -->
      <div v-if="!loaded" class="instance-list" aria-hidden="true">
        <div v-for="i in 3" :key="i" class="instance-card skeleton-card">
          <span class="skeleton-line w-name"></span>
          <span class="skeleton-line w-meta"></span>
        </div>
      </div>
      <div v-else-if="instances.length === 0" class="empty-state">
        <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="var(--gray-scrollbar)"
          stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <rect x="2" y="3" width="20" height="18" rx="2"/>
          <path d="M12 8v8M8 12h8"/>
        </svg>
        <p>还没有配置任何发送页面</p>
        <p class="empty-hint">点击下方按钮，或顶栏的「＋ 新增目标」</p>
        <!-- [ZC-12] 空态给真实动线：文案让用户去点顶栏 40px 高的按钮，不如直接给按钮 -->
        <button class="empty-action-btn" @click="openAddModal">添加第一个目标</button>
      </div>
      <div v-else class="instance-list">
        <!-- [ZC-12] 整卡可点进编辑（此前卡片看着能点、点正文毫无反应）；键盘 Enter/Space 同样可达
             [ZC-14] 一个动作一个入口：行尾只留删除，平台名与写入方式降为次行文字 -->
        <template v-for="row in rows" :key="row.inst.id">
          <!-- [ZC-14] 确认态是**独立元素**：不继承整行的 role/tabindex/@click，
               否则点确认行空白处会冒进编辑（删除/取消仍是真 button） -->
          <div v-if="showDeleteConfirm === row.inst.id" class="instance-card is-confirming">
            <span class="confirm-q">删除「<b>{{ row.inst.name }}</b>」？</span>
            <button class="row-btn danger-solid" @click="deleteInstance(row.inst.id)" aria-label="确认删除">删除</button>
            <button :ref="(el) => bindConfirmCancel(el)" class="row-btn" @click="cancelDelete" aria-label="取消删除">取消</button>
          </div>
          <div v-else class="instance-card is-clickable"
            role="button" tabindex="0" :aria-label="`编辑 ${row.inst.name}`"
            @click="openEditModal(row.inst)"
            @keydown.enter.prevent="openEditModal(row.inst)"
            @keydown.space.prevent="openEditModal(row.inst)">
            <TargetIcon :platform-type="row.inst.platform_type" variant="mono" />
            <div class="instance-text">
              <span class="instance-name">{{ row.inst.name }}</span>
              <span class="instance-type">{{ row.typeName }}<template v-if="row.mode"> · {{ row.mode }}</template></span>
            </div>
            <button :ref="(el) => bindDeleteBtn(row.inst.id, el)" class="icon-btn danger"
              @click.stop="askDelete(row.inst.id)" title="删除" aria-label="删除">
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor"
                stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="3 6 5 6 21 6"/>
                <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>
              </svg>
            </button>
          </div>
        </template>
      </div>
    </div>
    <!-- 配置窗是独立 webview（独立 JS 上下文），useToast 的队列必须由本窗口内的 ToastLayer 渲染 -->
    <ToastLayer />
  </div>
</template>

<style scoped>
.config-app {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--bg-page);
  font-family: var(--font-sans);
  -webkit-font-smoothing: antialiased;
  overflow: hidden;
  /* [ZC-14] 本窗专用几何（行高在行/确认行/骨架三处共用）；
     36 高直接复用 --control-h-lg，不再另立同值变量 */
  --cfg-row-h: 44px;
}

/* ═══ 顶栏 ═══ */
.config-titlebar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 var(--space-14) 0 var(--space-16);
  height: var(--titlebar-h);
  background: var(--accent-light);
  /* 不画下边线：与主窗顶栏同一处理，底色色差完成分层 */
  flex-shrink: 0;
  cursor: default;
  user-select: none;
}
/* [ZC-12] 窗口标题：管理窗顶栏此前没有一个字说明这是什么窗口 */
.config-title {
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--fg);
  letter-spacing: 0.01em;
  /* [ZC-14] 编辑态标题含实例名，过长时截断，不许挤掉右侧按钮 */
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.title-actions {
  display: flex;
  align-items: center;
  gap: var(--space-8);
  flex-shrink: 0;
}
/* [ZC-14] 顶栏按钮统一 28 高：图标钮 28×28，带字钮按内容宽（此前返回钮写死 148 宽） */
.tb-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--space-4);
  height: var(--control-h-sm);
  padding: 0 var(--space-10);
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--fg-secondary);
  font-family: var(--font-sans);
  font-size: var(--text-xs);
  font-weight: 600;
  white-space: nowrap;
  cursor: pointer;
  /* 只过渡真正会变的属性；transform 必须留（:active 用缩放反馈） */
  transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease,
    border-color var(--dur-fast) ease, transform var(--dur-fast) ease;
}
.tb-btn.is-icon { width: var(--control-h-sm); padding: 0; }
.tb-btn:hover { background: var(--gray-hover); color: var(--fg); }
.tb-btn:active { transform: scale(0.98); }
/* 新增目标：描边沿用系统控件同款 --control-border，文字用可读主色（零新增 token） */
.add-new-btn {
  background: var(--bg);
  border-color: var(--control-border);
  color: var(--accent-strong);
}
.add-new-btn:hover { background: var(--bg); border-color: var(--accent-strong); }
/* [ZC-12] 返回/关闭的 dirty 确认态：危险强调（危险确认统一交互，同删除确认） */
.tb-btn.confirm-exit,
.close-win-btn.confirm-exit {
  background: var(--danger-bg);
  color: var(--danger);
}
.tb-btn.confirm-exit:hover { background: var(--danger-bg); color: var(--danger); }
/* 关闭按钮（无边框窗口自绘） */
.close-win-btn {
  width: var(--btn-size);
  height: var(--btn-size);
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  border-radius: var(--radius-sm);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease;
  padding: 0;
}
.close-win-btn:hover {
  background: var(--danger-bg);
  color: var(--danger);
}
/* [ZC-14] 表单态分三段：内层滚动 + 窗口级固定动作条。
   两层都要 min-height:0，否则 flex 子项按内容高度撑开，滚动失效、底部按钮被挤出窗口 */
.edit-section {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg);
}
.edit-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: var(--space-16);
}
.edit-form {
  display: flex;
  flex-direction: column;
  gap: var(--space-12);
}
/* [ZC-14] 分组块：浅底承载一组字段，块内 10、块间 12（设计稿 §4 的分区感） */
.grp {
  background: var(--gray-input-bg);
  border: 1px solid var(--border-color);
  border-radius: var(--radius-md);
  padding: var(--space-12);
}
.grp-title {
  font-size: var(--text-2xs);
  font-weight: 600;
  color: var(--muted);
  letter-spacing: 0.06em;
  margin-bottom: var(--space-8);
}
.grp .form-row + .form-row { margin-top: var(--space-10); }
.form-row {
  display: flex;
  flex-direction: column;
  gap: var(--space-6);
}
.form-label {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--fg);
  display: flex;
  align-items: center;
  gap: var(--space-6);
}
.field-hint {
  font-size: var(--text-xs);
  color: var(--muted);
  margin-top: var(--space-2);
  line-height: 1.4;
}
.browse-btn {
  margin-left: auto;
  padding: var(--space-2) var(--space-8);
  border: 1px solid var(--control-border);
  border-radius: var(--radius-xs);
  background: var(--bg);
  font-size: var(--text-2xs);
  color: var(--fg-secondary);
  cursor: pointer;
  transition: background-color var(--dur-fast), border-color var(--dur-fast);
  font-family: var(--font-sans);
}
.browse-btn:hover { background: var(--gray-hover); border-color: var(--gray-scrollbar); }

.platform-select {
  position: relative;
}
/* 下拉箭头：CSS 描边绘制，随主题 --muted 变色（替代写死颜色的 data-URI，方案 C-6） */
.platform-select::after {
  content: '';
  position: absolute;
  right: var(--space-14);
  top: 50%;
  width: var(--space-8);
  height: var(--space-8);
  border-right: 2px solid var(--muted);
  border-bottom: 2px solid var(--muted);
  transform: translateY(-70%) rotate(45deg);
  pointer-events: none;
}
.platform-select select {
  width: 100%;
  height: var(--control-h-lg);
  padding: 0 var(--space-32) 0 var(--space-12);
  border: 1px solid var(--control-border);
  border-radius: var(--radius-md);
  background: var(--bg);
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--fg);
  cursor: pointer;
  outline: none;
  appearance: none;
  font-family: var(--font-sans);
  transition: border-color var(--dur-fast);
}
.platform-select select:focus {
  border-color: var(--accent-strong);
  background-color: var(--bg);
  box-shadow: var(--shadow-focus);
}
.platform-select select:disabled {
  opacity: 0.6;
  cursor: not-allowed;
  background-color: var(--gray-hover);
}

.form-input {
  width: 100%;
  height: var(--control-h-lg);
  padding: 0 var(--space-12);
  border: 1px solid var(--control-border);
  border-radius: var(--radius-md);
  font-size: var(--text-sm);
  color: var(--fg);
  /* [ZC-14] 输入框白底、分组块浅底：控件与承载面分层（此前两处同底色，输入框看不见边界） */
  background: var(--bg);
  outline: none;
  font-family: var(--font-sans);
  transition: border-color var(--dur-fast), box-shadow var(--dur-fast);
  box-sizing: border-box;
}
/* 凭证 / Target ID 用等宽（方案 4.8.2：名称等自然语言字段一律不用等宽） */
.form-input.input-mono { font-family: var(--font-mono); }
.form-input:focus {
  border-color: var(--accent-strong);
  background: var(--bg);
  box-shadow: var(--shadow-focus);
}
.form-input::placeholder { color: var(--placeholder); }

.input-with-toggle {
  position: relative;
  display: flex;
  align-items: center;
}
.input-with-toggle .form-input {
  padding-right: var(--control-h-lg);
}
.toggle-visibility {
  position: absolute;
  right: var(--space-4);
  width: var(--btn-size);
  height: var(--btn-size);
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  border-radius: var(--radius-sm);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color var(--dur-fast), color var(--dur-fast);
  padding: 0;
}
.toggle-visibility:hover {
  background: var(--gray-hover);
  color: var(--fg-secondary);
}

/* [ZC-14] 发送方式：分段直选（原生 radio + label，选中/焦点都靠 CSS，无 JS）。
   原生圆点视觉隐藏后，焦点环必须由 label 承接，否则键盘用户看不见焦点在哪。 */
.seg {
  position: relative;
  display: flex;
  gap: var(--space-2);
  height: var(--control-h-md);
  padding: var(--space-2);
  background: var(--gray-border);
  border-radius: var(--radius-md);
}
.seg-input {
  position: absolute;
  width: 1px;
  height: 1px;
  opacity: 0;
  pointer-events: none;
}
.seg-label {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  border-radius: var(--radius-sm);
  color: var(--fg-secondary);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  transition: background-color var(--dur-fast), color var(--dur-fast);
}
.seg-input:checked + .seg-label {
  background: var(--bg);
  color: var(--accent-strong);
  box-shadow: var(--shadow-e1);
}
.seg-input:focus-visible + .seg-label { box-shadow: var(--shadow-focus); }

/* [ZC-14] 底部动作条：窗口级固定 56 高（设计值），测试在左、保存贴右 */
.form-foot {
  flex: none;
  height: 56px;
  display: flex;
  align-items: center;
  gap: var(--space-10);
  padding: 0 var(--space-16);
  border-top: 1px solid var(--border-color);
  background: var(--bg);
}
/* 测试成功只出一个小状态点，不再用整行提示把按钮顶走 */
.foot-stat {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  font-size: var(--text-2xs);
  color: var(--success-text);
}
.foot-dot {
  width: var(--space-6);
  height: var(--space-6);
  border-radius: var(--radius-full);
  background: var(--success-text);
}
.action-btn {
  height: var(--control-h-md);
  padding: 0 var(--space-14);
  border: none;
  border-radius: var(--radius-md);
  font-size: var(--text-sm);
  font-weight: 600;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--space-6);
  font-family: var(--font-sans);
  transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease;
}
.action-btn:disabled { opacity: 0.45; cursor: not-allowed; }
.test-btn { background: var(--gray-hover); color: var(--fg); }
.test-btn:hover:not(:disabled) { background: var(--gray-border); }
.save-btn {
  margin-left: auto;
  padding: 0 var(--space-18);
  background: var(--accent-fill);
  color: var(--fg-on-accent);
}
.save-btn:hover:not(:disabled) { background: var(--accent-fill-hover); }

/* ═══ 实例列表 ═══ */
.list-section {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: var(--space-16);
}
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: var(--space-28) var(--space-20);
  color: var(--muted);
  text-align: center;
}
.empty-state p {
  margin: 0;
  font-size: var(--text-sm);
  font-weight: 500;
}
.empty-hint {
  margin-top: var(--space-6) !important;
  font-size: var(--text-xs) !important;
  font-weight: 400 !important;
  color: var(--placeholder);
}
/* [ZC-12] 空态主行动按钮：文案之外给真实动线（与顶栏加号钮同规格配色） */
.empty-action-btn {
  margin-top: var(--space-12);
  height: var(--control-h-sm);
  padding: 0 var(--space-16);
  border: none;
  border-radius: var(--radius-md);
  background: var(--accent-fill);
  color: var(--fg-on-accent);
  font-family: var(--font-sans);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  transition: background var(--dur-fast) ease;
}
.empty-action-btn:hover { background: var(--accent-fill-hover); }

.instance-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-6);
}
/* [ZC-14] 行高 44、无边框、hover 只给底色：8 条目标在 420×580 里一行一个动作，
   去掉边框后视线上不再是一排盒子，靠 hover 底色反馈可点。 */
.instance-card {
  display: flex;
  align-items: center;
  gap: var(--space-10);
  height: var(--cfg-row-h);
  padding: 0 var(--space-10);
  border-radius: var(--radius-md);
  background: transparent;
  transition: background-color var(--dur-fast) ease;
}
/* [ZC-12] 整卡可点进编辑：cursor 跟手 + 键盘可达（Enter/Space 由模板绑定，焦点环走全局 :focus-visible） */
.instance-card.is-clickable {
  cursor: pointer;
}
.instance-card.is-clickable:hover {
  background: var(--gray-hover);
}
/* [ZC-14] 删除确认就地换整行：行高不变、其它行一格不动；浅红底 + 一句问句 + 真按钮 */
.instance-card.is-confirming {
  gap: var(--space-8);
  background: var(--danger-bg);
}
.confirm-q {
  flex: 1;
  min-width: 0;
  font-size: var(--text-xs);
  color: var(--fg);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.confirm-q b { font-weight: 600; }
/* 行内小按钮：删除实心危险、取消描边 */
.row-btn {
  flex: none;
  height: var(--control-h-xs);
  padding: 0 var(--space-10);
  border: 1px solid var(--border-color);
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--fg-secondary);
  font-family: var(--font-sans);
  font-size: var(--text-2xs);
  font-weight: 600;
  cursor: pointer;
  transition: background-color var(--dur-fast) ease, border-color var(--dur-fast) ease,
    color var(--dur-fast) ease;
}
.row-btn:hover { border-color: var(--muted); color: var(--fg); }
.row-btn.danger-solid {
  border-color: var(--danger);
  background: var(--danger);
  color: var(--fg-on-accent);
}
.row-btn.danger-solid:hover {
  border-color: var(--danger);
  background: var(--danger);
  color: var(--fg-on-accent);
}

/* [ZC-10] 当前目标状态行：**只读状态**，不是第二扇改目标的门（2026-12-08）。
   改目标唯一入口是正文打 @ —— 那一下既完成选择、也把它记进 config.json。
   这里只回答"现在发往哪儿"，不再提供按钮。[ZC-14] 收成 36 高一行的状态条。 */
.default-target-card {
  display: flex;
  align-items: center;
  gap: var(--space-8);
  height: var(--control-h-lg);
  padding: 0 var(--space-10);
  background: var(--accent-light);
  border-radius: var(--radius-md);
  margin-bottom: var(--space-12);
}
.default-target-card.is-unset { background: var(--gray-input-bg); }
/* 「当前发往」是标签，名字是主体，指路在右端 */
.dt-key {
  flex: none;
  font-size: var(--text-2xs);
  color: var(--muted);
}
.dt-name {
  flex: 1;
  min-width: 0;
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--fg);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.dt-empty {
  font-size: var(--text-xs);
  color: var(--muted);
}
/* 改目标的指路：按钮拆了，这里必须留一句"去哪改"，否则用户找不到入口。
   颜色用 --muted（不再额外降透明度——那会把对比度压到 4.5 以下） */
.dt-hint {
  flex: none;
  font-size: var(--text-2xs);
  color: var(--muted);
}

/* [ZC-03] 加载骨架：复用 .instance-card 几何（同 padding/间距），只把内容换成呼吸占位条；
   占位条高度 = 真实行字高（--text-md / --text-xs），数据到来时不会跳动 */
.skeleton-card {
  flex-direction: column;
  align-items: stretch;
  justify-content: center;
  gap: var(--space-8);
  cursor: default;
}
/* 骨架不带 .is-clickable，本就吃不到 hover 底色，无需再单独压制 */
.skeleton-line {
  display: block;
  height: var(--text-md);
  border-radius: var(--radius-sm);
  background: var(--bg-hover);
  animation: skeleton-breathe 1.4s ease-in-out infinite;
}
.skeleton-line.w-meta { height: var(--text-xs); width: 26%; }
.skeleton-line.w-name { width: 42%; }
@keyframes skeleton-breathe {
  0%, 100% { opacity: 0.55; }
  50% { opacity: 1; }
}
.instance-text {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
}
.instance-name {
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--fg);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* [ZC-14] 次行「平台名 · 写入方式」：一行文字，超长截断（此前是徽标 + 追加/子页面 两个色块） */
.instance-type {
  font-size: var(--text-2xs);
  color: var(--muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.icon-btn {
  width: var(--btn-size);
  height: var(--btn-size);
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  border-radius: var(--radius-sm);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease,
    opacity var(--dur-fast) ease;
  padding: 0;
}
.icon-btn:hover { background: var(--gray-hover); color: var(--fg); }
/* [ZC-12] 删除图标默认即危险色（此前红只在 hover 出现，破坏性入口不可隐身） */
.icon-btn.danger { color: var(--danger); opacity: 0.72; }
.icon-btn.danger:hover { opacity: 1; background: var(--danger-bg); }

/* [ZC-12] 视图切换改瞬时（原 out-in 交叉期约 200ms 空白帧），过渡 CSS 一并移除 */

</style>