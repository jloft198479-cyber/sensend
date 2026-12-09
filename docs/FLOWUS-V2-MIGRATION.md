# FlowUs 适配器迁 v2 — 方案

> 状态：**已实施**（2026-12-09，分支 `feat/flowus-v2`），单测 125 项全绿；真机验收未做（见第十二节）｜代码影响：`flowus.rs`（主）+ `ir.rs`、`notion.rs`（各一处）
> 本文件是 FlowUs 格式规范的**唯一真实源**：协议事实、载荷形状、平台限制、验收口径都在这里。
> 机器可读规范快照：`docs/refs/flowus-v2-openapi.json`（本文件只引用，不复制 schema）。

## 一、结论

失真根因不是平台能力不足，是**我们按 v1 方言拼载荷**：块内容塞在 `data` 里，`children` 永远放不到块级字段位。v2 的 `BlockInput` 是扁平结构，`children` 就是块级字段。换端点 + 换形状**同一次提交**改完，嵌套列表、原生表格、表头、代码语言全部按官方定义表达，现有三处补丁（拍平、两步建表、语言直传）随之删除。

**红线**：只换 base URL 不换形状 = 全篇静默空块（`data` 被 `additionalProperties:false` 拒掉或被忽略，线上表现为 200 + 空段落）。端点与形状必须同批落地。

## 二、唯一依据

- 机器可读：`GET https://api.flowus.cn/v2/openapi.json`（公开路由、无需 token），本机快照 `docs/refs/flowus-v2-openapi.json`。
- 人读说明：`flowus.cn/developer-api/v2/zh/*`，同源。
- **冲突以 openapi 为准**，第三节即为逐条核对后的结论。

## 三、官方事实（逐条带出处）

| # | 事实 | 出处 |
|---|---|---|
| F1 | `BlockInput = {object?, type, <type>, children?}`，`additionalProperties:false`，**必填只有 `["type","<type>"]`**；`object:"block"` 允许但非必填（官方 append 示例的嵌套块就没带） | openapi `BlockInputInput`；`/v2/blocks/{block_id}/children` PATCH example |
| F2 | 内容字段：`BlockTextContentInput {rich_text*, text_color?, background_color?, text_align?}`、`ToDoContentInput {rich_text*, checked?}`、`CodeContentInput {rich_text*, language?}`、`TableContent {table_width*, has_column_header?, has_row_header?, width_mode?}`、`TableRowContentInput {cells*}`（`*` = 必填） | openapi 同名 schema |
| F3 | `language` 是裸 `string`，无 enum、服务端不归一化 | openapi `CodeContentInput` |
| F4 | `cells` 是 `RichTextInput[][]`；`table_width` 必填且 ≥1 | openapi `TableRowContentInput` / `TableContent` |
| F5 | 建页可直接给**顶层 `title`**（`RichTextInput[]`）：数据库行自动落到真实标题属性名，普通页落到 `properties.title`。反之 `properties` 的 key 必须是数据库属性**显示名**，未知名被拒 | openapi `CreatePageRequestInput.title` 描述；`Page.properties` 描述 |
| F6 | 错误壳是**扁平** `{object,status,code,message,request_id,details?}`，`details[].path` 指字段、`reason` 指原因 | openapi `Error` |
| F7 | 限流：**180 请求 / 滚动 60 秒，且 4 并发**；429 带 `Retry-After`；503 明确「下游未执行」 | openapi 各接口 429/503 描述（文档页写的「120 次/分钟」是旧值） |
| F8 | 树规模上限：10,000 块 / 深度 32 | openapi `CreatePageRequestInput.markdown` 描述 |
| F9 | `children` 单次 ≤100 个且至少 1 个。（**注意**：openapi 的 `AppendBlockChildrenRequestInput.children` 没有 `maxItems`，100 是平台行为说明里的约束，按保守值用） | `追加子块.md` 行为说明；openapi 该 schema 无数组长度约束 |
| F10 | `text_color`/`background_color` 是现行双通道，`color` 已标 `deprecated` | openapi 各 Content schema；`RichTextInput.annotations` |

