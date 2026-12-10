<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import type { InstanceItem } from '../types/platform'
import TargetIcon from './TargetIcon.vue'
import { cssPx } from '../styles/cssToken'
import { scrollRowIntoList } from '../composables/listScroll'

// ═══ 平台实例选择列表 —— 底栏目标弹窗 / 编辑器 @ 列表的唯一格式真源 ═══
// 行格式（单色图标 + 名字 + 当前标记）、按平台分组、键盘上下/回车导航、
// 悬停态、滚动跟随、空态、图标映射，均只在此处定义；消费方只负责定位与选后行为。

const props = withDefaults(defineProps<{
  items: InstanceItem[]
  activeId?: string | null   // 当前正在使用的目标（名字走主色 + 「当前」标记）
  maxHeight?: string         // 弹窗最大高度（定位策略由消费方决定）
  query?: string             // [ZC-09] 当前搜索词：命中字符高亮；空态据此区分"搜不到"与"没配置"
}>(), {
  activeId: null,
  maxHeight: 'var(--menu-max-h)',
  query: '',
})

const emit = defineEmits<{
  select: [item: InstanceItem]
}>()

const selectedIndex = ref(0)
const listRef = ref<HTMLElement | null>(null)
const lineRef = ref<HTMLElement | null>(null)

/** [滚动线] 原生滚动条整根藏掉，自己画一条 2px 的线浮在右边缘：
 *  原生条无论怎么调都会占 3px 宽、带一段视觉块，窄弹层里像一根柱子；
 *  线不占宽、不参与布局，位置直接由 scrollTop 比例算出来。
 *  最小可见长度读 --scroll-line-min-h（与 CSS 的 width/height 同源），滚动时每帧不重复读样式。 */
let lineMinH = 0
function minLineH(): number {
  if (!lineMinH) lineMinH = cssPx('--scroll-line-min-h', 20)
  return lineMinH
}
function updateLine() {
  const el = listRef.value
  const line = lineRef.value
  if (!el || !line) return
  const view = el.clientHeight
  const total = el.scrollHeight
  if (total <= view + 1) {
    line.style.opacity = '0'
    return
  }
  const h = Math.max(minLineH(), Math.round((view / total) * view))
  const max = total - view
  const y = max > 0 ? Math.round((el.scrollTop / max) * (view - h)) : 0
  line.style.opacity = '1'
  line.style.height = `${h}px`
  line.style.transform = `translateY(${y}px)`
}

// [ZC-11] 当前目标置顶（用户打开列表首先要确认"现在发给谁"），其余维持录入顺序。
// 分组之后这条规则变成"当前目标所在的平台排到第一组、它在组内排第一"，仍然成立。
const orderedItems = computed(() => {
  if (!props.activeId) return props.items
  const cur = props.items.find(i => i.id === props.activeId)
  if (!cur) return props.items
  return [cur, ...props.items.filter(i => i.id !== props.activeId)]
})

/** [ZC-15] 按平台分组：组序 = 平台首次出现在列表里的顺序，不按字典序（用户记得的是"我什么时候加的"）。
 *  index 是**扁平序号**，与 selectedIndex 同一套坐标系 —— 键盘 ↑↓ 跨组连续走，
 *  不另造第二套索引（两套索引必然打架，[ZC-07] 已在 hover 上踩过一次）。 */
const groups = computed(() => {
  const out: Array<{ key: string; name: string; items: Array<{ item: InstanceItem; index: number }> }> = []
  const byKey = new Map<string, (typeof out)[number]>()
  orderedItems.value.forEach((item, index) => {
    let g = byKey.get(item.platform_type)
    if (!g) {
      g = { key: item.platform_type, name: item.typeName, items: [] }
      byKey.set(item.platform_type, g)
      out.push(g)
    }
    g.items.push({ item, index })
  })
  return out
})

/** 只有一个平台时不画组标题：一个组标题 + 一行数量是纯噪音，等于把简单的东西做复杂 */
const showGroupTitle = computed(() => groups.value.length > 1)

/** [m-21] 打开时把高亮定位到「当前目标」而不是永远第一项：
 *  用户打开列表就是为了确认/改当前目标，光标落在第一项会让人多按一次方向键。
 *  [ZC-11] 当前目标已置顶，定位到第 0 项即它；无 activeId 时也定位 0。 */
function syncSelectedToActive() {
  const idx = props.activeId
    ? orderedItems.value.findIndex(i => i.id === props.activeId)
    : -1
  selectedIndex.value = idx >= 0 ? idx : 0
}

