use crate::config::dexter_dir;
use crate::cron::{create_job, delete_job, load_jobs};
use crate::memory::MemoryStore;
use crate::skills::get_skill;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn sandbox_path(raw: &str) -> Result<PathBuf> {
    let cwd = std::env::current_dir()?;
    let p = Path::new(raw);
    let resolved = if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) };
    // Prevent escaping above cwd via ..
    let norm = resolved.canonicalize().unwrap_or_else(|_| resolved.clone());
    let cwd_canon = cwd.canonicalize().unwrap_or(cwd);
    if !norm.starts_with(&cwd_canon) && !norm.starts_with(dexter_dir()) {
        return Err(anyhow!("Path '{}' is outside workspace sandbox", raw));
    }
    Ok(resolved)
}

pub fn exec_read_file(args: &Value) -> Result<Value> {
    let path = args["path"].as_str().ok_or_else(|| anyhow!("path is required"))?;
    let resolved = sandbox_path(path)?;
    let content = fs::read_to_string(&resolved)?;
    let limit = args["max_chars"].as_u64().unwrap_or(32_000) as usize;
    let truncated = content.len() > limit;
    let out: String = content.chars().take(limit).collect();
    Ok(json!({ "path": path, "content": out, "truncated": truncated }))
}

pub fn exec_write_file(args: &Value) -> Result<Value> {
    let path = args["path"].as_str().ok_or_else(|| anyhow!("path is required"))?;
    let content = args["content"].as_str().ok_or_else(|| anyhow!("content is required"))?;
    let resolved = sandbox_path(path)?;
    if let Some(p) = resolved.parent() {
        fs::create_dir_all(p)?;
    }
    fs::write(&resolved, content)?;
    Ok(json!({ "path": path, "bytes_written": content.len() }))
}

pub fn exec_edit_file(args: &Value) -> Result<Value> {
    let path = args["path"].as_str().ok_or_else(|| anyhow!("path is required"))?;
    let old_text = args["old_text"].as_str().ok_or_else(|| anyhow!("old_text is required"))?;
    let new_text = args["new_text"].as_str().ok_or_else(|| anyhow!("new_text is required"))?;
    let resolved = sandbox_path(path)?;
    let raw = fs::read_to_string(&resolved)?;
    if !raw.contains(old_text) {
        return Err(anyhow!("old_text not found in {}", path));
    }
    let updated = raw.replacen(old_text, new_text, 1);
    fs::write(&resolved, &updated)?;
    Ok(json!({ "path": path, "replaced": true }))
}

pub fn exec_bash(args: &Value) -> Result<Value> {
    let cmd = args["command"].as_str().ok_or_else(|| anyhow!("command is required"))?;
    let out = Command::new("/bin/sh").arg("-c").arg(cmd).output()?;
    let stdout: String = String::from_utf8_lossy(&out.stdout).chars().take(16_000).collect();
    let stderr: String = String::from_utf8_lossy(&out.stderr).chars().take(4_000).collect();
    Ok(json!({
        "exit_code": out.status.code().unwrap_or(-1),
        "stdout": stdout,
        "stderr": stderr,
    }))
}

pub fn exec_memory_search(args: &Value) -> Result<Value> {
    let query = args["query"].as_str().ok_or_else(|| anyhow!("query is required"))?;
    let limit = args["limit"].as_u64().unwrap_or(5) as usize;
    let store = MemoryStore::open_default()?;
    let hits = store.search(query, limit)?;
    Ok(json!(hits))
}

pub fn exec_memory_get(args: &Value) -> Result<Value> {
    let path = args["path"].as_str().unwrap_or("MEMORY.md");
    let start = args["start_line"].as_u64().unwrap_or(1) as usize;
    let end = args["end_line"].as_u64().unwrap_or(100) as usize;
    let store = MemoryStore::open_default()?;
    let content = store.read_lines(path, start, end)?;
    Ok(json!({ "path": path, "start_line": start, "end_line": end, "content": content }))
}

pub fn exec_memory_update(args: &Value) -> Result<Value> {
    let entry = args["entry"].as_str().ok_or_else(|| anyhow!("entry is required"))?;
    let file = args["file"].as_str();
    let store = MemoryStore::open_default()?;
    let p = store.append_memory(entry, file)?;
    Ok(json!({ "saved": true, "path": p }))
}

pub fn exec_heartbeat(args: &Value) -> Result<Value> {
    let action = args["action"].as_str().unwrap_or("read");
    let path = dexter_dir().join("HEARTBEAT.md");
    match action {
        "write" | "update" => {
            let content = args["content"].as_str().unwrap_or("");
            if let Some(p) = path.parent() { fs::create_dir_all(p)?; }
            fs::write(&path, content)?;
            Ok(json!({ "updated": true, "path": path }))
        }
        _ => {
            let content = fs::read_to_string(&path).unwrap_or_else(|_| "# Heartbeat Checklist\n".into());
            Ok(json!({ "path": path, "content": content }))
        }
    }
}

pub fn exec_cron(args: &Value) -> Result<Value> {
    let action = args["action"].as_str().unwrap_or("list");
    match action {
        "create" => {
            let name = args["name"].as_str().unwrap_or("job");
            let schedule = args["schedule"].as_str().unwrap_or("0 9 * * 1-5");
            let prompt = args["prompt"].as_str().ok_or_else(|| anyhow!("prompt is required"))?;
            Ok(json!(create_job(name, schedule, prompt)?))
        }
        "delete" => {
            let id = args["id"].as_str().ok_or_else(|| anyhow!("id is required"))?;
            Ok(json!({ "deleted": delete_job(id)? }))
        }
        _ => Ok(json!(load_jobs())),
    }
}

pub fn exec_skill(args: &Value) -> Result<Value> {
    let name = args["name"].as_str().ok_or_else(|| anyhow!("name is required"))?;
    let skill = get_skill(name).ok_or_else(|| anyhow!("Skill '{}' not found", name))?;
    Ok(json!(skill))
}
