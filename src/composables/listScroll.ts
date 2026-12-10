/**
 * [2026-12-10 回归修复] 弹层列表「把高亮行滚进视野」的唯一写法。
 *
 * 只调整列表容器自己的 scrollTop，绝不用 element.scrollIntoView ——
 * 它会一路向上找可滚祖先：弹层挂在 body 下、一旦伸出窗口，被滚的就是整个页面
 * （html/body 的 overflow:hidden 只挡用户手动滚，挡不住程序滚动），
 * 表现为顶栏被切、右侧露底、正文左移，看起来像"界面严重变形"。
 * 给 scrollTop 赋值只作用于容器本身，永不向外传播。
 *
 * pad = 列表上下 sticky 占位条的高度（--menu-pad-y，调用方用 cssPx 读）：
 * 滚动时留出这份留白，首/末行不贴边框，与占位条的视觉口径一致。
 */
export function scrollRowIntoList(list: HTMLElement, row: HTMLElement, pad: number): void {
  const listBox = list.getBoundingClientRect()
  const rowBox = row.getBoundingClientRect()
  const borderTop = list.clientTop
  const borderBottom = list.offsetHeight - list.clientHeight - borderTop
  const topLimit = listBox.top + borderTop + pad
  const bottomLimit = listBox.bottom - borderBottom - pad
  if (rowBox.top < topLimit) {
    list.scrollTop += rowBox.top - topLimit
  } else if (rowBox.bottom > bottomLimit) {
    list.scrollTop += rowBox.bottom - bottomLimit
  }
}
