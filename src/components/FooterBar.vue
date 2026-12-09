<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount } from 'vue'
import type { PlatformInstance } from '../types/platform'

defineProps<{
  instances: PlatformInstance[]
  currentTarget: PlatformInstance | null
  wordCount: number
}>()

const emit = defineEmits<{
  'open-config': []
  'open-hotkey': []
  'open-data-dir': []
  'clear': []
  'check-update': []
}>()

const showMenu = ref(false)

// ── 清空笔记（两步确认防误触，3 秒无操作还原）──
const confirmingClear = ref(false)
let clearTimer: ReturnType<typeof setTimeout> | null = null
function onClearClick() {
  if (confirmingClear.value) {
    emit('clear')
    confirmingClear.value = false
    if (clearTimer) { clearTimeout(clearTimer); clearTimer = null }
  } else {
    confirmingClear.value = true
    if (clearTimer) clearTimeout(clearTimer)
    clearTimer = setTimeout(() => { confirmingClear.value = false }, 3000)
  }
}

function toggleMenu() {
  showMenu.value = !showMenu.value
}

function closeMenu() {
  showMenu.value = false
}

function handleAddPlatform() {
  closeMenu()
  emit('open-config')
}

function handleHotkey() {
  closeMenu()
  emit('open-hotkey')
}

function handleOpenDataDir() {
  closeMenu()
  emit('open-data-dir')
}

function handleCheckUpdate() {
  closeMenu()
  emit('check-update')
}

// 点击外部关闭菜单
onMounted(() => {
  document.addEventListener('click', onDocClick)
})
onBeforeUnmount(() => {
  document.removeEventListener('click', onDocClick)
  if (clearTimer) { clearTimeout(clearTimer); clearTimer = null }
})
function onDocClick(e: MouseEvent) {
  if (showMenu.value && !(e.target as HTMLElement).closest('.settings-group')) {
    closeMenu()
  }
}
</script>

<template>
  <footer class="footer-bar">
    <div class="footer-left">
      <!-- 无平台：提示配置 -->
      <button v-if="instances.length === 0" class="target-btn no-target" @click.stop="$emit('open-config')"
        title="配置发送页面" aria-label="配置发送页面">
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor"
          stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/>
          <line x1="12" y1="16" x2="12.01" y2="16"/>
        </svg>
        <span>去配置</span>
      </button>

      <!-- 有平台：只报状态。视觉沿用原药丸（与正文 @ 同一语言），只是不再可操作 -->
      <!-- 无目标时必须留一句指路：这块不可点（pointer-events 关掉），没有 tooltip
           用户就只剩"点它没反应"这一种体验，不知道换目标的入口在正文 @ -->
      <div v-else class="target-status" :title="currentTarget?.name ?? '在正文打 @ 选择发送目标'">
        <span v-if="currentTarget" class="target-mention platform-mention">
          <span class="tm-at">@</span><span class="tm-text">{{ currentTarget.name }}</span>
        </span>
        <span v-else class="target-mention platform-mention placeholder">
          <span class="tm-text">@选择页面</span>
        </span>
      </div>
    </div>
    <div class="footer-right">
      <!-- 清空笔记（两步确认防误触） -->
      <button class="footer-btn clear-btn" :class="{ confirming: confirmingClear }"
        @click.stop="onClearClick"
        :title="confirmingClear ? '再次点击确认清空' : '清空笔记'"
        :aria-label="confirmingClear ? '再次点击确认清空笔记' : '清空笔记'">
        <svg v-if="!confirmingClear" width="14" height="14" viewBox="0 0 24 24" fill="none"
          stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <polyline points="3 6 5 6 21 6"/>
          <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>
          <line x1="10" y1="11" x2="10" y2="17"/><line x1="14" y1="11" x2="14" y2="17"/>
        </svg>
        <span v-else class="clear-confirm-text">确认清空？</span>
      </button>
      <!-- 设置按钮 + 下拉菜单 -->
      <div class="settings-group">
        <button class="footer-btn" @click.stop="toggleMenu" title="设置" aria-label="设置">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none"
            stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="3.5"/>
            <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>
          </svg>
        </button>
        <Transition name="menu-fade">
          <div v-if="showMenu" class="settings-menu">
            <button class="settings-item" @click.stop="handleAddPlatform" aria-label="管理页面">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none"
                stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="16"/>
                <line x1="8" y1="12" x2="16" y2="12"/>
              </svg>
              <span>管理页面</span>
            </button>
            <button class="settings-item" @click.stop="handleHotkey" aria-label="快捷键设置">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none"
                stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect x="2" y="4" width="20" height="16" rx="2"/>
                <path d="M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M8 16h8"/>
              </svg>
              <span>快捷键设置</span>
            </button>
            <button class="settings-item" @click.stop="handleOpenDataDir" aria-label="打开数据文件夹">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none"
                stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
              </svg>
              <span>打开数据文件夹</span>
            </button>
            <button class="settings-item" @click.stop="handleCheckUpdate" aria-label="检查更新">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none"
                stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="23 4 23 10 17 10"/>
                <path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/>
              </svg>
              <span>检查更新</span>
            </button>
          </div>
        </Transition>
      </div>
      <span class="word-count"><span class="wc-num">{{ wordCount }}</span><span class="wc-unit"> 字</span></span>
    </div>
  </footer>
