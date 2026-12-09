# 管理窗（发送目标）界面重构：设计规范与实施计划

> 日期：2026-12-09 ｜ 状态：**方案，未动代码** ｜ 决策人：简乐 ｜ 设计稿：[design-config-window-20261209.html](design-config-window-20261209.html)
> 交互语义（`@` 机制、目标落地、P1/P2/P3 决策）在 [SEND-TARGET-REDESIGN.md](SEND-TARGET-REDESIGN.md)，本文不重复，只补视觉与结构。

---

## 一、范围与不变量

**动**：`src/ConfigWindow.vue`（模板 + scoped 样式）、`src/components/TargetIcon.vue`（新增一个变体）。
**不动**：`useConfig.ts` 的任何逻辑分支、`platform.rs`、主窗（`App.vue` / `FooterBar.vue` / `InstanceMenu.vue`）、发送链路。

改完以下行为必须逐字不变（验收时对着核）：

| # | 不变量 | 落点 |
|---|---|---|
| 1 | 7 个 IPC 的命令名与参数 | `useConfig.ts` 全部 `invoke` |
| 2 | `canSave`（名称非空 + 必填字段非空，**与测试结果无关**） | `useConfig.ts:60` |
| 3 | `isDirty` 是「打开表单时的 JSON 快照 vs 当前表单」 | `useConfig.ts:40` |
| 4 | `exitConfirm` 二次确认、3 秒自动回退、back 与 close 语义不同（close 不丢内容） | `ConfigWindow.vue:58-77` |
| 5 | `showDeleteConfirm` 单值、`deleteInstance(id)` | `useConfig.ts:34` |
| 6 | 顶栏拖拽区递归（`.title-actions` 除外） | `ConfigWindow.vue:88-97` |
| 7 | 挂载即 `loadData()` + `show()` + 监听 `config-window-shown` 重拉 | `ConfigWindow.vue:79-87` |
| 8 | 骨架 → 数据的切换时机（`loaded` 之前不说空话） | 模板 `v-if="!loaded"` |
| 9 | `ToastLayer` 仍由本窗口渲染 | 模板末尾 |

---

## 二、设计口径：设计值 → token

设计稿里的每个数字都必须落到 token，否则 `check-tokens` 会拦（间距禁 px、圆角/阴影/字号/字重有白名单、颜色禁字面量）。

| 设计值 | 落到 | 依据 |
|---|---|---|
| 窗口 420×580 | 不动 | `platform.rs:106` 建窗参数 |
| 顶栏 44 | `var(--titlebar-h)` | 已有 |
| 内容内边距 16 | `var(--space-16)` | 已有 |
| 目标行高 44 / 间距 6 / 圆角 8 | `--cfg-row-h: 44px` ＋ `var(--space-6)` ＋ `var(--radius-md)` | 行高无同值 token，见下 |
| 图标 20 | `--cfg-icon: 20px` | 与 `TargetIcon` 的 `md` 一致 |
| 名称 13/600 · 次行 11 | `var(--text-sm)` · `var(--text-2xs)` + `var(--muted)` | 字阶白名单内 |
| 当前发往状态行 36 | `--cfg-status-h: 36px` ＋ `var(--accent-light)` | |
| 输入框 36 / 描边 | `var(--control-h-lg)` / `var(--control-border)` | 已有 |
| 分组块底 / 内距 / 圆角 | `var(--gray-input-bg)` / `var(--space-12)` / `var(--radius-md)` | `#F9FBFA` 就是它 |
| 主按钮 / 次按钮 | `var(--accent-fill)`+`var(--fg-on-accent)` / `var(--gray-hover)` | |
| 分段控件选中 | `var(--bg)` ＋ `var(--accent-strong)` | |
| 删除行底 / 删除按钮 | `var(--danger-bg)` / `var(--danger)`+`var(--fg-on-accent)` | |
| 底部动作条 56 | `--cfg-foot-h: 56px`，边框 `var(--border-color)` | |

