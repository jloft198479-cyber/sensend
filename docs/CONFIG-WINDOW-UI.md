# 管理窗（发送目标）界面重构：设计规范与实施记录

> 日期：2026-12-09 ｜ 状态：**已实施**（分支 `feat/config-ui`，S1~S5 五个提交）｜ 决策人：简乐 ｜ 设计稿：[design-config-window-20261209.html](design-config-window-20261209.html)
> 交互语义（`@` 机制、目标落地、P1/P2/P3 决策）在 [SEND-TARGET-REDESIGN.md](SEND-TARGET-REDESIGN.md)，本文不重复，只补视觉与结构。

---

## 一、范围与不变量

**动**：`src/ConfigWindow.vue`（模板 + scoped 样式）、`src/components/TargetIcon.vue`（新增 `variant`）、`src/types/platform.ts`（新增 `MODE_LABELS`）、`src/composables/useConfig.ts`（仅删僵尸 `savePulse`）。
**不动**：`useConfig.ts` 的任何逻辑分支、`commands/platform.rs`、主窗（`App.vue` / `FooterBar.vue` / `InstanceMenu.vue`）、发送链路。

改完以下行为逐字不变（验收对着核）：

| # | 不变量 | 落点 |
|---|---|---|
| 1 | **8 个** IPC 的命令名与参数 | `useConfig.ts` 全部 `invoke` |
| 2 | `canSave`（名称非空 + 必填字段非空，**与测试结果无关**） | `useConfig.ts` |
| 3 | `isDirty` 是「打开表单时的 JSON 快照 vs 当前表单」 | `useConfig.ts` |
| 4 | `exitConfirm` 二次确认、3 秒自动回退、back 与 close 语义不同（close 不丢内容） | `ConfigWindow.vue` |
| 5 | `showDeleteConfirm` 单值、`deleteInstance(id)` | `useConfig.ts` |
| 6 | 顶栏拖拽区递归（`.title-actions` 除外） | `ConfigWindow.vue` |
| 7 | 挂载即 `loadData()` + `show()` + 监听 `config-window-shown` 重拉 | `ConfigWindow.vue` |
| 8 | 骨架 → 数据的切换时机（`loaded` 之前不说空话） | 模板 `v-if="!loaded"` |
| 9 | `ToastLayer` 仍由本窗口渲染 | 模板末尾 |

---

## 二、设计口径：设计值 → token（落地版）

设计稿每个数字都落到 token，否则 `check-tokens` 会拦（间距禁 px、圆角/阴影/字号/字重有白名单、颜色禁字面量）。

| 设计值 | 落到 | 依据 |
|---|---|---|
| 窗口 420×580 | 不动 | `commands/platform.rs` 建窗 + `min_inner_size`；初始与最小尺寸同值，**可放大**（`resizable(true)`）|
| 顶栏 44 | `var(--titlebar-h)` | 已有 |
| 内容内边距 16 | `var(--space-16)` | 已有（列表与表单滚动区同值） |
| 顶栏按钮 28 / 图标钮 28×28 | `var(--control-h-sm)` / `var(--control-h-sm)` | 已有 |
| 目标行高 44 | `--cfg-row-h: 44px`（挂 `.config-app`） | 行 / 确认行 / 骨架三处共用，故立变量 |
| 行内距 10、行间 6 | `var(--space-10)`、`var(--space-6)` | 已有 |
| 圆角 8 | `var(--radius-md)` | 已有 |
| 图标 20 / 线稿 17·1.6 | TargetIcon 自身几何（`variant="mono"`），不在本窗定义变量 | 组件唯一渲染点自持尺寸 |
| 名称 13/600 · 次行 11 | `var(--text-sm)` · `var(--text-2xs)` + `var(--muted)` | 字阶白名单内 |
| 当前发往状态行 36 高 | `var(--control-h-lg)`（**不再另立同值变量**） | 既有 token 同值 |
| 状态行底 / 删除行底 | `var(--accent-light)` / `var(--danger-bg)` | 已有 |
| 输入框 36 / 描边 / 底 | `var(--control-h-lg)` / `var(--control-border)` / `var(--bg)` | 白底压浅底，控件边界才看得见 |
| 分组块底 / 内距 / 圆角 / 描边 | `var(--gray-input-bg)` / `var(--space-12)` / `var(--radius-md)` / `var(--border-color)` | 已有 |
| 分段控件轨道 / 选中 | `var(--gray-border)` / `var(--bg)` + `var(--accent-strong)` + `var(--shadow-e1)` | 轨道用最接近设计 #EDF2EF 的现成值 |
| 主按钮 / 次按钮 | `var(--accent-fill)`+`var(--fg-on-accent)` / `var(--gray-hover)` | 已有 |
| 新增目标按钮 28 | `var(--control-h-sm)` + `var(--control-border)` 描边 + `var(--accent-strong)` 文字 | 零新增 token |
| 成功状态药丸 | `.status-pill.is-success`（`--success-bg` / `--success-text` / `--success-border`） | S4 后续统一 |
| 底部动作条 56 | `height: 56px`（只此一处） | 门禁不扫 height；单点不值得立变量 |

