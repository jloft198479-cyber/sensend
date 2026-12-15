use super::{markdown, resolve_target_id, PlatformAdapter, PlatformInstance, PublishResult};
use async_trait::async_trait;
use serde_json::{json, Value};

/// 官方 v2 端点。载荷形状必须与之一致：块内容直接挂在 `type` 命名的键下，
/// `children` 是块级字段。数据塞在 `data` 里会被静默忽略（200 + 空块）。
/// 依据见 docs/FLOWUS-V2-MIGRATION.md。
const API_BASE: &str = "https://api.flowus.cn/v2";

/// children 单次上限（F9：平台行为说明为 100，openapi 未写 maxItems，按保守值用）
const MAX_CHILDREN: usize = 100;

pub struct FlowUsAdapter;

/// 目标类型
enum TargetType {
    Database { db_id: String },
    Page,
}

impl FlowUsAdapter {
    pub fn new() -> Self { 
        // 官方 v2 端点没有「日期型版本号」：版本就是路径里的 v2，如实报出即可
        log::info!("[FlowUs] 端点 {}", API_BASE);
        Self 
    }

    /// 发送 HTTP 请求
    async fn request(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let client = super::http_client();
        let url = format!("{}{}", API_BASE, path);
        
        log::debug!("[FlowUs] {} {}", method, url);
        
        let mut attempt: u32 = 0;
        loop {
            let mut req = match method {
                "GET" => client.get(&url),
                "POST" => client.post(&url),
                "PATCH" => client.patch(&url),
                "DELETE" => client.delete(&url),
                _ => return Err(format!("不支持的 HTTP 方法: {}", method)),
            };
            
            req = req.header("Authorization", format!("Bearer {}", token));
            
            if let Some(b) = &body {
                req = req.json(b);
                // [m-11 修复] 只记录请求体大小，不打印正文——正文是用户笔记，调试日志不应落盘
                log::debug!("[FlowUs] 请求体字节数: {}", serde_json::to_string(b).map(|s| s.len()).unwrap_or(0));
            }
            
            let res = req.send().await.map_err(|e| format!("请求失败: {}", e))?;
            let status = res.status();

            // [M-11] 限流/网关抖动就地吸收，减少"分片写到一半失败 → 用户手动重试 → 重复内容"
            if !status.is_success()
                && super::is_retryable_status(status.as_u16(), method)
                && attempt < super::MAX_RETRIES
            {
                attempt += 1;
                log::warn!("[FlowUs] {} 返回 {}，第 {} 次重试", path, status, attempt);
                tokio::time::sleep(super::retry_backoff(attempt)).await;
                continue;
            }
            
            let body: Value = res.json().await.unwrap_or_default();
            
            log::debug!("[FlowUs] 响应状态: {}", status);
            // [m-11 修复] 只记录响应体大小，不打印正文（可能含用户信息/链接）
            log::debug!("[FlowUs] 响应体字节数: {}", serde_json::to_string(&body).map(|s| s.len()).unwrap_or(0));
            
            if !status.is_success() {
                let default_msg = format!("HTTP 错误 ({})", status);
                // v2 错误壳是扁平的 {object,status,code,message,details}（见方案 F6）
                let msg = body.get("message").and_then(|m| m.as_str())
                    .or_else(|| body.get("code").and_then(|c| c.as_str()))
                    .unwrap_or(&default_msg);
                // 字段级原因只进日志：用户看概要，排查时靠日志定位到具体字段
                if let Some(path) = body.get("details")
                    .and_then(|d| d.as_array())
                    .and_then(|a| a.first())
                    .and_then(|d| d.get("path"))
                    .and_then(|p| p.as_str())
                {
                    log::warn!("[FlowUs] 字段校验失败: {}", path);
                }
                // 状态码必须始终入串：resolve_target 的 404 降级判定依赖 contains("404")，
                // 平台自定义 message（可能是中文）不能顶掉它（对齐 notion.rs 同款约定）
                return Err(format!("FlowUs API (HTTP {}): {}", status.as_str(), msg));
            }
            
            return Ok(body);
        }
    }

    // ── TipTap JSON → FlowUs Blocks 转换 ──

    /// 将 TipTap JSON 文档树转换为 FlowUs block 数组
    fn tiptap_to_blocks(&self, tree: &Value) -> Vec<Value> {
        let blocks: Vec<Value> = super::ir::parse(tree)
            .iter()
            .flat_map(|b| self.map_block(b))
            .collect();
        if blocks.is_empty() {
            // 空笔记不能发出零块请求（v2 要求 children 至少 1 个）
            return vec![self.text_block("paragraph", &[])];
        }
        blocks
    }

