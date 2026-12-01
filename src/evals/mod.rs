use anyhow::Result;
use serde::Serialize;

pub const FINANCE_AGENT_CSV: &str = include_str!("../../evals/finance_agent.csv");

#[derive(Debug, Clone, Serialize)]
pub struct EvalQuestion {
    pub index: usize,
    pub question: String,
    pub answer: String,
    pub category: String,
}

pub fn load_dataset(sample: Option<usize>) -> Result<Vec<EvalQuestion>> {
    let mut rdr = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(FINANCE_AGENT_CSV.as_bytes());
    let mut out = Vec::new();
    for (idx, rec) in rdr.records().enumerate() {
        let rec = rec?;
        let question = rec.get(0).unwrap_or("").trim().to_string();
        let answer = rec.get(1).unwrap_or("").trim().to_string();
        let category = rec.get(2).unwrap_or("general").trim().to_string();
        if !question.is_empty() {
            out.push(EvalQuestion {
                index: idx + 1,
                question,
                answer,
                category,
            });
        }
    }
    if let Some(n) = sample {
        out.truncate(n);
    }
    Ok(out)
}
