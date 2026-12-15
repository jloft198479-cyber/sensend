// 飞书适配器 - 仅支持追加内容到已有文档
// 注意：飞书 tenant_access_token 只能访问已添加应用的文档

use super::{PlatformAdapter, PlatformInstance, PublishResult};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const FEISHU_BASE: &str = "https://open.feishu.cn/open-apis";

/// 飞书「触发频控」业务码：多数情况下 HTTP 仍是 200/400，只能看 code 判断，
/// 语义与 HTTP 429 等价（请求被拒、未被处理，可安全重发）
const FEISHU_RATE_LIMITED: i64 = 99991400;

// ── 飞书 block_type 常量 ──
const BLOCK_TEXT: i64 = 2;
const BLOCK_HEADING1: i64 = 3;
const BLOCK_BULLET: i64 = 12;
const BLOCK_ORDERED: i64 = 13;
const BLOCK_CODE: i64 = 14;
const BLOCK_QUOTE: i64 = 15;
const BLOCK_TODO: i64 = 17;
const BLOCK_DIVIDER: i64 = 22;
const BLOCK_TABLE: i64 = 31;
const BLOCK_TABLE_CELL: i64 = 32;
const BLOCK_QUOTE_CONTAINER: i64 = 34;

// ── 飞书代码块语言映射（枚举值源自飞书官方 CodeLanguage 枚举）──
// 未知语言回落 1（PlainText）
const LARK_LANG_MAP: &[(&str, i64)] = &[
    ("plaintext", 1), ("text", 1), ("", 1),
    ("bash", 7), ("sh", 7),
    ("csharp", 8), ("cs", 8), ("c#", 8),
    ("cpp", 9), ("c++", 9),
    ("c", 10),
    ("css", 12),
    ("dockerfile", 18),
    ("go", 22), ("golang", 22),
    ("html", 24),
    ("json", 28),
    ("java", 29),
    ("javascript", 30), ("js", 30),
    ("kotlin", 32),
    ("lua", 36),
    ("markdown", 39), ("md", 39),
    ("php", 43),
    ("perl", 44),
    ("python", 49), ("py", 49),
    ("ruby", 52), ("rb", 52),
    ("rust", 53), ("rs", 53),
    ("scala", 57),
    ("shell", 60), ("console", 60),
    ("swift", 61),
    ("typescript", 63), ("ts", 63),
    ("yaml", 67), ("yml", 67),
    ("sql", 56),
    ("xml", 66),
    ("toml", 75),
];

/// 将编辑器语言字符串映射为飞书 CodeLanguage 枚举值，未知回落 1（PlainText）
fn map_language(lang: &str) -> i64 {
    let lower = lang.to_lowercase();
    LARK_LANG_MAP
        .iter()
        .find(|(k, _)| *k == lower)
        .map(|(_, v)| *v)
        .unwrap_or(1)
}

/// 飞书 tenant_access_token 进程内缓存：key=app_id，有效期 2h（提前 5min 刷新）
struct CachedToken {
    token: String,
    expire_at: Instant,
}

static TOKEN_CACHE: OnceLock<Mutex<HashMap<String, CachedToken>>> = OnceLock::new();

pub struct LarkAdapter;

impl LarkAdapter {
    pub fn new() -> Self {
        // 飞书开放平台无版本号概念（版本体现在 URL 本身），如实报端点
        log::info!("[Lark] 端点 {}", FEISHU_BASE);
        Self
    }

    fn get_credentials(instance: &PlatformInstance) -> Result<(String, String), String> {
        let app_id = instance.token.trim();
        let app_secret = instance.token2.trim();
        
        if app_id.is_empty() || app_secret.is_empty() {
            return Err("请填写飞书 App ID 和 App Secret".into());
        }
        Ok((app_id.to_string(), app_secret.to_string()))
    }