**只新增 1 个组件级变量**（`--cfg-row-h`，挂 `.config-app`，`:root` 不碰）。理由：36 高与 `--control-h-lg` 同值，重复即冗余；`--cfg-icon` 无消费者（图标几何在 TargetIcon 内部），直接不立。

---

## 三、实施步骤（实际五个提交，每步单独 revert）

### S1 顶栏
- 新增 `formTitle` computed：`编辑「{name}」` / `新增目标` / 列表态「发送目标」；标题 `min-width:0` + 省略号，长名不挤按钮。
- 加号钮 `32×32` → 带字小按钮「＋ 新增目标」28 高（`--control-h-sm`，`--control-border` 描边，`--accent-strong` 文字）；`title` / `aria-label` 同步为「新增目标」（旧文案「新增页面」与界面名不符）。
- 返回钮 `min-width:148px` → 28 图标钮；`isDirty` 且已进入确认态时就地展开成文字「确认放弃？」（沿用原字符串与红底，3 秒回退不变）。关闭钮的确认态原样保留。
- 顶栏按钮统一 `.tb-btn`（图标钮加 `.is-icon`），过渡只留 `background-color / color / border-color / transform`——`transform` 必须留，`:active` 靠它做缩放反馈。

### S2 列表行
- 行高 44、`gap var(--space-6)`、去边框改 hover 底色（`var(--gray-hover)`），**类名 `.instance-card` 不改**（骨架 `.skeleton-card` 复用同一几何）。
- 行内：`TargetIcon(variant="mono")` + 名称 + 次行「FlowUs · 子页面」；删右侧铅笔、删 `.type-badge` 用法（**该类已于 [ZC-15] 全量删除**，全仓零消费）、删 `.mode-tag`。
- 平台名不再逐行 `platformTypes.find`，也不新建 Map：`rows` computed 复用 `toInstanceItem()`（`types/platform.ts`，注释明写「唯一的映射规则」）。
- 写入方式文案收口到 `MODE_LABELS`（`page`/`block` → `{ label, short }`），选项与次行同源；本轮删掉写死的「创建子页面 / 追加到页面 / 追加 / 子页面」四份字面量。
- 当前目标卡 → 状态行：36 高、无边框、`--accent-light` 底，文案仍是「当前发往 + 名称 + 正文打 @ 换」，仍然**不可点**（P3 拍板：不提供第二扇门）；`dtTypeName` 随之删除。