**平台限制（不再当 bug 修）**：`numbered_list_item` 无 `start`（起始号表达不了）；`table_row.cells` 无跨行跨列字段（合并单元格表达不了）。

**已有真机结论（2026-12-09，工作区「好猫应用」，测试页 `4b266298-aa1c-4c6d-ade1-646f61644620`，可整页删）**：三层嵌套无序列表、带子项有序列表、3 列表格（`table_width=3` + `has_column_header=true` + 格内 bold）、引用带子段落、`Vue`/`rs` 语言原样回读，全部生效；同一 `data` 包裹载荷打 `/v1` 正常、打 `/v2` 200 但空块。

## 四、现状：`data` 字面量共 8 处（生成端）+ 1 处读取端

| 行 | 位置 | 生成什么 | 漏改的后果 |
|---|---|---|---|
| 122 | `tiptap_to_blocks` 空文档兜底 | 空 paragraph | 空笔记发送 → 空块 |
| 153 | `map_block` CodeBlock | code | 代码块空 |
| 186 | `map_block` TableRow | table_row | 整表 400/空 |
| 191 | `map_block` Table | table | 表格空 |
| 198 | `map_block` HorizontalRule | divider | 分割线空 |
| 213 | `text_block` | paragraph/heading/quote | **正文全空** |
| 250 | `map_list_item` | 列表项 | 列表空 |
| 572 | `append_blocks` 分隔线 | divider | 追加模式首块空 |

> 另有 **1 处读取端**：`flowus.rs:527` 的标题去重从 `first["data"]["rich_text"]` 取文本。它不生成 `data`，但形状一改就会取到空串 → 标题与正文重复。归入改动 #8。

> 这就是「一个位置一个位置补」注定翻车的原因——8 个出口，漏一个就丢一类内容。所以第五节的第一条改动是**收成一个出口函数**，不是逐个修 JSON。

根因一句话：`children` 从未放对位置（塞进 `data` 被丢弃），被误判成「平台不支持嵌套」，于是拍平保内容、两步建表绕 400。

## 五、目标设计

### 5.1 唯一出口（结构性防线）

```
fn block(kind: &str, content: Value, children: Vec<Value>) -> Value
// => { "type": kind, kind: content, "children": [...]? }   children 为空则不带该键
```

所有块一律经它生成，**禁止再在别处手拼 `json!({...})` 块对象**。`data` 这个键从此在文件里没有存在的理由。`object:"block"` 不传（F1 非必填，官方嵌套示例也不带，少一个字段少一处争议）。

### 5.2 列表：嵌套进 `children`

`map_list_item` 改为返回**单个**块，子列表递归进自己的 `children`，保持 kind（无序里嵌有序不串型）。删除拍平循环与 `data`。

深度不设守卫：F8 上限 32 层，笔记里出现 4 层以上已属罕见；真触到上限也不会静默丢内容（平台 400，进度文案会报"已写入 N/M 块"），为不会发生的场景写降级分支不划算。

### 5.3 表格：一次提交，表头用真实值

```
{"type":"table","table":{"table_width":n,"has_column_header":b},"children":[{"type":"table_row","table_row":{"cells":[[rt…],…]}}…]}
```

- 行数 ≤100：整张表随所在批一次写入，**不再建壳**。
- 行数 >100：先带前 100 行建表 → 取回 table id → 其余按 100/批挂表下。这是全流程唯一的二次请求，原因是 F9 的硬上限。
- `cells` 每行列数补齐到 `table_width`（现有逻辑保留）。

### 5.4 代码语言：不映射，原样传

F3 已定：自由字符串、不归一化、真机 `rs`/`Vue` 原样存回。故**不建 `FLOWUS_LANG_MAP`**：

- 非空 → 原样传（用户写什么高亮什么）。
- 空串 → **不带 `language` 键**（平台默认纯文本；现在传的 `"plain text"` 是我们自己编的值）。

不映射的另一个理由：前端根本没有语言选择器（`useSlashCommand.ts` 只判 `codeBlock` 类型，无语言 UI），映射表没有输入源。三平台值域不同（Notion 小写 slug、飞书整数枚举、FlowUs 显示名/自由串），抽公共表只会把三家耦合成一个要一起回归的模块。