    /// IR 块 → FlowUs block(s)
    fn map_block(&self, ir_block: &super::ir::Block) -> Vec<Value> {
        use super::ir::Block;
        let mut out = Vec::new();
        match ir_block {
            Block::Paragraph(inlines) => {
                out.push(self.text_block("paragraph", inlines));
            }
            Block::Heading { level, inlines } => {
                let ht = match level {
                    1 => "heading_1",
                    2 => "heading_2",
                    _ => "heading_3",
                };
                out.push(self.text_block(ht, inlines));
            }
            Block::List { kind, items } => {
                for item in items {
                    out.push(self.map_list_item(*kind, item));
                }
            }
            Block::CodeBlock { language, code } => {
                let mut content = serde_json::Map::new();
                // [M-08] 单个 rich_text content 有长度上限，整段代码塞一个元素里会被拒收
                content.insert("rich_text".into(), json!(split_plain_rich(code)));
                // [M-08] 语言是自由字符串，服务端不归一化：用户写什么传什么；
                // 空串不传该键，交给平台默认（不自己编 "plain text" 这种值）
                if !language.is_empty() {
                    content.insert("language".into(), json!(language));
                }
                out.push(block("code", Value::Object(content), Vec::new()));
            }
            Block::BlockQuote(paras) => {
                for para in paras {
                    out.push(self.text_block("quote", para));
                }
            }
            Block::Table(table) => {
                let col_count = table.rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                let mut rows: Vec<Value> = Vec::new();
                for row in &table.rows {
                    let mut row_cells: Vec<Value> = Vec::new();
                    for cell in row {
                        // [M-09] `cells` 是二维数组：外层每项是一列，每列本身是一个
                        // rich_text 数组，列数必须等于 table_width。原代码 `extend(rt)`
                        // 把每格的多个样式段摊成了多个「列位」——一格两段就占两列。
                        row_cells.push(json!(map_rich_text(cell)));
                    }
                    while row_cells.len() < col_count {
                        row_cells.push(empty_cell());
                    }
                    rows.push(block("table_row", json!({ "cells": row_cells }), Vec::new()));
                }
                // 行随 table 块一次性交出去（≤100 行）；超过 100 行由 append_children 分片补挂
                let content = json!({
                    "table_width": col_count,
                    "has_column_header": table.has_header,
                });
                out.push(block("table", content, rows));
            }
            Block::HorizontalRule => {
                out.push(divider());
            }
        }
        out
    }

    /// 带颜色默认值的文本块（paragraph / heading / quote）
    fn text_block(&self, block_type: &str, inlines: &[super::ir::Inline]) -> Value {
        let mut rt = map_rich_text(inlines);
        if rt.is_empty() {
            rt.push(make_rich_element("", &[]));
        }
        block(
            block_type,
            json!({
                "rich_text": rt,
                "text_color": "default",
                "background_color": "default"
            }),
            Vec::new(),
        )
    }

    /// 列表项 → 单个 block（嵌套子列表进自己的 `children`，保持 kind）。
    /// v2 的 `children` 是块级字段，嵌套是真嵌套，不再拍平。
    /// 类型名必须用 `to_do`（`todo` 会被降级成 paragraph，勾选态丢失）
    fn map_list_item(&self, kind: super::ir::ListKind, item: &super::ir::ListItem) -> Value {
        let block_type = match kind {
            super::ir::ListKind::Bullet => "bulleted_list_item",
            super::ir::ListKind::Ordered => "numbered_list_item",
            super::ir::ListKind::Task => "to_do",
        };

        let mut rt = map_rich_text(&item.inlines);
        for para in &item.extra_paras {
            rt.push(json!({"type": "text", "text": {"content": "\n", "link": null}}));
            rt.extend(map_rich_text(para));
        }
        if rt.is_empty() {
            rt.push(make_rich_element("", &[]));
        }

        let mut content = serde_json::Map::new();
        content.insert("rich_text".into(), json!(rt));
        if kind == super::ir::ListKind::Task {
            content.insert("checked".into(), json!(item.checked.unwrap_or(false)));
        }
        content.insert("text_color".into(), json!("default"));
        content.insert("background_color".into(), json!("default"));

        let mut children = Vec::new();
        for child in &item.children {
            if let super::ir::Block::List { items: sub_items, kind: sub_kind } = child {
                for it in sub_items {
                    children.push(self.map_list_item(*sub_kind, it));
                }
            }
        }

        block(block_type, Value::Object(content), children)
    }

    // ── 目标类型判断 ──