### S3 删除确认改整行
- 确认态是**独立元素** `.instance-card.is-confirming`：不继承整行的 `role` / `tabindex` / `@click`（否则点确认行空白处会冒进编辑态）。
- 删除 / 取消仍是 `<button>`（设计稿里的 `span` 不可照抄），保留 `aria-label`；行高不变，其它行不位移。
- 焦点跟着走：确认行出现时聚焦「取消」，取消后把焦点还给那一行的删除钮（整行替换会让焦点掉到 `body`）。
- 删样式 `.confirm-btn`、`.cancel-delete`、`.instance-actions`（只剩一个删除钮，容器冗余）。

### S4 表单
- 三个 `.grp` 分组：基础 / 连接凭证 / 发送方式（纯包装 div，不新增状态）。
- 写入方式 `select` → 原生 `input[type=radio]` + `label` 分段外观（`v-model` 不变，零 JS）；原生圆点视觉隐藏后，**焦点环由 `:focus-visible + .seg-label` 承接**，否则键盘用户看不见焦点。
- `.form-foot` 移到窗口级固定 56 高，`.edit-scroll` 承担滚动：`.edit-section` 与 `.edit-scroll` **都要 `min-height:0`**，否则 flex 子项按内容撑开、滚动失效、按钮被挤出窗口（窗口初始 420×580、可放大，但内容再多也不能把按钮挤走）。
- 测试结果拆两处：成功 → 底栏状态药丸「已连接」（`.status-pill.is-success`，与底栏目标同一个形状）；**失败 → 滚动区末尾原位置**（完整报错可读，另挂 `title` 全文）。两份各绑一份 `testResult`。
- 平台类型 `select` 一字未动（仍带 `:disabled` 与 `@change`）。

### S5 清理与文档
- 删无引用样式：`.label-hint`、`.mode-tag`、`.confirm-btn`、`.cancel-delete`、`.instance-actions`、`.form-group(‑title)`、`.form-actions`、`.skeleton-card:hover`（骨架不带 `.is-clickable`，本就没有 hover 底色）。
- `transition: all` → 具体属性（本窗 3 处剩余：关闭钮、浏览钮、密钥显示钮）。
- 空态文案「右上角的加号」→「顶栏的「＋ 新增目标」」（按钮形态变了，旧话变假话）。

---

## 四、删除清单（每条附「谁不再引用」的依据）

| 项 | 依据 |
|---|---|
| `.label-hint` | 全 `src/` 无引用（模板里没有这个 class） |
| `.mode-tag` | 只被 ConfigWindow 列表行使用，S2 换成次行文字 |
| `.confirm-btn` / `.cancel-delete` / `.instance-actions` | 只被旧行尾确认结构使用，S3 整行替换后无引用 |
| `dtTypeName` | 只为旧卡片的平台徽标服务，S2 后无消费者 |
| `.type-badge` 的**用法** | S2 后本窗不用；定义也已随 [ZC-15] 删除，全仓零消费 |
| `min-width:148px` | S1 返回钮改 28 图标钮 |
| `savePulse` + `:class="btn-bounce"` + `@keyframes btn-bounce` | 僵尸三件套：只在**测试连接成功**时置位，`btn-bounce` 全仓无 animation 规则（孤立 keyframes），保存路径从不触发 |

**不删**：骨架屏、`browseFolder`、`field.hint`、全局 `.test-msg`（`HotkeyModal` 仍在用）。

---

## 五、风险与对策（实施中真正踩到的）

