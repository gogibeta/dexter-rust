use crate::config::dexter_dir;
use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct MemoryHit {
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content: String,
    pub score: f64,
}

pub struct MemoryStore {
    pub root: PathBuf,
    pub db: Connection,
}

impl MemoryStore {
    pub fn open_default() -> Result<Self> {
        Self::open(dexter_dir())
    }

    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let db = Connection::open(root.join("memory.db"))?;
        db.execute_batch(
            r#"
            PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS memory_chunks (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                path       TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line   INTEGER NOT NULL,
                content    TEXT NOT NULL,
                hash       TEXT NOT NULL,
                vector     BLOB NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(
                chunk_id UNINDEXED,
                path,
                content,
                tokenize='porter unicode61'
            );
            "#,
        )?;
        Ok(Self { root, db })
    }

    pub fn memory_file(&self) -> PathBuf {
        self.root.join("MEMORY.md")
    }

    pub fn index_all(&self) -> Result<usize> {
        let mut files = Vec::new();
        let main_mem = self.memory_file();
        if main_mem.exists() {
            files.push(main_mem);
        }
        let sub_dir = self.root.join("memory");
        if sub_dir.exists() {
            for e in walkdir::WalkDir::new(&sub_dir).into_iter().filter_map(|x| x.ok()) {
                if e.file_type().is_file() && e.path().extension().and_then(|s| s.to_str()) == Some("md") {
                    files.push(e.path().to_path_buf());
                }
            }
        }

        self.db.execute("DELETE FROM memory_chunks", [])?;
        self.db.execute("DELETE FROM memory_fts", [])?;

        let mut total = 0usize;
        let now = Utc::now().to_rfc3339();
        for f in files {
            let rel = f
                .strip_prefix(&self.root)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            let text = fs::read_to_string(&f)?;
            for (start, end, chunk) in chunk_markdown(&text, 24) {
                let vec = local_embed(&chunk);
                let blob = encode_vec(&vec);
                let mut h = Sha256::new();
                h.update(chunk.as_bytes());
                let hash = hex::encode(h.finalize());
                self.db.execute(
                    "INSERT INTO memory_chunks (path, start_line, end_line, content, hash, vector, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![rel, start as i64, end as i64, chunk, hash, blob, now],
                )?;
                let cid = self.db.last_insert_rowid();
                self.db.execute(
                    "INSERT INTO memory_fts (chunk_id, path, content) VALUES (?1, ?2, ?3)",
                    params![cid.to_string(), rel, chunk],
                )?;
                total += 1;
            }
        }
        Ok(total)
    }

    /// Hybrid FTS5 + cosine similarity + temporal decay + MMR diversity re-ranking.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<MemoryHit>> {
        let _ = self.index_all();
        let qvec = local_embed(query);