    async fn get_tenant_token(client: &reqwest::Client, app_id: &String, app_secret: &String) -> Result<String, String> {
        // 1. 查缓存（临界区不含 .await，不会阻塞 async 线程池）
        {
            let cache = TOKEN_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
            if let Ok(g) = cache.lock() {
                if let Some(c) = g.get(app_id) {
                    if c.expire_at > Instant::now() {
                        return Ok(c.token.clone());
                    }
                }
            }
        }

        // 2. 缓存未命中或已过期 → 重新获取
        let res = client
            .post(format!("{}/auth/v3/tenant_access_token/internal", FEISHU_BASE))
            .header("Content-Type", "application/json; charset=utf-8")
            .json(&json!({
                "app_id": app_id,
                "app_secret": app_secret,
            }))
            .send()
            .await
            .map_err(|e| format!("飞书认证请求失败: {}", e))?;

        let status = res.status();
        let body: Value = res.json().await.unwrap_or_default();

        if let Some(code) = body.get("code").and_then(|c| c.as_i64()) {
            if code != 0 {
                let msg = body.get("msg").and_then(|m| m.as_str()).unwrap_or("未知错误");
                return Err(format!("飞书认证失败 (code={}): {}", code, msg));
            }
        }

        if !status.is_success() {
            return Err(format!("飞书认证 HTTP 错误 ({})", status));
        }

        let token = body.get("tenant_access_token")
            .and_then(|t| t.as_str())
            .map(|t| t.to_string())
            .ok_or_else(|| "飞书认证响应中缺少 tenant_access_token".to_string())?;

        // 3. 写入缓存（提前 5 分钟刷新，避免边界失效；失败不写缓存）
        {
            let cache = TOKEN_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
            if let Ok(mut g) = cache.lock() {
                g.insert(app_id.clone(), CachedToken {
                    token: token.clone(),
                    expire_at: Instant::now() + Duration::from_secs(2 * 3600 - 300),
                });
            }
        }

        Ok(token)
    }

    async fn request(
        &self,
        client: &reqwest::Client,
        method: &str,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let url = format!("{}{}", FEISHU_BASE, path);

        log::debug!("[Lark] {} {}", method, url);

        let mut attempt: u32 = 0;
        loop {
            let mut req = match method {
                "GET" => client.get(&url),
                "POST" => client.post(&url),
                _ => return Err(format!("不支持的 HTTP 方法: {}", method)),
            };

            req = req
                .header("Authorization", format!("Bearer {}", token))
                .header("Content-Type", "application/json; charset=utf-8");

            if let Some(b) = &body {
                req = req.json(b);
                // [m-11 修复] 只记录请求体大小，不打印正文——正文是用户笔记
                log::debug!("[Lark] 请求体字节数: {}", serde_json::to_string(b).map(|s| s.len()).unwrap_or(0));
            }

            let res = req.send().await.map_err(|e| format!("请求失败: {}", e))?;
            let status = res.status();

            // [M-11] 限流/网关抖动就地吸收，减少"分片写到一半失败 → 用户手动重试 → 重复"
            if !status.is_success()
                && super::is_retryable_status(status.as_u16(), method)
                && attempt < super::MAX_RETRIES
            {
                attempt += 1;
                log::warn!("[Lark] {} 返回 {}，第 {} 次重试", path, status, attempt);
                tokio::time::sleep(super::retry_backoff(attempt)).await;
                continue;
            }

            let body: Value = res.json().await.unwrap_or_default();

            log::debug!("[Lark] 响应状态: {}", status);

            let biz_code = body.get("code").and_then(|c| c.as_i64()).unwrap_or(0);

            // [M-11] 飞书限流主要是「HTTP 200/400 + code 99991400」，光看 HTTP 状态码看不出来。
            // 与 429 同性质：请求被拒、没处理过，可以安全重发
            if biz_code == FEISHU_RATE_LIMITED && attempt < super::MAX_RETRIES {
                attempt += 1;
                log::warn!("[Lark] 触发频控（code={}），第 {} 次重试", biz_code, attempt);
                tokio::time::sleep(super::retry_backoff(attempt)).await;
                continue;
            }

            if biz_code != 0 {
                let msg = body.get("msg").and_then(|m| m.as_str()).unwrap_or("未知错误");
                return Err(format!("飞书 API 错误 (code={}): {}", biz_code, msg));
            }

            if !status.is_success() {
                return Err(format!("HTTP 错误 ({})", status));
            }

            return Ok(body);
        }
    }

    pub fn resolve_lark_id(raw: &str) -> String {
        let trimmed = raw.trim();

        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            return trimmed.to_string();
        }

        // [M-07] 必须连 `#` 一起剥：飞书文档链接常带 `#锚点`（定位到某个块），
        // 只剥 `?` 会让锚点粘在 document_id 末尾，后续 API 全部报错。
        // notion/flowus 的解析都是 split(['?','#'])，这里对齐。
        let without_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
        let without_trailing = without_query.trim_end_matches('/');
        let segments: Vec<&str> = without_trailing.split('/').filter(|s| !s.is_empty()).collect();