### 5.5 建页：改用顶层 `title`，删 `properties` 拼装

F5 给了官方捷径：顶层 `title` 字段对页面和数据库行**都**自动落到正确的属性名。当前代码固定拼 `properties:{"title":{…}}`，一旦目标是多维表且标题列不叫 `title`（FlowUs 默认常叫「名称」/`Name`），按 F5 会被拒。改用顶层 `title`：一条路径覆盖两种父级，还少一层嵌套。

### 5.6 IR 补 `has_header`

TipTap 首行是 `tableHeader` 节点（前端建表 `TABLE_INIT = {rows:3, cols:3, withHeaderRow:true}`），IR 现在把它当普通单元格丢掉，导致每个平台各猜一次（md 恒当表头、Notion 恒 `false`）。正解是 IR 补 `has_header: bool`，`parse_table` 看首行首格节点类型是否 `tableHeader`；FlowUs 填 `has_column_header`，Notion 同样改用真实值。

markdown 维持现状：GFM 表格必须有分隔行、没有「无表头」表达，改不动，在本文档写明即可。

**影响面已核全**：`Table` 的唯一构造点是 `ir.rs:288`；消费方 `notion.rs:230`、`flowus.rs:165` 用新值，`markdown.rs:220` 与 `lark.rs:616` 不消费该字段（前者受 GFM 限制恒当表头，后者平台无表头概念）——只加字段不影响它们编译与输出。

### 5.7 错误串：`message` 优先，回退 `code`

F6 的壳是扁平的，现有 `body["message"]` 取值**是对的**（网上流传的 `{"error":{"message"}}` 不适用于本 API），状态码前缀也已由 `flowus.rs:78` 带上（`resolve_target` 的 404 降级靠它）。只补两处：

- `message` 缺失时用 `code`（如 `validation_error`、`unsupported_block_type`），不再退化成 `HTTP 错误 (400)` 这种没有信息量的串。
- `details[0].path` 进 `log::warn`，不进用户文案（真机失败时靠日志定位到具体字段，用户看到的仍是概要）。

### 5.8 分批与进度

顶层 100 块/批（F9），顺序即数组顺序；进度文案沿用现有「已写入 N/M 块后中断…」。串行请求，不并发（F7 的 4 并发对我们无意义，反增复杂度）。

## 六、改动清单

| # | 位置 | 动作 |
|---|---|---|
| 1 | `flowus.rs:5` | `API_BASE` → `https://api.flowus.cn/v2`（路径串不变） |
| 2 | `flowus.rs` 新增 `block()` 出口 | 第四节 8 处生成点全部改走它；删所有 `data` 键 |
| 3 | `map_block:165-193` | 表格产出 5.3 形状，带 `has_column_header`；不再剥离 children |
| 4 | `map_list_item:224-262` | 返回单块 + `children` 递归，删拍平循环 |
| 5 | `map_block:149-158` | 代码语言按 5.4（非空原样 / 空省略） |
| 6 | `append_children:344-390` | 删表格特判；仅「表行 >100」走二次挂行 |
| 7 | `append_table:417-470` | 收窄为「>100 行补挂」，不再建壳逻辑重复 |
| 8 | `publish:520-538` | 标题去重改从 `<type>.rich_text` 取文本（原读 `data.rich_text`，见第四节读取端） |
| 9 | `create_page:308-339` | 请求体构造抽成纯函数 `page_body(parent, title) -> Value`，改顶层 `title`；删 `make_title_property` |
| 10 | `request:72-79` | 错误串补 `code` 回退；`details[0].path` 进日志 |
| 11 | `ir.rs:55-59, 266-289` | `Table` 加 `has_header`；`parse_table` 读首行类型 |
| 12 | `notion.rs:230` | `has_column_header: table.has_header`（原恒 `false`） |
| 13 | 测试 | 见第七节 |
| 14 | 文档 | 见第七节之后「SSOT 收口」 |