    /// 判断目标 ID 是数据库还是页面
    /// 仅当目标不存在（404）时降级为 Page，其他错误（401/403/网络等）向上传递
    async fn resolve_target(
        &self,
        token: &str,
        target_id: &str,
    ) -> Result<TargetType, String> {
        // 获取块的子块
        let result = self.request(
            "GET",
            &format!("/blocks/{}/children?page_size=100", target_id),
            token,
            None,
        ).await;

        match result {
            Ok(children) => {
                // 检查是否有 child_database
                if let Some(results) = children.get("results").and_then(|r| r.as_array()) {
                    for block in results {
                        let block_type = block.get("type").and_then(|t| t.as_str()).unwrap_or("");
                        if block_type == "child_database" {
                            let db_id = block.get("id").and_then(|id| id.as_str())
                                .unwrap_or(target_id);
                            return Ok(TargetType::Database { db_id: db_id.to_string() });
                        }
                    }
                }
                Ok(TargetType::Page)
            }
            Err(e) => {
                // 仅当 404（目标不存在）时降级为 Page
                // 其他错误（401 认证失败、403 无权限、网络错误等）必须向上传递
                if e.contains("404") || e.to_lowercase().contains("not found") {
                    Ok(TargetType::Page)
                } else {
                    Err(e)
                }
            }
        }
    }

    /// 创建页面
    async fn create_page(
        &self,
        token: &str,
        parent_id: &str,
        title: &str,
        is_database: bool,
    ) -> Result<(String, String), String> {
        let parent = if is_database {
            json!({ "database_id": parent_id })
        } else {
            json!({ "page_id": parent_id })
        };

        let body = page_body(parent, title);

        let result = self.request("POST", "/pages", token, Some(body)).await?;
        
        let page_id = result.get("id").and_then(|id| id.as_str())
            .ok_or("创建页面失败：未返回页面 ID")?
            .to_string();
        
        let page_url = result.get("url")
            .and_then(|u| u.as_str())
            .map(|u| u.to_string())
            .unwrap_or_else(|| format!("https://flowus.cn/docs/{}", page_id));

        Ok((page_id, page_url))
    }

    /// 追加内容块到页面（每批 ≤100 个顶层块）。
    /// 唯一例外：行数 >100 的表格，v2 规定 children 单次 ≤100，必须拆成
    /// 「带前 100 行建表 → 取回 table id → 其余行按 100/批挂表下」。
    async fn append_children(
        &self,
        token: &str,
        page_id: &str,
        blocks: Vec<Value>,
    ) -> Result<(), String> {
        let total = blocks.len();
        let mut written = 0usize;
        // [M-11] 半途失败要交代进度：平台上已经写进去的块不会自己消失，
        // 用户不知道就会重点一次，产生重复内容
        let progress = |e: &str, done: usize| -> String {
            format!(
                "已写入 {}/{} 块后中断：{}（平台上已保留这 {} 块，请先删除再重试，否则会重复）",
                done, total, e, done
            )
        };

        let mut batch: Vec<Value> = Vec::new();
        for block in blocks {
            let row_count = block.get("children")
                .and_then(|c| c.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let oversized_table = block.get("type").and_then(|t| t.as_str()) == Some("table")
                && row_count > MAX_CHILDREN;

            if oversized_table {
                let n = batch.len();
                self.flush_batch(token, page_id, &mut batch)
                    .await
                    .map_err(|e| progress(&e, written))?;
                written += n;
                match self.append_large_table(token, page_id, block).await {
                    Ok(()) => written += 1,
                    // 表格可能已建表（1）或完全没建（0），按实际数字报，别少报
                    Err((n, e)) => return Err(progress(&e, written + n)),
                }
            } else {
                batch.push(block);
                if batch.len() >= MAX_CHILDREN {
                    let n = batch.len();
                    self.flush_batch(token, page_id, &mut batch)
                        .await
                        .map_err(|e| progress(&e, written))?;
                    written += n;
                }
            }
        }
        self.flush_batch(token, page_id, &mut batch)
            .await
            .map_err(|e| progress(&e, written))?;
        Ok(())
    }

    /// 把攒好的普通块一次追加（空批直接跳过）
    async fn flush_batch(
        &self,
        token: &str,
        page_id: &str,
        batch: &mut Vec<Value>,
    ) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        let body = json!({ "children": batch });
        self.request(
            "PATCH",
            &format!("/blocks/{}/children", page_id),
            token,
            Some(body),
        ).await?;
        batch.clear();
        Ok(())
    }

