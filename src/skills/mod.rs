use crate::config::dexter_dir;
use serde::Serialize;
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct SkillDef {
    pub name: String,
    pub description: String,
    pub body: String,
    pub builtin: bool,
}

const BUILTIN_DCF: &str = include_str!("../../skills/dcf/SKILL.md");
const BUILTIN_DCF_WACC: &str = include_str!("../../skills/dcf/sector-wacc.md");
const BUILTIN_MEMO: &str = include_str!("../../skills/write-memo/SKILL.md");
const BUILTIN_MEMO_STYLE: &str = include_str!("../../skills/write-memo/memo-style.md");
const BUILTIN_X_RESEARCH: &str = include_str!("../../skills/x-research/SKILL.md");

pub fn discover_skills() -> Vec<SkillDef> {
    let mut out = vec![
        SkillDef {
            name: "dcf".into(),
            description: "Discounted Cash Flow (DCF) valuation workflow with sector WACC reference".into(),
            body: format!("{}\n\n---\n\n{}", BUILTIN_DCF, BUILTIN_DCF_WACC),
            builtin: true,
        },
        SkillDef {
            name: "write-memo".into(),
            description: "Institutional investment memo authoring workflow and style guide".into(),
            body: format!("{}\n\n---\n\n{}", BUILTIN_MEMO, BUILTIN_MEMO_STYLE),
            builtin: true,
        },
        SkillDef {
            name: "x-research".into(),
            description: "X/Twitter public sentiment and market chatter research workflow".into(),
            body: BUILTIN_X_RESEARCH.into(),
            builtin: true,
        },
    ];

    let user_dir = dexter_dir().join("skills");
    if let Ok(entries) = fs::read_dir(user_dir) {
        for e in entries.flatten() {
            let p = e.path().join("SKILL.md");
            if p.exists() {
                if let Ok(body) = fs::read_to_string(&p) {
                    let name = e.file_name().to_string_lossy().to_string();
                    out.push(SkillDef {
                        name: name.clone(),
                        description: format!("User skill '{}'", name),
                        body,
                        builtin: false,
                    });
                }
            }
        }
    }
    out
}

pub fn get_skill(name: &str) -> Option<SkillDef> {
    discover_skills().into_iter().find(|s| s.name.eq_ignore_ascii_case(name))
}