不改的：`map_rich_text` / `make_rich_element`（`RichTextInput` 是 `additionalProperties:true`，现有 annotations 六项合法且已验证）；`resolve_target` 逻辑（v2 同形）；`request` 的重试策略（F7 说明 503 对写也安全，但 `is_retryable_status` 是全平台共享代码，另立项）。

## 七、测试

**必改（不改就会被测试拽回旧行为）**

| 测试 | 动作 |
|---|---|
| `fix2_nested_list_flattened_no_content_loss` | **删除**（它断言的正是内容丢失的根因），换成 `nested_list_kept_in_children` |
| `fix1_hardbreak_becomes_newline` | 取值路径 `blocks[0]["data"]["rich_text"]` → `blocks[0]["paragraph"]["rich_text"]` |
| `fix5_table_cell_keeps_annotations`、`fix_p1_…`、`table_col_count_…` | cells 路径 → `["children"][i]["table_row"]["cells"]` |

**新增**

| 断言 | 目的 |
|---|---|
| `payload_never_contains_data_key` | 递归遍历整棵树（含 children、cells 内 rich_text），任何对象都不得有 `data` 键 → 锁死「只改 base 不改形状」的回归 |
| `block_keys_are_type_plus_children` | 每个块对象的键 ⊆ `{type, <type>, children}` → 结构防漏，比逐个用例更硬 |
| `nested_list_kept_in_children` | 父项含 `children`、三层深度、文本与 kind 正确 |
| `table_single_payload_with_header` | 一条表格块：`table_width`/行数/`has_column_header` 正确，行 ≤100 时不产生额外块 |
| `code_language_passthrough` | `rs` 原样保留；`""` → 无 `language` 键 |
| `create_page_body_uses_top_level_title` | 建页请求体是顶层 `title`（`RichTextInput[]`）、**不含 `properties`**；数据库父级与页面父级各一条 → 这是 F5 唯一的守卫（建页走 HTTP，不抽纯函数就测不到） |
| `title_dedup_reads_type_content` | 首块 heading 文本与标题相同时被移除（形状改后仍生效） |
| `empty_doc_fallback_v2_shape`、`append_divider_v2_shape` | 空笔记兜底块、追加模式分隔线也是 v2 形状 |
| `ir_parse_table_header_flag` | 首行 `tableHeader` → `true`；首行 `tableCell` → `false`（新 fixture `table_header`） |
| `notion_table_header_from_ir` | Notion 用 IR 真实值（新 fixture，不新增 golden） |

**golden 影响面（有限且已核）**

- `fixtures/expected_current/flowus/` 11 个基准全部失效，需 `SENSEND_UPDATE_GOLDEN=1` 重生成，**逐个目视比对**（工具只负责写盘，不负责判断对错）。
- notion / markdown / lark 的 33 个基准**不受影响**：老 fixture 首行是 `tableCell`，IR 给 `false`，与 Notion 现状（恒 false）一致。表头行为由新 fixture 的断言覆盖，不进 golden。

## 八、验收

本机 cargo 不在系统 PATH，但项目脚本会加载 M 盘工具链（`BUILD-GUIDE.md` §0：Rust 在 `M:\rust`、MSVC 在 `M:\VS\BuildTools`，**不要裸跑 cargo**）。已实测 `scripts\run-tests.ps1` 可正常编译并跑单测，分三段：

**0. 探针（1 次请求，可跳过）**：把目标载荷 PATCH 到**既有测试页** `4b266298…`，`GET /v2/blocks/{id}/children` 逐层回读比对。不新建页面——CLI 没有删除能力，新建的页删不掉。

