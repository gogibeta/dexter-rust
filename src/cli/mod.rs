use crate::agent::run_agent_query;
use crate::config::{dexter_dir, DexterConfig};
use crate::cron::{create_job, delete_job, load_jobs};
use crate::evals::load_dataset;
use crate::gateway::start_gateway;
use crate::memory::MemoryStore;
use crate::providers::{provider_has_credentials, resolve_provider, PROVIDERS};
use crate::skills::discover_skills;
use crate::tools::get_tool_registry;
use clap::{Parser, Subcommand};
use serde_json::json;
use std::fs;
use std::io::{self, BufRead, Write};

#[derive(Parser, Debug)]
#[command(
    name = "dexter",
    version = env!("CARGO_PKG_VERSION"),
    about = "Dexter (Rust Edition) — autonomous AI agent for deep financial research."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Start interactive financial research REPL (default)
    Chat {
        #[arg(short = 'm', long)]
        model: Option<String>,
        #[arg(short = 'y', long = "yes")]
        auto_approve: bool,
    },
    /// Run a single research query non-interactively
    Ask {
        query: String,
        #[arg(short = 'm', long)]
        model: Option<String>,
        #[arg(long, default_value_t = 15)]
        max_iterations: usize,
        #[arg(short = 'y', long = "yes")]
        auto_approve: bool,
        #[arg(short = 'j', long = "json")]
        json_output: bool,
    },
    /// List all supported LLM providers and credential status
    Models {
        #[arg(short = 'j', long = "json")]
        json_output: bool,
    },
    /// List all registered agent tools
    Tools {
        #[arg(short = 'j', long = "json")]
        json_output: bool,
    },
    /// List available financial research skills
    Skills {
        #[arg(short = 'j', long = "json")]
        json_output: bool,
    },
    /// Manage persistent hybrid memory
    Memory {
        #[command(subcommand)]
        cmd: MemoryCmd,
    },
    /// Manage scheduled cron jobs
    Cron {
        #[command(subcommand)]
        cmd: CronCmd,
    },
    /// Inspect or run the built-in financial evaluation dataset
    Eval {
        #[arg(short = 'n', long)]
        sample: Option<usize>,
        #[arg(long)]
        list_only: bool,
        #[arg(short = 'm', long)]
        model: Option<String>,
        #[arg(short = 'j', long = "json")]
        json_output: bool,
    },
    /// Start the Dexter HTTP webhook gateway
    Gateway {
        #[arg(short = 'p', long, default_value_t = 8787)]
        port: u16,
        #[arg(long)]
        allow: Vec<String>,
    },
    /// View or update Dexter configuration
    Config {
        #[arg(long)]
        set_model: Option<String>,
        #[arg(long)]
        set_search: Option<String>,
        #[arg(short = 'j', long = "json")]
        json_output: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum MemoryCmd {
    Search { query: String, #[arg(short = 'l', long, default_value_t = 5)] limit: usize, #[arg(short = 'j', long = "json")] json_output: bool },
    Add { entry: String, #[arg(short = 'j', long = "json")] json_output: bool },
    Show,
}

#[derive(Subcommand, Debug)]
pub enum CronCmd {
    List { #[arg(short = 'j', long = "json")] json_output: bool },
    Create { name: String, schedule: String, prompt: String, #[arg(short = 'j', long = "json")] json_output: bool },
    Delete { id: String, #[arg(short = 'j', long = "json")] json_output: bool },
}

pub async fn run() -> i32 {
    let cli = Cli::parse();
    let mut cfg = DexterConfig::load();

    match cli.command {
        None => run_repl(&mut cfg, false).await,
        Some(Commands::Chat { model, auto_approve }) => {
            if let Some(m) = model { cfg.model = m; }
            run_repl(&mut cfg, auto_approve).await
        }
        Some(Commands::Ask { query, model, max_iterations, auto_approve, json_output }) => {
            let m = model.unwrap_or(cfg.model);
            match run_agent_query(&query, &m, max_iterations, auto_approve).await {
                Ok(res) => {
                    if json_output {
                        println!("{}", serde_json::to_string_pretty(&res).unwrap());
                    } else {
                        println!("{}", res.answer);
                    }
                    0
                }
                Err(e) => {
                    if json_output {
                        println!("{}", json!({ "ok": false, "error": e.to_string() }));
                    } else {
                        eprintln!("Error: {}", e);
                    }
                    1
                }
            }
        }
        Some(Commands::Models { json_output }) => {
            let items: Vec<_> = PROVIDERS.iter().map(|p| json!({
                "id": p.id, "name": p.display_name, "prefix": p.model_prefix,
                "fast_model": p.fast_model, "context_window": p.context_window,
                "configured": provider_has_credentials(p),
            })).collect();
            if json_output {
                println!("{}", serde_json::to_string_pretty(&items).unwrap());
            } else {
                println!("Active model: {} ({})\n", cfg.model, resolve_provider(&cfg.model).display_name);
                for p in PROVIDERS {
                    let status = if provider_has_credentials(p) { "ready" } else { "missing key" };
                    println!("- {:14} prefix={:14} ctx={:<9} [{}]", p.display_name, if p.model_prefix.is_empty() { "(default)" } else { p.model_prefix }, p.context_window, status);
                }
            }
            0
        }
        Some(Commands::Tools { json_output }) => {
            let tools = get_tool_registry();
            if json_output {
                println!("{}", serde_json::to_string_pretty(&tools).unwrap());
            } else {
                for t in &tools {
                    println!("- {:18} [{}] {}", t.name, if t.concurrency_safe { "parallel" } else { "gated" }, t.compact_description);
                }
            }
            0
        }
        Some(Commands::Skills { json_output }) => {
            let skills = discover_skills();
            if json_output {
                println!("{}", serde_json::to_string_pretty(&skills).unwrap());
            } else {
                for s in &skills {
                    println!("- {:14} ({}) {}", s.name, if s.builtin { "builtin" } else { "user" }, s.description);
                }
            }
            0
        }
        Some(Commands::Memory { cmd }) => match cmd {
            MemoryCmd::Search { query, limit, json_output } => {
                let Ok(store) = MemoryStore::open_default() else { return 1; };
                let hits = store.search(&query, limit).unwrap_or_default();
                if json_output {
                    println!("{}", serde_json::to_string_pretty(&hits).unwrap());
                } else {
                    for h in &hits {
                        println!("- {}:L{}-{} (score={:.3})\n  {}", h.path, h.start_line, h.end_line, h.score, h.content.replace('\n', " "));
                    }
                }
                0
            }
            MemoryCmd::Add { entry, json_output } => {
                let Ok(store) = MemoryStore::open_default() else { return 1; };
                match store.append_memory(&entry, None) {
                    Ok(p) => {
                        if json_output { println!("{}", json!({ "saved": true, "path": p })); }
                        else { println!("Saved memory to {}", p.display()); }
                        0
                    }
                    Err(e) => { eprintln!("Error: {}", e); 1 }
                }
            }
            MemoryCmd::Show => {
                let p = dexter_dir().join("MEMORY.md");
                println!("{}", fs::read_to_string(&p).unwrap_or_else(|_| "(no memories stored yet)".into()));
                0
            }
        },
        Some(Commands::Cron { cmd }) => match cmd {
            CronCmd::List { json_output } => {
                let jobs = load_jobs();
                if json_output { println!("{}", serde_json::to_string_pretty(&jobs).unwrap()); }
                else if jobs.is_empty() { println!("No scheduled jobs."); }
                else {
                    for j in jobs { println!("- [{}] {} ({}) -> {}", j.id, j.name, j.schedule, j.prompt); }
                }
                0
            }
            CronCmd::Create { name, schedule, prompt, json_output } => match create_job(&name, &schedule, &prompt) {
                Ok(j) => {
                    if json_output { println!("{}", serde_json::to_string_pretty(&j).unwrap()); }
                    else { println!("Created cron job [{}] {}", j.id, j.name); }
                    0
                }
                Err(e) => { eprintln!("Error: {}", e); 1 }
            },
            CronCmd::Delete { id, json_output } => match delete_job(&id) {
                Ok(ok) => {
                    if json_output { println!("{}", json!({ "deleted": ok })); }
                    else { println!("Deleted: {}", ok); }
                    0
                }
                Err(e) => { eprintln!("Error: {}", e); 1 }
            },
        },
        Some(Commands::Eval { sample, list_only, model, json_output }) => {
            let Ok(qs) = load_dataset(sample) else { eprintln!("Failed to load eval dataset"); return 1; };
            if list_only || model.is_none() {
                if json_output { println!("{}", serde_json::to_string_pretty(&qs).unwrap()); }
                else {
                    println!("Loaded {} financial benchmark questions (pass --model <name> to execute):", qs.len());
                    for q in qs.iter().take(10) {
                        println!("  {}. [{}] {}", q.index, q.category, q.question);
                    }
                }
                return 0;
            }
            let m = model.unwrap();
            let mut results = Vec::new();
            for q in &qs {
                let ans = run_agent_query(&q.question, &m, 10, false).await.map(|r| r.answer).unwrap_or_else(|e| format!("ERROR: {}", e));
                results.push(json!({ "index": q.index, "question": q.question, "expected": q.answer, "actual": ans }));
            }
            println!("{}", serde_json::to_string_pretty(&results).unwrap());
            0
        }
        Some(Commands::Gateway { port, allow }) => match start_gateway(port, allow).await {
            Ok(_) => 0,
            Err(e) => { eprintln!("Gateway error: {}", e); 1 }
        },
        Some(Commands::Config { set_model, set_search, json_output }) => {
            if let Some(m) = set_model { cfg.model = m; let _ = cfg.save(); }
            if let Some(s) = set_search { cfg.web_search_preferred_provider = Some(s); let _ = cfg.save(); }
            if json_output { println!("{}", serde_json::to_string_pretty(&cfg).unwrap()); }
            else { println!("{}", serde_json::to_string_pretty(&cfg).unwrap()); }
            0
        }
    }
}

async fn run_repl(cfg: &mut DexterConfig, auto_approve: bool) -> i32 {
    println!("Dexter v{} (Rust) — model: {} ({})", env!("CARGO_PKG_VERSION"), cfg.model, resolve_provider(&cfg.model).display_name);
    println!("Type a financial research question, or /help for slash commands. Ctrl+D to exit.\n");

    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut history: Vec<String> = Vec::new();

    loop {
        print!("dexter> ");
        let _ = stdout.flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let input = line.trim();
        if input.is_empty() { continue; }

        if input.starts_with('/') {
            let parts: Vec<&str> = input.splitn(2, ' ').collect();
            match parts[0] {
                "/help" => {
                    println!("Slash commands:\n  /model <name>   Switch LLM model\n  /search <prov>  Set preferred search provider (exa|perplexity|tavily|langsearch)\n  /rules          Show configured research rules\n  /memory         Show persistent memory\n  /heartbeat      Show heartbeat checklist\n  /history        Show recent session queries\n  /clear          Clear session history\n  /exit           Quit");
                }
                "/model" => {
                    if let Some(m) = parts.get(1) {
                        cfg.model = m.trim().to_string();
                        let _ = cfg.save();
                        println!("Switched model to {} ({})", cfg.model, resolve_provider(&cfg.model).display_name);
                    } else {
                        println!("Current model: {}", cfg.model);
                    }
                }
                "/search" => {
                    if let Some(s) = parts.get(1) {
                        cfg.web_search_preferred_provider = Some(s.trim().to_string());
                        let _ = cfg.save();
                        println!("Preferred search provider set to {}", s.trim());
                    } else {
                        println!("Preferred search provider: {:?}", cfg.web_search_preferred_provider);
                    }
                }
                "/rules" => {
                    if cfg.rules.is_empty() { println!("No custom research rules configured."); }
                    else { for r in &cfg.rules { println!("- {}", r); } }
                }
                "/memory" => {
                    let p = dexter_dir().join("MEMORY.md");
                    println!("{}", fs::read_to_string(&p).unwrap_or_else(|_| "(empty)".into()));
                }
                "/heartbeat" => {
                    let p = dexter_dir().join("HEARTBEAT.md");
                    println!("{}", fs::read_to_string(&p).unwrap_or_else(|_| "(no HEARTBEAT.md)".into()));
                }
                "/history" => {
                    for (i, h) in history.iter().enumerate() { println!("{}. {}", i + 1, h); }
                }
                "/clear" => { history.clear(); println!("Session history cleared."); }
                "/exit" | "/quit" => break,
                other => println!("Unknown command: {} (try /help)", other),
            }
            continue;
        }

        history.push(input.to_string());
        match run_agent_query(input, &cfg.model, cfg.max_iterations, auto_approve).await {
            Ok(res) => {
                println!("\n{}\n[{} iterations, {} in / {} out tokens]\n", res.answer, res.iterations, res.total_input_tokens, res.total_output_tokens);
            }
            Err(e) => eprintln!("Error: {}\n", e),
        }
    }
    0
}
