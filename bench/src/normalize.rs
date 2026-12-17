//! The one text normalization function that every model and the reference
//! transcript are passed through before words are compared.
//!
//! Rules, in order:
//!
//! 1. Lowercase everything.
//! 2. Drop punctuation.
//!    - An apostrophe between two letters is removed without a break, so
//!      `don't` becomes `dont`.
//!    - A comma between two digits is removed, so `1,000` becomes `1000`.
//!    - A period between two digits becomes the word `point`, so `3.5`
//!      becomes `3 point 5`.
//!    - Any other punctuation is a word break, so `well-known` becomes
//!      `well known` and `Ctrl+Alt` becomes `ctrl alt`.
//! 3. Numbers are written one way: English number words become digits, so
//!    `twenty one` becomes `21`, `three point five` becomes `3 point 5`, and
//!    `nineteen eighty four` becomes `1984`.
//! 4. Whitespace collapses to single spaces and is trimmed.

/// Normalize text before word error rate comparison.
pub fn normalize(text: &str) -> String {
    let cleaned = strip_punctuation(text);
    let tokens: Vec<String> = cleaned.split_whitespace().map(str::to_string).collect();
    normalize_numbers(&tokens).join(" ")
}

/// Step 1 and 2: punctuation handling and lowercasing.
fn strip_punctuation(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);

    for (i, &c) in chars.iter().enumerate() {
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next = chars.get(i + 1).copied();

        if c.is_alphanumeric() {
            for lower in c.to_lowercase() {
                out.push(lower);
            }
            continue;
        }

        let between_letters = matches!(prev, Some(p) if p.is_alphanumeric())
            && matches!(next, Some(n) if n.is_alphanumeric());
        let between_digits =
            matches!(prev, Some(p) if p.is_ascii_digit()) && matches!(next, Some(n) if n.is_ascii_digit());

        // Contraction / possessive apostrophe: join, do not break the word.
        if (c == '\'' || c == '\u{2019}') && between_letters {
            continue;
        }
        // Thousands separator: "1,000" -> "1000".
        if c == ',' && between_digits {
            continue;
        }
        // Decimal point: "3.5" -> "3 point 5".
        if c == '.' && between_digits {
            out.push_str(" point ");
            continue;
        }

        out.push(' ');
    }

    out
}

/// Number words this normalizer understands.
fn small_value(word: &str) -> Option<u64> {
    let value = match word {
        "zero" => 0,
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    };
    Some(value)
}

fn scale_value(word: &str) -> Option<u64> {
    let value = match word {
        "hundred" => 100,
        "thousand" => 1_000,
        "million" => 1_000_000,
        _ => return None,
    };
    Some(value)
}

fn is_number_word(word: &str) -> bool {
    small_value(word).is_some() || scale_value(word).is_some()
}

/// Parse a run of number words into a value.
///
/// Returns `None` when the run cannot be read as one number (then the words
/// are left alone).
fn parse_number_words(words: &[&str]) -> Option<u64> {
    if words.is_empty() {
        return None;
    }

    // Year style: two two-digit groups, e.g. "nineteen eighty four" -> 1984.
    if (2..=3).contains(&words.len()) {
        let first = small_value(words[0])?;
        if (10..=19).contains(&first) {
            let second = small_value(words[1])?;
            if (20..=90).contains(&second) && second % 10 == 0 {
                let value = if words.len() == 3 {
                    let third = small_value(words[2])?;
                    if !(1..=9).contains(&third) {
                        return None;
                    }
                    first * 100 + second + third
                } else {
                    first * 100 + second
                };
                return Some(value);
            }
        }
    }

    let mut total: u64 = 0;
    let mut current: u64 = 0;
    let mut any = false;

    for &word in words {
        if let Some(value) = small_value(word) {
            current += value;
            any = true;
        } else if let Some(scale) = scale_value(word) {
            any = true;
            if scale == 100 {
                current = current.max(1) * 100;
            } else {
                total += current.max(1) * scale;
                current = 0;
            }
        } else {
            return None;
        }
    }

    if any {
        Some(total + current)
    } else {
        None
    }
}

/// Step 3: replace runs of number words with their digits.
fn normalize_numbers(tokens: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut i = 0;

    while i < tokens.len() {
        if !is_number_word(&tokens[i]) {
            out.push(tokens[i].clone());
            i += 1;
            continue;
        }

        let mut run: Vec<&str> = Vec::new();
        let mut j = i;
        while j < tokens.len() {
            let word = tokens[j].as_str();
            if is_number_word(word) {
                run.push(word);
                j += 1;
            } else if word == "and"
                && !run.is_empty()
                && j + 1 < tokens.len()
                && is_number_word(&tokens[j + 1])
            {
                // "one hundred and five": the "and" belongs to the number.
                j += 1;
            } else {
                break;
            }
        }

        match parse_number_words(&run) {
            Some(value) => out.push(value.to_string()),
            None => out.extend(run.iter().map(|w| (*w).to_string())),
        }
        i = j;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn lowercases_and_drops_sentence_punctuation() {
        assert_eq!(normalize("Hello, World!"), "hello world");
        assert_eq!(normalize("The end."), "the end");
    }

    #[test]
    fn contractions_keep_one_word() {
        assert_eq!(normalize("Don't stop."), "dont stop");
        assert_eq!(normalize("it\u{2019}s fine"), "its fine");
    }

    #[test]
    fn hyphens_and_symbols_split_words() {
        assert_eq!(normalize("Well-known fact"), "well known fact");
        assert_eq!(normalize("Hold Ctrl+Alt"), "hold ctrl alt");
        assert_eq!(normalize("50% off"), "50 off");
    }

    #[test]
    fn thousands_separator_is_removed() {
        assert_eq!(normalize("It costs 1,000 dollars."), "it costs 1000 dollars");
        assert_eq!(normalize("41,500"), "41500");
    }

    #[test]
    fn decimals_read_the_same_as_words() {
        assert_eq!(normalize("3.5 seconds"), "3 point 5 seconds");
        assert_eq!(normalize("three point five seconds"), "3 point 5 seconds");
    }

    #[test]
    fn number_words_become_digits() {
        assert_eq!(normalize("twenty one pilots"), "21 pilots");
        assert_eq!(normalize("one hundred and five"), "105");
        assert_eq!(normalize("two thousand twenty five"), "2025");
        assert_eq!(normalize("nineteen eighty four"), "1984");
        assert_eq!(normalize("fifty percent"), "50 percent");
        assert_eq!(normalize("nine to five"), "9 to 5");
        assert_eq!(normalize("zero errors"), "0 errors");
    }

    #[test]
    fn version_strings_are_consistent_on_both_sides() {
        assert_eq!(normalize("v2.4.1"), "v2 point 4 point 1");
        assert_eq!(normalize("fixes issue 813"), "fixes issue 813");
    }

    #[test]
    fn whitespace_is_collapsed() {
        assert_eq!(normalize("  lots   of\nspace  "), "lots of space");
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("   "), "");
    }

    #[test]
    fn file_names_and_email_shapes_are_stable() {
        // A period only becomes "point" between two digits; in a file name or
        // an email address it is a word break.
        assert_eq!(normalize("Open main.rs now."), "open main rs now");
        assert_eq!(
            normalize("anastasia.kowalski@example.com"),
            "anastasia kowalski example com"
        );
        assert_eq!(
            normalize("Open main dot rs now."),
            "open main dot rs now"
        );
    }
}