watch(() => props.items, () => {
  syncSelectedToActive()
}, { immediate: true })

// [m-21] activeId 也会自己变：编辑器里改 @mention 目标会同步底栏当前目标（App.vue 的
// onMentionChange）。只盯 items 的话，重开列表时高亮仍停在上次鼠标点的那项，
// 一按回车就选错目标。两项都要跟。
watch(() => props.activeId, () => {
  syncSelectedToActive()
}, { immediate: true })

// ── 平台图标字形 [ZC-10] 已上收 types/platform.ts 单一源，此处仅消费 ──

// 键盘选中项自动滚动到可见区域。
// [2026-12-10 回归修复] 只滚列表自己（scrollRowIntoList），不用 scrollIntoView——
// 后者会连带滚动祖先，弹层出窗时把整页滚走。写法真源在 composables/listScroll.ts。
async function scrollSelectedIntoView() {
  await nextTick()
  const list = listRef.value
  if (!list) return
  const selected = list.querySelector('.inst-item.is-selected') as HTMLElement | null
  if (selected) scrollRowIntoList(list, selected, cssPx('--menu-pad-y', 8))
}
watch(selectedIndex, () => { void scrollSelectedIntoView() })

// [m-21] 首次挂载补一次滚动：高亮在 setup 阶段就由 immediate 的 watch 定好了，
// selectedIndex 之后不再变化 → 上面的 watch 不会触发。实例超过一屏（默认 8 行）时，
// 打开弹窗看不到高亮，按一下 ↓ 才突然跳过去。
onMounted(() => {
  void scrollSelectedIntoView()
  void nextTick(updateLine)
})

function onKeyDown(event: KeyboardEvent): boolean {
  if (orderedItems.value.length === 0) return false
  if (event.key === 'ArrowUp') {
    selectedIndex.value = (selectedIndex.value + orderedItems.value.length - 1) % orderedItems.value.length
    return true
  }
  if (event.key === 'ArrowDown') {
    selectedIndex.value = (selectedIndex.value + 1) % orderedItems.value.length
    return true
  }
  if (event.key === 'Enter' || event.key === ' ') {
    // [ZC-07] 统一 preventDefault：否则 button 原生 Enter/Space click 与外层 keydown
    // 各触发一次选中（双次发送的来源）；高亮只有 selectedIndex 一套，回车选的就是它
    event.preventDefault()
    selectItem(selectedIndex.value)
    return true
  }
  return false
}

/** [ZC-07] 悬停 = 意图选中：只在鼠标真正移动（mousemove）时把 selectedIndex 同步过来。
 *  此前是 mouseenter/mouseleave 维护一套独立的 hoverIndex，与键盘 selectedIndex 两套高亮
 *  打架——键盘停在第 3 行、鼠标恰好滑过第 1 行时按回车，选中的是 hover 行且界面看不出来。
 *  现在高亮永远只有一个，且与回车将要选中的那一项一致（"最后一次有效输入"为准）。
 *  mouseleave 不再清高亮：离开列表后高亮留在最后悬停项，仍是"最后一次输入"。 */
function onItemHover(index: number) {
  if (selectedIndex.value !== index) selectedIndex.value = index
}

function selectItem(index: number) {
  const item = orderedItems.value[index]
  if (item) emit('select', item)
}

/** [ZC-09] 把 text 按 query 命中位置切成分段数组：命中段标 hit=true，模板里包 <mark>。
 *  大小写不敏感（与 items 的 toLowerCase 筛选口径一致）；query 为空或不在 text 里
 *  返回单段原文。搜索串是多字段拼接（名字/类型/key），这里对每个字段单独找命中。 */
function splitHit(text: string, q: string): Array<{ t: string; hit: boolean }> {
  if (!q) return [{ t: text, hit: false }]
  const lower = text.toLowerCase()
  const ql = q.toLowerCase()
  const out: Array<{ t: string; hit: boolean }> = []
  let i = 0
  while (i <= text.length) {
    const idx = lower.indexOf(ql, i)
    if (idx < 0) {
      out.push({ t: text.slice(i), hit: false })
      break
    }
    if (idx > i) out.push({ t: text.slice(i, idx), hit: false })
    out.push({ t: text.slice(idx, idx + q.length), hit: true })
    i = idx + q.length
  }
  return out
}