**1. 编译与单测**：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\run-tests.ps1`。这是唯一能验证第 7 节全部断言的环节，不做就等于没测。

> 基线现状（2026-12-09 实测）：114 个用例 **113 通过 / 1 失败**，失败者是 `flowus::tests::nested_list`，原因是该 golden 文件 `fixtures/expected_current/flowus/nested_list.json` 存的是 CRLF，其余 43 个 golden 全是 LF，`trim()` 去不掉行内 CR。**与本次迁移无关**，但会挡住"全绿"结论，需先按下方「前置修复」处理。

**前置修复（先做，独立于迁移）**

1. `test_helpers::assert_or_update_golden` 比较前把两侧 `\r\n` 归一为 `\n`——换行被 git 或编辑器改写不该算"内容变了"。
2. 把 `fixtures/expected_current/flowus/nested_list.json` 转成 LF（其余 43 个已是 LF）。
3. 不加 `.gitattributes` 全局规则：全仓只有这一个文件漂了，改规则的影响面大于收益。

**2. 真机**：按「先追加、后建页」两条路径走，把垃圾控制在最小：

| 路径 | 做什么 | 会不会留垃圾 |
|---|---|---|
| 追加模式（`append_blocks`）**先做** | 发到既有测试页：3 层列表 + 3×3 表 + 代码 + 引用 + 分割线；再发一张 120 行表验证分片 | 只污染测试页，整页可删 |
| 建页模式（`publish` + `create_page`）**后做** | 发一篇到页面父级（验证顶层 `title` 落位）；再发一次到多维表父级（验证行创建） | **会留 1~2 个页面**，CLI 删不掉，由用户在前端回收站手动删——这是唯一无法自动清理的残留，事先说明 |

两条路径共用同一个 `tiptap_to_blocks`，所以块形状只需验一次；建页单独验的是 `create_page` 的请求体（F5）。

## 九、SSOT 收口

| 内容 | 归属 |
|---|---|
| 协议事实、载荷形状、平台限制、验收口径 | 本文件 |
| 机器可读 schema | `docs/refs/flowus-v2-openapi.json`（引用，不复制） |
| rich_text 构造规则 | `flowus.rs` 代码本身（无语言映射表，理由见 5.4） |

需改的重复描述（核实过，仅这些）：

| 文件:行 | 现状 | 动作 |
|---|---|---|
| `SEND-EVALUATION.md:70` | 「嵌套列表已真机验证须拍平」 | 改一行，链本文件 |
| `SEND-EVALUATION.md:100,113` | 「嵌套列表须拍平 / FlowUs 100 块/批」 | 前者链本文件，后者保留（仍成立） |
| `TODO.md:176` | FlowUs 表格修复项 | 保持已修复状态，补链本文件 |
| `FORMAT-FIXES.md:104-128`（1.10–1.12） | 裸 table_row / `to_do` / `data.children` 三条 v1 结论 | 段首加「已由 v2 迁移废止」，链本文件 |
| `FEISHU-GUIDE.md` | 无 FlowUs 内容 | 不动（已核实） |
| `CODE-WIKI.md:825`、`adapter-development-guide.md:410` | 「FlowUs 100 块/批」 | 不动，仍成立 |

## 十、非目标

| 不做 | 理由 |
|---|---|
| `POST /v2/pages` 带首批 `children`（省 1 次 RTT） | 会改变失败语义（整篇原子成功/失败），错误文案与用户预期要一起重设计，收益仅 1 次请求 |
| 有序列表起始号 | v2 无 `start`，平台限制 |
| 合并单元格 | `cells` 无跨行跨列，平台限制 |
| 引用改 `quote` + 子段落 | 现行为（每段一个 quote）可用，改动无收益 |
| 列表项 `extra_paras` 拆成子段落块 | 现有 `\n` 拼接已通，编辑器极少产出项内多段落 |
| `Idempotency-Key` | 涉及建页流程重设计，另立项 |
| 503 对写请求也重试 | `is_retryable_status` 全平台共享，另立项 |
| 颜色支持（`text_color`/`background_color` 非 default） | IR 无颜色表达能力，前端也没有调色入口；本次只保证「不传即默认」 |
| 抽公共语言映射模块 | 见 5.4 |

## 十一、风险与回滚

- **令牌**：应用里存的是 FlowUs 集成授权码，v2 是否认同一凭证**未实测**（本地加密存不出明文）。若 401，改用 CLI/OAuth token，不动代码结构。
- **最大风险**：端点与形状分两次上线 → 全篇空块。守卫是 `payload_never_contains_data_key` + `block_keys_are_type_plus_children` 两条遍历断言。
- **表 >100 行**仍二次请求，行写入失败沿用现有文案（「已写入 N/M 行，请整块删除后重试」）。
- **回滚**：单文件为主 + IR 新增字段（默认 `false`，向后兼容），`git revert` 单笔即可。

## 十二、实施记录（2026-12-09）

落地范围：第六节 14 项全部完成（含 SSOT 收口）。`cargo test` 125 项全绿（比迁移前 +11 项）。

与方案的三处偏差，均为实现时暴露：

| 偏差 | 原因 |
|---|---|
| `map_block` 的参数名 `block` → `ir_block` | 新增的出口函数叫 `block()`，参数同名会把它遮蔽，`block("code", …)` 直接编译不过 |
| 删除 `default_annotations()` | 原本只被 `make_title_property` 使用，后者按方案删掉后它成了死代码。rich_text 的注解由 `make_rich_element` 逐段生成，不依赖它 |
| 标题去重抽成 `drop_duplicate_heading()`、分隔线抽成 `divider()` | 这两段都藏在 `publish`/`append_blocks` 里（走 HTTP），不抽成纯函数就无法被单测覆盖；抽出来才落得了第七节那两条断言 |

另：`append_table` 按方案收窄并改名 `append_large_table`，**仅在表格行数 >100 时**才被调用（≤100 行随所在批一次写入，全流程单请求）。

golden 处理：`fixtures/expected_current/flowus/` 下 11 个基准用 `SENSEND_UPDATE_GOLDEN=1` 重生成，逐个目视核对过——嵌套列表进 `children`、表格为 `table` + `table_row.children` + `has_column_header`、`code.language` 原样、`to_do.checked` 保留，无 `data` 键。

**真机验收（CLI 载荷探针，2026-12-09 已完成）**：把代码产出的载荷（`fixtures/expected_current/flowus/v2_probe.json`，13 个块覆盖标题/段落/三层无序/双层有序/3×3 带表头表格/代码/引用/待办/分割线）原样追加到测试页 `4b266298…`，一次 200 全成功，逐层回读一致：

- 三层无序列表真嵌套（子块 `parent.type=block_id`，不是靠文本缩进）；有序子项仍是 `numbered_list_item`。
- 表格 `table_width=3`、`has_column_header=true`、两行各 3 格；表头首格 `bold=true`、数据格 `italic=true` 均保留。
- `code.language="rs"` 原样、引用两段各成一块、`to_do.checked` 为 true/false、分割线正常。
- 页面顶层块由 10 → 23，与追加的 13 个块吻合。

探针页残留：`b511d0b7…`～`7490838b…` 共 10 块是上一轮手工拼载荷的旧内容，同页还有这次 13 块，整页可删。

**未做 / 待办**：第八节第 2 段真机验收的另一半——**应用内发送**（验应用存的集成授权码过不过 v2），尚未执行；表 >100 行的二次挂行路径也只有单测覆盖，未上真机。

## 附录：独立审核记录（2026-12-09，只读，未改代码）

| 级别 | 审核意见 | 处理 |
|---|---|---|
| P1 | 建页改顶层 `title` 无测试拦截，退回旧写法测不出来 | 改动 #9 抽出纯函数 `page_body`，新增 `create_page_body_uses_top_level_title` |
| P1 | 验收自相矛盾：第 0 步禁建页、第 2 步又要建页 | 第八节改为「先追加（不建页）、后建页」，并写明残留页由用户手动删 |
| P1 | F9 的「≤100、至少 1 个」在 openapi 无 `maxItems` 依据 | F9 补注：100 来自平台行为说明，schema 未约束，按保守值用 |
| P1 | `has_header` 影响面漏写 `lark.rs` | 5.6 补影响面：markdown/lark 都不消费该字段 |
| P2 | 第四节清单未计入读取端 `flowus.rs:527` | 第四节补「另有 1 处读取端」 |
| P2 | 5.7 对「状态码前缀」的表述是既有行为，非改动 | 改动 #10 收窄为「`code` 回退 + `details.path` 进日志」 |
| — | 载荷形状 / 表格 / 顶层 `title` / 语言不映射 / golden 影响面 / 8 处行号 / 测试清单 | 审核逐条复核，结论与方案一致，无修改 |