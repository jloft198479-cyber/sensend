# Sensend Code Wiki

> 超轻量级桌面悬浮记事本 — 代码百科文档
> 版本：v0.6.1（随主线） ｜ 仓库：[github.com/jloft198479-cyber/sensend](https://github.com/jloft198479-cyber/sensend)
> 最近更新：2026-12-10（v0.6.1：修复 `@` 弹层在窗口边缘把整页滚走导致的界面变形；弹层溢出保护轴向改对、列表滚动改为只滚自身）

---

## 目录

- [1. 项目概览](#1-项目概览)
- [2. 整体架构](#2-整体架构)
- [3. 目录结构](#3-目录结构)
- [4. 前端模块详解](#4-前端模块详解)
- [5. 后端模块详解](#5-后端模块详解)
- [6. 关键类与函数说明](#6-关键类与函数说明)
- [7. 数据流与核心交互](#7-数据流与核心交互)
- [8. 依赖关系](#8-依赖关系)
- [9. 配置与运行方式](#9-配置与运行方式)
- [10. 数据存储](#10-数据存储)
- [11. 平台适配器扩展指南](#11-平台适配器扩展指南)

---

## 1. 项目概览

### 1.1 简介

**Sensend** 是一款超轻量级的桌面悬浮记事本，定位为「灵感速记 + 一键分发」工具。用户通过全局快捷键唤醒悬浮窗口，使用富文本编辑器记录内容，再通过 `@提及` 选择目标平台，一键发送到 Notion / FlowUs / 飞书 / 本地文件夹。

### 1.2 核心特性

| 特性 | 说明 |
|------|------|
| 极速启动 | 悬浮窗口 + 全局快捷键唤醒，随时记录 |
| 富文本编辑 | 基于 TipTap，支持标题、列表、引用、代码块、行内样式、待办清单、下划线 |
| 多平台分发 | Notion / FlowUs / 飞书 / 本地文件夹，统一适配器接口 |
| 极简设计 | 无边框窗口、自定义标题栏、托盘常驻 |
| 自动保存 | 编辑内容防抖 800ms 自动落盘到 `note.json`（v0.4.0 起从 note.md 迁移） |
| 默认目标记忆 | 上次发送/选择的平台实例 ID 存后端 `config.json`（v0.3.0 起，不再用 localStorage） |
| 七主题系统 | 浅色 草绿 / 天青 / 魅蓝 / 墨白 / 秋珀 + 深色 夜山 / 暗夜；两窗口实时同步，菜单顺序＝`THEMES` 数组顺序（先浅后深，用户按亮暗找）（v0.4.0 四主题 → 后加墨白、天青、夜山） |
| 发送成功标记 | 发送后编辑区末尾显示"✓ 已发送"徽章，3 秒自动消失（v0.4.0 新增） |

### 1.3 技术栈

| 层 | 技术 |
|----|------|
| 前端 | Vue 3.5 + TypeScript 5.6 + Vite 6 |
| 富文本 | TipTap 3（StarterKit + Mention + Placeholder + TableKit + Markdown 扩展）|
| 弹层 | tippy.js（Mention 下拉）|
| 桌面框架 | Tauri 2 |
| 后端 | Rust 2021 edition |
| HTTP | reqwest 0.12（rustls-tls）|
| 异步运行时 | tokio（full features）|
| 持久化 | tauri-plugin-store（JSON 文件）|

### 1.4 平台支持矩阵

| 平台 | 创建子页面 | 追加内容 | 说明 |
|------|-----------|---------|------|
| Notion | ✅ | ✅ | 支持 Database 与 Page，自动识别 |
| FlowUs | ✅ | ✅ | 支持多维表与页面 |
| 飞书 (Lark) | ❌ | ✅ | 仅追加到已有文档，需 App ID + App Secret |
| 本地 (Local) | ✅ | ❌ | 生成 `标题_时间戳.md` 文件（带 UTF-8 BOM）|

---

## 2. 整体架构

### 2.1 架构总览

```
┌─────────────────────────────────────────────────────────────┐
│                      Tauri 应用进程                          │
│                                                             │
│  ┌───────────────────────┐      ┌────────────────────────┐  │
│  │   前端 (WebView)      │      │   后端 (Rust)          │  │
│  │   Vue 3 + TipTap      │      │   tauri::Builder       │  │
│  │                       │ IPC  │                        │  │
│  │  ┌─────────────────┐  │◀────▶│  ┌──────────────────┐  │  │
│  │  │  main 窗口     │  │invoke│  │  commands/       │  │  │
│  │  │  (编辑器)       │  │      │  │  note/platform/  │  │  │
│  │  └─────────────────┘  │emit  │  │  hotkey/updater  │  │  │
│  │  ┌─────────────────┐  │◀─────│  └────────┬─────────┘  │  │
│  │  │  config 窗口   │  │      │           │             │  │
│  │  │  (发送目标)     │  │      │  ┌────────▼─────────┐   │  │
│  │  └─────────────────┘  │      │  │  adapters/       │   │  │
│  └───────────────────────┘      │  │ notion/flowus/   │   │  │
│                                 │  │ lark/local       │   │  │
│                                 │  └────────┬─────────┘   │  │
│                                 │           │             │  │
│  ┌─────────────────────────┐    │  ┌────────▼─────────┐   │  │
│  │ 插件层                  │    │  │ PlatformAdapter   │   │  │
│  │ store / dialog /        │    │  │ (统一 trait)      │   │  │
│  │ global-shortcut /       │    │  └────────┬─────────┘   │  │
│  │ single-instance / opener│    │           │             │  │
│  └─────────────────────────┘    └───────────┼─────────────┘  │
│                                              │               │
└──────────────────────────────────────────────┼───────────────┘
                                               │
                          ┌────────────────────┼────────────────────┐
                          ▼                    ▼                    ▼
                   Notion API           FlowUs API           飞书 OpenAPI
                   (REST)               (REST)               (REST)
                                                 本地文件系统 (fs)
```

### 2.2 前后端通信机制

Sensend 使用 Tauri 2 的标准 IPC 通信模型：

- **前端 → 后端**：通过 `@tauri-apps/api/core` 的 `invoke('command_name', { args })` 调用后端 `#[tauri::command]` 标注的函数。
- **后端 → 前端**：通过 `app.emit('event_name', payload)` 推送事件，前端用 `getCurrentWindow().listen('event_name', cb)` 监听。
- **窗口间通信**：配置窗口保存/删除实例后，后端 `emit("instances-updated", ())` 广播，主窗口监听后刷新实例列表（并据此判断当前目标是否已被删）。**注意：该刷新不重读 `default_target`**——写目标的一方负责同步自己的状态（主窗 `selectTarget` 就地写 `activeInstanceId`）。配置窗口被重新显示时后端 `emit_to("config", "config-window-shown")`，配置页据此重拉数据（窗口不销毁，否则显示的是隐藏期间的旧状态）。

### 2.3 双窗口模型

项目通过 URL 参数 `?page=config` 在同一前端入口（`index.html`）中区分两个窗口：

- **主窗口（`main`）**：无边框、置顶、跳过任务栏、`visibleOnAllWorkspaces`，承载编辑器。关闭按钮被拦截为隐藏。
- **配置窗口（`config`）**：**无边框（`decorations(false)`）+ 自绘顶栏**、置顶、`420×580`（最小尺寸同值，可放大）、任务栏可见（未设 `skipTaskbar`），承载发送目标管理界面。由主窗口触发 `open_config_window` 命令创建；**关闭请求同样被拦截为 `hide()`，窗口不销毁**（2026-11-17 整改：二次打开由冷启动变为瞬开），重新显示时后端 `emit_to("config", "config-window-shown")` 通知前端重拉数据。新建时为 `visible(false)` + builder 阶段 `background_color` 上底色，前端挂载完成后自行 `show()`，另有 500ms 后端兜底强制显示。窗口标题为 `Sensend - 发送目标`（与窗内顶栏同名）。

入口判定见 [src/main.ts](../src/main.ts)：

```typescript
// 先用 localStorage 缓存同步上色（无 IPC、挂载前生效），后端真值由 initTheme() 异步校正
applyCachedThemeSync()
const page = params.get('page')
if (page === 'config') {
  import('./ConfigWindow.vue').then(({ default: ConfigWindow }) => { /* mount */ })
} else {
  import('./App.vue').then(async ({ default: App }) => {
    await import('./styles/editor.css')   // 编辑器样式只进主窗
    /* mount */
  })
}
```

> 两个分支都是**动态** `import()`：配置页不再加载 TipTap 主包（689 KB → 约 118 KB），`editor.css` 也移出配置页加载链（2026-11-17 整改）。`initTheme()` 不再阻塞挂载。

---

## 3. 目录结构

```
sensend/
├── index.html                  # HTML 入口
├── package.json                # 前端依赖与脚本
├── package-lock.json           # 前端依赖锁定
├── vite.config.ts              # Vite 配置（端口 1420）
├── tsconfig.json               # TypeScript 配置（strict）
├── tsconfig.node.json
├── README.md
├── LICENSE
├── logo.png
│
├── docs/                       # 文档目录
│   ├── BUILD-GUIDE.md          # 打包发布手册（已并入原 BUILD-ENV）
│   ├── EXPERIENCE.md           # 开发经验手册（重难点）
│   ├── CODE-WIKI.md            # 本文档
│   ├── TODO.md                 # 待办事项（含已知未修复问题队列）
│   ├── FORMAT-FIXES.md         # 格式修复记录与验证规范
│   ├── FEISHU-GUIDE.md         # 飞书对接指南 + 格式规范（已并入原 FEISHU-FORMAT-SPEC）
│   ├── NOTION-FORMAT-SPEC.md   # Notion 格式调研报告（block 类型/富文本/修复状态）
│   ├── SEND-EVALUATION.md      # 发送质量评估报告
│   ├── UX-PERFORMANCE-EVALUATION.md  # 体验与性能评估报告
│   └── YOUDAO-MCP-FEASIBILITY.md  # 有道云笔记 MCP 接入可行性报告
│
├── 启动开发模式.bat            # 【日常入口】双击即进热更新开发模式（转调 scripts/run-dev.bat）
├── scripts/                    # 辅助脚本（环境加载逻辑只写在 ps1 里，bat 只做转调）
│   ├── run-dev.ps1             # 开发模式：tauri dev + HMR，改样式秒生效不重编译
│   ├── run-dev.bat             # 上述脚本的双击壳
│   ├── run-app.ps1             # 验证成品：全量构建出 release exe 再启动（慢是正常的）
│   ├── run-app.bat             # 上述脚本的双击壳
│   ├── run-tests.ps1           # 跑 cargo test（不弹窗不杀进程）
│   ├── run-tests.bat           # 上述脚本的双击壳
│   ├── build-release.ps1       # 打包发布：安装包 + .sig + latest.json，加 -Upload 直发 Release
│   ├── check-tokens.mjs        # 设计门禁：禁颜色/间距字面量
│   ├── check-contrast.mjs      # 设计门禁：七主题 × 14 组色对 WCAG + 主题同构 + import 校验
│   └── check-docs.mjs          # 文档门禁：断链/绝对路径/版本头漂移/索引对账（含正则自检）
│
├── src/                        # ── 前端源码 ──
│   ├── main.ts                 # 入口：按 URL 参数路由 main/config
│   ├── App.vue                 # 主窗口根组件（编辑器）
│   ├── ConfigWindow.vue        # 配置窗口根组件（发送目标管理）
│   ├── vite-env.d.ts
│   │
│   ├── components/             # Vue 组件
│   │   ├── TitleBar.vue        # 自定义标题栏（主题/置顶/发送/隐藏）
│   │   ├── FooterBar.vue       # 底栏（发送目标状态/菜单/字数）
│   │   ├── HotkeyModal.vue     # 快捷键设置弹窗
│   │   ├── MentionList.vue      # @提及下拉列表
│   │   ├── SlashList.vue        # 斜杠命令弹层（/ 触发，InstanceMenu 同款键鼠单一高亮）
│   │   ├── InstanceMenu.vue    # 目标选择列表（正文 @ 列表的格式真源）
│   │   ├── TargetIcon.vue      # 平台图标唯一渲染点（内联 SVG，禁字母/汉字混排）
│   │   └── ToastLayer.vue     # Toast 提示浮层
│   │
│   ├── composables/            # 组合式函数（业务逻辑层）
│   │   ├── useEditor.ts        # TipTap 编辑器核心
│   │   ├── useEditorFormat.ts  # 格式操作（粗体/标题/列表…）
│   │   ├── useSlashCommand.ts  # 斜杠命令扩展（COMMANDS 注册表 + when 上下文限位）
│   │   ├── listGuards.ts       # 列表结构守护（退格不劈列/嵌套回车守卫，自 solo 移植）
│   │   ├── listScroll.ts       # 弹层滚动到可见（只滚容器自己，不碰 scrollIntoView）
│   │   ├── useTheme.ts         # 主题注册表（SSOT）与切换逻辑（v0.4.0 新增）
│   │   ├── usePlatform.ts      # 平台实例与发送逻辑
│   │   ├── useConfig.ts        # 配置窗口表单状态机
│   │   ├── useHotkey.ts        # 快捷键录制与拦截
│   │   ├── useSentMark.ts      # 发送成功视觉标记（ProseMirror decoration，v0.4.0 新增）
│   │   ├── useUpdater.ts       # 自动更新检查/下载/安装与 24h·1h 限频
│   │   └── useToast.ts         # 全局 Toast（success/error/warning/info 四类）
│   │
│   ├── types/
│   │   └── platform.ts         # 平台相关 TS 类型与工具函数
│   │
│   └── styles/                 # 样式（v0.4.0 起主题组件化）
│       ├── vars.css            # 样式唯一入口（@import base + 全部主题）
│       ├── base.css            # 基础样式（字体/reset/非颜色变量/动画）
│       ├── cssToken.ts         # 读设计 token 的像素值（cssPx，供弹层几何计算）
│       ├── themes/             # 每主题一个 CSS 文件
│       │   ├── light.css       # 草绿（浅色默认）
│       │   ├── tianqing.css    # 天青
│       │   ├── tech.css        # 魅蓝（科技风，冷白底）
│       │   ├── ink.css         # 墨白
│       │   ├── wenyi.css       # 秋珀（文艺风）
│       │   ├── yeyan.css       # 夜山（深色）
│       │   └── dark.css        # 暗夜
│       └── editor.css          # TipTap 编辑器样式
│
└── src-tauri/                  # ── 后端源码（Rust）──
    ├── Cargo.toml              # Rust 依赖
    ├── Cargo.lock
    ├── build.rs                # tauri-build 构建脚本
    ├── tauri.conf.json         # Tauri 应用配置
    ├── tauri.dev.conf.json     # 开发身份覆盖（identifier 改 .dev + 关 updater）
    ├── capabilities/
    │   └── default.json        # 窗口权限声明
    ├── icons/                  # 应用图标
    ├── fixtures/               # TipTap 输入样例 + expected_current/<平台>/ 基准
    ├── gen/schemas/            # Tauri 生成的 window/capability schema
    │
    └── src/
        ├── main.rs             # 二进制入口
        ├── lib.rs              # 应用主体（插件注册/托盘/窗口事件）
        ├── memory_trim.rs      # 隐藏即瘦身（进程树工作集修剪）
        ├── security.rs         # 凭证加解密（DPAPI 用户级，enc1: 前缀密文，v0.5.x 安全加固）
        │
        ├── commands/           # ── Tauri 命令层 ──
        │   ├── mod.rs
        │   ├── note.rs         # 笔记读写/窗口隐藏/退出
        │   ├── platform.rs     # 平台实例 CRUD/测试/发送
        │   ├── hotkey.rs       # 全局快捷键注册与保存
        │   └── updater.rs      # 更新代理探测与环境变量还原
        │
        └── adapters/           # ── 平台适配器层 ──
            ├── mod.rs          # 公共 trait/类型/ID 解析/HTTP 客户端
            ├── ir.rs           # 中间表示（IR）— TipTap JSON → IR Block 统一遍历点
            ├── markdown.rs     # TipTap JSON ↔ Markdown 转换
            ├── notion.rs       # Notion 适配器
            ├── flowus.rs       # FlowUs 适配器
            ├── lark.rs         # 飞书适配器
            ├── local.rs        # 本地文件夹适配器
            └── test_helpers.rs # 测试辅助工具（fixture 加载/比较）
```

---

## 4. 前端模块详解

### 4.1 入口与路由：`src/main.ts`

职责：根据 URL 参数 `?page=config` 决定挂载 `App`（主窗口）还是 `ConfigWindow`（配置窗口）。只静态引入 `vars.css`；`editor.css` 由主窗分支内 `await import()` 注入。两窗口启动时均调用 `initTheme()` 读取后端 `get_theme` 设置 `document.documentElement.dataset.theme`，并监听 `theme-updated` 事件实现跨窗口实时同步（v0.4.0 新增）。**`App` 与 `ConfigWindow` 均动态 `import()` 懒加载**（2026-11-17 整改：此前 `App.vue` 是静态 import，导致配置页被迫解析整个 TipTap），入口只剩 `main.ts` + `useTheme`（约 84 KB）。`initTheme()` 不阻塞挂载：先在挂载前用 `applyCachedThemeSync()` 读 localStorage 同步上色，IPC 回来再校正（失败时保留缓存值，不强行回落 light）。

### 4.2 主窗口：`src/App.vue`

主窗口的根组件，负责编排各 composable 与子组件。

**编排逻辑**：

1. 调用 `usePlatform()` 获取平台实例列表与发送能力。
2. 调用 `useSensendEditor(instances, platformTypes)` 初始化 TipTap 编辑器，并接收选目标回调（`setOnTargetChange`）。
3. 调用 `useEditorFormat(editor)` 获取格式操作。
4. 调用 `useHotkey(publishNote, () => editor.value, isSending)` 注册发送快捷键拦截。

**选目标 → 底栏单向同步**（2026-12-08 起，核心设计）：

- 正文打 `@` 是换目标的唯一入口，且**目标不落进正文**（详见 §7.2）。底栏只报状态，不是第二条通道——原先底栏也能选目标，等于同一个值开了两扇门（冗余），已删。
- `suggestion.command` → `onTargetChange(id)` 回调 → 写 `activeInstanceId` + `invoke('set_default_target')` 落盘。落盘挂在这个**动作**上，不挂文档变化——否则关掉重开目标就丢。
- `resolvedTarget` 计算属性：直接取 `activeInstance`（唯一真相是 `config.json` 的 `default_target`，或本次选择）。
- 目标实例被删：启动路径与 `reloadInstances` 走同一口径——**置空 + 提示重选，绝不静默改发到别处**（详见 §7.4 D-02）。

**模板结构**：`TitleBar` + `ToastLayer` + 编辑区（含 `BubbleMenu` + `EditorContent`）+ `FooterBar` + `HotkeyModal`。

### 4.3 配置窗口：`src/ConfigWindow.vue`

平台实例的增删改查界面，逻辑全部委托给 `useConfig()`。

**两种视图**：
- 列表视图：展示已配置实例卡片（带平台色点、写入模式标签）+ 顶部「当前目标」卡（**只读**，只回答"现在发往哪儿"；2026-12-08 起不再提供「设为当前」按钮——改目标的唯一入口是正文打 `@`）。
- 表单视图：新增/编辑表单，含名称、平台类型、写入方式（page/block，local 与 lark 隐藏）、动态字段（按平台类型渲染）、测试连接、保存按钮。

字段渲染依据后端 `get_platform_types()` 返回的 `ConfigField` 元数据（`secret/hidden/browse/default_value/optional`）动态生成。

### 4.4 组件层

| 组件 | 文件 | 职责 |
|------|------|------|
| TitleBar | [src/components/TitleBar.vue](../src/components/TitleBar.vue) | 自定义标题栏；递归标记拖拽区域（`data-tauri-drag-region`）；主题菜单（数据来自 useTheme 注册表）、置顶、发送、隐藏按钮 |
| FooterBar | [src/components/FooterBar.vue](../src/components/FooterBar.vue) | 底栏；发送目标状态（只读文字，不是选择器）、设置菜单（配置/快捷键/数据目录）、清空笔记（两步确认 + 撤销）、字数统计 |
| HotkeyModal | [src/components/HotkeyModal.vue](../src/components/HotkeyModal.vue) | 快捷键设置弹窗；焦点陷阱（Tab 循环）、焦点恢复 |
| MentionList | [src/components/MentionList.vue](../src/components/MentionList.vue) | `@提及` 下拉项；键盘上下选择、自动滚动、hover 态 |
| SlashList | [src/components/SlashList.vue](../src/components/SlashList.vue) | 斜杠命令（/）弹层；键鼠单一高亮（ZC-07 同配方）、限高滚动（与 @ 列表同一几何 token）、↑↓/Enter/Esc |
| InstanceMenu | [src/components/InstanceMenu.vue](../src/components/InstanceMenu.vue) | 目标选择列表（正文 `@` 列表的唯一行格式；底栏已不再使用）；当前目标置顶 + 行首竖条 + 「当前」标签、搜索命中高亮、键鼠单一高亮（`mousemove` 同步 `selectedIndex`） |
| TargetIcon | [src/components/TargetIcon.vue](../src/components/TargetIcon.vue) | 平台图标唯一渲染点：四平台内联 SVG 线稿（同视觉重量），底色走 `--plat-*` token；未知平台才回退首字母 |
| ToastLayer | [src/components/ToastLayer.vue](../src/components/ToastLayer.vue) | 全局 Toast 浮层（Teleport 到 body）；success/error/info 三类 |

### 4.5 Composables 层

详见 [第 6 章](#6-关键类与函数说明)。

### 4.6 类型定义：`src/types/platform.ts`

定义前后端共享的平台相关 TypeScript 类型，并提供两个工具函数：

- `getInstanceDisplayName(types, inst)`：生成「实例名-平台类型」统一显示名（如「工作 Notion-Notion」）。

> v0.4.0 已移除无实义的 `getColorForType` 平台色点函数（平台列表不再显示连接态色点）。

### 4.7 样式：`src/styles/`

- `vars.css`：样式唯一入口，`@import` 引入 `base.css` + 全部主题文件（v0.4.0 起）。
- `base.css`：基础样式（字体栈、全局 reset、非颜色变量、动画），`@fontsource/dm-sans` 引入。
- `themes/{light,tianqing,tech,ink,wenyi,yeyan,dark}.css`：每主题一个文件定义颜色变量，经 `data-theme` 属性切换。v0.4.0 起主题组件化，新增主题只需加文件 + `useTheme.ts` 注册表登记（**清单由脚本从目录派生并与注册表交叉校验**，见下）。
- `editor.css`：TipTap 编辑器内容样式（标题、列表、代码块、blockquote、placeholder 等），含 `.sent-mark-badge` 发送成功标记样式（v0.4.0 新增）。

**焦点环拆成两个 token**（2026-11-16 m-25）：`--focus-ring` 是**实色**（键盘焦点指示，对 `--bg` 须 ≥3:1）；`--focus-ring-soft` 是低透明度版，只用于列表选中行的内描边这类氛围层。此前两者共用一个 0.35 透明度值，实测键盘焦点对白底只有 1.42:1，等于看不见。

**样式门禁**（`npm run check`，已串进 `npm run build`）：

| 脚本 | 查什么 |
|------|--------|
| `scripts/check-tokens.mjs` | 颜色字面量（含 `.ts` 代码，仅 `useTheme.ts` 与 `themes/*.css` 作为 token 源头豁免）、字号字重白名单、间距/圆角/阴影/z-index 必须走 token |
| `scripts/check-contrast.mjs` | 七主题 × 14 组色对按 WCAG 2.1 复算（含焦点环 3:1）；主题清单从目录派生并与 `useTheme.ts` 交叉校验；`windowBg` 必须等于该主题 `--bg`；同名变量重复定义会报错 |

---

## 5. 后端模块详解

### 5.1 入口：`src-tauri/src/main.rs` 与 `lib.rs`

- `main.rs`：二进制入口，仅调用 `sensend_lib::run()`；release 模式下隐藏控制台窗口。
- `lib.rs`：应用主体，`pub fn run()` 中完成：
  - 插件注册：`log`（日志后端） / `opener` / `dialog` / `store` / `global-shortcut` / `single-instance` / `updater`。
  - 命令注册：`invoke_handler!` 注册全部 23 个命令（v0.4.0 新增 `get_theme` / `set_theme`；2026-11-16 第 4 批新增 `open_path`）。
  - `setup` 钩子：创建应用数据目录、初始化全局快捷键、构建系统托盘（显示/退出菜单 + 左键点击显示窗口）。
  - 窗口事件处理：主窗口与配置窗口的关闭请求均被拦截为 `hide()`（不销毁，二次打开瞬开）；隐藏 10 秒后连同 WebView2 子进程一并修剪工作集。
  - `single-instance` 回调：二次启动时显示并聚焦主窗口。

### 5.2 命令层：`src-tauri/src/commands/`

所有命令通过 `#[tauri::command]` 标注，由前端 `invoke` 调用。

#### 5.2.1 `note.rs` — 笔记与窗口

| 命令 | 签名 | 说明 |
|------|------|------|
| `read_note` | `(app) -> Result<String>` | 读取 `app_data_dir/note.json`（v0.4.0 起），兜底读旧 `note.md` |
| `save_note` | `(app, content: String) -> Result<()>` | 写入 `note.json`（tmp 改名原子写入；**进程内串行锁 + pid/序号唯一 tmp 名**） |
| `hide_window` | `(app) -> Result<()>` | 隐藏主窗口 |
| `open_data_dir` | `(app) -> Result<()>` | 在文件管理器中打开数据目录 |
| `open_path` | `(path: String) -> Result<()>` | 打开本地发送结果文件（只接受存在的绝对路径） |
| `request_quit` | `(app) -> Result<()>` | `app.exit(0)` 退出应用 |

> **保存为什么要锁**（2026-11-16 n-01）：前端 `inFlightSave` 只守在单个编辑器实例上，命令层却是全局入口（重试、退出前 flush、未来多窗口都会进来）。旧实现固定用 `.note.json.tmp` 一个路径，两个 save 并发时后进者会截断先进者正在写的内容，rename 后落盘的就是残缺文件。现在整段「建 tmp → 写 → sync → rename」在 `SAVE_LOCK` 内完成，tmp 名带 pid + 自增序号，绕过锁也撞不上。

#### 5.2.2 `platform.rs` — 平台实例与发送

| 命令 | 说明 |
|------|------|
| `open_config_window` | 创建或显示配置窗口；定位在主窗口右下方 40,60 偏移。已存在则 `show()+set_focus()` 并广播 `config-window-shown`；新建则 `visible(false)` + 建窗即上主题底色，由前端挂载后 `show()`（500ms 后端兜底） |
| `get_platform_types` | 返回平台类型元数据（local/notion/flowus/lark）|
| `list_platform_instances` | 从 `config.json` store 读取实例列表 |
| `save_platform_instance` | 新增或更新实例，emit `instances-updated` |
| `delete_platform_instance` | 删除实例，emit `instances-updated`；若删的正是 `config.json` 里的当前 `default_target`，一并写空串（按后端**当前落库值**判断，前端不凭本地副本清） |
| `test_platform_connection` | 调用适配器 `test_connection` |
| `publish_note` | 核心：按 `publish_mode` 分发到 `publish` 或 `append_blocks` |
| `get_default_target` | 读取后端 config.json 中记忆的默认发送目标 ID（v0.3.0 新增）|
| `set_default_target` | 写入默认发送目标 ID 到后端 config.json（v0.3.0 新增）|
| `get_theme` | 读取主题 ID（`light`/`tianqing`/`tech`/`ink`/`wenyi`/`yeyan`/`dark`），无记录默认 `light`（v0.4.0 新增）|
| `set_theme` | 写入主题 ID + 窗口底色到 config.json + emit `theme-updated` 通知两窗口（v0.4.0 新增）|

**适配器工厂** `get_adapter(platform_type)` 根据 `platform_type` 字符串返回 `Box<dyn PlatformAdapter>`。

#### 5.2.3 `hotkey.rs` — 全局快捷键

| 函数 | 说明 |
|------|------|
| `init_hotkeys(app)` | setup 阶段调用，从 store 读取并注册唤醒快捷键 |
| `register_show_hotkey(app, hotkey_str)` | 注册全局快捷键，按下时切换主窗口显示/隐藏 |
| `get_hotkeys` | 命令：返回 `{show, send}` 配置 |
| `save_hotkeys` | 命令：校验格式 → 注销全部 → 重新注册 → 持久化 |
| `unregister_all_hotkeys` | 注销所有已注册快捷键 |

默认快捷键：唤醒 `Alt+Shift+F`，发送 `Control+Enter`。

> 注：发送快捷键并非全局注册，而是在前端 `useHotkey.ts` 中通过 `document.keydown` 监听拦截（仅当编辑器聚焦时生效）。

#### 5.2.4 `memory_trim.rs` — 隐藏即瘦身

窗口隐藏 10 秒后修剪 `sensend.exe` + 全部 WebView2 子进程的工作集（`SetProcessWorkingSetSizeEx(-1,-1)`），零新增依赖，直接声明 kernel32 FFI。

| 要点 | 说明 |
|------|------|
| `VISIBILITY_TICKET` | 可见性票号：hide/show 都自增，延迟线程只在「票号没变」时执行，避免隐藏后马上唤起被误修剪 |
| 进程树收集 | `CreateToolhelp32Snapshot` 拿全系统 (pid, ppid)，从自身 pid 做 BFS（`visited` 防环） |
| **映像名白名单** | 修剪前用 `QueryFullProcessImageNameW` 核对映像名，只认「自身 exe 名 + `msedgewebview2.exe`」（2026-11-16 n-05：快照到 OpenProcess 之间 pid 可能被系统复用给别的程序，不校验就会误修剪无关进程） |

### 5.3 适配器层：`src-tauri/src/adapters/`

#### 5.3.1 公共模块：`mod.rs`

定义统一接口与共享设施：

- **`http_client()`**：全局 `reqwest::Client`（`OnceLock` 单例，15s 超时，连接池复用）。
- **`PlatformInstance`**：用户配置的平台实例结构（id/name/platform_type/token/token2/target_id/publish_mode）。
- **`PlatformTypeInfo` / `ConfigField`**：平台类型元数据，驱动前端表单动态渲染；`supported_modes` 下发各平台支持的写入模式，是「写入方式」显隐与归一的唯一依据。
- **`PlatformAdapter` trait**：统一适配器接口（见 [6.1](#61-platformadapter-trait)）。
- **`PublishResult`**：发送结果（`success` / `message` / `url`）。
- **`get_platform_types()`**：返回四种平台的字段定义。
- **`resolve_target_id(platform_type, raw)`**：从 URL 或纯文本提取平台 ID（分发到 `resolve_notion_id` / `resolve_flowus_id` / `LarkAdapter::resolve_lark_id`）。

#### 5.3.2 中间表示：`ir.rs`

IR（中间表示）是 TipTap JSON → 平台格式的唯一中间层。`ir::parse(content)` 将 TipTap JSON 解析为 `Vec<Block>` 序列，只发生一次；markdown/notion/flowus/lark 四个映射层各自把 IR 渲染成平台格式，不再各自遍历 TipTap JSON。

核心类型：`Mark`（Bold/Italic/Strike/Underline/Code/Link）、`Inline`（Text/Break/Mention）、`Block`（Paragraph/Heading/List/CodeBlock/Blockquote/HardBreak/Table/TaskList）、`ListKind`（Bullet/Ordered）。

#### 5.3.3 公共转换：`markdown.rs`

IR → Markdown 文本转换，供 `local.rs` 等适配器复用（TipTap 解析统一走 `ir::parse`）：

- `tiptap_to_markdown(tree)`：内部先调 `ir::parse(tree)` 得到 IR，再递归渲染 paragraph/heading/list/codeBlock/blockquote/horizontalRule/hardBreak/table，处理嵌套列表与 marks（粗体/斜体/删除线/代码/链接），mention 输出为 `@名称`。表格输出标准 GFM 语法（`| cell |` + `| --- |` 分隔行）。
- `extract_title(content)`：优先取首个 heading 文本，兜底取首个非空段落，截取前 18 字。
- `extract_plain_text(node)`：忽略格式的纯文本提取。

#### 5.3.4 适配器实现

| 适配器 | 文件 | 关键能力 |
|--------|------|---------|
| `LocalAdapter` | [local.rs](../src-tauri/src/adapters/local.rs) | 写入 `标题_时间戳.md`（UTF-8 BOM）；`test_connection` 通过写测试文件验证权限 |
| `NotionAdapter` | [notion.rs](../src-tauri/src/adapters/notion.rs) | `resolve_target` 三步试探法判断 Database/Page；`extract_schema_from_properties` 提取 title/date 列；IR→Notion blocks；分块追加（每批 100）|
| `FlowUsAdapter` | [flowus.rs](../src-tauri/src/adapters/flowus.rs) | `resolve_target` 检测 child_database；IR→FlowUs blocks（带完整 annotations）；创建页面后追加内容 |
| `LarkAdapter` | [lark.rs](../src-tauri/src/adapters/lark.rs) | App ID+Secret 换 `tenant_access_token`；wiki URL 解析 `node_token`→`document_id`；IR→飞书 blocks（block_type 常量）；仅追加模式 |

---

## 6. 关键类与函数说明

### 6.1 `PlatformAdapter` trait

[adapters/mod.rs](../src-tauri/src/adapters/mod.rs#L143-L161) 定义统一接口（只有三个方法；`probe_type` / `ProbeResult` 已于 2026-11-16 `2d702be` 随死命令 `probe_target` 一并删除）：

```rust
#[async_trait]
pub trait PlatformAdapter: Send + Sync {
    async fn publish(&self, content: &Value, instance: &PlatformInstance)
        -> Result<PublishResult, String>;
    async fn test_connection(&self, instance: &PlatformInstance) -> Result<(), String>;

    /// 追加内容到已有页面（默认不支持，各适配器按需覆盖）
    async fn append_blocks(&self, _content: &Value, _instance: &PlatformInstance)
        -> Result<PublishResult, String> { Err("该平台不支持追加写入".into()) }
}
```

- `publish`：创建新子页面（page 模式）。飞书的实现与 `append_blocks` 同体（平台只有追加能力）。
- `append_blocks`：追加到已有页面（block 模式），默认不支持。
- `test_connection`：测试连通性。

### 6.2 前端 Composables

#### `useSensendEditor(instances, platformTypes)` — [useEditor.ts](../src/composables/useEditor.ts)

编辑器核心。返回 `editor/saveStatus/wordCount/setOnTargetChange/markSent/noteLoadFailed/retryLoadNote/saveNow/flushSave`（`charCount` 于 2026-11-16 作死代码删除；`setMention` 随底栏改只读于 2026-12-08 删除；`getMentionId` / `setOnMentionChange` 随「目标不进正文」一并拆除）。

关键内部逻辑：
- **TipTap 初始化**：`StarterKit` + `Placeholder` + `Mention`（自定义 `renderHTML`、`suggestion` 配置）+ `TableKit`（表格扩展，v0.2.0 起）+ `SentMarkExtension`（发送成功标记，v0.4.0 新增）。
- **mention 唯一性**：`suggestion.command` 先清掉正文里可能残留的 `mention` 节点（仅来自粘贴旧内容），再修正 range 偏移删除 `@+查询词`。
- **mention 渲染**：基于 `tippy.js` + `VueRenderer(MentionList)`，根据剩余空间自动判断向上/向下弹出。
- **自动保存**：`onUpdate` 触发防抖 800ms → `doSave` → `invoke('save_note')`。并发控制是 **`inFlightSave` 串行等待**（不是只看 `saveStatus === 'saving'`：打字会把状态改回 `unsaved`，只靠状态守卫会被绕过，而两次 save 共用临时文件会交错损坏）。
- **退出前保存**：监听 `app-exit-request` → **无条件** `doSave` + 兜底等 `inFlightSave`（不按状态判断：防抖定时器已取消，此时不存就永久丢末次编辑）。
- **读取闸门**：`noteLoadReady` 未置位前一律不写盘（读失败 / 加载中都锁着），避免空文档覆盖原笔记。
- **字数统计**：中文按字符计、英文按单词计。

#### `usePlatform()` — [usePlatform.ts](../src/composables/usePlatform.ts)

平台实例管理与发送。返回 `instances/activeInstanceId/platformTypes/isSending/activeInstance/selectTarget/openConfigWindow/publishNote/reloadInstances`。

关键逻辑：
- `publishNote(editorValue, overrideTargetId)`：返回 `Promise<boolean>`，发送成功返回 true。`stripMentions` 只作兜底（粘贴旧 HTML 才可能有节点）→ `invoke('publish_note')` → 成功 Toast 带「查看 ↗」按钮 → 记忆目标到后端 `config.json`。App.vue 在成功时调用 `markSent(editor)` 显示已发送标记。
- `friendlyError(raw)`：仅做网络断开兜底判断，其余错误消息原样透传（v0.4.0 简化，后端错误消息已包含足够上下文）。
- 监听 `instances-updated` 事件自动刷新。

#### `useConfig()` — [useConfig.ts](../src/composables/useConfig.ts)

配置窗口状态机。返回表单状态、`canSave` 计算属性、`loadData/openAddModal/openEditModal/browseFolder/testConnection/saveInstance/deleteInstance`。

`canSave`：名称非空且所有非可选非隐藏字段已填。

#### `useEditorFormat(editor)` — [useEditorFormat.ts](../src/composables/useEditorFormat.ts)

纯函数集合，封装 TipTap chain 操作（toggleBold/toggleH1/toggleBulletList…）与 `isActive` 判定。

#### `useHotkey(publishNote, editorRef, isSending)` — [useHotkey.ts](../src/composables/useHotkey.ts)

- `handleSendHotkey`：document 级 keydown 监听，匹配发送快捷键时调用 `publishNote`（仅编辑器聚焦且非发送中）。
- `onKeyDownForHotkey`：弹窗内快捷键录制，组装 `Control+Alt+Shift+Key` 格式串。
- `saveHotkeys`：调用后端 `save_hotkeys`。

#### `useToast()` — [useToast.ts](../src/composables/useToast.ts)

模块级单例 Toast 队列，四类语义：`success` / `error` / `warning` / `info`，另有 `remove` / `updateMessage`。

时长口径：`success` 3000、`error` / `warning` 4000、`info` 2500（ms）；**`duration <= 0` = 常驻**，由调用方自己 `remove`（下载进度用 `info(msg, 0)` + `updateMessage` 原地刷新）。

### 6.3 关键后端函数

| 函数 | 位置 | 说明 |
|------|------|------|
| `resolve_target_id` | [mod.rs](../src-tauri/src/adapters/mod.rs#L165) | 平台 ID 解析分发 |
| `resolve_notion_id` | [mod.rs](../src-tauri/src/adapters/mod.rs#L183) | 只取 URL 最后一段，从左向右找第一个「去连字符恰 32 位 hex」子串（兼容 UUID / 尾斜杠 / id 后跟 slug）|
| `NotionAdapter::resolve_target` | [notion.rs](../src-tauri/src/adapters/notion.rs#L343) | 三步试探：直接查 Database → 查子块 child_database → 兜底 Page |
| `NotionAdapter::extract_schema_from_properties` | [notion.rs](../src-tauri/src/adapters/notion.rs#L316) | 提取 title 列与 date 列名 |
| `LarkAdapter::get_tenant_token` | [lark.rs](../src-tauri/src/adapters/lark.rs#L100) | App ID+Secret 换租户 token |
| `LarkAdapter::resolve_document_id` | [lark.rs](../src-tauri/src/adapters/lark.rs#L262) | wiki URL → document_id（调用 `/wiki/v2/spaces/get_node`）|
| `tiptap_to_markdown` | [markdown.rs](../src-tauri/src/adapters/markdown.rs#L9) | TipTap JSON → Markdown 文本 |
| `extract_title` | [markdown.rs](../src-tauri/src/adapters/markdown.rs#L24) | 提取文档标题（前 18 字）|

> 行号会漂：只当导航用；定位以符号名（`grep -n "fn 名称"`）为准。

---

## 7. 数据流与核心交互

### 7.1 编辑器自动保存

```
用户输入
   │
   ▼
TipTap onUpdate
   │
   ├─► saveStatus = 'unsaved'
   ├─► autoSave() ── 防抖 800ms ──► doSave()
   └─► scheduleWordCount() ── 防抖 300ms ──► updateWordCount()

选目标（@ 列表选中，与上述无关）：
   suggestion.command ─► onTargetChange(id) ─► App.vue selectTarget()
                       ─► invoke('set_default_target') 落盘

                         doSave: invoke('save_note', { content: JSON.stringify(getJSON()) })
                                    │
                                    ▼
                          后端写 app_data_dir/note.json
```

> 2026-12-08 起 `onUpdate` 里**不再**遍历文档找 `mention`（目标不落正文），自动保存链路只剩“保存 + 字数”两件事，选目标走独立的事件回调。

### 7.2 `@` 目标选择机制

**2026-12-08 起：目标不再落进正文。** `@` 只是一次输入手势——它唤起列表、选完就消失，正文里不留任何节点。目标存在 `config.json`（`default_target`），底栏负责显示。决策与方案见 [SEND-TARGET-REDESIGN.md](SEND-TARGET-REDESIGN.md)。

**输入触发**：键入 `@` → TipTap suggestion `onStart` → tippy 弹出 `MentionList`（自动判断上下空间翻转）→ 键盘/鼠标选择 → `suggestion.command`：

1. 清掉正文里可能残留的 `mention` 节点（只会来自「粘贴旧版本复制出的 HTML」）。
2. 删除 `@触发字符 + 查询文本`，并修正 `range.from/to` 偏移。
3. 该事务打 `addToHistory: false`——不进撤销栈，否则 Ctrl+Z 会在正文吐出一个孤零零的 `@`。
4. 调 `onTargetChange(id)` 交给 App.vue：写 `activeInstanceId` + `invoke('set_default_target')` 落盘。

**旧笔记迁移**：`loadNote` 在 `setContent` **之前**用 `stripLegacyMentions(tree)` 洗掉历史 `mention` 节点，纯数据处理、不碰编辑器（零事务、零撤销记录、不误触发保存）。函数防御性优先：结构异常一律原样返回，宁留旧 `@` 也不让笔记打不开。清洗结果随下次自然编辑落盘，幂等。

**底栏状态显示**：底栏只读 `resolvedTarget`（= `activeInstance`）显示 `@目标名` 药丸，无按钮态、无下拉、无键盘展开——这三样都是"这里能点"的暗示。要换目标，在正文任意位置打 `@`。

**不再有的东西**：mention 唯一性约束（正文里没有节点，不存在重复）、`getMentionId()`、`lastMentionId`、`onUpdate` 里的全量遍历快路径。

### 7.3 发送流程

```
publishNote(editor, resolvedTargetId)
        │
        ├─ 1. 提取纯文本，空内容则报错（不再剔 `@词`：目标已不进正文，
        │     旧写法会把手打的「@张三」误判成空内容）
        ├─ 2. 检查 navigator.onLine
        ├─ 3. stripMentions(jsonTree)  // 仅兜底：粘贴旧 HTML 才会带出节点
        │
        ▼
   invoke('publish_note', { instanceId, content: jsonTree })
        │
        ▼
   platform.rs::publish_note
        ├─ 查找 instance
        ├─ get_adapter(platform_type)
        │
        ├─ publish_mode == "block" ─► adapter.append_blocks(content, instance)
        └─ publish_mode == "page"  ─► adapter.publish(content, instance)
                                        │
                                        ▼
                                  PublishResult { success, message, url }
                                        │
                                        ▼
   前端 Toast 成功 + 「查看 ↗」按钮 (openUrl)
   markSent(editor) → 编辑区末尾显示"✓ 已发送"徽章（3 秒后自动消失）
```

### 7.4 快捷键机制

| 快捷键 | 注册位置 | 作用域 |
|--------|---------|--------|
| 唤醒（默认 `Alt+Shift+F`） | 后端 `tauri-plugin-global-shortcut` | 系统全局 |
| 发送（默认 `Control+Enter`） | 前端 `document.keydown` | 编辑器聚焦时 |
| `Esc` | 前端 | **只管弹层**：关 `@` 列表 / 斜杠命令弹层、取消快捷键录制、关快捷键设置窗；**不会隐藏主窗** |

> 主窗隐退只有三条路：顶栏关闭钮（`hide_window`）、唤醒快捷键再按一次（toggle）、托盘菜单。曾有一版文档写「Esc 隐藏窗口」，但源码从未实现——2026-12-15 已按源码修正文档。

唤醒快捷键在 `lib.rs::setup` 中通过 `init_hotkeys` 注册，按下时**切换**主窗口可见性。

### 7.5 配置窗口更新广播

```
配置窗口 saveInstance/deleteInstance
        │
        ▼
   invoke('save_platform_instance' / 'delete_platform_instance')
        │
        ▼
   后端持久化 + app.emit("instances-updated", ())
        │
        ▼
   主窗口 usePlatform 监听 → reloadInstances()
```

---

## 8. 依赖关系

### 8.1 前端依赖（package.json）

**运行时**：

| 依赖 | 用途 |
|------|------|
| `vue` ^3.5.13 | 响应式 UI 框架 |
| `@tiptap/vue-3` / `@tiptap/starter-kit` / `@tiptap/pm` | 富文本编辑器 |
| `@tiptap/extension-mention` | `@提及` 扩展 |
| `@tiptap/extension-table` | 表格扩展（TableKit，v0.2.0 起）|
| `@tiptap/markdown` | Markdown 解析/序列化扩展 |
| `@tiptap/extension-placeholder` | 空内容占位 |
| `@tiptap/extension-task-list` / `@tiptap/extension-task-item` | 待办清单 |
| `tippy.js` | Mention 下拉弹层 |
| `@tauri-apps/api` | Tauri IPC（invoke/listen）|
| `@tauri-apps/plugin-dialog` | 文件夹选择对话框 |
| `@tauri-apps/plugin-global-shortcut` | 快捷键（前端类型）|
| `@tauri-apps/plugin-opener` | `openUrl` 打开链接 |
| `@tauri-apps/plugin-updater` | 应用内自动更新（check / download / install）|
| `@fontsource/dm-sans` | UI 字体（离线）|

**开发时**：`@tauri-apps/cli`、`@vitejs/plugin-vue`、`typescript`、`vite`、`vue-tsc`。

### 8.2 后端依赖（Cargo.toml）

| 依赖 | 用途 |
|------|------|
| `tauri` 2 (tray-icon) | 桌面框架核心 + 系统托盘 |
| `tauri-plugin-opener` | 打开 URL/文件 |
| `tauri-plugin-store` | JSON 持久化（config.json）|
| `tauri-plugin-single-instance` | 单实例保护 |
| `tauri-plugin-dialog` | 文件夹选择 |
| `tauri-plugin-global-shortcut` | 全局快捷键 |
| `tauri-plugin-updater` | 应用内自动更新（签名验证 + 下载安装）|
| `reqwest` 0.12 (rustls-tls, json) | HTTP 客户端 |
| `tokio` 1 (full) | 异步运行时 |
| `serde` / `serde_json` | 序列化 |
| `async-trait` | trait 异步方法 |
| `chrono` | 时间戳生成 |
| `open` | 跨平台打开目录 |
| `winreg` 0.55 | Windows 注册表（平台检测）|
| `windows-sys` 0.52 | Windows 原生 API（DPAPI 加解密、进程工作集修剪）|
| `base64` 0.21 | 密文编码（`enc1:` 前缀密文载体）|
| `log` | 日志 |
| `tauri-plugin-log` 2 | 日志后端：文件滚动落盘（release）+ stdout（dev），接入后 `log::` 调用才真正有输出 |

### 8.3 模块间依赖（Rust）

```
lib.rs
  ├── commands::{note, platform, hotkey, updater}
  │     └── adapters (via platform.rs::get_adapter)
  └── adapters::{mod, ir, markdown, notion, flowus, lark, local, test_helpers}
        ├── mod.rs: PlatformAdapter trait, http_client, 类型
        ├── ir.rs: TipTap JSON → IR Block 统一遍历点（所有适配器共享）
        ├── markdown.rs: 被 local / flowus 复用
        ├── notion/flowus/lark: 各自实现 IR → 平台 blocks
        └── test_helpers.rs: 测试 fixture 加载与比较
```

### 8.4 前端模块依赖

```
App.vue
  ├── usePlatform ── useToast
  ├── useSensendEditor ── types/platform, MentionList.vue
  ├── useEditorFormat
  └── useHotkey
ConfigWindow.vue
  └── useConfig ── types/platform
```

---

## 9. 配置与运行方式

### 9.1 环境要求

| 软件 | 版本 | 用途 |
|------|------|------|
| Node.js | 18+ | 前端构建 |
| Rust | 最新稳定版 | 后端编译（本机装在 `M:\rust`，不在系统 PATH） |
| Tauri CLI | 2.x | 打包。**项目已内置 `@tauri-apps/cli`（devDependencies），无需全局安装** |

> Windows 打包 NSIS 安装包需额外下载 NSIS 3.11 与 `nsis_tauri_utils.dll` v0.5.3（详见 `docs/BUILD-GUIDE.md`）。
>
> ⚠️ 本机 Rust / VS Build Tools 都不在系统 PATH，**任何 cargo / tauri 命令都必须走 `scripts/` 下的脚本**，裸跑必报"找不到 cargo / cl.exe"。完整路径说明见 `docs/BUILD-GUIDE.md` §〇。

### 9.2 开发运行

```bash
# 安装依赖
npm install

# 改样式 / 调交互（日常首选）：双击仓库根 启动开发模式.bat
# 等价命令：
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\run-dev.ps1
```

`run-dev.ps1` 会加载 M 盘 Rust + MSVC 环境、释放残留的 1420 端口，再跑 `tauri dev --config src-tauri/tauri.dev.conf.json`（HMR，前端改动秒生效不重编译）。

> 直接裸跑 `npm run tauri dev` 会失败——环境不在 PATH，且不会带测试身份配置。

### 9.3 构建与发布

```bash
# 验证编出来的成品（全量构建，慢是正常的）
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\run-app.ps1

# 打包发布（生成安装包 + .sig + latest.json；加 -Upload 则连 Release 一起发）
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-release.ps1 -Notes "更新说明"
```

**产物**（都在 `src-tauri/target/release/` 下）：
- 便携版：`sensend.exe`
- `bundle/nsis/Sensend_<版本号>_x64-setup.exe` — 安装包
- `bundle/nsis/Sensend_<版本号>_x64-setup.exe.sig` — 更新签名
- `bundle/nsis/latest.json` — 自动更新清单（**发 Release 时必须一起上传，否则自动更新失效**）

### 9.4 前端脚本

| 脚本 | 说明 |
|------|------|
| `npm run dev` | 仅启动 Vite 开发服务器 |
| `npm run build` | `npm run check`（token + 对比度 + 文档三道门禁）`&& vue-tsc --noEmit && vite build` |
| `npm run check` | 三道门禁：`check:tokens` + `check:contrast` + `check:docs` |
| `npm run preview` | Vite 预览构建产物 |
| `npm run tauri` | 透传 tauri CLI（**需已加载 M 盘环境，别裸跑**） |

### 9.5 Tauri 配置要点（`tauri.conf.json`）

- **窗口**：`main` 窗口 `420×210`，`decorations: false`、`alwaysOnTop: true`、`skipTaskbar: true`、`visibleOnAllWorkspaces: true`。
- **构建**：`beforeDevCommand: npm run dev`、`devUrl: http://localhost:1420`、`frontendDist: ../dist`。
- **打包**：`targets: ["nsis"]`，安装模式 `currentUser`，语言中英文。
- **CSP**：`script-src 'self'`（无 unsafe-eval）、`connect-src` 仅 IPC（前端零直连网络），补 `object-src` / `base-uri` / `form-action`；不开 asset 协议（无本地资源直读需求）。
- **标识符**：`com.jloft.sensend`。

### 9.6 权限声明（`capabilities/default.json`）

授权 `main` 与 `config` 两个窗口共 10 项：

- `core:default`
- `core:window:allow-start-dragging` / `allow-set-always-on-top` / `allow-show` / `allow-close`
- `opener:default`、`dialog:default`
- `updater:default`、`updater:allow-check`、`updater:allow-download-and-install`

> `allow-show` 是两窗口「先隐藏建窗、挂载后自行 show」的前提；`allow-close` 是自绘关闭钮的前提（Tauri 层面 close 会被拦成 hide）。

### 9.7 Vite 配置要点（`vite.config.ts`）

- 固定端口 `1420`（`strictPort: true`），与 Tauri devUrl 对齐。
- 忽略监听 `src-tauri/**`。
- 支持 `TAURI_DEV_HOST` 环境变量（移动端/远程开发 HMR）。

---

## 10. 数据存储

### 10.1 存储位置

所有持久化数据位于 Tauri 应用数据目录（`app_data_dir`）：

| 文件/目录 | 内容 |
|----------|------|
| `note.json` | 当前编辑器内容（TipTap JSON 字符串，v0.4.0 起从 note.md 迁移；旧 note.md 自动兜底读取）|
| `config.json` | 平台实例列表、快捷键配置、默认目标、主题设置 |

> Windows 默认路径：`C:\Users\<user>\AppData\Roaming\com.jloft.sensend\`

### 10.2 `config.json` 结构

由 `tauri-plugin-store` 管理，键值：

- `platform_instances`：`PlatformInstance[]`。其中 `token` / `token2` 为 **DPAPI 加密密文**（`enc1:` 前缀 + base64，见 `security.rs`；v0.5.x 起替代明文）。
- `token_memory`：各平台最近填写的授权码记忆，同样 DPAPI 加密。
- `hotkey_show`：唤醒快捷键字符串。
- `hotkey_send`：发送快捷键字符串。
- `default_target`：上次发送/选择的平台实例 ID，用于启动时恢复默认目标（v0.3.0 起从 localStorage 迁移至此）。
- `theme`：主题 ID（`light`/`tianqing`/`tech`/`ink`/`wenyi`/`yeyan`/`dark`），无记录默认 `light`（v0.4.0 新增）。
- `theme_bg`：该主题的原生窗口底色（`#rrggbb`），切主题时由前端一并写入；后端 `stored_window_bg` 读它给两个窗口上底色，防启动闪白/闪黑。

> **凭证加密（v0.5.x 安全加固）**：加解密只发生在 `commands/platform.rs` 的存/读边界——保存实例或授权码时加密落盘，读取时解密，业务层与前端全程拿明文内存值。旧明文兼容读取；启动时 `migrate_credentials_at_startup` 幂等迁移残留明文，首次迁移前备份整份 `config.json` → `config.json.bak`（可回滚）。**明文备份不会长期留存**：迁移写盘后回读校验（可解析 + 至少一个凭证 + 每个凭证都能解密）通过即当场删除；历史遗留的 `config.json.pre-encrypt-backup` 一并纳入同一清理名单（`PLAINTEXT_BACKUPS`）。校验不通过（配置损坏 / 跨机解不开 / 仍有明文 / 无凭证）则保留备份并 warn，等下个启动周期再试。密文绑死「本机 + 当前 Windows 账户」，拷到别处无法解密（错误提示引导重新填写授权码）。

### 10.3 前端 localStorage

> v0.3.0 起，**业务数据**（默认发送目标等）已迁到后端 `config.json`。localStorage 只留下三个非业务键：

| 键 | 用途 | 位置 |
|---|---|---|
| `sensend:theme` | 上次主题 id，供启动前**同步上色**（无 IPC、无闪色）。两窗口不共享，管理窗首开可能闪一次浅色，但后端的窗口底色已经补上 | `useTheme.ts` |
| `last-auto-update-check-at` | 自动更新限频计数器（`{at, ok}`，失败退避 1h） | `useUpdater.ts` |
| `sensend-default-target` | **旧版迁移残留**：只读不写，后端读不到 `default_target` 时兼它一次 | `usePlatform.ts` |

---

## 11. 平台适配器扩展指南

新增一个平台适配器（如「语雀」）需完成以下步骤：

### 11.1 后端

1. **新增适配器文件** `src-tauri/src/adapters/yuque.rs`：
   - 定义 `pub struct YuqueAdapter;`
   - `impl YuqueAdapter` 实现内部 HTTP 请求、TipTap→平台 blocks 转换、目标解析等。
   - `#[async_trait] impl PlatformAdapter for YuqueAdapter`：必须实现 `publish`、`test_connection`，按需覆写 `append_blocks`（默认返回「不支持追加写入」）。

2. **注册模块**：在 [adapters/mod.rs](../src-tauri/src/adapters/mod.rs) 末尾 `pub mod yuque;`，并在 `get_platform_types()` 中添加 `PlatformTypeInfo`（定义 `key` / `name` / `fields` / `supported_modes`）。**`supported_modes` 是能力开关的唯一真源**：单档平台（如只有追加）必须只写一档，前端据此隐藏「发送方式」并把旧档位归一。

3. **工厂分发**：在 [commands/platform.rs](../src-tauri/src/commands/platform.rs#L95) 的 `get_adapter` 中添加 `"yuque" => Ok(Box::new(adapters::yuque::YuqueAdapter::new()))`。

4. **ID 解析**（可选）：若平台 URL 需特殊解析，在 `resolve_target_id` 中增加分支。

### 11.2 前端

- 通常无需改动。前端表单由后端 `get_platform_types()` 返回的 `ConfigField` 元数据驱动动态渲染；平台图标由 `types/platform.ts` 的 `PLAT_GLYPHS` / `TargetIcon` 决定（未知平台回退首字母）。
- 仅当需要平台特定 UI 行为时才需修改 `useConfig.ts` 或 `ConfigWindow.vue`。

### 11.3 适配器实现要点

- **HTTP 客户端**：复用 `super::http_client()`，避免重复创建。
- **错误处理**：返回 `Result<_, String>`，错误消息会经前端 `friendlyError` 转译。
- **分块追加**：Notion/FlowUs 单次限制 100 块，飞书平铺 50 块（嵌套/表格走 descendant API，单次 1000 块），需 `chunks(N)` 分批。
- **标题提取**：复用 `markdown::extract_title(content)`。
- **日志**：使用 `log::info!` / `log::debug!`，便于调试。

---

## 附：核心设计原则

源自 `docs/EXPERIENCE.md`：

| 原则 | 实践 |
|------|------|
| 极简 | 只做「发送」一件事，无冗余功能 |
| 极致 | 窗口尺寸精确到像素，每个细节打磨 |
| 轻盈 | 主窗口 420×210px，体积小启动快 |
| 优雅 | 无边框窗口、自定义标题栏、流畅交互 |
| 极速 | 全局快捷键秒开，防抖自动保存 |

**代码风格**：用最少的代码实现功能；原子化组件职责；按需加载；错误解释用大白话。
