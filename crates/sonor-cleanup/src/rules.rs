use anyhow::Result;

pub trait CleanupProvider: Send + Sync {
    fn cleanup(&self, raw: &str) -> Result<String>;
}

pub struct RuleBasedProvider;

impl Default for RuleBasedProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleBasedProvider {
    pub fn new() -> Self {
        Self
    }
}

impl CleanupProvider for RuleBasedProvider {
    fn cleanup(&self, raw: &str) -> Result<String> {
        let fillers = ["um,", "um", "uh,", "uh", "like,"];
        let mut text = raw.to_string();
        for f in fillers {
            // Strip lowercase, UPPERCASE, and Titlecase ("Um,", "Uh,")
            let title = match f.chars().next() {
                None => String::new(),
                Some(c) => c.to_uppercase().collect::<String>() + &f[c.len_utf8()..],
            };
            text = text
                .replace(f, "")
                .replace(&f.to_uppercase(), "")
                .replace(&title, "");
        }
        let trimmed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if trimmed.is_empty() {
            return Ok(raw.to_string());
        }
        let mut chars = trimmed.chars();
        let capitalized = match chars.next() {
            None => String::new(),
            Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
        };
        Ok(capitalized)
    }
}
