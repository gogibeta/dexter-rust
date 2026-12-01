use crate::providers::{resolve_provider, strip_provider_prefix};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String, // "system" | "user" | "assistant" | "tool"
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
}

#[derive(Debug, Clone)]
pub struct LlmResponse {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub input_tokens: usize,
    pub output_tokens: usize,
}

pub async fn call_llm(
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> Result<LlmResponse> {
    let provider = resolve_provider(model);
    let actual_model = strip_provider_prefix(model, provider);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;

    match provider.id {
        "anthropic" => call_anthropic(&client, actual_model, messages, tools).await,
        "google" => call_gemini(&client, actual_model, messages, tools).await,
        _ => {
            let base_url = if provider.id == "ollama" {
                std::env::var("OLLAMA_BASE_URL")
                    .map(|u| format!("{}/v1", u.trim_end_matches('/')))
                    .unwrap_or_else(|_| provider.base_url.to_string())
            } else {
                provider.base_url.to_string()
            };
            let api_key = match provider.api_key_env_var {
                Some(var) => std::env::var(var)
                    .map_err(|_| anyhow!("Missing API key environment variable: {}", var))?,
                None => "ollama".into(),
            };
            call_openai_compat(&client, &base_url, &api_key, actual_model, messages, tools).await
        }
    }
}

async fn call_openai_compat(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> Result<LlmResponse> {
    let msgs: Vec<Value> = messages
        .iter()
        .map(|m| {
            let mut obj = json!({ "role": m.role, "content": m.content });
            if let Some(ref tid) = m.tool_call_id {
                obj["tool_call_id"] = json!(tid);
            }
            if let Some(ref tcs) = m.tool_calls {
                obj["tool_calls"] = json!(tcs
                    .iter()
                    .map(|tc| json!({
                        "id": tc.id,
                        "type": "function",
                        "function": {
                            "name": tc.name,
                            "arguments": tc.arguments.to_string(),
                        }
                    }))
                    .collect::<Vec<_>>());
            }
            obj
        })
        .collect();

    let mut payload = json!({
        "model": model,
        "messages": msgs,
    });
    if !tools.is_empty() {
        payload["tools"] = json!(tools
            .iter()
            .map(|t| json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                }
            }))
            .collect::<Vec<_>>());
    }

    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("LLM HTTP {}: {}", code, body));
    }
    let v: Value = resp.json().await?;
    let msg = &v["choices"][0]["message"];
    let content = msg["content"].as_str().unwrap_or("").to_string();
    let mut tool_calls = Vec::new();
    if let Some(arr) = msg["tool_calls"].as_array() {
        for tc in arr {
            let id = tc["id"].as_str().unwrap_or("call_0").to_string();
            let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
            let args_str = tc["function"]["arguments"].as_str().unwrap_or("{}");
            let arguments = serde_json::from_str(args_str).unwrap_or_else(|_| json!({}));
            tool_calls.push(ToolCall { id, name, arguments });
        }
    }
    Ok(LlmResponse {
        content,
        tool_calls,
        input_tokens: v["usage"]["prompt_tokens"].as_u64().unwrap_or(0) as usize,
        output_tokens: v["usage"]["completion_tokens"].as_u64().unwrap_or(0) as usize,
    })
}

async fn call_anthropic(
    client: &reqwest::Client,
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> Result<LlmResponse> {
    let api_key = std::env::var("ANTHROPIC_API_KEY")
        .map_err(|_| anyhow!("Missing ANTHROPIC_API_KEY"))?;
    let system_prompt: String = messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let mut anthro_msgs = Vec::new();
    for m in messages.iter().filter(|m| m.role != "system") {
        if m.role == "tool" {
            anthro_msgs.push(json!({
                "role": "user",
                "content": [{
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.as_deref().unwrap_or("call_0"),
                    "content": m.content,
                }]
            }));
        } else if let Some(ref tcs) = m.tool_calls {
            let mut blocks = Vec::new();
            if !m.content.is_empty() {
                blocks.push(json!({ "type": "text", "text": m.content }));
            }
            for tc in tcs {
                blocks.push(json!({
                    "type": "tool_use",
                    "id": tc.id,
                    "name": tc.name,
                    "input": tc.arguments,
                }));
            }
            anthro_msgs.push(json!({ "role": "assistant", "content": blocks }));
        } else {
            anthro_msgs.push(json!({ "role": m.role, "content": m.content }));
        }
    }

    let mut payload = json!({
        "model": model,
        "max_tokens": 8192,
        "system": system_prompt,
        "messages": anthro_msgs,
    });
    if !tools.is_empty() {
        payload["tools"] = json!(tools
            .iter()
            .map(|t| json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.parameters,
            }))
            .collect::<Vec<_>>());
    }

    let resp = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&payload)
        .send()
        .await?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Anthropic HTTP {}: {}", code, body));
    }
    let v: Value = resp.json().await?;
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for blk in v["content"].as_array().cloned().unwrap_or_default() {
        match blk["type"].as_str() {
            Some("text") => {
                if let Some(t) = blk["text"].as_str() {
                    text.push_str(t);
                }
            }
            Some("tool_use") => {
                tool_calls.push(ToolCall {
                    id: blk["id"].as_str().unwrap_or("call_0").into(),
                    name: blk["name"].as_str().unwrap_or("").into(),
                    arguments: blk["input"].clone(),
                });
            }
            _ => {}
        }
    }
    Ok(LlmResponse {
        content: text,
        tool_calls,
        input_tokens: v["usage"]["input_tokens"].as_u64().unwrap_or(0) as usize,
        output_tokens: v["usage"]["output_tokens"].as_u64().unwrap_or(0) as usize,
    })
}

async fn call_gemini(
    client: &reqwest::Client,
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> Result<LlmResponse> {
    let api_key = std::env::var("GOOGLE_API_KEY")
        .map_err(|_| anyhow!("Missing GOOGLE_API_KEY"))?;
    let system_prompt: String = messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let contents: Vec<Value> = messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| {
            let role = if m.role == "assistant" { "model" } else { "user" };
            json!({ "role": role, "parts": [{ "text": m.content }] })
        })
        .collect();

    let mut payload = json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": contents,
    });
    if !tools.is_empty() {
        payload["tools"] = json!([{
            "functionDeclarations": tools.iter().map(|t| json!({
                "name": t.name,
                "description": t.description,
                "parameters": t.parameters,
            })).collect::<Vec<_>>()
        }]);
    }

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
        model, api_key
    );
    let resp = client.post(&url).json(&payload).send().await?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Gemini HTTP {}: {}", code, body));
    }
    let v: Value = resp.json().await?;
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for (idx, part) in v["candidates"][0]["content"]["parts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        if let Some(t) = part["text"].as_str() {
            text.push_str(t);
        }
        if let Some(fc) = part.get("functionCall") {
            tool_calls.push(ToolCall {
                id: format!("gemini_call_{}", idx),
                name: fc["name"].as_str().unwrap_or("").into(),
                arguments: fc["args"].clone(),
            });
        }
    }
    Ok(LlmResponse {
        content: text,
        tool_calls,
        input_tokens: v["usageMetadata"]["promptTokenCount"].as_u64().unwrap_or(0) as usize,
        output_tokens: v["usageMetadata"]["candidatesTokenCount"].as_u64().unwrap_or(0) as usize,
    })
}