</template>

<style scoped>
/* ═══ 底栏 ═══ */
.footer-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-8) var(--space-14) var(--space-10);
  min-height: 40px;
  background: var(--bg);
  flex-shrink: 0;
  user-select: none;
  cursor: default;
  /* 界面文字统一 --font-sans；仅目标名称沿用内容字体（方案 F-1） */
  font-family: var(--font-sans);
}
.footer-left {
  display: flex;
  align-items: center;
  gap: 0;
  min-width: 0;
  flex: 1;
  overflow: visible;
}
.footer-right {
  display: flex;
  align-items: center;
  gap: var(--space-10);
  flex-shrink: 0;
}

/* 无平台按钮 */
.target-btn {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  padding: var(--space-6) var(--space-8);
  border: none;
  background: transparent;
  cursor: pointer;
  border-radius: var(--radius-xs);
  transition: all var(--dur-fast);
  white-space: nowrap;
  line-height: 1;
}
.target-btn:hover { background: var(--bg-hover); }
.target-btn.no-target {
  color: var(--muted);
  font-size: var(--text-xs);
}

/* ═══ 发送目标状态（只读）═══ */
/* 药丸造型原样沿用全局 .platform-mention——那是正文 @ 的同一视觉语言，不另造一套。
   只摘掉"这里能点"的三处暗示：下拉箭头、手型光标、hover 高亮。
   换目标去正文打 @。 */
.target-status {
  display: flex;
  align-items: center;
  min-width: 0;
}
/* pointer-events 关掉：连 hover 都不触发，只读状态不该有任何点击反馈 */
/* 标签（tag）形态：圆角 8 + 淡底 + 1px 发丝边 + 紧内边距。
   4 太方（看着像输入框），50% 又变成按钮；8 在 21 高的标签上只剩 5px 直边，
   四角全是弧，读起来是"圆润的小名签"。 */
.target-status .platform-mention {
  pointer-events: none;
  background: var(--bg-hover);
  border-color: var(--border-color);
  border-radius: var(--radius-md);
  padding: var(--space-2) var(--space-6);
  color: var(--fg);
  font-weight: 400;
}
.tm-at {
  color: var(--muted);
}
/* 标签的排版：比正文小一号、行高收紧，长度超了省略 */
.target-mention {
  display: inline-flex;
  align-items: center;
  font-family: var(--font-editor);
  font-size: var(--text-xs);
  line-height: var(--text-xs-lh);
  max-width: 160px;
  overflow: hidden;
}
.tm-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* 空态：同一个标签壳，只把字降成次要色 —— 位置和尺寸都不跳 */
.target-mention.placeholder {
  color: var(--muted);
  background: var(--bg-hover);
  border-color: var(--border-color);
}

/* 字数统计 */
.word-count {
  font-size: var(--text-2xs);
  color: var(--muted);
}

/* 表单控件默认不继承父级字体（UA 样式表行为），统一拉回组件字体栈（--font-editor） */
.footer-bar button {
  font-family: inherit;
}

/* 底栏设置按钮 */
.footer-btn {
  width: var(--btn-size);
  height: var(--btn-size);
  border: none;
  background: transparent;
  color: var(--fg-secondary);
  cursor: pointer;
  border-radius: var(--radius-sm);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all var(--dur-fast);
}
.footer-btn:hover {
  background: var(--bg-hover);
  color: var(--fg);
}

/* 清空按钮（两步确认态） */
.clear-btn { color: var(--fg-secondary); }
.clear-btn.confirming {
  width: 88px;
  padding: 0;
  color: var(--danger);
  background: var(--danger-bg);
}
.clear-confirm-text {
  font-size: var(--text-xs);
  font-weight: 600;
  white-space: nowrap;
}

/* 设置按钮组 */
.settings-group {
  position: relative;
}

/* 设置下拉菜单（尺寸与 InstanceMenu 同一档方言：radius/padding/字号统一） */
.settings-menu {
  position: absolute;
  bottom: calc(100% + var(--space-4));
  right: 0;
  background: var(--bg);
  border: 1px solid var(--border-color);
  border-radius: var(--radius-md);
  padding: var(--space-4);
  min-width: 160px;
  box-shadow: var(--shadow-e2);
  z-index: var(--z-dropdown);
  font-family: var(--font-sans);
}
.settings-item {
  display: flex;
  align-items: center;
  gap: var(--space-8);
  width: 100%;
  height: var(--menu-row-h);
  padding: 0 var(--space-8);
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--fg);
  cursor: pointer;
  white-space: nowrap;
  text-align: left;
  transition: background var(--dur-fast);
}
.settings-item:hover {
  background: var(--bg-hover);
}
.settings-item svg {
  color: var(--muted);
  flex-shrink: 0;
}

/* 菜单过渡 */
.menu-fade-enter-active,
.menu-fade-leave-active {
  transition: opacity var(--dur-fast) ease;
}
.menu-fade-enter-from,
.menu-fade-leave-to {
  opacity: 0;
}

/* 窄窗压缩（方案 4.11）：字数只留数字，药丸进一步收窄，底栏内边距收紧 */
@media (max-width: 359px) {
  .footer-bar { padding: var(--space-8) var(--space-10) var(--space-10); }
  .wc-unit { display: none; }
  .target-mention { max-width: 130px; }
}

</style>