        if let Some(&last) = segments.last() {
            return last.to_string();
        }

        trimmed.to_string()
    }

    fn is_wiki_url(raw: &str) -> bool {
        // [M-07] 先剥 query/hash 再判断：`?from=/wiki/xxx` 这类参数会把普通文档链接
        // 误判成 wiki 链接，进而去调 get_node 拿不到节点而报错
        raw.split(['?', '#'])
            .next()
            .unwrap_or(raw)
            .trim()
            .to_lowercase()
            .contains("/wiki/")
    }

    async fn resolve_document_id(
        &self,
        client: &reqwest::Client,
        token: &str,
        raw_target: &str,
    ) -> Result<String, String> {
        let extracted = Self::resolve_lark_id(raw_target);

        if !Self::is_wiki_url(raw_target) {
            return Ok(extracted);
        }

        log::debug!("[Lark] 检测到 wiki URL，解析 node_token={} → document_id", extracted);

        let body = self.request(
            client,
            "GET",
            &format!("/wiki/v2/spaces/get_node?token={}", extracted),
            token,
            None,
        ).await?;

        let node = body
            .get("data")
            .and_then(|d| d.get("node"))
            .ok_or("飞书 wiki 节点响应中缺少 node")?;

        let obj_type = node.get("obj_type").and_then(|t| t.as_str()).unwrap_or("");

        if obj_type != "docx" && obj_type != "doc" {
            return Err(format!("wiki 中嵌入的类型 '{}' 暂不支持，请使用文档链接", obj_type));
        }

        let obj_token = node.get("obj_token").and_then(|t| t.as_str())
            .ok_or("飞书 wiki 节点响应中缺少 obj_token")?;

        log::debug!("[Lark] wiki 解析成功: {} → {}", extracted, obj_token);
        Ok(obj_token.to_string())
    }

    async fn append_blocks(
        &self,
        client: &reqwest::Client,
        token: &str,
        document_id: &str,
        blocks: Vec<Value>,
    ) -> Result<(), String> {
        // 按文档顺序分段发送：普通块走 children API，带 children 的嵌套块（表格）走 descendant API
        let total = blocks.len();
        let mut written = 0usize;
        // [M-11] 半途失败要交代进度：已写入的块留在文档里，用户不知道就会重点一次
        let progress = |e: &str, done: usize| -> String {
            format!(
                "已写入 {}/{} 块后中断：{}（文档里已保留这 {} 块，请先删除再重试，否则会重复）",
                done, total, e, done
            )
        };

        let mut flat_batch: Vec<Value> = Vec::new();

        for block in blocks {
            let has_children = block
                .get("children")
                .and_then(|c| c.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false);

            if has_children {
                // 先冲刷平铺批次，保证内容顺序
                if !flat_batch.is_empty() {
                    match self
                        .append_flat_batch(client, token, document_id, &flat_batch)
                        .await
                    {
                        Ok(n) => written += n,
                        Err((n, e)) => return Err(progress(&e, written + n)),
                    }
                    flat_batch.clear();
                }
                self.append_nested_block(client, token, document_id, &block)
                    .await
                    .map_err(|e| progress(&e, written))?;
                written += 1;
            } else {
                flat_batch.push(block);
            }
        }
        if !flat_batch.is_empty() {
            // 最后一批：成功路径不需要再记总数，失败时才用（written + n）
            if let Err((n, e)) = self
                .append_flat_batch(client, token, document_id, &flat_batch)
                .await
            {
                return Err(progress(&e, written + n));
            }
        }

        Ok(())
    }

    /// 平铺块：children API，单次上限 50
    /// 分批追加平铺块。返回已写入块数；
    /// 失败时把「已写入块数」一并带回，供调用方拼准确的整体进度。
    async fn append_flat_batch(
        &self,
        client: &reqwest::Client,
        token: &str,
        document_id: &str,
        blocks: &[Value],
    ) -> Result<usize, (usize, String)> {
        let mut written = 0usize;
        for (chunk_idx, chunk) in blocks.chunks(50).enumerate() {
            log::debug!("[Lark] append chunk {} 共 {} 个 block", chunk_idx, chunk.len());

            self.request(
                client,
                "POST",
                &format!("/docx/v1/documents/{}/blocks/{}/children", document_id, document_id),
                token,
                Some(json!({ "children": chunk })),
            )
            .await
            .map_err(|e| (written, e))?;
            written += chunk.len();
        }
        Ok(written)
    }

    /// 嵌套块（表格 / 带子项的列表）：descendant API，一次请求建整棵树，单次上限 1000 块
    async fn append_nested_block(
        &self,
        client: &reqwest::Client,
        token: &str,
        document_id: &str,
        root: &Value,
    ) -> Result<(), String> {
        let mut descendants: Vec<Value> = Vec::new();
        let root_id = flatten_to_descendants(root, &mut 0usize, &mut descendants);

        if descendants.len() > 1000 {
            // 文案别再提「表格」：这条路径自 2026-11-18 起也承载带子项的嵌套列表，
            // 长列表超限时提示"拆分表格"会让人找错对象
            return Err(format!(
                "内容过大（{} 个块，飞书单次上限 1000），请拆分成多篇后重试",
                descendants.len()
            ));
        }

        log::debug!("[Lark] descendant 写入 {} 个嵌套块", descendants.len());

        self.request(
            client,
            "POST",
            &format!(
                "/docx/v1/documents/{}/blocks/{}/descendant?document_revision_id=-1",
                document_id, document_id
            ),
            token,
            Some(json!({
                "index": -1,
                "children_id": [root_id],
                "descendants": descendants
            })),
        ).await?;
        Ok(())
    }

    async fn get_file_url(
        &self,
        client: &reqwest::Client,
        token: &str,
        document_id: &str,
    ) -> Result<String, String> {
        let body = self.request(
            client,
            "GET",
            &format!("/drive/v1/files/{}?type=docx", document_id),
            token,
            None,
        ).await?;

        body.get("data")
            .and_then(|d| d.get("file"))
            .and_then(|f| f.get("url"))
            .and_then(|u| u.as_str())
            .map(|u| u.to_string())
            .ok_or_else(|| "飞书文档链接响应中缺少 url 字段".into())
    }
}

