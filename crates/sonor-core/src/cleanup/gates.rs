#[derive(Debug, Clone, PartialEq)]
pub enum GateReason {
    LostEntity(String),
    BannedPattern(String),
    OverDeletion,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GateVerdict {
    Pass,
    Fail(GateReason),
}

impl GateVerdict {
    pub fn passed(&self) -> bool {
        matches!(self, GateVerdict::Pass)
    }
}

const BANNED_PREFIXES: &[&str] = &["sure,", "here is", "i'm sorry", "certainly"];

pub fn evaluate_gates(raw: &str, cleaned: &str) -> GateVerdict {
    let cleaned_lc = cleaned.trim_start().to_lowercase();
    let raw_lc = raw.to_lowercase();

    for p in BANNED_PREFIXES {
        if cleaned_lc.starts_with(p) && !raw_lc.contains(p) {
            return GateVerdict::Fail(GateReason::BannedPattern((*p).to_string()));
        }
    }

    // Preserve 4+ digit numbers
    for word in raw.split_whitespace() {
        let digits: String = word.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 4 && !cleaned.contains(&digits) {
            return GateVerdict::Fail(GateReason::LostEntity(digits));
        }
    }

    GateVerdict::Pass
}