**新增 5 个组件级变量**，写在 `.config-app` 上（`:root` 不碰）：

```css
.config-app {
  --cfg-row-h: 44px;      /* 目标行高：设计稿 §2 */
  --cfg-status-h: 36px;   /* 当前发往状态行 */
  --cfg-foot-h: 56px;     /* 表单底部动作条 */
  --cfg-icon: 20px;       /* 列表图标边长 */
}
```

理由：这些值只有本窗用，放 `base.css` 会变成没人再用的全局 token（YAGNI）。哪天第二个组件真要用，再上提。

---

## 三、实施步骤（5 步，每步一个提交，可单独 revert）

### S1 顶栏
- 新增 `formTitle` computed：`编辑「{name}」` / `新增目标`；列表态固定「发送目标」。
- 加号钮 `32×32` → 文字按钮「＋ 新增目标」28 高（`--control-h-sm`，accent 描边、`var(--radius-md)`）。
- 返回钮 `min-width:148px` → 28 图标钮；`isDirty` 且已进入确认态时**展开成文字**「确认放弃？」（沿用原字符串与红底，不新增文案）。
- 删 `dtTypeName` computed（状态行不显示平台名，见 S2）。

### S2 列表行
- 行高 44、`gap var(--space-6)`、去边框改为 hover 底色（`var(--gray-hover)`），保留类名 `.instance-card`（骨架屏 `.skeleton-card` 继承同一几何，改名会连带破骨架）。
- 行内：`TargetIcon(mono)` + 名称 + 次行「FlowUs · 子页面」；删右侧铅笔、删 `.type-badge` 用法（**全局类保留**，`InstanceMenu.vue:166` 还在用）、删 `.mode-tag`。
- 平台名查找：`platformTypes.find(...)` 每行一次 → 一次 `computed` 建 `Map`，模板 `typeName(inst.platform_type)`。
- 当前目标卡 → 状态行：36 高、无边框、`--accent-light` 底，文案仍是「当前发往 + 名称 + 正文打 @ 换」，仍然**不可点**（P3 拍板：不提供第二扇门）。

### S3 删除确认改整行
- 模板加 `is-confirming` 分支：整行换成浅红底 + 「删除「{name}」？」+ 删除 / 取消。
- 事件不变：`@click.stop="deleteInstance(inst.id)"`、`showDeleteConfirm = null`；行高不变，其它行不位移。
- 删样式 `.confirm-btn`、`.cancel-delete`（新结构不再引用）。

### S4 表单
- 三个 `.grp` 分组：基础 / 连接凭证 / 发送方式（纯包装 div，不新增状态）。
- 写入方式 `select` → 原生 `input[type=radio]` + `label`（`v-model` 不变，零 JS，键盘方向键与焦点环天然可用）。
- `.form-actions` 从滚动区内部**移到窗口级**：`.edit-section` 变 `flex column`，内层 `.edit-scroll` 承担 `overflow-y:auto`，动作条固定 56 高。DOM 层级变，`@click` 绑定不变。
- 测试结果：成功只出状态点（`已连接`）；**失败块留在滚动区末尾原位置**（底部条已固定，它不再推挤任何东西），完整错误照旧可读，另挂 `title` 全文。

### S5 清理与文档
- 删无引用样式：`.label-hint`、`.mode-tag`、`.confirm-btn`、`.cancel-delete`。
- `transition: all` → 具体属性（`background-color, border-color, color`），避免无关属性触发过渡计算。
- 提交文档与本文件、README 索引。

---

## 四、删除清单（每条附「谁不再引用」的依据）

| 项 | 依据 |
|---|---|
| `.label-hint` | 全 `src/` 无引用（模板里没有这个 class） |
| `.mode-tag` | 只被 ConfigWindow 列表行使用，S2 换成次行文字 |
| `.confirm-btn` / `.cancel-delete` | 只被行尾确认结构使用，S3 整行替换后无引用 |
| `dtTypeName` | 只为旧卡片的平台徽标服务，S2 后无消费者 |
| `.type-badge` 的**用法** | S2 后本窗不用；**全局类定义保留**，`InstanceMenu.vue:166` 仍在用 |
| `min-width:148px` | S1 返回钮改图标 |