/// IR 行内内容 → 飞书 text elements
/// hardBreak → 换行文本；mention → "@标签" 文本（防数据丢失）
fn inlines_to_elements(inlines: &[super::ir::Inline]) -> Vec<Value> {
    use super::ir::{Inline, Mark};
    let mut elements = Vec::new();
    for inline in inlines {
        let (text, marks): (String, &Vec<Mark>) = match inline {
            Inline::Text { text, marks } => (text.clone(), marks),
            Inline::Break => ("\n".to_string(), &Vec::new()),
            Inline::Mention(label) => {
                elements.push(make_text_run(&format!("@{}", label), &[]));
                continue;
            }
        };
        if text.is_empty() {
            continue;
        }
        elements.push(make_text_run(&text, marks));
    }
    elements
}

/// 构造单个 text_run（marks → text_element_style）
fn make_text_run(text: &str, marks: &[super::ir::Mark]) -> Value {
    use super::ir::Mark;
    let mut text_run = serde_json::Map::new();
    text_run.insert("content".into(), json!(text));

    let mut style = serde_json::Map::new();
    for mark in marks {
        match mark {
            Mark::Bold => { style.insert("bold".into(), json!(true)); }
            Mark::Italic => { style.insert("italic".into(), json!(true)); }
            Mark::Strike => { style.insert("strikethrough".into(), json!(true)); }
            Mark::Underline => { style.insert("underline".into(), json!(true)); }
            Mark::Code => { style.insert("inline_code".into(), json!(true)); }
            Mark::Link(href) => {
                if !href.is_empty() {
                    style.insert("link".into(), json!({ "url": href }));
                }
            }
        }
    }
    if !style.is_empty() {
        text_run.insert("text_element_style".into(), Value::Object(style));
    }

    json!({ "text_run": Value::Object(text_run) })
}

/// 嵌套块树 → descendant API 的 descendants 拍平数组（自增临时 ID，请求内唯一即可）
/// 返回当前节点的临时 ID
fn flatten_to_descendants(block: &Value, counter: &mut usize, descendants: &mut Vec<Value>) -> String {
    let id = format!("t{}", counter);
    *counter += 1;

    let child_ids: Vec<String> = block
        .get("children")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .map(|child| flatten_to_descendants(child, counter, descendants))
                .collect()
        })
        .unwrap_or_default();

    let mut node = block.clone();
    let obj = node.as_object_mut().unwrap();
    obj.insert("block_id".into(), json!(id));
    obj.insert("children".into(), json!(child_ids));
    descendants.push(node);
    id
}

