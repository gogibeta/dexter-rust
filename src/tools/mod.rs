pub mod finance;
pub mod search;
pub mod system;

use crate::model::ToolSpec;
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
pub struct RegisteredTool {
    pub name: &'static str,
    pub compact_description: &'static str,
    pub concurrency_safe: bool,
    pub parameters: Value,
}

pub fn get_tool_registry() -> Vec<RegisteredTool> {
    vec![
        RegisteredTool {
            name: "get_financials",
            compact_description: "Fetch financial statements (income, balance, cash flow, segments, metrics, earnings) for a ticker.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": {
                    "ticker": { "type": "string", "description": "Stock ticker symbol (e.g., AAPL)" },
                    "statement": { "type": "string", "enum": ["income_statements", "balance_sheets", "cash_flow_statements", "all", "segmented_revenues", "metrics", "metrics_snapshot", "earnings"] },
                    "period": { "type": "string", "enum": ["annual", "quarterly", "ttm"] },
                    "limit": { "type": "integer" }
                },
                "required": ["ticker"]
            }),
        },
        RegisteredTool {
            name: "get_market_data",
            compact_description: "Fetch stock/crypto prices, company news, insider trades, institutional holdings, and company facts.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": {
                    "ticker": { "type": "string" },
                    "kind": { "type": "string", "enum": ["price_snapshot", "prices", "crypto_snapshot", "news", "insider_trades", "institutional_holdings", "company_facts"] },
                    "start_date": { "type": "string" },
                    "end_date": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["ticker"]
            }),
        },
        RegisteredTool {
            name: "read_filings",
            compact_description: "List or extract sections from SEC filings (10-K, 10-Q, 8-K).",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": {
                    "ticker": { "type": "string" },
                    "filing_type": { "type": "string" },
                    "accession_number": { "type": "string" },
                    "year": { "type": "integer" },
                    "item": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["ticker"]
            }),
        },
        RegisteredTool {
            name: "stock_screener",
            compact_description: "Screen stocks by financial criteria (P/E, revenue growth, margins, market cap).",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": {
                    "filters": { "type": "array", "items": { "type": "object" } },
                    "limit": { "type": "integer" }
                }
            }),
        },
        RegisteredTool {
            name: "web_search",
            compact_description: "Search the web via Exa, Perplexity, Tavily, or LangSearch.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "max_results": { "type": "integer" }
                },
                "required": ["query"]
            }),
        },
        RegisteredTool {
            name: "x_search",
            compact_description: "Search X/Twitter for recent tweets and market sentiment.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "max_results": { "type": "integer" }
                },
                "required": ["query"]
            }),
        },
        RegisteredTool {
            name: "web_fetch",
            compact_description: "Fetch a public URL and extract clean text/markdown (SSRF-protected).",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "url": { "type": "string" } },
                "required": ["url"]
            }),
        },
        RegisteredTool {
            name: "read_file",
            compact_description: "Read a local file within the workspace sandbox.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" }, "max_chars": { "type": "integer" } },
                "required": ["path"]
            }),
        },
        RegisteredTool {
            name: "write_file",
            compact_description: "Create or overwrite a file in the workspace (approval-gated).",
            concurrency_safe: false,
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" }, "content": { "type": "string" } },
                "required": ["path", "content"]
            }),
        },
        RegisteredTool {
            name: "edit_file",
            compact_description: "Replace exact text in a workspace file (approval-gated).",
            concurrency_safe: false,
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" }, "old_text": { "type": "string" }, "new_text": { "type": "string" } },
                "required": ["path", "old_text", "new_text"]
            }),
        },
        RegisteredTool {
            name: "bash",
            compact_description: "Execute a shell command (approval-gated by permission engine).",
            concurrency_safe: false,
            parameters: json!({
                "type": "object",
                "properties": { "command": { "type": "string" } },
                "required": ["command"]
            }),
        },
        RegisteredTool {
            name: "memory_search",
            compact_description: "Hybrid FTS5 + semantic + MMR search over persistent memory.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "query": { "type": "string" }, "limit": { "type": "integer" } },
                "required": ["query"]
            }),
        },
        RegisteredTool {
            name: "memory_get",
            compact_description: "Read specific line ranges from persistent memory files.",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" }, "start_line": { "type": "integer" }, "end_line": { "type": "integer" } }
            }),
        },
        RegisteredTool {
            name: "memory_update",
            compact_description: "Append a durable fact or user preference to persistent memory.",
            concurrency_safe: false,
            parameters: json!({
                "type": "object",
                "properties": { "entry": { "type": "string" }, "file": { "type": "string" } },
                "required": ["entry"]
            }),
        },
        RegisteredTool {
            name: "heartbeat",
            compact_description: "Read or update the periodic monitoring checklist (.dexter/HEARTBEAT.md).",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "action": { "type": "string", "enum": ["read", "write"] }, "content": { "type": "string" } }
            }),
        },
        RegisteredTool {
            name: "cron",
            compact_description: "Manage scheduled cron jobs (list, create, delete).",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "action": { "type": "string", "enum": ["list", "create", "delete"] }, "name": { "type": "string" }, "schedule": { "type": "string" }, "prompt": { "type": "string" }, "id": { "type": "string" } }
            }),
        },
        RegisteredTool {
            name: "skill",
            compact_description: "Load a specialized financial research skill workflow (e.g., dcf, write-memo, x-research).",
            concurrency_safe: true,
            parameters: json!({
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }),
        },
    ]
}

pub fn get_tool_specs() -> Vec<ToolSpec> {
    get_tool_registry()
        .into_iter()
        .map(|t| ToolSpec {
            name: t.name.into(),
            description: t.compact_description.into(),
            parameters: t.parameters,
        })
        .collect()
}

pub async fn dispatch_tool(name: &str, args: &Value) -> Result<Value> {
    match name {
        "get_financials" => finance::exec_get_financials(args).await,
        "get_market_data" => finance::exec_get_market_data(args).await,
        "read_filings" => finance::exec_read_filings(args).await,
        "stock_screener" => finance::exec_stock_screener(args).await,
        "web_search" => search::exec_web_search(args).await,
        "x_search" => search::exec_x_search(args).await,
        "web_fetch" => search::exec_web_fetch(args).await,
        "read_file" => system::exec_read_file(args),
        "write_file" => system::exec_write_file(args),
        "edit_file" => system::exec_edit_file(args),
        "bash" => system::exec_bash(args),
        "memory_search" => system::exec_memory_search(args),
        "memory_get" => system::exec_memory_get(args),
        "memory_update" => system::exec_memory_update(args),
        "heartbeat" => system::exec_heartbeat(args),
        "cron" => system::exec_cron(args),
        "skill" => system::exec_skill(args),
        _ => Err(anyhow!("Unknown tool: {}", name)),
    }
}