| # | 风险 | 对策 |
|---|---|---|
| R1 | 改类名会连带破骨架屏（`.skeleton-card` 复用 `.instance-card` 几何） | 类名一律不改，只重写样式；新增态用 `.is-confirming` 变体 |
| R2 | `.form-foot` 固定后，滚动区没设 `min-height:0` → 按钮被挤出 420×580 窗口 | 外层 `overflow:hidden` + 两层 `min-height:0`，只让内层滚 |
| R3 | `select → radio` 后原生圆点不可见，键盘焦点环跟着消失 | `:focus-visible + .seg-label` 补焦点环 |
| R4 | 返回钮窄化成图标后，脏退出提示丢失 | `title`/`aria-label` 保留「返回列表」；确认态展开成文字，沿用原文案与 3 秒超时 |
| R5 | 成功后反馈太弱，错误详情被吞 | 失败块留在滚动区末尾原位置，另挂 `title` 全文 |
| R6 | `TargetIcon` 加变体影响 4 处调用 | 默认 `brand` 一像素不改（尺寸/描边改为组件内 `computed`，只此一处定义），本窗与 `@` 弹层（`InstanceMenu.vue`）都传 `variant="mono"` |
| R7 | 图标去色后平台识别变弱 | 次行文字写平台名；状态行靠图标形状 + 名称 |
| R8 | 触发 `check-tokens`（间距 px / 字号 / 颜色字面量） | 全部走 token，不引入任何新颜色；`14px` 的「＋」用现成 SVG 而非文字字符 |
| R9 | 文档闸拦（新文档未进索引） | `docs/README.md` 已加索引行，`check-docs` 通过 |

---

## 六、验证

**已跑（全绿才提交）**：

1. `npx vue-tsc --noEmit` → 0
2. `npm run check`（tokens / contrast / docs 三闸）→ 通过，7 套主题各 40 变量仍同构
3. `powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\run-tests.ps1"` → **实测 126 passed / 0 failed**（2026-12-09 本分支跑）。本轮不动 Rust，数字不应变化；`FLOWUS-V2-MIGRATION.md` 记的 125 是那份文档写作时的快照，之后 `v2_probe` 又加了用例，以实测为准。

**得人工点**（应用内真实操作，不代点）：

- 列表：8 条目标显示完整、名称过长截断、hover 有反馈
- 编辑：顶栏显示「编辑「xxx」」；改一个字符后点返回 → 变「确认放弃？」→ 再点才退出；**关闭窗口不丢已填内容**
- 新增：顶栏显示「新增目标」，保存后回到列表
- 删除：点垃圾桶整行变红问句 → 取消可退出、确认才删；**其它行位置不动**
- 测试：成功出 success 色药丸；故意填错 token → 滚动区内有完整报错
- 表单：三块分组、发送方式两段直选点得动、**底部动作条不随内容滚动**
- 空态：删完所有目标后出现「添加第一个目标」
- 骨架：冷启动管理窗不闪空白
- 拖拽：按住顶栏能拖动窗口，按钮区不能拖
- 主题：切到暗色 / 墨白 / 天青各看一遍（全部走 token）

---

## 七、明确不做

- **`@` 弹层重排、底栏图标换 mono**：那是另一轮（弹层改分组 + 去徽章）。两个窗口不同时出现，不存在同屏不一致；但**同批切 mono 才叫真统一**，所以 TargetIcon 这轮只加变体、不改默认。
- 搜索、拖拽排序、批量选择、层级目录：8 条目标以内用不到。
- 任何后端改动。

---

## 八、回滚

分支 `feat/config-ui`，从 `feat/flowus-v2` 的文档提交切出，S1~S5 一一对应。

- 单步：`git revert <sha>`（同一文件多区块被多步改过，跨步回退需手工解冲突）。
- 整轮：`git switch feat/flowus-v2` 后 `git branch -D feat/config-ui`。
- **不要**用 `git checkout main -- src docs`：会连带抹掉本分支上未合 main 的 FlowUs v2 改动与 docs 索引行。

---

## 九、口径说明（别写没有口径的话）

本轮是**结构与视觉重排**，不做性能承诺。可核的三项：

1. 列表每行 `platformTypes.find` 调用次数：2 → 0（改为 `toInstanceItem` 投影一次）；
2. 列表每行 DOM 节点：减 2（铅笔钮、`mode-tag`／徽章层）；
3. 本窗死 CSS 规则：减 8 条（见 §四）。

`transition: all` 收窄、去边框去阴影在 8 条目标的量级上肉眼与计时都测不出来，不作为结论。