    /// 超长表格：前 100 行随表块一起写入，其余按 100/批挂到 table 下。
    /// 失败时返回 (已落地的表格块数, 错误)：建表失败 = 0，行失败 = 1（表已存在），
    /// 供调用方拼出准确的整体进度——报少了用户会残留半张表。
    async fn append_large_table(
        &self,
        token: &str,
        page_id: &str,
        table_block: Value,
    ) -> Result<(), (usize, String)> {
        let rows: Vec<Value> = match table_block.get("children") {
            Some(Value::Array(rows)) => rows.clone(),
            _ => Vec::new(),
        };
        let (head, rest) = rows.split_at(rows.len().min(MAX_CHILDREN));

        let mut table = table_block;
        if let Some(obj) = table.as_object_mut() {
            obj.insert("children".into(), Value::Array(head.to_vec()));
        }
        let body = json!({ "children": [table] });
        let res = self.request(
            "PATCH",
            &format!("/blocks/{}/children", page_id),
            token,
            Some(body),
        ).await.map_err(|e| (0usize, e))?;
        let table_id = res.get("results")
            .and_then(|r| r.as_array())
            .and_then(|arr| arr.first())
            .and_then(|b| b.get("id"))
            .and_then(|id| id.as_str())
            .ok_or((1usize, "创建表格失败：未返回表格块 ID".to_string()))?
            .to_string();

        let total_rows = rows.len();
        let mut written_rows = head.len();
        for chunk in rest.chunks(MAX_CHILDREN) {
            let body = json!({ "children": chunk });
            self.request(
                "PATCH",
                &format!("/blocks/{}/children", table_id),
                token,
                Some(body),
            )
            .await
            .map_err(|e| {
                // 表已经建出来了，光删 1 个块不够，必须把整张表删掉，
                // 否则重试会多出一张半成品表
                (
                    1usize,
                    format!(
                        "表格已创建（table_id={}），但行写入失败：已写入 {}/{} 行。请整块删除这张表后重试：{}",
                        table_id, written_rows, total_rows, e
                    ),
                )
            })?;
            written_rows += chunk.len();
        }
        Ok(())
    }
}

#[async_trait]
impl PlatformAdapter for FlowUsAdapter {

    async fn test_connection(&self, instance: &PlatformInstance) -> Result<(), String> {
        let target_id = resolve_target_id("flowus", &instance.target_id);
        log::info!("[FlowUs] 测试连接, target_id={}", &target_id);
        
        // 获取页面信息
        match self.request("GET", &format!("/pages/{}", target_id), &instance.token, None).await {
            Ok(_result) => {
                log::info!("[FlowUs] 测试连接成功");
                // [m-11 修复] 不再打印页面信息整对象（可能含笔记标题等元数据）
                Ok(())
            }
            Err(e) => {
                log::warn!("[FlowUs] 测试连接失败: {}", e);
                Err(e)
            }
        }
    }

    async fn publish(&self, content: &Value, instance: &PlatformInstance) -> Result<PublishResult, String> {
        let target_id = resolve_target_id("flowus", &instance.target_id);
        
        // 提取标题
        let title = markdown::extract_title_full(content);
        
        // 判断目标类型，获取正确的父级 ID
        let target = self.resolve_target(&instance.token, &target_id).await?;
        let (parent_id, is_database) = match target {
            TargetType::Database { db_id } => (db_id, true),
            TargetType::Page => (target_id, false),
        };
        
        // 创建页面
        let (page_id, page_url) = self.create_page(
            &instance.token,
            &parent_id,
            &title,
            is_database,
        ).await?;
        
        log::info!("[FlowUs] 创建页面成功: {}", page_id);
        
        // 转换内容为 blocks
        let mut blocks = self.tiptap_to_blocks(content);

        // 标题已由建页写入：正文首个 heading 与标题重复时删掉
        drop_duplicate_heading(&mut blocks, &title);
        
        // 追加内容到新页面
        if !blocks.is_empty() {
            let block_count = blocks.len();
            self.append_children(&instance.token, &page_id, blocks)
                .await
                .map_err(|e| {
                    // [m-03] 页面外壳已经建好了，平台上留着一篇空文档。错误必须带上
                    // 链接和块数，否则用户只看到"发送失败"，不知道平台上多了个空页
                    format!(
                        "页面已创建（{}），但正文写入失败（共 {} 块）：{}。请到该页面补内容或删除后重试",
                        page_url, block_count, e
                    )
                })?;
            log::info!("[FlowUs] 追加内容成功");
        }

        Ok(PublishResult {
            success: true,
            message: "发送成功".into(),
            url: Some(page_url),
        })
    }

    async fn append_blocks(&self, content: &Value, instance: &PlatformInstance) -> Result<PublishResult, String> {
        let target_id = resolve_target_id("flowus", &instance.target_id);
        
        // 构建追加 blocks：分隔线 + 正文
        let mut children: Vec<Value> = Vec::new();

        // 分隔线：本次追加与上文的分界
        children.push(divider());

        // 正文
        children.extend(self.tiptap_to_blocks(content));

        // 追加
        self.append_children(&instance.token, &target_id, children).await?;
        
        log::info!("[FlowUs] 追加内容成功");

        Ok(PublishResult {
            success: true,
            message: "追加成功".into(),
            url: Some(format!("https://flowus.cn/docs/{}", target_id)),
        })
    }
}