/// 空的 text_run（飞书要求 elements 非空）
fn empty_element() -> Value {
    json!({ "text_run": { "content": "" } })
}

/// 纯文本 → 飞书 elements 数组（text_run 链），按 2000 字符切片。
/// 代码块专用：不带格式，只保证内容完整、不超单元素长度上限。
fn split_text_elements(text: &str) -> Vec<Value> {
    if text.is_empty() {
        return vec![empty_element()];
    }
    text.chars()
        .collect::<Vec<char>>()
        .chunks(2000)
        .map(|c| json!({ "text_run": { "content": c.iter().collect::<String>() } }))
        .collect()
}

/// IR 块 → 飞书 block(s)
fn map_blocks(blocks: &[super::ir::Block], out: &mut Vec<Value>) {
    use super::ir::Block;
    for block in blocks {
        match block {
            Block::Paragraph(inlines) => {
                let mut elements = inlines_to_elements(inlines);
                if elements.is_empty() {
                    elements.push(empty_element());
                }
                out.push(json!({
                    "block_type": BLOCK_TEXT,
                    "text": { "elements": elements, "style": {} }
                }));
            }
            Block::Heading { level, inlines } => {
                let level = *level as i64;
                let block_type = BLOCK_HEADING1 + level - 1;
                let bt = if block_type > 11 { 11 } else { block_type };
                let heading_level = if level > 9 { 9 } else { level };
                let mut elements = inlines_to_elements(inlines);
                if elements.is_empty() {
                    elements.push(empty_element());
                }
                let heading_key = format!("heading{}", heading_level);
                let mut block = json!({ "block_type": bt });
                block.as_object_mut().unwrap().insert(heading_key, json!({
                    "elements": elements,
                    "style": {}
                }));
                out.push(block);
            }
            Block::List { kind, items } => {
                for item in items {
                    map_list_item(*kind, item, out);
                }
            }
            Block::CodeBlock { code, language } => {
                out.push(json!({
                    "block_type": BLOCK_CODE,
                    "code": {
                        // [M-08] 单个 text_run.content 有长度上限，超长代码块整段塞一个
                        // 元素会被平台拒收（整篇发送失败）
                        "elements": split_text_elements(code),
                        // wrap=true：长代码行自动换行。此前未设置，飞书默认不换行，
                        // 发送后长行会横向溢出（实测回读 style.wrap=false）
                        "style": { "language": map_language(language), "wrap": true }
                    }
                }));
            }
            Block::BlockQuote(paras) => {
                // 整段引用包进 quote_container(34)：多段引用在飞书里是「同一个引用块」，
                // 此前拆成多个独立 quote(15) 块，段落间失去引用归属（实测 2 段 → 2 个散块）
                let mut children = Vec::new();
                for para in paras {
                    let elements = inlines_to_elements(para);
                    if elements.is_empty() {
                        continue;
                    }
                    children.push(json!({
                        "block_type": BLOCK_QUOTE,
                        "quote": { "elements": elements, "style": {} }
                    }));
                }
                if children.is_empty() {
                    continue;
                }
                out.push(json!({
                    "block_type": BLOCK_QUOTE_CONTAINER,
                    "quote_container": {},
                    "children": children
                }));
            }
            Block::Table(table) => {
                // 飞书原生表格：table(31) → table_cell(32) → text(2)（官方 FAQ「创建含内容的表格」）
                // children API 无法创建嵌套结构，发送层对带 children 的块自动改走 descendant API
                let row_size = table.rows.len();
                // 列数取各行最大值：首行含合并单元格（colspan）或短行时，
                // 按首行取会把后续行的多出单元格静默截断（丢内容）——与 notion/flowus 对齐
                let col_size = table.rows.iter().map(|r| r.len()).max().unwrap_or(0);
                if row_size == 0 || col_size == 0 {
                    continue;
                }

                let mut cells = Vec::new();
                for row in &table.rows {
                    // 参差行按最大列数补空，保证 cells 数量 = row_size * col_size
                    for ci in 0..col_size {
                        let empty: Vec<super::ir::Inline> = Vec::new();
                        let cell = row.get(ci).unwrap_or(&empty);
                        let mut elements = inlines_to_elements(cell);
                        if elements.is_empty() {
                            // 官方要求：table_cell 必须至少含一个子块，空内容填空 text 块
                            elements.push(empty_element());
                        }
                        cells.push(json!({
                            "block_type": BLOCK_TABLE_CELL,
                            "table_cell": {},
                            "children": [{
                                "block_type": BLOCK_TEXT,
                                "text": { "elements": elements, "style": {} }
                            }]
                        }));
                    }
                }
                out.push(json!({
                    "block_type": BLOCK_TABLE,
                    "table": { "property": { "row_size": row_size, "column_size": col_size } },
                    "children": cells
                }));
            }
            Block::HorizontalRule => {
                out.push(json!({
                    "block_type": BLOCK_DIVIDER,
                    "divider": {}
                }));
            }
        }
    }
}

