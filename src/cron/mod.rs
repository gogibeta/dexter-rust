use crate::config::dexter_dir;
use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    pub name: String,
    pub schedule: String,
    pub prompt: String,
    pub enabled: bool,
    pub created_at: String,
    pub last_run_at: Option<String>,
}

fn store_path() -> PathBuf {
    dexter_dir().join("cron.json")
}

pub fn load_jobs() -> Vec<CronJob> {
    fs::read_to_string(store_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_jobs(jobs: &[CronJob]) -> Result<()> {
    let p = store_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&p, serde_json::to_string_pretty(jobs)?)?;
    Ok(())
}

pub fn create_job(name: &str, schedule: &str, prompt: &str) -> Result<CronJob> {
    let mut jobs = load_jobs();
    let job = CronJob {
        id: uuid::Uuid::new_v4().to_string()[..8].to_string(),
        name: name.into(),
        schedule: schedule.into(),
        prompt: prompt.into(),
        enabled: true,
        created_at: Utc::now().to_rfc3339(),
        last_run_at: None,
    };
    jobs.push(job.clone());
    save_jobs(&jobs)?;
    Ok(job)
}

pub fn delete_job(id: &str) -> Result<bool> {
    let mut jobs = load_jobs();
    let before = jobs.len();
    jobs.retain(|j| j.id != id);
    save_jobs(&jobs)?;
    Ok(jobs.len() < before)
}
