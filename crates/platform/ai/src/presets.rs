//! Provider presets (ADR 0040): a fixed address per provider, so choosing one can never point Atlas at another host.
//! Addresses and list endpoints come from each provider's own documentation (links in the ADR).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wire {
    /// Anthropic Messages API: `x-api-key`, `GET /v1/models` with `after_id` paging.
    Anthropic,
    /// OpenAI chat-completions format: `Authorization: Bearer`, `GET {base}/models`.
    OpenAi,
}

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    pub wire: Wire,
    /// Path of the model list under `base_url`.
    pub models_path: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "anthropic",
        label: "Anthropic",
        base_url: crate::ANTHROPIC_URL,
        wire: Wire::Anthropic,
        models_path: "/v1/models",
    },
    Preset {
        id: "openai",
        label: "OpenAI",
        base_url: "https://api.openai.com/v1",
        wire: Wire::OpenAi,
        models_path: "/models",
    },
    Preset {
        id: "gemini",
        label: "Google Gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        wire: Wire::OpenAi,
        models_path: "/models",
    },
    Preset {
        id: "mistral",
        label: "Mistral",
        base_url: "https://api.mistral.ai/v1",
        wire: Wire::OpenAi,
        models_path: "/models",
    },
    Preset {
        id: "groq",
        label: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        wire: Wire::OpenAi,
        models_path: "/models",
    },
    // `/models` is the public catalogue and answers without a key; `/models/user` needs one, so a wrong key is noticed.
    Preset {
        id: "openrouter",
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        wire: Wire::OpenAi,
        models_path: "/models/user",
    },
    Preset {
        id: "together",
        label: "Together AI",
        base_url: "https://api.together.ai/v1",
        wire: Wire::OpenAi,
        models_path: "/models",
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Providers a settings row may name: the presets, `openai_compatible` and `local` (both a custom endpoint).
pub fn is_provider(id: &str) -> bool {
    preset(id).is_some() || id == "openai_compatible" || id == "local"
}

pub fn is_custom(id: &str) -> bool {
    id == "openai_compatible" || id == "local"
}
