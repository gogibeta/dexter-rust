use dexter::agent::{build_system_prompt, compact_if_needed, estimate_tokens};
use dexter::evals::load_dataset;
use dexter::gateway::{is_sender_allowed, mentions_dexter};
use dexter::memory::MemoryStore;
use dexter::model::ChatMessage;
use dexter::permissions::{classify_bash_command, Classification, PermissionEngine, PermissionMode};
use dexter::providers::{get_provider_by_id, resolve_provider, strip_provider_prefix, PROVIDERS};
use dexter::skills::{discover_skills, get_skill};
use dexter::tools::finance::{merge_page, strip_fields_deep};
use dexter::tools::get_tool_registry;
use dexter::tools::search::validate_safe_url;
use serde_json::json;
use tempfile::TempDir;

#[test]
fn test_provider_routing() {
    assert_eq!(PROVIDERS.len(), 9);
    assert_eq!(resolve_provider("gpt-4o").id, "openai");
    assert_eq!(resolve_provider("claude-sonnet-4-5").id, "anthropic");
    assert_eq!(resolve_provider("gemini-2.5-pro").id, "google");
    assert_eq!(resolve_provider("grok-3").id, "xai");
    assert_eq!(resolve_provider("kimi-k2").id, "moonshot");
    assert_eq!(resolve_provider("deepseek-reasoner").id, "deepseek");
    let or = resolve_provider("openrouter:anthropic/claude-3.5-sonnet");
    assert_eq!(or.id, "openrouter");
    assert_eq!(strip_provider_prefix("openrouter:anthropic/claude-3.5-sonnet", or), "anthropic/claude-3.5-sonnet");
    assert!(get_provider_by_id("ollama").is_some());
}

#[test]
fn test_permission_engine_classification() {
    assert_eq!(classify_bash_command("git status"), (Classification::ReadOnly, true));
    assert_eq!(classify_bash_command("ls -la"), (Classification::ReadOnly, true));
    assert_eq!(classify_bash_command("rm -rf /tmp/foo"), (Classification::Mutating, false));
    assert_eq!(classify_bash_command("echo hi | bash"), (Classification::Mutating, false));
    assert_eq!(classify_bash_command("python3 -c 'print(1)'"), (Classification::Mutating, false));

    let eng = PermissionEngine {
        rules: Default::default(),
        session_grants: Default::default(),
        auto_approve: false,
    };
    assert_eq!(eng.evaluate("get_financials", &json!({"ticker": "AAPL"})).mode, PermissionMode::Allow);
    assert_eq!(eng.evaluate("write_file", &json!({"path": "memo.md"})).mode, PermissionMode::Ask);
    assert_eq!(eng.evaluate("bash", &json!({"command": "ls"})).mode, PermissionMode::Ask);
}

#[test]
fn test_hybrid_memory_store() {
    let dir = TempDir::new().unwrap();
    let store = MemoryStore::open(dir.path().to_path_buf()).unwrap();
    store.append_memory("User prefers conservative WACC assumptions of 9% for mega-cap tech.", None).unwrap();
    store.append_memory("Focus on free cash flow conversion and ROIC over GAAP EPS.", None).unwrap();

    let hits = store.search("WACC mega-cap tech", 5).unwrap();
    assert!(!hits.is_empty());
    assert!(hits[0].content.contains("WACC"));

    let lines = store.read_lines("MEMORY.md", 1, 10).unwrap();
    assert!(lines.contains("ROIC"));
}

#[test]
fn test_skills_tools_and_finance_helpers() {
    let skills = discover_skills();
    assert!(skills.len() >= 3);
    assert!(get_skill("dcf").unwrap().body.contains("WACC"));
    assert!(get_skill("write-memo").is_some());
    assert!(get_skill("x-research").is_some());

    let tools = get_tool_registry();
    assert_eq!(tools.len(), 17);

    let stripped = strip_fields_deep(&json!({"ticker": "AAPL", "cik": "0000320193", "nested": {"currency": "USD", "revenue": 100}}), &["cik", "currency"]);
    assert!(stripped.get("cik").is_none());
    assert!(stripped["nested"].get("currency").is_none());
    assert_eq!(stripped["nested"]["revenue"], 100);

    let mut acc = json!({"financials": {"income": [1, 2]}, "next_page_url": "p2"});
    merge_page(&mut acc, &json!({"financials": {"income": [3, 4]}, "next_page_url": "p3"}));
    assert_eq!(acc["financials"]["income"], json!([1, 2, 3, 4]));
}

#[test]
fn test_ssrf_evals_gateway_and_prompt() {
    assert!(validate_safe_url("http://127.0.0.1/admin").is_err());
    assert!(validate_safe_url("http://169.254.169.254/latest").is_err());
    assert!(validate_safe_url("https://sec.gov/edgar").is_ok());

    let qs = load_dataset(Some(10)).unwrap();
    assert_eq!(qs.len(), 10);

    assert!(is_sender_allowed("alice", &[]));
    assert!(is_sender_allowed("alice", &["alice".into()]));
    assert!(!is_sender_allowed("bob", &["alice".into()]));
    assert!(mentions_dexter("@dexter analyze NVDA"));
    assert!(!mentions_dexter("hello everyone"));

    let prompt = build_system_prompt();
    assert!(prompt.contains("get_financials"));
    assert!(prompt.contains("dcf"));

    let mut msgs = vec![
        ChatMessage { role: "system".into(), content: "sys".into(), tool_call_id: None, tool_calls: None },
        ChatMessage { role: "user".into(), content: "q".into(), tool_call_id: None, tool_calls: None },
    ];
    assert!(estimate_tokens(&msgs) > 0);
    compact_if_needed(&mut msgs, "gpt-4o");
}
