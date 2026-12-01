use crate::config::dexter_dir;
use crate::model::{call_llm, ChatMessage};
use crate::permissions::{PermissionEngine, PermissionMode};
use crate::providers::resolve_provider;
use crate::skills::discover_skills;
use crate::tools::{dispatch_tool, get_tool_registry, get_tool_specs};
use anyhow::Result;
use chrono::Utc;
use serde::Serialize;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const SOUL_MD: &str = include_str!("../../SOUL.md");

#[derive(Debug, Clone, Serialize)]
pub struct ToolTrace {
    pub tool: String,
    pub args: Value,
    pub ok: bool,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentResult {
    pub answer: String,
    pub iterations: usize,
    pub total_input_tokens: usize,
    pub total_output_tokens: usize,
    pub tool_traces: Vec<ToolTrace>,
    pub scratchpad_path: String,
}

pub fn build_system_prompt() -> String {
    let tools_summary: String = get_tool_registry()
        .iter()
        .map(|t| format!("- **{}**: {}", t.name, t.compact_description))
        .collect::<Vec<_>>()
        .join("\n");

    let skills_summary: String = discover_skills()
        .iter()
        .map(|s| format!("- **{}**: {}", s.name, s.description))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "{soul}\n\n## Current Date\n{date}\n\n## Available Tools\n{tools}\n\n## Available Skills\n{skills}\n\n## Research Discipline\n- Verify financial numbers directly from tool outputs; never fabricate metrics or filings.\n- Cite tickers, filing types, periods, and URLs clearly in your final answer.\n- Call independent read-only tools in parallel when comparing multiple companies.\n",
        soul = SOUL_MD.trim(),
        date = Utc::now().format("%Y-%m-%d"),
        tools = tools_summary,
        skills = skills_summary,
    )
}

pub fn estimate_tokens(messages: &[ChatMessage]) -> usize {
    messages.iter().map(|m| (m.content.len() + 3) / 4).sum()
}

pub fn compact_if_needed(messages: &mut Vec<ChatMessage>, model: &str) {
    let window = resolve_provider(model).context_window;
    let threshold = (window * 3) / 4;
    if estimate_tokens(messages) <= threshold || messages.len() <= 6 {
        return;
    }
    // Keep system prompt + first user query + last 6 messages, summarizing older tool results
    let keep_tail = 6usize;
    let cut = messages.len().saturating_sub(keep_tail);
    for msg in &mut messages[2..cut] {
        if msg.role == "tool" && msg.content.len() > 400 {
            let head: String = msg.content.chars().take(300).collect();
            msg.content = format!("{}...\n[compacted {} chars]", head, msg.content.len());
        }
    }
}

fn append_scratchpad(path: &PathBuf, entry: &Value) {
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", entry);
    }
}

pub async fn run_agent_query(
    query: &str,
    model: &str,
    max_iterations: usize,
    auto_approve: bool,
) -> Result<AgentResult> {
    let run_id = format!("{}-{}", Utc::now().format("%Y%m%d-%H%M%S"), &uuid::Uuid::new_v4().to_string()[..6]);
    let scratchpad = dexter_dir().join("scratchpad").join(format!("{}.jsonl", run_id));
    append_scratchpad(&scratchpad, &json!({ "type": "init", "query": query, "model": model, "timestamp": Utc::now().to_rfc3339() }));

    let mut messages = vec![
        ChatMessage { role: "system".into(), content: build_system_prompt(), tool_call_id: None, tool_calls: None },
        ChatMessage { role: "user".into(), content: query.into(), tool_call_id: None, tool_calls: None },
    ];
    let tools = get_tool_specs();
    let perms = PermissionEngine::load(auto_approve);

    let mut total_in = 0usize;
    let mut total_out = 0usize;
    let mut traces = Vec::new();
    let mut final_answer = String::new();
    let mut iterations = 0usize;

    for step in 1..=max_iterations.max(1) {
        iterations = step;
        compact_if_needed(&mut messages, model);
        let resp = call_llm(model, &messages, &tools).await?;
        total_in += resp.input_tokens;
        total_out += resp.output_tokens;

        if resp.tool_calls.is_empty() {
            final_answer = resp.content;
            append_scratchpad(&scratchpad, &json!({ "type": "final", "iteration": step, "answer": final_answer }));
            break;
        }

        messages.push(ChatMessage {
            role: "assistant".into(),
            content: resp.content.clone(),
            tool_call_id: None,
            tool_calls: Some(resp.tool_calls.clone()),
        });

        for tc in &resp.tool_calls {
            let decision = perms.evaluate(&tc.name, &tc.arguments);
            let result_str = match decision.mode {
                PermissionMode::Deny => json!({ "error": format!("Denied by permission policy: {}", decision.reason) }).to_string(),
                PermissionMode::Ask => json!({ "error": format!("Tool '{}' requires approval (--yes or interactive approval): {}", tc.name, decision.reason) }).to_string(),
                PermissionMode::Allow => match dispatch_tool(&tc.name, &tc.arguments).await {
                    Ok(v) => {
                        let s = v.to_string();
                        if s.len() > 24_000 {
                            format!("{}...[truncated {} chars]", &s[..24_000], s.len())
                        } else {
                            s
                        }
                    }
                    Err(e) => json!({ "error": e.to_string() }).to_string(),
                },
            };

            let ok = !result_str.contains("\"error\"");
            let preview: String = result_str.chars().take(160).collect();
            traces.push(ToolTrace {
                tool: tc.name.clone(),
                args: tc.arguments.clone(),
                ok,
                preview: preview.clone(),
            });
            append_scratchpad(&scratchpad, &json!({
                "type": "tool_result", "iteration": step, "tool": tc.name, "args": tc.arguments, "ok": ok, "preview": preview
            }));

            messages.push(ChatMessage {
                role: "tool".into(),
                content: result_str,
                tool_call_id: Some(tc.id.clone()),
                tool_calls: None,
            });
        }
    }

    Ok(AgentResult {
        answer: final_answer,
        iterations,
        total_input_tokens: total_in,
        total_output_tokens: total_out,
        tool_traces: traces,
        scratchpad_path: scratchpad.display().to_string(),
    })
}
