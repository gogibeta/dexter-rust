# Dexter (Rust Edition)

A complete, standalone Rust rewrite of [virattt/dexter](https://github.com/virattt/dexter) — an autonomous AI agent for deep financial research, built as a single native binary with zero Node.js/Bun runtime dependencies, bundled SQLite + FTS5 hybrid memory, 9 LLM providers, 17 financial & research tools, a permission engine, cron scheduler, benchmark evals, and an Axum HTTP gateway.

---

## Table of Contents

1. [Why Rust](#why-rust)
2. [Installation & Build](#installation--build)
3. [Architecture & Codebase Map](#architecture--codebase-map)
4. [Supported LLM Providers (9)](#supported-llm-providers-9)
5. [CLI & Interactive REPL](#cli--interactive-repl)
6. [Registered Tools (17)](#registered-tools-17)
7. [Permission Engine & Workspace Sandbox](#permission-engine--workspace-sandbox)
8. [Persistent Hybrid Memory (SQLite + FTS5 + MMR)](#persistent-hybrid-memory-sqlite--fts5--mmr)
9. [Embedded Financial Skills](#embedded-financial-skills)
10. [Cron Jobs, Heartbeat & HTTP Gateway](#cron-jobs-heartbeat--http-gateway)
11. [Financial Benchmark Evals](#financial-benchmark-evals)
12. [Environment Variables](#environment-variables)
13. [Development & Testing](#development--testing)
14. [License](#license)

---

## Why Rust

- **Single native binary (`dexter`):** No Bun, no Node.js, no `node_modules`, no Playwright install step.
- **Native Multi-Provider LLM Client:** Speaks OpenAI-compatible Chat Completions, Anthropic Messages API (`/v1/messages`), and Google Gemini (`generateContent`) directly over `reqwest` + `rustls` with native tool calling.
- **Bundled SQLite + FTS5 (`rusqlite`):** Hybrid full-text + vector + temporal decay + MMR memory compiled straight into the binary.
- **Embedded Assets:** `SOUL.md`, built-in skills (`dcf`, `write-memo`, `x-research`), and the `evals/finance_agent.csv` benchmark dataset are compiled into the binary via `include_str!`.

---

## Installation & Build

### Prerequisites

- **Rust 1.80+** (`rustup` / `cargo`)

### Install Globally

```bash
git clone https://github.com/gogibeta/dexter-rust.git
cd dexter-rust
cargo install --path .
```

### Build Release Binary

```bash
cargo build --release
# Binary: target/release/dexter
```

### Configure API Keys

Copy `env.example` to `.env` and populate at least one LLM key and your `FINANCIAL_DATASETS_API_KEY`:

```bash
cp env.example .env
```

---

## Architecture & Codebase Map

```text
+-------------------------------------------------------------------+
|                   CLI / Interactive REPL (`dexter`)               |
|           chat | ask | models | tools | skills | memory           |
|                   cron | eval | gateway | config                  |
+---------+--------------------+--------------------+---------------+
          |                    |                    |
          v                    v                    v
+-------------------+  +---------------+  +-------------------------+
|    Agent Core     |  |  LLM Router   |  |    Tool Registry (17)   |
|  src/agent/mod.rs |  | src/model/    |  |       src/tools/        |
|                   |  | src/providers |  |                         |
| - SOUL.md prompt  |  |               |  | - Financial Datasets API|
| - ReAct loop      |  | - OpenAI      |  | - Web Search fallback   |
| - Scratchpad JSONL|  | - Anthropic   |  | - X/Twitter Search      |
| - Context compact |  | - Google      |  | - SSRF-safe Web Fetch   |
| - Permission gate |  | - xAI/Moonshot|  | - Sandboxed FS & Bash   |
|                   |  | - DeepSeek    |  | - Memory / Cron / Skill |
|                   |  | - OpenRouter  |  | - Heartbeat             |
|                   |  | - Ollama      |  +------------+------------+
+---------+---------+  +---------------+               |
          |                                            v
          v                                 +-----------------------+
+-------------------+                       |  .dexter/ Workspace   |
| Permission Engine |                       | - config.json         |
| src/permissions/  |                       | - memory.db (FTS5)    |
| - Read-only class |                       | - MEMORY.md           |
| - Allow/Ask/Deny  |                       | - HEARTBEAT.md        |
| - Metachar guard  |                       | - cron.json           |
+-------------------+                       | - cache/*.json        |
                                            | - scratchpad/*.jsonl  |
                                            +-----------------------+
```

### Module Breakdown

| Path | Responsibility |
| :--- | :--- |
| `src/providers.rs` | Canonical registry of all 9 LLM providers, model prefix routing, context windows, and credential checks |
| `src/model/mod.rs` | Unified async LLM client for OpenAI-compatible endpoints, Anthropic Messages API, and Google Gemini API |
| `src/agent/mod.rs` | System prompt builder (`SOUL.md` + tools + skills), ReAct tool-calling loop, context compaction, and `.dexter/scratchpad/*.jsonl` tracing |
| `src/tools/finance.rs` | Financial Datasets API client (`get_financials`, `get_market_data`, `read_filings`, `stock_screener`) with `.dexter/cache/` caching, `strip_fields_deep`, and pagination `merge_page` |
| `src/tools/search.rs` | `web_search` fallback chain (Exa -> Perplexity -> Tavily -> LangSearch), `x_search`, and SSRF-protected `web_fetch` |
| `src/tools/system.rs` | Workspace-sandboxed `read_file`, `write_file`, `edit_file`, `bash`, `memory_*`, `heartbeat`, `cron`, `skill` |
| `src/tools/mod.rs` | `RegisteredTool` registry, JSON schemas, concurrency-safety metadata, and async dispatcher |
| `src/permissions/mod.rs` | Bash command classifier (`read-only` / `mutating` / `unknown`), shell metacharacter guard, allow/ask/deny rules in `.dexter/permissions.json` |
| `src/memory/mod.rs` | SQLite + FTS5 + 256-d local embeddings + temporal decay + Maximal Marginal Relevance (MMR) hybrid memory store |
| `src/skills/mod.rs` | Embedded financial skills (`dcf`, `write-memo`, `x-research`) + user skill discovery from `.dexter/skills/*/SKILL.md` |
| `src/cron/mod.rs` | Scheduled job store (`.dexter/cron.json`) and CRUD helpers |
| `src/evals/mod.rs` | Embedded `evals/finance_agent.csv` benchmark dataset loader and evaluation runner |
| `src/gateway/mod.rs` | Axum HTTP webhook gateway (`GET /health`, `POST /webhook`) with sender allow-listing and `@dexter` group mention detection |
| `src/cli/mod.rs` | `clap` CLI subcommands and interactive REPL with slash commands |
| `src/config.rs` | Persistent `.dexter/config.json` settings (`model`, `max_iterations`, `web_search_preferred_provider`, `rules`) |

---

## Supported LLM Providers (9)

Dexter automatically routes requests based on the model name prefix:

| Provider | Model Prefix | Environment Variable | Context Window |
| :--- | :--- | :--- | :---: |
| **OpenAI** *(default)* | *(none, e.g. `gpt-4o`)* | `OPENAI_API_KEY` | 1,047,576 |
| **Anthropic** | `claude-` | `ANTHROPIC_API_KEY` | 1,000,000 |
| **Google Gemini** | `gemini-` | `GOOGLE_API_KEY` | 1,000,000 |
| **xAI** | `grok-` | `XAI_API_KEY` | 500,000 |
| **Moonshot** | `kimi-` | `MOONSHOT_API_KEY` | 1,000,000 |
| **DeepSeek** | `deepseek-` | `DEEPSEEK_API_KEY` | 1,000,000 |
| **OpenRouter** | `openrouter:` | `OPENROUTER_API_KEY` | 128,000 |
| **Ollama (Local)** | `ollama:` | `OLLAMA_BASE_URL` *(optional)* | 128,000 |
| **Ollama Cloud** | `ollama-cloud:` | `OLLAMA_CLOUD_API_KEY` | 128,000 |

Check which providers have credentials configured:

```bash
dexter models
dexter models --json
```

---

## CLI & Interactive REPL

### Interactive Chat (Default)

```bash
dexter
# or specify a model directly:
dexter chat --model claude-sonnet-4-5
```

#### Slash Commands

| Command | Action |
| :--- | :--- |
| `/model <name>` | Switch LLM provider and model (persisted to `.dexter/config.json`) |
| `/search <provider>` | Set preferred web search provider (`exa`, `perplexity`, `tavily`, `langsearch`) |
| `/rules` | Display configured research rules |
| `/memory` | Show contents of `.dexter/MEMORY.md` |
| `/heartbeat` | Show `.dexter/HEARTBEAT.md` monitoring checklist |
| `/history` | Show queries from the current session |
| `/clear` | Clear session history |
| `/help` | Show available commands |
| `/exit` | Quit REPL |

### Non-Interactive One-Shot Queries

```bash
dexter ask "Compare NVDA and AMD gross margins over the last 4 quarters" --model claude-sonnet-4-5
dexter ask "Summarize AAPL's latest 10-K risk factors" --json
```

### Utility Subcommands

```bash
dexter models [--json]
dexter tools [--json]
dexter skills [--json]
dexter memory add "Prefer 9% WACC for mega-cap tech"
dexter memory search "WACC" --json
dexter memory show
dexter cron create "morning-brief" "0 9 * * 1-5" "Check pre-market moves for AAPL, MSFT, NVDA"
dexter cron list [--json]
dexter cron delete <id>
dexter eval --sample 10 --list-only
dexter eval --sample 5 --model gpt-4o
dexter gateway --port 8787 --allow alice --allow bob
dexter config --set-model claude-sonnet-4-5 --set-search exa
```

---

## Registered Tools (17)

| Tool | Concurrency | Description |
| :--- | :---: | :--- |
| `get_financials` | Parallel | Income statements, balance sheets, cash flows, segmented revenues, metrics, key ratios, earnings (`api.financialdatasets.ai`) |
| `get_market_data` | Parallel | Stock/crypto price snapshots & history, company news, insider trades, institutional holdings, company facts |
| `read_filings` | Parallel | List SEC filings (`10-K`, `10-Q`, `8-K`) and extract specific filing items |
| `stock_screener` | Parallel | Multi-criteria stock screening (P/E, revenue growth, margins, market cap) |
| `web_search` | Parallel | Web search with automatic fallback chain: Exa -> Perplexity -> Tavily -> LangSearch |
| `x_search` | Parallel | Recent X/Twitter search for market sentiment and chatter (`X_BEARER_TOKEN`) |
| `web_fetch` | Parallel | SSRF-guarded HTTP fetch + HTML-to-Markdown extraction |
| `read_file` | Parallel | Read workspace files within the sandbox |
| `write_file` | Approval-gated | Create or overwrite workspace files |
| `edit_file` | Approval-gated | Exact string replacement in workspace files |
| `bash` | Approval-gated | Run shell commands gated by the permission engine |
| `memory_search` | Parallel | Hybrid FTS5 + semantic + temporal decay + MMR search over `.dexter/MEMORY.md` |
| `memory_get` | Parallel | Read exact line ranges from memory files |
| `memory_update` | Sequential | Append durable facts/preferences to `.dexter/MEMORY.md` |
| `heartbeat` | Parallel | Read or update `.dexter/HEARTBEAT.md` |
| `cron` | Parallel | Create, list, or delete scheduled jobs in `.dexter/cron.json` |
| `skill` | Parallel | Load built-in or user financial workflow skills |

---

## Permission Engine & Workspace Sandbox

- **Command Classification (`src/permissions/mod.rs`):** Every `bash` invocation is classified as `read-only` (`ls`, `cat`, `git status`, `rg`, etc.), `mutating` (`rm`, `mv`, `curl`, `sudo`, etc.), or `unknown`.
- **Metacharacter & Interpreter Guard:** Commands containing pipes (`|`), command chaining (`;`, `&`), redirections (`>`, `<`), subshells (`$(...)`, backticks), or interpreters (`bash`, `sh`, `python3`, `node`) are marked `session_cacheable = false` so they can never be silently skipped by a cached session grant.
- **Workspace Sandbox:** `read_file`, `write_file`, and `edit_file` restrict access to the current working directory and `.dexter/`.
- **SSRF Guard:** `web_fetch` blocks `localhost`, `.local`, `.internal`, loopback, RFC-1918 private IPs, and cloud metadata IPs (`169.254.169.254`) both before and after HTTP redirects.

---

## Persistent Hybrid Memory (SQLite + FTS5 + MMR)

Memories live as plain Markdown in `.dexter/MEMORY.md` (and `.dexter/memory/*.md`) and are indexed into `.dexter/memory.db`:

1. **Chunking:** Splits Markdown into line-indexed chunks with SHA-256 hashes.
2. **Hybrid Scoring:** Combines 256-dimensional vector cosine similarity (`0.6`) with SQLite FTS5 BM25 lexical relevance (`0.4`).
3. **Temporal Decay:** Applies a 30-day half-life decay curve (`floor = 0.25`) so recent facts rank higher.
4. **MMR Diversity Re-ranking:** Uses Maximal Marginal Relevance (`lambda = 0.7`) to avoid returning near-duplicate chunks.

---

## Embedded Financial Skills

Built-in skills are compiled into the binary and discoverable via `dexter skills` or the `skill` tool:

- **`dcf`** — Complete Discounted Cash Flow valuation methodology with `sector-wacc.md` reference.
- **`write-memo`** — Institutional investment memo workflow with style guide (`memo-style.md`).
- **`x-research`** — Structured X/Twitter market sentiment research playbook.

Add custom skills by creating `.dexter/skills/<skill-name>/SKILL.md`.

---

## Cron Jobs, Heartbeat & HTTP Gateway

- **Cron Jobs:** Stored in `.dexter/cron.json` and manageable via CLI (`dexter cron`) or agent tool (`cron`).
- **Heartbeat:** Stored in `.dexter/HEARTBEAT.md` for recurring watchlist and alert checks.
- **HTTP Gateway (`dexter gateway --port 8787`):**
  - `GET /health` — Service health and version check.
  - `POST /webhook` — Accepts `{"sender": "...", "text": "...", "is_group": false}`, enforces `--allow` sender access control and `@dexter` group mention detection, runs the agent loop, and returns `{"ok": true, "reply": "...", "iterations": N}`.

---

## Financial Benchmark Evals

The full `evals/finance_agent.csv` dataset is embedded in the binary:

```bash
# Preview benchmark questions
dexter eval --sample 10 --list-only

# Run live evaluation against a model
dexter eval --sample 5 --model gpt-4o
```

---

## Environment Variables

| Variable | Purpose |
| :--- | :--- |
| `DEXTER_MODEL` | Default LLM model (defaults to `gpt-4o`) |
| `DEXTER_HOME` | Override `.dexter` state directory |
| `FINANCIAL_DATASETS_API_KEY` | Required for `get_financials`, `get_market_data`, `read_filings`, `stock_screener` |
| `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GOOGLE_API_KEY`, `XAI_API_KEY`, `MOONSHOT_API_KEY`, `DEEPSEEK_API_KEY`, `OPENROUTER_API_KEY`, `OLLAMA_CLOUD_API_KEY` | LLM provider API keys |
| `OLLAMA_BASE_URL` | Local Ollama endpoint (default `http://127.0.0.1:11434`) |
| `EXASEARCH_API_KEY`, `PERPLEXITY_API_KEY`, `TAVILY_API_KEY`, `LANGSEARCH_API_KEY` | Web search providers (tried in preference/fallback order) |
| `X_BEARER_TOKEN` | X/Twitter API v2 bearer token for `x_search` |

---

## Development & Testing

```bash
cargo check --all-targets
cargo test --all-targets
cargo build --release
```

## License

MIT