/// 唯一块出口：按 v2 `BlockInput` 形状拼装 —— `{type, <type>: 内容, children?}`。
///
/// 全文件只允许经此生成块。`children` 是块级字段，塞进别处（历史上的 `data`）
/// 会被服务端静默忽略，线上表现为 200 + 空块。`children` 为空时不带该键。
fn block(kind: &str, content: Value, children: Vec<Value>) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("type".into(), json!(kind));
    obj.insert(kind.into(), content);
    if !children.is_empty() {
        obj.insert("children".into(), Value::Array(children));
    }
    Value::Object(obj)
}

/// 分割线块
fn divider() -> Value {
    block("divider", json!({}), Vec::new())
}

/// 建页请求体：顶层 `title`（RichTextInput[]）。
/// 页面的 `properties.title` 与数据库行的标题属性由服务端按父级自动对应，
/// 不用 `properties` 手拼——多维表标题列未必叫 title，按名字拼会被拒。
fn page_body(parent: Value, title: &str) -> Value {
    json!({
        "parent": parent,
        "title": [make_rich_element(title, &[])]
    })
}

/// 首个块是 heading 且文本等于标题时删除（标题已写入页面标题，正文再来一遍是重复）
fn drop_duplicate_heading(blocks: &mut Vec<Value>, title: &str) {
    let Some(first) = blocks.first() else { return };
    let Some(kind) = first.get("type").and_then(|t| t.as_str()) else { return };
    if !kind.starts_with("heading_") {
        return;
    }
    let text: String = first.get(kind)
        .and_then(|c| c.get("rich_text"))
        .and_then(|rt| rt.as_array())
        .map(|arr| arr.iter()
            .filter_map(|t| t.get("text").and_then(|t| t.get("content")).and_then(|c| c.as_str()))
            .collect())
        .unwrap_or_default();
    if text == title {
        blocks.remove(0);
    }
}

/// IR 行内内容 → FlowUs rich_text 数组（annotations 全字段 + plain_text + href）
/// hardBreak → 换行文本（修复 #1）；mention → "@标签" 文本（防数据丢失）
fn map_rich_text(inlines: &[super::ir::Inline]) -> Vec<Value> {
    use super::ir::Inline;
    let mut rt = Vec::new();
    for inline in inlines {
        let (text, marks) = match inline {
            Inline::Text { text, marks } => (text.as_str(), marks),
            Inline::Break => ("\n", &Vec::new()),
            Inline::Mention(label) => {
                rt.push(make_rich_element(&format!("@{}", label), &[]));
                continue;
            }
        };
        rt.push(make_rich_element(text, marks));
    }
    rt
}

/// 构造单个 FlowUs rich_text 元素
fn make_rich_element(text: &str, marks: &[super::ir::Mark]) -> Value {
    use super::ir::Mark;
    let mut anno = serde_json::Map::new();
    let mut link_url: Option<String> = None;
    for mark in marks {
        match mark {
            Mark::Bold => { anno.insert("bold".into(), json!(true)); }
            Mark::Italic => { anno.insert("italic".into(), json!(true)); }
            Mark::Strike => { anno.insert("strikethrough".into(), json!(true)); }
            Mark::Underline => { anno.insert("underline".into(), json!(true)); }
            Mark::Code => { anno.insert("code".into(), json!(true)); }
            Mark::Link(href) => link_url = Some(href.clone()),
        }
    }

    let mut text_obj = serde_json::Map::new();
    text_obj.insert("content".into(), json!(text));
    match link_url {
        Some(ref url) => text_obj.insert("link".into(), json!({ "url": url })),
        None => text_obj.insert("link".into(), Value::Null),
    };

    let mut full_anno = serde_json::Map::new();
    full_anno.insert("bold".into(), json!(anno.contains_key("bold")));
    full_anno.insert("italic".into(), json!(anno.contains_key("italic")));
    full_anno.insert("strikethrough".into(), json!(anno.contains_key("strikethrough")));
    full_anno.insert("underline".into(), json!(anno.contains_key("underline")));
    full_anno.insert("code".into(), json!(anno.contains_key("code")));
    full_anno.insert("color".into(), json!("default"));

    let mut obj = serde_json::Map::new();
    obj.insert("type".into(), json!("text"));
    obj.insert("text".into(), Value::Object(text_obj));
    obj.insert("annotations".into(), Value::Object(full_anno));
    obj.insert("plain_text".into(), json!(text));
    obj.insert("href".into(), match link_url {
        Some(url) => json!(url),
        None => Value::Null,
    });
    Value::Object(obj)
}

