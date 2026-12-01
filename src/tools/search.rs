use crate::config::DexterConfig;
use anyhow::{anyhow, Result};
use scraper::{Html, Selector};
use serde_json::{json, Value};
use std::net::IpAddr;
use url::Url;

pub fn validate_safe_url(raw: &str) -> Result<Url> {
    let parsed = Url::parse(raw)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(anyhow!("Only http/https URLs are permitted"));
    }
    let host = parsed.host_str().ok_or_else(|| anyhow!("Missing host"))?.to_lowercase();
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".internal") {
        return Err(anyhow!("SSRF guard blocked private host: {}", host));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => {
                v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified()
                    || (v4.octets()[0] == 169 && v4.octets()[1] == 254)
            }
            IpAddr::V6(v6) => {
                v6.is_loopback() || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if blocked {
            return Err(anyhow!("SSRF guard blocked private IP: {}", ip));
        }
    }
    Ok(parsed)
}

pub async fn exec_web_search(args: &Value) -> Result<Value> {
    let query = args["query"].as_str().ok_or_else(|| anyhow!("query is required"))?;
    let max_results = args["max_results"].as_u64().unwrap_or(5) as usize;
    let cfg = DexterConfig::load();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("dexter-rust/1.0.6")
        .build()?;

    let mut order = vec!["exa", "perplexity", "tavily", "langsearch"];
    if let Some(ref pref) = cfg.web_search_preferred_provider {
        order.sort_by_key(|p| if *p == pref.as_str() { 0 } else { 1 });
    }

    for prov in order {
        match prov {
            "exa" => {
                if let Ok(key) = std::env::var("EXASEARCH_API_KEY") {
                    if let Ok(resp) = client
                        .post("https://api.exa.ai/search")
                        .header("x-api-key", key)
                        .json(&json!({ "query": query, "numResults": max_results }))
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            if let Ok(v) = resp.json::<Value>().await {
                                return Ok(json!({ "provider": "exa", "results": v["results"] }));
                            }
                        }
                    }
                }
            }
            "perplexity" => {
                if let Ok(key) = std::env::var("PERPLEXITY_API_KEY") {
                    if let Ok(resp) = client
                        .post("https://api.perplexity.ai/search")
                        .bearer_auth(key)
                        .json(&json!({ "query": query, "max_results": max_results }))
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            if let Ok(v) = resp.json::<Value>().await {
                                return Ok(json!({ "provider": "perplexity", "results": v["results"] }));
                            }
                        }
                    }
                }
            }
            "tavily" => {
                if let Ok(key) = std::env::var("TAVILY_API_KEY") {
                    if let Ok(resp) = client
                        .post("https://api.tavily.com/search")
                        .json(&json!({ "api_key": key, "query": query, "max_results": max_results }))
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            if let Ok(v) = resp.json::<Value>().await {
                                return Ok(json!({ "provider": "tavily", "results": v["results"] }));
                            }
                        }
                    }
                }
            }
            "langsearch" => {
                if let Ok(key) = std::env::var("LANGSEARCH_API_KEY") {
                    if let Ok(resp) = client
                        .post("https://api.langsearch.com/v1/web-search")
                        .bearer_auth(key)
                        .json(&json!({ "query": query, "count": max_results }))
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            if let Ok(v) = resp.json::<Value>().await {
                                return Ok(json!({ "provider": "langsearch", "results": v["data"]["webPages"]["value"] }));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    Err(anyhow!("No configured web search provider succeeded (set EXASEARCH_API_KEY, PERPLEXITY_API_KEY, TAVILY_API_KEY, or LANGSEARCH_API_KEY)"))
}

pub async fn exec_x_search(args: &Value) -> Result<Value> {
    let query = args["query"].as_str().ok_or_else(|| anyhow!("query is required"))?;
    let max_results = args["max_results"].as_u64().unwrap_or(10).clamp(10, 100);
    let token = std::env::var("X_BEARER_TOKEN").map_err(|_| anyhow!("X_BEARER_TOKEN is not set"))?;
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.x.com/2/tweets/search/recent")
        .bearer_auth(token)
        .query(&[
            ("query", query.to_string()),
            ("max_results", max_results.to_string()),
            ("tweet.fields", "created_at,public_metrics,author_id".into()),
        ])
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(anyhow!("X API HTTP {}", resp.status()));
    }
    Ok(resp.json().await?)
}

pub async fn exec_web_fetch(args: &Value) -> Result<Value> {
    let url = args["url"].as_str().ok_or_else(|| anyhow!("url is required"))?;
    let parsed = validate_safe_url(url)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .user_agent("Mozilla/5.0 (compatible; Dexter/1.0.6)")
        .build()?;
    let resp = client.get(parsed.as_str()).send().await?;
    let final_url = resp.url().to_string();
    validate_safe_url(&final_url)?;
    if !resp.status().is_success() {
        return Err(anyhow!("HTTP {} fetching {}", resp.status(), url));
    }
    let body = resp.text().await?;
    let doc = Html::parse_document(&body);
    let title = doc
        .select(&Selector::parse("title").unwrap())
        .next()
        .map(|e| e.text().collect::<Vec<_>>().join(" ").trim().to_string())
        .unwrap_or_else(|| final_url.clone());
    let sel = Selector::parse("h1, h2, h3, p, li, pre").unwrap();
    let mut lines = Vec::new();
    for el in doc.select(&sel) {
        let t = el.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            lines.push(t);
        }
    }
    let content: String = lines.join("\n\n").chars().take(16_000).collect();
    Ok(json!({ "url": final_url, "title": title, "content": content }))
}
