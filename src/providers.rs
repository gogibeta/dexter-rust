use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ProviderDef {
    pub id: &'static str,
    pub display_name: &'static str,
    pub model_prefix: &'static str,
    pub api_key_env_var: Option<&'static str>,
    pub fast_model: Option<&'static str>,
    pub context_window: usize,
    pub base_url: &'static str,
}

pub const PROVIDERS: &[ProviderDef] = &[
    ProviderDef {
        id: "openai",
        display_name: "OpenAI",
        model_prefix: "",
        api_key_env_var: Some("OPENAI_API_KEY"),
        fast_model: Some("gpt-4o-mini"),
        context_window: 1_047_576,
        base_url: "https://api.openai.com/v1",
    },
    ProviderDef {
        id: "anthropic",
        display_name: "Anthropic",
        model_prefix: "claude-",
        api_key_env_var: Some("ANTHROPIC_API_KEY"),
        fast_model: Some("claude-haiku-4-5"),
        context_window: 1_000_000,
        base_url: "https://api.anthropic.com/v1",
    },
    ProviderDef {
        id: "google",
        display_name: "Google",
        model_prefix: "gemini-",
        api_key_env_var: Some("GOOGLE_API_KEY"),
        fast_model: Some("gemini-2.5-flash"),
        context_window: 1_000_000,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
    },
    ProviderDef {
        id: "xai",
        display_name: "xAI",
        model_prefix: "grok-",
        api_key_env_var: Some("XAI_API_KEY"),
        fast_model: Some("grok-3-mini"),
        context_window: 500_000,
        base_url: "https://api.x.ai/v1",
    },
    ProviderDef {
        id: "moonshot",
        display_name: "Moonshot",
        model_prefix: "kimi-",
        api_key_env_var: Some("MOONSHOT_API_KEY"),
        fast_model: Some("kimi-k2"),
        context_window: 1_000_000,
        base_url: "https://api.moonshot.cn/v1",
    },
    ProviderDef {
        id: "deepseek",
        display_name: "DeepSeek",
        model_prefix: "deepseek-",
        api_key_env_var: Some("DEEPSEEK_API_KEY"),
        fast_model: Some("deepseek-chat"),
        context_window: 1_000_000,
        base_url: "https://api.deepseek.com/v1",
    },
    ProviderDef {
        id: "openrouter",
        display_name: "OpenRouter",
        model_prefix: "openrouter:",
        api_key_env_var: Some("OPENROUTER_API_KEY"),
        fast_model: Some("openrouter:openai/gpt-4o-mini"),
        context_window: 128_000,
        base_url: "https://openrouter.ai/api/v1",
    },
    ProviderDef {
        id: "ollama",
        display_name: "Ollama",
        model_prefix: "ollama:",
        api_key_env_var: None,
        fast_model: None,
        context_window: 128_000,
        base_url: "http://127.0.0.1:11434/v1",
    },
    ProviderDef {
        id: "ollama-cloud",
        display_name: "Ollama Cloud",
        model_prefix: "ollama-cloud:",
        api_key_env_var: Some("OLLAMA_CLOUD_API_KEY"),
        fast_model: None,
        context_window: 128_000,
        base_url: "https://ollama.com/v1",
    },
];

pub fn resolve_provider(model_name: &str) -> &'static ProviderDef {
    PROVIDERS
        .iter()
        .find(|p| !p.model_prefix.is_empty() && model_name.starts_with(p.model_prefix))
        .unwrap_or(&PROVIDERS[0])
}

pub fn get_provider_by_id(id: &str) -> Option<&'static ProviderDef> {
    PROVIDERS.iter().find(|p| p.id == id)
}

pub fn strip_provider_prefix<'a>(model_name: &'a str, provider: &ProviderDef) -> &'a str {
    if provider.model_prefix.ends_with(':') {
        model_name.strip_prefix(provider.model_prefix).unwrap_or(model_name)
    } else {
        model_name
    }
}

pub fn provider_has_credentials(p: &ProviderDef) -> bool {
    match p.api_key_env_var {
        Some(var) => std::env::var(var).map(|v| !v.trim().is_empty()).unwrap_or(false),
        None => true,
    }
}