        let rows: Vec<(i64, String, usize, usize, String, Vec<u8>, String)> = {
            let mut stmt = self.db.prepare(
                "SELECT id, path, start_line, end_line, content, vector, updated_at FROM memory_chunks",
            )?;
            let out = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)? as usize,
                        r.get::<_, i64>(3)? as usize,
                        r.get::<_, String>(4)?,
                        r.get::<_, Vec<u8>>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                })?
                .filter_map(|x| x.ok())
                .collect();
            out
        };

        let mut fts_boost: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
        let sanitized: String = query
            .split_whitespace()
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");
        if !sanitized.is_empty() {
            if let Ok(mut stmt) = self.db.prepare(
                "SELECT CAST(chunk_id AS INTEGER), -bm25(memory_fts) FROM memory_fts WHERE memory_fts MATCH ?1 LIMIT 50",
            ) {
                for r in stmt
                    .query_map([&sanitized], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?)))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    fts_boost.insert(r.0, r.1.max(0.0));
                }
            }
        }

        let mut scored: Vec<(MemoryHit, Vec<f32>)> = rows
            .into_iter()
            .map(|(id, path, s, e, content, blob, updated_at)| {
                let vec = decode_vec(&blob);
                let sem = cosine(&qvec, &vec);
                let bm25 = *fts_boost.get(&id).unwrap_or(&0.0);
                let decay = temporal_decay(&updated_at, 30.0);
                let score = (0.6 * sem + 0.4 * (bm25 / (bm25 + 1.0))) * decay;
                (
                    MemoryHit {
                        path,
                        start_line: s,
                        end_line: e,
                        content,
                        score,
                    },
                    vec,
                )
            })
            .filter(|(h, _)| h.score > 0.01)
            .collect();

        scored.sort_by(|a, b| b.0.score.partial_cmp(&a.0.score).unwrap_or(std::cmp::Ordering::Equal));
        Ok(mmr_rerank(scored, limit, 0.7))
    }

    pub fn read_lines(&self, rel_path: &str, start_line: usize, end_line: usize) -> Result<String> {
        let p = self.root.join(rel_path);
        if !p.exists() {
            return Ok(String::new());
        }
        let raw = fs::read_to_string(&p)?;
        let lines: Vec<&str> = raw.lines().collect();
        let s = start_line.saturating_sub(1).min(lines.len());
        let e = end_line.min(lines.len());
        Ok(lines[s..e].join("\n"))
    }

    pub fn append_memory(&self, entry: &str, file: Option<&str>) -> Result<PathBuf> {
        let target = match file {
            Some(f) => self.root.join(f),
            None => self.memory_file(),
        };
        if let Some(p) = target.parent() {
            fs::create_dir_all(p)?;
        }
        let mut existing = if target.exists() {
            fs::read_to_string(&target)?
        } else {
            String::from("# Dexter Memory\n\n")
        };
        if !existing.ends_with('\n') {
            existing.push('\n');
        }
        existing.push_str(&format!("- [{}] {}\n", Utc::now().format("%Y-%m-%d"), entry.trim()));
        fs::write(&target, existing)?;
        let _ = self.index_all();
        Ok(target)
    }
}

pub fn chunk_markdown(text: &str, max_lines: usize) -> Vec<(usize, usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let end = (i + max_lines).min(lines.len());
        let body = lines[i..end].join("\n").trim().to_string();
        if !body.is_empty() {
            chunks.push((i + 1, end, body));
        }
        i = end;
    }
    chunks
}

pub fn temporal_decay(iso: &str, half_life_days: f64) -> f64 {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else { return 1.0 };
    let age_days = (Utc::now().signed_duration_since(dt.with_timezone(&Utc)).num_seconds() as f64) / 86400.0;
    if age_days <= 0.0 {
        return 1.0;
    }
    0.5f64.powf(age_days / half_life_days).max(0.25)
}

fn mmr_rerank(mut candidates: Vec<(MemoryHit, Vec<f32>)>, k: usize, lambda: f64) -> Vec<MemoryHit> {
    let mut selected: Vec<(MemoryHit, Vec<f32>)> = Vec::new();
    while selected.len() < k && !candidates.is_empty() {
        let mut best_idx = 0usize;
        let mut best_val = f64::NEG_INFINITY;
        for (i, (hit, vec)) in candidates.iter().enumerate() {
            let max_sim = selected
                .iter()
                .map(|(_, sv)| cosine(vec, sv))
                .fold(0.0f64, f64::max);
            let mmr = lambda * hit.score - (1.0 - lambda) * max_sim;
            if mmr > best_val {
                best_val = mmr;
                best_idx = i;
            }
        }
        selected.push(candidates.remove(best_idx));
    }
    selected.into_iter().map(|(h, _)| h).collect()
}

pub fn local_embed(text: &str) -> Vec<f32> {
    const DIM: usize = 256;
    let mut v = vec![0.0f32; DIM];
    for tok in text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|s| s.len() >= 2) {
        let mut h: u64 = 14695981039346656037;
        for b in tok.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        v[(h as usize) % DIM] += if (h >> 63) == 0 { 1.0 } else { -1.0 };
    }
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v { *x /= norm; }
    }
    v
}

fn encode_vec(v: &[f32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(v.len() * 4);
    for &x in v { b.extend_from_slice(&x.to_le_bytes()); }
    b
}

fn decode_vec(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() { return 0.0; }
    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.iter().zip(b.iter()) {
        dot += (x as f64) * (y as f64);
        na += (x as f64) * (x as f64);
        nb += (y as f64) * (y as f64);
    }
    let d = na.sqrt() * nb.sqrt();
    if d == 0.0 { 0.0 } else { dot / d }
}