/** [m-21] Tab 焦点进入某行时，把「键盘选中」同步到该行：
 *  列表里只有一个**选中态**（整行浅底 + 左侧竖条），
 *  而「焦点在哪」由 base.css 的 `button:focus-visible` 实色环给出（≥3:1，看得见）。
 *  注意：这里**不能**写 outline:none —— scoped 选择器特异性高于全局 :focus-visible，
 *  会把键盘焦点提示整个抹掉（本行原来的 bug）。 */
function onItemFocus(index: number) {
  selectedIndex.value = index
}

defineExpose({ onKeyDown })
</script>

<template>
  <div class="inst-wrap">
  <div class="inst-menu" ref="listRef" v-if="orderedItems.length > 0" :style="{ maxHeight }" @scroll.passive="updateLine">
    <template v-for="(g, gi) in groups" :key="g.key">
      <!-- [ZC-15] 组标题 = 平台名 + 条数；只有一个平台时不出现 -->
      <div v-if="showGroupTitle" class="inst-group" :class="{ 'is-first': gi === 0 }">
        <span class="inst-group-name">{{ g.name }}</span>
        <span class="inst-group-count">{{ g.items.length }}</span>
      </div>
      <button
        v-for="row in g.items"
        :key="row.item.id"
        class="inst-item"
        :class="{
          'is-selected': row.index === selectedIndex,
          'is-current': row.item.id === activeId,
        }"
        @click="selectItem(row.index)"
        @focus="onItemFocus(row.index)"
        @mousemove="onItemHover(row.index)"
        :aria-label="row.item.label"
      >
        <TargetIcon :platform-type="row.item.platform_type" size="sm" variant="mono" class="inst-icon" />
        <span class="inst-name">
          <template v-for="(seg, si) in splitHit(row.item.name, props.query)" :key="si">
            <mark v-if="seg.hit" class="inst-hit">{{ seg.t }}</mark>
            <template v-else>{{ seg.t }}</template>
          </template>
        </span>
        <!-- [ZC-11] 当前目标：名字走主色 + 行内「当前」二字（竖条已让给键盘选中态，见样式） -->
        <span v-if="row.item.id === activeId" class="current-tag">当前</span>
      </button>
    </template>
  </div>
  <div class="inst-menu inst-empty" v-else :style="{ maxHeight }">
    <!-- [ZC-09] @ 场景（query 非空）零实例已被 allow 拦截不弹层，走到这里必然是"有实例但搜不到"；
         底栏目标弹窗（query 空）维持原文案 -->
    <template v-if="props.query">没有匹配「{{ props.query }}」的目标</template>
    <template v-else>无匹配平台</template>
  </div>
  <!-- 滚动线：不占宽、不参与布局，位置由 scrollTop 算出来 -->
  <div v-if="orderedItems.length > 0" class="inst-line" ref="lineRef"></div>
  </div>
</template>

<style scoped>
/* ═══ 容器 ═══ */
/* 外层只负责"宽度"和"滚动线的定位坐标系"：线必须挂在滚动容器外的定位容器里，
   挂在里面会跟着内容一起滚走 */
.inst-wrap {
  /* [ZC-15] 宽取 --menu-w：行内只剩「图标 + 名字」，宽度再随内容塌缩会让每行右边缘参差，
     分组标题也没地方放条数。窗口比它窄时（把主窗拖窄）跟着窗口收，左右各留 --list-edge-gap */
  position: relative;
  width: min(var(--menu-w), calc(100vw - var(--list-edge-gap) * 2));
  max-width: 100%;
}
.inst-menu {
  width: 100%;
  overflow-y: auto;
  /* 原生滚动条整根藏掉，改由 .inst-line 画一条 2px 线（不占宽、无轨道） */
  scrollbar-width: none;
  background: var(--bg);
  border: 1px solid var(--border-color);
  border-radius: var(--radius-lg);
  /* 上下留白不用 padding（会随内容滚走），改用下方 sticky 占位条 */
  padding: 0 var(--space-6);
  box-shadow: var(--shadow-e2);
  font-family: var(--font-sans);
  z-index: var(--z-dropdown);
}
.inst-menu::-webkit-scrollbar {
  display: none;
}
/* 滚动线：宽/内缩/最小长度都取 token，JS 算线长时读同一组，不各写一份 */
.inst-line {
  position: absolute;
  right: var(--scroll-line-inset);
  top: 0;
  width: var(--scroll-line-w);
  height: var(--scroll-line-min-h);
  border-radius: var(--radius-full);
  /* 2px 线要读得出来：--scrollbar-thumb 只有 10% 黑，在白底上等于消失 */
  background: color-mix(in srgb, var(--fg) 30%, transparent);
  opacity: 0;
  pointer-events: none;
  transition: opacity var(--dur-fast) linear;
}
/* 滚动时上下留白钉在边缘：内容从占位条下方滑过，永不贴边 */
.inst-menu::before,
.inst-menu::after {
  content: '';
  display: block;
  position: sticky;
  height: var(--menu-pad-y);
  background: var(--bg);
  z-index: var(--z-sticky);
}
.inst-menu::before {
  top: 0;
  border-radius: var(--radius-lg) var(--radius-lg) 0 0;
}
.inst-menu::after {
  bottom: 0;
  border-radius: 0 0 var(--radius-lg) var(--radius-lg);
}
/* 空态自带内边距，不需要占位条 */
.inst-empty::before,
.inst-empty::after { display: none; }
.inst-empty {
  padding: var(--space-8) var(--space-10);
  font-size: var(--text-xs);
  color: var(--muted);
  white-space: nowrap;
}