**不删**：`savePulse`（保存成功的脉冲反馈）、骨架屏、`browseFolder`、`field.hint`。

---

## 五、风险与对策

| # | 风险 | 对策 |
|---|---|---|
| R1 | 改类名会连带破骨架屏（`.skeleton-card` 复用 `.instance-card` 几何） | 类名一律不改，只重写样式；新增态用 `.is-confirming` 变体 |
| R2 | 移动 `.form-actions` 的 DOM 层级可能触发重排问题 | 只改层级与 flex，不改事件；`overflow` 收进内层，外层给固定高 |
| R3 | `select → radio` 改变键盘/无障碍行为 | 用原生 `input` + `label`，`v-model` 直连，不写自绘键盘逻辑 |
| R4 | 返回钮窄化成图标后，脏退出提示丢失 | `title`/`aria-label` 保留「返回列表」；确认态展开成文字按钮，沿用原文案与 3 秒超时 |
| R5 | 成功后只剩一个状态点，错误详情被吞 | 失败块保留原位置（滚动区内），底部条固定后不再推挤布局 |
| R6 | `TargetIcon` 加变体影响 4 处调用（本窗 / 底栏 / `@` 弹层 / 空态） | 默认 `brand` 一像素不改，只有本窗传 `variant="mono"`；改完肉眼核底栏与弹层 |
| R7 | 图标去色后平台识别变弱 | 次行文字写平台名；状态行靠图标形状 + 名称 |
| R8 | 触发 `check-tokens`（间距 px / 字号 / 颜色字面量） | 全部走 token，见 §二；不引入任何新颜色 |
| R9 | 文档闸拦（新文档未进索引） | 提交前 `docs/README.md` 加一行，跑 `node scripts/check-docs.mjs` |

---

## 六、验证

**我能跑**（改完立刻跑，全绿才提交）：

1. `npx vue-tsc --noEmit`
2. `npm run check`（tokens / contrast / docs 三闸）
3. `powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\run-tests.ps1"` —— 期望仍是 126 passed；数字若变说明误触了后端

**得你点**（应用内真实操作，我不代点）：

- 列表：8 条目标显示完整、名称过长截断、hover 有反馈
- 编辑：顶栏显示「编辑「xxx」」；改一个字符后点返回 → 变「确认放弃？」→ 再点才退出；**关闭窗口不丢已填内容**
- 新增：顶栏显示「新增目标」，保存后回到列表
- 删除：点垃圾桶整行变红问句 → 取消可退出、确认才删；**其它行位置不动**
- 测试：成功出绿点；故意填错 token → 红点 + 滚动区内有完整报错
- 空态：删完所有目标后出现「添加第一个目标」
- 骨架：冷启动管理窗不闪空白
- 拖拽：按住顶栏能拖动窗口，按钮区不能拖
- 主题：切到暗色 / 墨白 / 天青各看一遍（全部走 token，理应无硬伤）

---

## 七、明确不做

- **`@` 弹层重排、底栏图标换 mono**：那是另一轮（弹层改分组 + 去徽章）。两个窗口不同时出现，不存在同屏不一致；但**同批切 mono 才叫真统一**，所以 TargetIcon 这轮只加变体、不改默认。
- 搜索、拖拽排序、批量选择、层级目录：8 条目标以内用不到。
- 任何后端改动。

---

## 八、回滚

全部在分支 `feat/config-ui`，5 个提交一一对应 S1~S5。任一步不满意：`git revert <sha>`（单步回退，不影响其它步骤）。
整轮不要了：`git checkout main -- src docs` 或 `git branch -D feat/config-ui`（未合入 main 前）。