/// 列表项 → 飞书 block（修复 #2 拍平保文本 + #3 多段落合并）
fn map_list_item(kind: super::ir::ListKind, item: &super::ir::ListItem, out: &mut Vec<Value>) {
    // rich_text：首段 + 后续段落（\n 分隔，修复 #3 多段落丢失）
    let mut elements = inlines_to_elements(&item.inlines);
    for para in &item.extra_paras {
        elements.push(make_text_run("\n", &[]));
        elements.extend(inlines_to_elements(para));
    }

    if !elements.is_empty() {
        // 待办项：使用原生 todo 块（block_type 17）+ style.done 标记勾选状态（S3 验证结论）
        let (block_type, key, extra_style): (i64, &str, serde_json::Map<String, Value>) = match kind {
            super::ir::ListKind::Task => (
                BLOCK_TODO,
                "todo",
                {
                    let mut m = serde_json::Map::new();
                    m.insert("done".into(), json!(item.checked.unwrap_or(false)));
                    m
                },
            ),
            super::ir::ListKind::Bullet => (BLOCK_BULLET, "bullet", serde_json::Map::new()),
            super::ir::ListKind::Ordered => (BLOCK_ORDERED, "ordered", serde_json::Map::new()),
        };
        let mut block = json!({ "block_type": block_type });
        block.as_object_mut().unwrap().insert(key.to_string(), json!({
            "elements": elements,
            "style": extra_style
        }));
        // 嵌套子列表挂成子块（children）：此前拍平成同级 block，层级全丢
        // （实测子项与父项 parent_id 相同、无 indentation_level）。
        // 发送层检测到 children 会走 descendant API，树形结构原样落库
        let mut child_blocks = Vec::new();
        for child in &item.children {
            map_blocks(std::slice::from_ref(child), &mut child_blocks);
        }
        if !child_blocks.is_empty() {
            block.as_object_mut().unwrap().insert("children".into(), json!(child_blocks));
        }
        out.push(block);
    } else {
        // 空项本身丢弃，但子列表内容不能跟着丢
        for child in &item.children {
            map_blocks(std::slice::from_ref(child), out);
        }
    }
}

/// TipTap JSON → 飞书 block 数组
pub(crate) fn tiptap_to_lark_blocks(content: &Value) -> Vec<Value> {
    let mut blocks = Vec::new();
    map_blocks(&super::ir::parse(content), &mut blocks);
    blocks
}

#[async_trait]
impl PlatformAdapter for LarkAdapter {

    async fn test_connection(&self, instance: &PlatformInstance) -> Result<(), String> {
        let (app_id, app_secret) = Self::get_credentials(instance)?;
        let client = super::http_client();

        log::info!("[Lark] 测试连接, app_id={}...", &app_id[..8.min(app_id.len())]);

        let token = Self::get_tenant_token(&client, &app_id, &app_secret).await?;
        log::info!("[Lark] tenant_access_token 获取成功");

        let document_id = self.resolve_document_id(&client, &token, &instance.target_id).await?;

        self.request(&client, "GET", &format!("/docx/v1/documents/{}", document_id), &token, None).await?;
        log::info!("[Lark] 文档访问成功");

        Ok(())
    }

    async fn publish(&self, content: &Value, instance: &PlatformInstance) -> Result<PublishResult, String> {
        let (app_id, app_secret) = Self::get_credentials(instance)?;
        let client = super::http_client();

        let token = Self::get_tenant_token(&client, &app_id, &app_secret).await?;
        log::info!("[Lark] tenant_access_token 获取成功");

        let document_id = self.resolve_document_id(&client, &token, &instance.target_id).await?;
        log::info!("[Lark] 目标文档: {}", document_id);

        let mut blocks = vec![json!({
            "block_type": BLOCK_DIVIDER,
            "divider": {}
        })];
        let content_blocks = tiptap_to_lark_blocks(content);
        // [m-04] 空笔记不能只发一条分隔线就报"追加成功"：飞书是追加模式，
        // 用户在文档尾部会莫名多出一条分割线，却什么内容都没有
        if content_blocks.is_empty() {
            return Err("笔记内容为空，未发送".into());
        }
        blocks.extend(content_blocks);

        self.append_blocks(&client, &token, &document_id, blocks).await?;

        let url = self.get_file_url(&client, &token, &document_id).await
            .unwrap_or_else(|_| instance.target_id.trim().to_string());

        Ok(PublishResult {
            success: true,
            message: "追加成功".into(),
            url: Some(url),
        })
    }