/* ═══ 分组标题 [ZC-15] ═══ */
.inst-group {
  display: flex;
  align-items: center;
  gap: var(--space-6);
  padding: var(--space-8) var(--space-10) var(--space-6);
}
/* 组之间一条发丝线；第一组不画（顶上就是弹窗边缘） */
.inst-group:not(.is-first) {
  border-top: 1px solid var(--border-color);
  margin-top: var(--space-2);
}
.inst-group-name {
  font-size: var(--text-2xs);
  font-weight: 600;
  letter-spacing: 0.1em;
  color: var(--muted);
  text-transform: uppercase;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.inst-group-count {
  margin-left: auto;
  font-size: var(--text-2xs);
  font-weight: 600;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}

/* ═══ 行 ═══ */
.inst-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: var(--space-10);
  width: 100%;
  height: var(--menu-row-h-lg);
  padding: 0 var(--space-10);
  margin: 0;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  /* button 不继承父级字体（UA 行为），显式拉回容器声明的字体栈 */
  font-family: inherit;
  font-size: var(--text-sm);
  color: var(--fg);
  cursor: pointer;
  white-space: nowrap;
  text-align: left;
  /* 不再 outline:none —— 那会把全局 :focus-visible 的实色焦点环压掉（scoped 特异性更高），
     键盘用户 Tab 进来后完全看不出焦点在哪。焦点环走 base.css 统一规则。 */
  transition: background var(--dur-fast);
}
.inst-item:hover,
.inst-item.is-selected {
  background: var(--bg-hover);
}
/* [ZC-15] 选中 = 整行浅底 + 左侧 2px 竖条（一个整块，不再套一圈内描边）。
   竖条只表示"回车会选这一行"，与"当前目标"（名字主色 + 「当前」）是两套语言。 */
/* 竖条上下留白由行高和条长算出来，行高改（34→别的）自动居中，不再写死 7px */
.inst-item.is-selected::before {
  content: '';
  position: absolute;
  left: 0;
  top: calc((var(--menu-row-h-lg) - var(--select-bar-h)) / 2);
  bottom: calc((var(--menu-row-h-lg) - var(--select-bar-h)) / 2);
  width: var(--select-bar-w);
  border-radius: var(--radius-xs);
  background: var(--accent-strong);
}
/* 选中行：名字加重、图标跟着亮一档 —— 整行是一个整块，不是只换底色 */
.inst-item.is-selected .inst-name {
  font-weight: 600;
}
.inst-item.is-selected .inst-icon {
  color: var(--accent-strong);
}
/* [ZC-11] 当前目标：名字走可读主色；竖条让给选中态后，识别靠颜色 + 行内「当前」 */
.inst-item.is-current .inst-name {
  color: var(--accent-strong);
}
.current-tag {
  flex-shrink: 0;
  font-size: var(--text-2xs);
  font-weight: 600;
  line-height: 1;
  color: var(--accent-strong);
}
.inst-name {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--text-sm);
  font-weight: 400;
  color: var(--fg);
  overflow: hidden;
  text-overflow: ellipsis;
}

/* [ZC-09] 搜索命中高亮：底/字走主题 token（覆盖 mark 的 UA 默认黄底） */
.inst-hit {
  background: var(--accent-light);
  color: var(--accent-strong);
  border-radius: var(--radius-xs);
  font-weight: 600;
}
</style>