/** 读设计 token 的像素数值。
 *
 *  styles/base.css 是几何值的唯一真源；TS 里算布局（弹层限高、滚动线长度）时从这里取值，
 *  不要在调用点另写一个数字。fallback 只是"token 被删/被改成非像素"时的兜底，
 *  它必须与 base.css 里的真值一致 —— 不一致就等于埋一个只在异常时触发的暗坑。
 */
export function cssPx(name: string, fallback: number): number {
  const n = parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name))
  return Number.isFinite(n) ? n : fallback
}