/// 空单元格：`cells` 是二维数组，一格 = 一个 rich_text 数组（补列用）
fn empty_cell() -> Value {
    json!([make_rich_element("", &[])])
}

/// 纯文本 → FlowUs rich_text 数组，按 2000 字符切片。
/// 代码块专用：不带任何 annotations，只保证内容完整、不超单元素长度上限。
fn split_plain_rich(text: &str) -> Vec<Value> {
    if text.is_empty() {
        return vec![make_rich_element("", &[])];
    }
    text.chars()
        .collect::<Vec<char>>()
        .chunks(2000)
        .map(|c| make_rich_element(&c.iter().collect::<String>(), &[]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::test_helpers;

    fn convert(tree: &Value) -> Vec<Value> {
        FlowUsAdapter::new().tiptap_to_blocks(tree)
    }

    macro_rules! golden_tests {
        ($($name:ident),* $(,)?) => {
            $(
                #[test]
                fn $name() {
                    let fixture = test_helpers::load_fixture(stringify!($name));
                    let output = convert(&fixture);
                    test_helpers::assert_or_update_golden("flowus", stringify!($name), "json", &test_helpers::format_json(&serde_json::Value::Array(output)));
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
        combined,
        v2_probe
    );

    // ── 目标断言：缺陷修复不被快照更新悄悄退化 ──

    #[test]
    fn fix1_hardbreak_becomes_newline() {
        let fixture = test_helpers::load_fixture("hardbreak");
        let blocks = convert(&fixture);
        let rich = blocks[0]["paragraph"]["rich_text"].as_array().unwrap();
        let content: String = rich.iter()
            .filter_map(|t| t["text"]["content"].as_str())
            .collect();
        assert_eq!(content, "第一行\n第二行\n第三行");
    }

    #[test]
    fn nested_list_kept_in_children() {
        let fixture = test_helpers::load_fixture("nested_list");
        let blocks = convert(&fixture);
        assert_eq!(blocks.len(), 2, "两个顶层项 = 两个顶层块: {:?}", blocks);
        let children = blocks[0]["children"].as_array()
            .expect("父项的子列表必须进 children（v2 块级字段）");
        assert_eq!(children.len(), 2, "两条子项: {:?}", children);
        for c in children {
            assert_eq!(c["type"], "bulleted_list_item", "子项保持原列表类型（不串型）");
        }
        assert_eq!(
            children[0]["bulleted_list_item"]["rich_text"][0]["text"]["content"],
            json!("子项 1.1")
        );
        assert!(blocks[1].get("children").is_none(), "无子项的顶层项不带 children 键");
    }

    #[test]
    fn nested_list_three_levels_kept() {
        // 三层逐层挂在 children 上，不再拍平成同级
        let doc = json!({"type":"doc","content":[{"type":"bulletList","content":[
            {"type":"listItem","content":[
                {"type":"paragraph","content":[{"type":"text","text":"L1"}]},
                {"type":"bulletList","content":[
                    {"type":"listItem","content":[
                        {"type":"paragraph","content":[{"type":"text","text":"L2"}]},
                        {"type":"bulletList","content":[
                            {"type":"listItem","content":[
                                {"type":"paragraph","content":[{"type":"text","text":"L3"}]}
                            ]}
                        ]}
                    ]}
                ]}
            ]}
        ]}]});
        let blocks = convert(&doc);
        let l2 = &blocks[0]["children"][0];
        assert_eq!(l2["bulleted_list_item"]["rich_text"][0]["text"]["content"], json!("L2"));
        let l3 = &l2["children"][0];
        assert_eq!(l3["bulleted_list_item"]["rich_text"][0]["text"]["content"], json!("L3"));
        assert!(l3.get("children").is_none());
    }

    #[test]
    fn fix5_table_cell_keeps_annotations() {
        let fixture = test_helpers::load_fixture("table_with_inline");
        let blocks = convert(&fixture);
        assert_eq!(blocks[0]["type"], "table");
        // cells 是二维数组：cells[行] → [列] → rich_text 数组 → 段
        let cell = &blocks[0]["children"][0]["table_row"]["cells"][0][0];
        assert_eq!(cell["annotations"]["bold"], json!(true), "表头第一格粗体应保留");
    }

    #[test]
    fn table_single_payload_with_header() {
        let blocks = convert(&test_helpers::load_fixture("table_header"));
        assert_eq!(blocks.len(), 1, "行数 ≤100 的表格随所在批一次写入，不额外产生块: {:?}", blocks);
        let t = &blocks[0];
        assert_eq!(t["type"], "table");
        assert_eq!(t["table"]["table_width"], json!(2), "列数 = 各行最大格数");
        assert_eq!(t["table"]["has_column_header"], json!(true), "首行是 tableHeader 必须传 true");
        let rows = t["children"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for r in rows {
            assert_eq!(r["type"], "table_row");
            assert_eq!(r["table_row"]["cells"].as_array().unwrap().len(), 2, "每行补齐到 table_width");
        }
    }

    #[test]
    fn code_language_passthrough() {
        let blocks = convert(&json!({"type":"doc","content":[
            {"type":"codeBlock","attrs":{"language":"rs"},"content":[{"type":"text","text":"fn main() {}"}]}
        ]}));
        assert_eq!(blocks[0]["code"]["language"], json!("rs"), "语言原样传，不映射");

        let blocks = convert(&json!({"type":"doc","content":[
            {"type":"codeBlock","attrs":{"language":""},"content":[{"type":"text","text":"x"}]}
        ]}));
        assert!(blocks[0]["code"].get("language").is_none(),
            "空语言不传该键，交给平台默认: {:?}", blocks[0]);
    }

    #[test]
    fn create_page_body_uses_top_level_title() {
        for parent in [json!({"page_id":"p1"}), json!({"database_id":"d1"})] {
            let body = page_body(parent.clone(), "标题");
            assert!(body.get("properties").is_none(),
                "不拼 properties：多维表标题列未必叫 title，按名字拼会被拒: {}", body);
            let title = body["title"].as_array().expect("顶层 title 必须是 RichTextInput[]");
            assert_eq!(title[0]["text"]["content"], json!("标题"));
            assert_eq!(body["parent"], parent);
        }
    }

    #[test]
    fn title_dedup_reads_type_content() {
        let heading = json!({"type":"heading_1","heading_1":{"rich_text":[
            {"type":"text","text":{"content":"标题","link":null}}
        ]}});
        let mut blocks = vec![heading.clone(), json!({"type":"paragraph","paragraph":{"rich_text":[]}})];
        drop_duplicate_heading(&mut blocks, "标题");
        assert_eq!(blocks.len(), 1, "首个 heading 与标题重复应被移除");
        assert_eq!(blocks[0]["type"], "paragraph");

        let mut blocks = vec![heading];
        drop_duplicate_heading(&mut blocks, "别的标题");
        assert_eq!(blocks.len(), 1, "标题不同则保留 heading");
    }

    #[test]
    fn empty_doc_fallback_v2_shape() {
        let blocks = convert(&json!({"type":"doc","content":[{"type":"paragraph"}]}));
        assert_eq!(blocks.len(), 1, "空笔记也要发 1 个块（v2 要求 children 至少 1 个）");
        assert_eq!(blocks[0]["type"], "paragraph");
        assert!(blocks[0]["paragraph"]["rich_text"].as_array().is_some());
        assert!(blocks[0].get("data").is_none());
    }

    #[test]
    fn append_divider_v2_shape() {
        let d = divider();
        assert_eq!(d["type"], "divider");
        assert_eq!(d["divider"], json!({}));
        assert!(d.get("data").is_none());
        assert!(d.get("children").is_none());
    }

    #[test]
    fn fix_p1_table_cell_keeps_all_rich_text_segments() {
        // 混合样式单元格（粗体+普通）应输出多段 rich_text，不再只取 rt[0]
        let doc = json!({
            "type": "doc",
            "content": [{
                "type": "table",
                "attrs": { "col_count": 1 },
                "content": [{
                    "type": "tableRow",
                    "content": [{
                        "type": "tableCell",
                        "attrs": { "colspan": 1, "colwidth": 100 },
                        "content": [{
                            "type": "paragraph",
                            "content": [
                                { "type": "text", "text": "粗体", "marks": [{ "type": "bold" }] },
                                { "type": "text", "text": "普通" }
                            ]
                        }]
                    }]
                }]
            }]
        });
        let blocks = convert(&doc);
        assert_eq!(blocks[0]["type"], "table");
        let cells = blocks[0]["children"][0]["table_row"]["cells"].as_array().unwrap();
        // [M-09] cells 是二维数组（一格 = 一个 rich_text 数组）：
        // 1 列表格 = 1 项，且这一项里保留格内的全部样式段（粗体 + 普通 = 2 段）。
        // 原断言写的是 cells.len()==2，等于把「段数当列数」的错误结构固化成了期望行为。
        assert_eq!(
            cells.len(), 1,
            "1 列表格只能有 1 个 cell（段数不能当列数，否则整行右移）: {:?}", cells
        );
        let segs = cells[0].as_array().unwrap();
        assert_eq!(segs.len(), 2, "格内多段样式必须保留为 2 段 rich_text: {:?}", segs);
        assert_eq!(segs[0]["text"]["content"], json!("粗体"));
        assert_eq!(segs[0]["annotations"]["bold"], json!(true));
        assert_eq!(segs[1]["text"]["content"], json!("普通"));
    }

    #[test]
    fn table_col_count_matches_columns_not_segment_count() {
        // 2 行 × 2 列，每格都含两段样式：cells 长度必须恒等于列数（2），
        // 而不是段数（4）——否则后续每列都会错位
        let doc = json!({
            "type": "doc",
            "content": [{
                "type": "table",
                "attrs": { "col_count": 2 },
                "content": [
                    { "type": "tableRow", "content": [
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [
                            { "type": "text", "text": "A1", "marks": [{ "type": "bold" }] },
                            { "type": "text", "text": "-补" }
                        ]}]},
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [
                            { "type": "text", "text": "B1" },
                            { "type": "text", "text": "-补", "marks": [{ "type": "italic" }] }
                        ]}]}
                    ]},
                    { "type": "tableRow", "content": [
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [
                            { "type": "text", "text": "A2" }, { "type": "text", "text": "x" }
                        ]}]},
                        { "type": "tableCell", "content": [{ "type": "paragraph", "content": [
                            { "type": "text", "text": "B2" }, { "type": "text", "text": "y" }
                        ]}]}
                    ]}
                ]
            }]
        });
        let blocks = convert(&doc);
        let table_rows = blocks[0]["children"].as_array().unwrap();
        for (i, row) in table_rows.iter().enumerate() {
            let cells = row["table_row"]["cells"].as_array().unwrap();
            // 列数恒等于 2（不是段数 4），这是 table_width 的唯一依据
            assert_eq!(cells.len(), 2, "第 {} 行应恰好 2 个 cell: {:?}", i, cells);
            for (j, cell) in cells.iter().enumerate() {
                assert_eq!(
                    cell.as_array().map(|a| a.len()), Some(2),
                    "第 {} 行第 {} 格应保留 2 段样式: {:?}", i, j, cell
                );
            }
        }
        assert_eq!(table_rows[0]["table_row"]["cells"][0][0]["text"]["content"], json!("A1"));
        assert_eq!(table_rows[0]["table_row"]["cells"][0][1]["text"]["content"], json!("-补"));
        assert_eq!(table_rows[0]["table_row"]["cells"][1][0]["text"]["content"], json!("B1"));
        assert_eq!(table_rows[0]["table_row"]["cells"][1][1]["text"]["content"], json!("-补"));
    }

    // ── 形状守卫：一处漏改就丢一类内容，靠遍历断言而不是逐个用例兜 ──

    /// 全部 fixture（覆盖每种块类型）
    const ALL_FIXTURES: [&str; 13] = [
        "simple_paragraph", "headings", "nested_list", "table_with_inline", "table_header",
        "hardbreak", "tasklist", "codeblock", "blockquote", "long_title", "underline_link", "v2_probe",
        "combined",
    ];

    fn assert_no_data_key(v: &Value) {
        match v {
            Value::Object(map) => {
                assert!(!map.contains_key("data"),
                    "载荷里不允许出现 data 键（v1 方言，v2 会静默丢弃）: {:?}", v);
                for child in map.values() {
                    assert_no_data_key(child);
                }
            }
            Value::Array(arr) => arr.iter().for_each(assert_no_data_key),
            _ => {}
        }
    }

    fn assert_block_shape(v: &Value) {
        let obj = v.as_object().unwrap_or_else(|| panic!("块必须是对象: {:?}", v));
        let kind = obj.get("type").and_then(|t| t.as_str()).expect("块必须有 type");
        for key in obj.keys() {
            assert!(
                key == "type" || key == kind || key == "children",
                "块 {} 只能有 type/{} /children 三个键，多出 {}: {:?}", kind, kind, key, v
            );
        }
        if let Some(children) = obj.get("children").and_then(|c| c.as_array()) {
            children.iter().for_each(assert_block_shape);
        }
    }

    #[test]
    fn payload_never_contains_data_key() {
        for name in ALL_FIXTURES {
            for b in convert(&test_helpers::load_fixture(name)) {
                assert_no_data_key(&b);
            }
        }
    }

    #[test]
    fn block_keys_are_type_plus_children() {
        for name in ALL_FIXTURES {
            for b in convert(&test_helpers::load_fixture(name)) {
                assert_block_shape(&b);
            }
        }
    }
}