    async fn append_blocks(&self, content: &Value, instance: &PlatformInstance) -> Result<PublishResult, String> {
        // 飞书只有追加模式，publish 和 append_blocks 行为一致
        self.publish(content, instance).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::test_helpers;

    fn convert(tree: &Value) -> Vec<Value> {
        tiptap_to_lark_blocks(tree)
    }

    macro_rules! golden_tests {
        ($($name:ident),* $(,)?) => {
            $(
                #[test]
                fn $name() {
                    let fixture = test_helpers::load_fixture(stringify!($name));
                    let output = convert(&fixture);
                    test_helpers::assert_or_update_golden("lark", stringify!($name), "json", &test_helpers::format_json(&serde_json::Value::Array(output)));
                }
            )*
        };
    }

    golden_tests!(
        simple_paragraph,
        headings,
        nested_list,
        table_with_inline,
        hardbreak,
        tasklist,
        codeblock,
        blockquote,
        long_title,
        underline_link,
        combined
    );

    // ── 目标断言：缺陷修复不被快照更新悄悄退化 ──

    #[test]
    fn fix_s3_todo_uses_native_block() {
        let fixture = test_helpers::load_fixture("tasklist");
        let blocks = convert(&fixture);
        assert_eq!(blocks.len(), 2);
        // 待办项应为原生 todo 块（block_type 17），不是 bullet(12)
        for (i, expected_done) in [true, false].iter().enumerate() {
            let b = &blocks[i];
            assert_eq!(b["block_type"], json!(BLOCK_TODO), "待办应使用 todo 块");
            assert_eq!(b["todo"]["style"]["done"], json!(expected_done));
            // 无 [x]/[ ] 文本前缀（原生勾选框，避免重复显示）
            let content = b["todo"]["elements"][0]["text_run"]["content"].as_str().unwrap_or("");
            assert!(!content.starts_with('['), "不应有文本前缀: {}", content);
        }
    }

    #[test]
    fn fix2_nested_list_keeps_hierarchy() {
        let fixture = test_helpers::load_fixture("nested_list");
        let blocks = convert(&fixture);
        // 顶层 2 项；子项挂在父项的 children 下（此前拍平成 4 个同级 bullet）
        assert_eq!(blocks.len(), 2, "顶层应只有 2 个 bullet，子项不得拍平: {:?}", blocks);
        let children = blocks[0]["children"].as_array().expect("父项应带 children");
        assert_eq!(children.len(), 2, "父项下应挂 2 个子项");
        let texts: Vec<String> = children.iter().map(|b| {
            b["bullet"]["elements"][0]["text_run"]["content"].as_str().unwrap_or("").to_string()
        }).collect();
        assert!(texts.contains(&"子项 1.1".to_string()), "子项文本不丢: {:?}", texts);
        assert!(texts.contains(&"子项 1.2".to_string()));
        assert!(blocks[1].get("children").is_none(), "无子项的顶层项不应带 children");
    }

    #[test]
    fn fix3_list_item_multi_paragraph_kept() {
        let doc = serde_json::json!({
            "type": "doc",
            "content": [{
                "type": "bulletList",
                "content": [{
                    "type": "listItem",
                    "content": [
                        { "type": "paragraph", "content": [{ "type": "text", "text": "首段" }] },
                        { "type": "paragraph", "content": [{ "type": "text", "text": "次段" }] }
                    ]
                }]
            }]
        });
        let blocks = convert(&doc);
        let elements = blocks[0]["bullet"]["elements"].as_array().unwrap();
        let content: String = elements.iter()
            .filter_map(|e| e["text_run"]["content"].as_str())
            .collect();
        assert_eq!(content, "首段\n次段", "列表项多段落应保留（\\n 分隔）");
    }

    #[test]
    fn fix_p1_table_col_size_takes_max_row() {
        // 首行含合并单元格（colspan）或短行时，列数若按首行取，后续行多出的单元格会被静默截断（丢内容）
        let doc = json!({
            "type": "doc",
            "content": [{
                "type": "table",
                "content": [
                    { "type": "tableRow", "content": [
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "合并宽列" }] }] }
                    ]},
                    { "type": "tableRow", "content": [
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "a" }] }] },
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "b" }] }] }
                    ]}
                ]
            }]
        });
        let blocks = convert(&doc);
        let prop = &blocks[0]["table"]["property"];
        assert_eq!(prop["column_size"], json!(2), "列数应取各行最大值，不能用首行");
        let cells = blocks[0]["children"].as_array().unwrap();
        assert_eq!(cells.len(), 4, "cells = row_size × col_size（首行按最大列数补空）");
        // 第二行第二个单元格内容必须保留
        let last = &cells[3]["children"][0]["text"]["elements"][0]["text_run"]["content"];
        assert_eq!(last.as_str().unwrap(), "b", "参差表格不得丢单元格");
    }

    #[test]
    fn fix_table_native_block_not_degraded_text() {
        let fixture = test_helpers::load_fixture("table_with_inline");
        let blocks = convert(&fixture);
        // 表格应为原生 table 块（block_type 31），不是降级的 text 块（block_type 2）
        assert_eq!(blocks.len(), 1, "fixture 只含一个表格");
        assert_eq!(blocks[0]["block_type"], json!(BLOCK_TABLE), "应使用原生 table 块");

        let prop = &blocks[0]["table"]["property"];
        assert_eq!(prop["row_size"], json!(2));
        assert_eq!(prop["column_size"], json!(2));

        // 单元格数量 = 行 × 列，每个 cell 都含至少一个 text 子块（官方要求）
        let cells = blocks[0]["children"].as_array().unwrap();
        assert_eq!(cells.len(), 4);
        for (i, cell) in cells.iter().enumerate() {
            assert_eq!(cell["block_type"], json!(BLOCK_TABLE_CELL), "cell[{}] 应为 table_cell", i);
            assert!(!cell["children"].as_array().unwrap().is_empty(), "cell[{}] 必须含子块", i);
        }

        // 行内格式保留在单元格 text 块中
        let first_text = &cells[0]["children"][0]["text"]["elements"];
        assert!(first_text.as_array().unwrap().len() > 0);
    }

    #[test]
    fn fix_table_flatten_descendants_shape() {
        // descendant API 结构：拍平后每块带 block_id/children(ID 数组)，树根在 children_id
        let fixture = test_helpers::load_fixture("table_with_inline");
        let blocks = convert(&fixture);
        let mut descendants = Vec::new();
        let root_id = flatten_to_descendants(&blocks[0], &mut 0usize, &mut descendants);

        // 1 table + 4 cell + 4 text = 9 块
        assert_eq!(descendants.len(), 9);
        let root = descendants.iter().find(|d| d["block_id"] == json!(root_id)).unwrap();
        assert_eq!(root["block_type"], json!(BLOCK_TABLE));
        let root_children = root["children"].as_array().unwrap();
        assert_eq!(root_children.len(), 4, "table 的 children 应为 cell ID 数组");
        // 子 ID 均存在于 descendants 中
        for cid in root_children {
            assert!(
                descendants.iter().any(|d| d["block_id"] == *cid),
                "子 ID {} 应存在于 descendants",
                cid
            );
        }
        // 所有块都带 block_id（descendant API 必填）
        assert!(descendants.iter().all(|d| d.get("block_id").is_some()));
    }

    #[test]
    fn b2_language_mapping() {
        // 已知语言 → 对应枚举值
        assert_eq!(map_language("Rust"), 53, "Rust 大写应命中");
        assert_eq!(map_language("rust"), 53);
        assert_eq!(map_language("python"), 49);
        assert_eq!(map_language("JavaScript"), 30);
        assert_eq!(map_language("typescript"), 63);
        assert_eq!(map_language("go"), 22);
        assert_eq!(map_language("cs"), 8, "cs 别名应命中 CSharp");
        assert_eq!(map_language("cpp"), 9);
        assert_eq!(map_language("yaml"), 67);
        assert_eq!(map_language("YAML"), 67, "大小写不敏感");
        // 未知语言 → PlainText
        assert_eq!(map_language("brainfuck"), 1, "未知语言回落 PlainText");
        assert_eq!(map_language(""), 1, "空串回落 PlainText");
    }
}