use crate::config::dexter_dir;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;

const BASE_URL: &str = "https://api.financialdatasets.ai";

pub fn strip_fields_deep(val: &Value, fields: &[&str]) -> Value {
    let set: HashSet<&str> = fields.iter().copied().collect();
    fn walk(node: &Value, set: &HashSet<&str>) -> Value {
        match node {
            Value::Array(arr) => Value::Array(arr.iter().map(|x| walk(x, set)).collect()),
            Value::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    if !set.contains(k.as_str()) {
                        out.insert(k.clone(), walk(v, set));
                    }
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }
    walk(val, &set)
}

pub fn merge_page(accumulated: &mut Value, page: &Value) {
    let (Some(acc_obj), Some(page_obj)) = (accumulated.as_object_mut(), page.as_object()) else {
        return;
    };
    for (k, v) in page_obj {
        if k == "next_page_url" {
            continue;
        }
        if let Some(existing) = acc_obj.get_mut(k) {
            if let (Some(a), Some(b)) = (existing.as_array_mut(), v.as_array()) {
                a.extend(b.iter().cloned());
            } else if existing.is_object() && v.is_object() {
                merge_page(existing, v);
            }
        } else {
            acc_obj.insert(k.clone(), v.clone());
        }
    }
}

fn cache_key(url: &str) -> String {
    let mut h = Sha256::new();
    h.update(url.as_bytes());
    hex::encode(h.finalize())
}

async fn api_get(endpoint: &str, params: &[(&str, String)]) -> Result<Value> {
    let api_key = std::env::var("FINANCIAL_DATASETS_API_KEY")
        .map_err(|_| anyhow!("FINANCIAL_DATASETS_API_KEY is not set"))?;

    let mut url = url::Url::parse(&format!("{}{}", BASE_URL, endpoint))?;
    {
        let mut qp = url.query_pairs_mut();
        for (k, v) in params {
            if !v.is_empty() {
                qp.append_pair(k, v);
            }
        }
    }
    let full_url = url.to_string();
    let cpath = dexter_dir().join("cache").join(format!("{}.json", cache_key(&full_url)));
    if cpath.exists() {
        if let Ok(raw) = fs::read_to_string(&cpath) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                return Ok(v);
            }
        }
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let resp = client
        .get(&full_url)
        .header("X-API-KEY", &api_key)
        .send()
        .await?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("FinancialDatasets HTTP {}: {}", code, body));
    }
    let data: Value = resp.json().await?;
    if let Some(p) = cpath.parent() {
        let _ = fs::create_dir_all(p);
    }
    let _ = fs::write(&cpath, serde_json::to_string(&data)?);
    Ok(data)
}

pub async fn exec_get_financials(args: &Value) -> Result<Value> {
    let ticker = args["ticker"].as_str().ok_or_else(|| anyhow!("ticker is required"))?.to_uppercase();
    let statement = args["statement"].as_str().unwrap_or("income_statements");
    let period = args["period"].as_str().unwrap_or("annual");
    let limit = args["limit"].as_u64().unwrap_or(5).to_string();

    let endpoint = match statement {
        "income_statements" | "income" => "/financials/income-statements",
        "balance_sheets" | "balance" => "/financials/balance-sheets",
        "cash_flow_statements" | "cash_flow" => "/financials/cash-flow-statements",
        "all" | "financials" => "/financials",
        "segmented_revenues" | "segments" => "/financials/segmented-revenues",
        "metrics" | "key_ratios" => "/financial-metrics",
        "metrics_snapshot" => "/financial-metrics/snapshot",
        "earnings" => "/earnings",
        _ => "/financials/income-statements",
    };

    let data = api_get(
        endpoint,
        &[
            ("ticker", ticker),
            ("period", period.to_string()),
            ("limit", limit),
        ],
    )
    .await?;
    Ok(strip_fields_deep(&data, &["cik", "currency"]))
}

pub async fn exec_get_market_data(args: &Value) -> Result<Value> {
    let ticker = args["ticker"].as_str().ok_or_else(|| anyhow!("ticker is required"))?.to_uppercase();
    let kind = args["kind"].as_str().unwrap_or("price_snapshot");

    let (endpoint, mut params) = match kind {
        "price_snapshot" | "snapshot" => ("/prices/snapshot", vec![("ticker", ticker)]),
        "prices" | "historical" => {
            let mut p = vec![
                ("ticker", ticker),
                ("interval", args["interval"].as_str().unwrap_or("day").into()),
                ("interval_multiplier", args["interval_multiplier"].as_u64().unwrap_or(1).to_string()),
            ];
            if let Some(s) = args["start_date"].as_str() { p.push(("start_date", s.into())); }
            if let Some(e) = args["end_date"].as_str() { p.push(("end_date", e.into())); }
            ("/prices", p)
        }
        "crypto_snapshot" => ("/crypto/prices/snapshot", vec![("ticker", ticker)]),
        "news" => ("/news", vec![("ticker", ticker), ("limit", args["limit"].as_u64().unwrap_or(10).to_string())]),
        "insider_trades" => ("/insider-trades", vec![("ticker", ticker), ("limit", args["limit"].as_u64().unwrap_or(20).to_string())]),
        "institutional_holdings" => ("/institutional-ownership", vec![("ticker", ticker), ("limit", args["limit"].as_u64().unwrap_or(20).to_string())]),
        "company_facts" => ("/company/facts", vec![("ticker", ticker)]),
        _ => ("/prices/snapshot", vec![("ticker", ticker)]),
    };
    let _ = &mut params;
    api_get(endpoint, &params).await
}

pub async fn exec_read_filings(args: &Value) -> Result<Value> {
    let ticker = args["ticker"].as_str().ok_or_else(|| anyhow!("ticker is required"))?.to_uppercase();
    let filing_type = args["filing_type"].as_str().unwrap_or("10-K");
    let limit = args["limit"].as_u64().unwrap_or(5).to_string();

    if let Some(accession) = args["accession_number"].as_str() {
        let mut params = vec![
            ("ticker", ticker),
            ("filing_type", filing_type.into()),
            ("accession_number", accession.into()),
        ];
        if let Some(year) = args["year"].as_u64() {
            params.push(("year", year.to_string()));
        }
        if let Some(item) = args["item"].as_str() {
            params.push(("item", item.into()));
        }
        return api_get("/filings/items", &params).await;
    }

    api_get(
        "/filings",
        &[
            ("ticker", ticker),
            ("filing_type", filing_type.into()),
            ("limit", limit),
        ],
    )
    .await
}

pub async fn exec_stock_screener(args: &Value) -> Result<Value> {
    let api_key = std::env::var("FINANCIAL_DATASETS_API_KEY")
        .map_err(|_| anyhow!("FINANCIAL_DATASETS_API_KEY is not set"))?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let payload = json!({
        "filters": args.get("filters").cloned().unwrap_or_else(|| json!([])),
        "limit": args["limit"].as_u64().unwrap_or(25),
    });
    let resp = client
        .post(format!("{}/financials/search/screener", BASE_URL))
        .header("X-API-KEY", &api_key)
        .json(&payload)
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(anyhow!("Screener HTTP {}", resp.status()));
    }
    Ok(resp.json().await?)
}
