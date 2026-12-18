//! The one text normalization function that every model and the reference
//! transcript are passed through before words are compared.
//!
//! Rules, in order:
//!
//! 1. Lowercase everything.
//! 2. Punctuation is either dropped, turned into a word, or a word break:
//!    - An apostrophe between two letters is removed (`don't` -> `dont`).
//!    - A comma between two digits is removed (`1,000` -> `1000`).
//!    - A period between two digits becomes `point` (`3.5` -> `3 point 5`).
//!    - A period between letters becomes `dot` (`main.rs` -> `main dot rs`).
//!    - `@` becomes `at`, `%` becomes `percent`, `/` becomes `slash`,
//!      `&` becomes `and`; a currency sign in front of a number moves behind
//!      it (`$41,500` -> `41500 dollars`, `$5 million` -> `5000000 dollars`).
//!    - Any other punctuation is a word break (`well-known` -> `well known`,
//!      `9:45` -> `9 45`).
//! 3. A small table replaces spoken forms and abbreviations
//!    (`mr` -> `mister`, `dr` -> `doctor`, `ok` -> `okay`, `e mail` -> `email`).
//! 4. Ordinal suffixes are dropped (`21st` -> `21`), and ordinal words after a
//!    tens or scale word become numbers (`twenty first` -> `21`).
//! 5. Number words become digits (`twenty one` -> `21`,
//!    `one hundred and five` -> `105`, `ten million` -> `10000000`), but words
//!    that are separate numbers stay separate (`seven thirty` -> `7 30` so it
//!    matches `7:30`, and `one two three` -> `1 2 3`). Two-digit groups in a
//!    row join into a year (`twenty twenty six` -> `2026`).
//! 6. Whitespace collapses to single spaces and is trimmed.

/// Normalize text before word error rate comparison.
pub fn normalize(text: &str) -> String {
    let tokens = tokenize(text);
    let tokens = expand_abbreviations(tokens);
    let tokens = join_split_words(tokens);
    let tokens = remove_ordinal_suffixes(tokens);
    let tokens = normalize_numbers(&tokens);
    tokens.join(" ")
}

fn currency_word(c: char) -> Option<&'static str> {
    match c {
        '$' => Some("dollars"),
        '\u{a3}' => Some("pounds"), // £
        '\u{20ac}' => Some("euros"), // €
        _ => None,
    }
}

/// Step 1 and 2: lowercase, punctuation, symbols and word breaks.
fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next = chars.get(i + 1).copied();

        if c.is_alphanumeric() {
            for lower in c.to_lowercase() {
                cur.push(lower);
            }
            i += 1;
            continue;
        }

        // Currency sign in front of a number: "$41,500" -> "41500 dollars",
        // "$5 million" -> "5 million dollars".
        if let Some(unit) = currency_word(c) {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j].is_ascii_digit() {
                flush(&mut tokens, &mut cur);
                let after = read_number(&chars, j, &mut tokens);
                let (word, word_end) = read_word(&chars, after);
                if is_scale_word(&word) {
                    tokens.push(word);
                    tokens.push(unit.to_string());
                    i = word_end;
                } else {
                    tokens.push(unit.to_string());
                    i = after;
                }
                continue;
            }
            flush(&mut tokens, &mut cur);
            i += 1;
            continue;
        }

        let between_alnum = matches!(prev, Some(p) if p.is_alphanumeric())
            && matches!(next, Some(n) if n.is_alphanumeric());
        let between_digits = matches!(prev, Some(p) if p.is_ascii_digit())
            && matches!(next, Some(n) if n.is_ascii_digit());

        match c {
            // Contraction / possessive: join, do not break the word.
            '\'' | '\u{2019}' if between_alnum => {}

            // Thousands separator: join the digits.
            ',' if between_digits => {}

            // Decimal point: 3.5 -> "3 point 5".
            '.' if between_digits => {
                flush(&mut tokens, &mut cur);
                tokens.push("point".to_string());
            }

            // Name separator: main.rs -> "main dot rs".
            '.' if between_alnum => {
                flush(&mut tokens, &mut cur);
                tokens.push("dot".to_string());
            }

            '@' => {
                flush(&mut tokens, &mut cur);
                tokens.push("at".to_string());
            }

            '%' => {
                flush(&mut tokens, &mut cur);
                tokens.push("percent".to_string());
            }

            '&' => {
                flush(&mut tokens, &mut cur);
                tokens.push("and".to_string());
            }

            '/' => {
                flush(&mut tokens, &mut cur);
                tokens.push("slash".to_string());
            }

            // Everything else is a word break.
            _ => flush(&mut tokens, &mut cur),
        }

        i += 1;
    }

    flush(&mut tokens, &mut cur);
    tokens
}

fn flush(tokens: &mut Vec<String>, cur: &mut String) {
    if !cur.is_empty() {
        tokens.push(std::mem::take(cur));
    }
}

/// Read a number that starts at `start` (a digit): digits, comma thousands
/// separators and a decimal point. Returns the index after the number.
fn read_number(chars: &[char], start: usize, tokens: &mut Vec<String>) -> usize {
    let mut j = start;
    let mut cur = String::new();

    while j < chars.len() {
        let c = chars[j];
        if c.is_ascii_digit() {
            cur.push(c);
            j += 1;
        } else if c == ','
            && j > start
            && chars[j - 1].is_ascii_digit()
            && matches!(chars.get(j + 1), Some(n) if n.is_ascii_digit())
        {
            j += 1; // thousands separator
        } else if c == '.'
            && !cur.is_empty()
            && matches!(chars.get(j + 1), Some(n) if n.is_ascii_digit())
        {
            tokens.push(std::mem::take(&mut cur));
            tokens.push("point".to_string());
            j += 1;
        } else {
            break;
        }
    }

    if !cur.is_empty() {
        tokens.push(cur);
    }
    j
}

/// Read the word that starts after `start` (skipping spaces). Returns the
/// lowercased word and the index just after it.
fn read_word(chars: &[char], start: usize) -> (String, usize) {
    let mut j = start;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    let mut word = String::new();
    while j < chars.len() && chars[j].is_alphanumeric() {
        for lower in chars[j].to_lowercase() {
            word.push(lower);
        }
        j += 1;
    }
    (word, j)
}

/// Step 3: spoken forms of common abbreviations.
fn expand_abbreviations(tokens: Vec<String>) -> Vec<String> {
    tokens
        .into_iter()
        .map(|t| {
            let replacement = match t.as_str() {
                "mr" => "mister",
                "mrs" => "missus",
                "ms" => "miss",
                "dr" => "doctor",
                "jr" => "junior",
                "sr" => "senior",
                "vs" => "versus",
                "etc" => "etcetera",
                "ok" => "okay",
                _ => return t,
            };
            replacement.to_string()
        })
        .collect()
}

/// Step 3b: spellings that differ only in spacing ("e mail" -> "email").
fn join_split_words(tokens: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        let next = tokens.get(i + 1).map(|s| s.as_str());
        let joined = match (word, next) {
            ("e", Some("mail")) => Some("email"),
            _ => None,
        };
        if let Some(joined) = joined {
            out.push(joined.to_string());
            i += 2;
        } else {
            out.push(tokens[i].clone());
            i += 1;
        }
    }
    out
}

/// Step 4a: drop the suffix of written ordinals ("21st" -> "21").
fn remove_ordinal_suffixes(tokens: Vec<String>) -> Vec<String> {
    tokens
        .into_iter()
        .map(|t| {
            let bytes = t.as_bytes();
            if bytes.len() > 2 {
                let stem = &t[..t.len() - 2];
                let suffix = &t[t.len() - 2..];
                if !stem.is_empty()
                    && stem.bytes().all(|b| b.is_ascii_digit())
                    && matches!(suffix, "st" | "nd" | "rd" | "th")
                {
                    return stem.to_string();
                }
            }
            t
        })
        .collect()
}

/// Ordinal words that can finish a number ("twenty first" -> "twenty one").
fn ordinal_to_cardinal(word: &str) -> Option<&'static str> {
    let cardinal = match word {
        "first" => "one",
        "second" => "two",
        "third" => "three",
        "fourth" => "four",
        "fifth" => "five",
        "sixth" => "six",
        "seventh" => "seven",
        "eighth" => "eight",
        "ninth" => "nine",
        "tenth" => "ten",
        "eleventh" => "eleven",
        "twelfth" => "twelve",
        "thirteenth" => "thirteen",
        "fourteenth" => "fourteen",
        "fifteenth" => "fifteen",
        "sixteenth" => "sixteen",
        "seventeenth" => "seventeen",
        "eighteenth" => "eighteen",
        "nineteenth" => "nineteen",
        "twentieth" => "twenty",
        "thirtieth" => "thirty",
        "fortieth" => "forty",
        "fiftieth" => "fifty",
        "sixtieth" => "sixty",
        "seventieth" => "seventy",
        "eightieth" => "eighty",
        "ninetieth" => "ninety",
        "hundredth" => "hundred",
        "thousandth" => "thousand",
        "millionth" => "million",
        _ => return None,
    };
    Some(cardinal)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// zero .. nine
    Unit,
    /// ten .. nineteen
    Teen,
    /// twenty .. ninety (multiples of ten)
    Tens,
    /// hundred, thousand, million
    Scale,
    /// a token that was already written in digits
    Digit,
}

/// A number word and its value.
fn number_word(word: &str) -> Option<(Kind, u64)> {
    let (kind, value) = match word {
        "zero" => (Kind::Unit, 0),
        "one" => (Kind::Unit, 1),
        "two" => (Kind::Unit, 2),
        "three" => (Kind::Unit, 3),
        "four" => (Kind::Unit, 4),
        "five" => (Kind::Unit, 5),
        "six" => (Kind::Unit, 6),
        "seven" => (Kind::Unit, 7),
        "eight" => (Kind::Unit, 8),
        "nine" => (Kind::Unit, 9),
        "ten" => (Kind::Teen, 10),
        "eleven" => (Kind::Teen, 11),
        "twelve" => (Kind::Teen, 12),
        "thirteen" => (Kind::Teen, 13),
        "fourteen" => (Kind::Teen, 14),
        "fifteen" => (Kind::Teen, 15),
        "sixteen" => (Kind::Teen, 16),
        "seventeen" => (Kind::Teen, 17),
        "eighteen" => (Kind::Teen, 18),
        "nineteen" => (Kind::Teen, 19),
        "twenty" => (Kind::Tens, 20),
        "thirty" => (Kind::Tens, 30),
        "forty" => (Kind::Tens, 40),
        "fifty" => (Kind::Tens, 50),
        "sixty" => (Kind::Tens, 60),
        "seventy" => (Kind::Tens, 70),
        "eighty" => (Kind::Tens, 80),
        "ninety" => (Kind::Tens, 90),
        "hundred" => (Kind::Scale, 100),
        "thousand" => (Kind::Scale, 1_000),
        "million" => (Kind::Scale, 1_000_000),
        _ => return None,
    };
    Some((kind, value))
}

fn is_scale_word(word: &str) -> bool {
    matches!(number_word(word), Some((Kind::Scale, _)))
}

fn is_digits(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())
}

fn is_number_token(word: &str) -> bool {
    is_digits(word) || number_word(word).is_some()
}

/// Parse one run of number tokens (words and/or digit strings) into numbers.
///
/// Only grammatically joined words form one number (`twenty one` -> 21,
/// `one hundred and five` -> 105, `ten million` -> 10000000). Separate spoken
/// numbers stay separate (`seven thirty` -> 7, 30; `one two three` -> 1, 2, 3),
/// and a row of two-digit groups joins into a year (`twenty twenty six` ->
/// 2026, `nineteen eighty four` -> 1984).
fn parse_run(run: &[String]) -> Option<Vec<u64>> {
    if run.is_empty() {
        return None;
    }

    let mut out: Vec<u64> = Vec::new();
    let mut total: u64 = 0;
    let mut current: u64 = 0;
    let mut has_current = false;
    let mut prev: Option<Kind> = None;

    for raw in run {
        let (kind, value) = if is_digits(raw) {
            (Kind::Digit, raw.parse::<u64>().ok()?)
        } else {
            number_word(raw)?
        };

        match kind {
            Kind::Digit => {
                if has_current {
                    out.push(total + current);
                    total = 0;
                }
                current = value;
                has_current = true;
            }
            Kind::Scale => {
                // A scale word multiplies what is pending ("one hundred"),
                // or stands for one of itself ("hundred").
                let base = if has_current { current } else { 1 };
                if value == 100 {
                    current = base * 100;
                    has_current = true;
                } else {
                    total += base * value;
                    current = 0;
                    has_current = false;
                }
            }
            Kind::Tens => match prev {
                // Year style: "nineteen eighty (four)" -> 1980 (1984).
                Some(Kind::Teen) if has_current => {
                    current = current * 100 + value;
                }
                // Continues a scaled number: "two thousand twenty" -> 2020.
                Some(Kind::Scale) if has_current || total > 0 => {
                    current += value;
                    has_current = true;
                }
                // Otherwise this is a separate number: "seven thirty" -> 7, 30.
                _ => {
                    if has_current {
                        out.push(total + current);
                        total = 0;
                    }
                    current = value;
                    has_current = true;
                }
            },
            Kind::Unit | Kind::Teen => match prev {
                // "twenty one" -> 21, "one hundred five" -> 105.
                Some(Kind::Tens) | Some(Kind::Scale) if has_current => {
                    current += value;
                }
                // Otherwise a separate number: "one two three" -> 1, 2, 3.
                _ => {
                    if has_current {
                        out.push(total + current);
                        total = 0;
                    }
                    current = value;
                    has_current = true;
                }
            },
        }

        prev = Some(kind);
    }

    if has_current || total > 0 {
        out.push(total + current);
    }

    if out.is_empty() {
        return None;
    }

    // A row of two-digit groups is a year: "twenty twenty six" -> 2026.
    if out.len() >= 2 && out.len() <= 3 && out.iter().all(|v| (10..=99).contains(v)) {
        let mut joined: u64 = 0;
        for value in &out {
            joined = joined * 100 + value;
        }
        return Some(vec![joined]);
    }

    Some(out)
}

/// Steps 4b and 5: replace runs of number tokens with digits.
fn normalize_numbers(tokens: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut i = 0;

    while i < tokens.len() {
        if !is_number_token(&tokens[i]) {
            out.push(tokens[i].clone());
            i += 1;
            continue;
        }

        let mut run: Vec<String> = Vec::new();
        let mut last_kind: Option<Kind> = None;
        let mut has_scale = false;
        let mut j = i;

        while j < tokens.len() {
            let word = tokens[j].as_str();

            if is_digits(word) {
                run.push(word.to_string());
                last_kind = Some(Kind::Digit);
                j += 1;
                continue;
            }

            if let Some((kind, _)) = number_word(word) {
                if kind == Kind::Scale {
                    has_scale = true;
                }
                run.push(word.to_string());
                last_kind = Some(kind);
                j += 1;
                continue;
            }

            // Ordinal words only finish a number after a tens or scale word
            // ("twenty first" -> 21), so "one second" stays "1 second".
            if let Some(cardinal) = ordinal_to_cardinal(word) {
                let finishes_number = matches!(last_kind, Some(Kind::Tens) | Some(Kind::Scale));
                if finishes_number && !run.is_empty() {
                    if let Some((kind, _)) = number_word(cardinal) {
                        if kind == Kind::Scale {
                            has_scale = true;
                        }
                        last_kind = Some(kind);
                    }
                    run.push(cardinal.to_string());
                    j += 1;
                    continue;
                }
                break;
            }

            // "between two and three" keeps its "and"; "one hundred and five"
            // loses it, because a scale word is already in the number.
            if word == "and"
                && has_scale
                && !run.is_empty()
                && j + 1 < tokens.len()
                && is_number_token(&tokens[j + 1])
            {
                j += 1;
                continue;
            }

            break;
        }

        match parse_run(&run) {
            Some(values) => out.extend(values.iter().map(|v| v.to_string())),
            None => out.extend(run),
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
        assert_eq!(normalize("50% off"), "50 percent off");
        assert_eq!(normalize("rock & roll"), "rock and roll");
    }

    #[test]
    fn thousands_separator_is_removed() {
        assert_eq!(normalize("It costs 1,000 dollars."), "it costs 1000 dollars");
        assert_eq!(normalize("41,500"), "41500");
    }

    #[test]
    fn currency_moves_behind_the_number() {
        assert_eq!(normalize("$41,500"), "41500 dollars");
        assert_eq!(normalize("41,500 dollars"), "41500 dollars");
        assert_eq!(normalize("12 percent"), normalize("12%"));
        assert_eq!(normalize("$5"), "5 dollars");
        assert_eq!(normalize("\u{20ac}10"), "10 euros");
    }

    #[test]
    fn millions_match_whether_written_as_words_or_digits() {
        assert_eq!(normalize("ten million people"), normalize("10 million people"));
        assert_eq!(normalize("ten million people"), "10000000 people");
        assert_eq!(normalize("five million dollars"), normalize("$5 million"));
        assert_eq!(normalize("five million dollars"), "5000000 dollars");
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
    fn years_join_and_times_stay_split() {
        assert_eq!(normalize("in twenty twenty six"), normalize("in 2026"));
        assert_eq!(normalize("in twenty twenty six"), "in 2026");
        assert_eq!(normalize("nineteen eighty four"), "1984");
    }

    #[test]
    fn and_between_separate_numbers_is_kept() {
        assert_eq!(
            normalize("between two and three days"),
            normalize("between 2 and 3 days")
        );
        assert_eq!(normalize("between two and three days"), "between 2 and 3 days");
        // A scale word in the number still swallows the "and".
        assert_eq!(normalize("one hundred and five"), "105");
        assert_eq!(normalize("two thousand and twenty five"), "2025");
    }

    #[test]
    fn ordinals_become_plain_numbers() {
        assert_eq!(
            normalize("the twenty first of may"),
            normalize("the 21st of May")
        );
        assert_eq!(normalize("the twenty first of may"), "the 21 of may");
        assert_eq!(normalize("the 3rd of June"), "the 3 of june");
        // "one second" is a unit of time, not an ordinal.
        assert_eq!(normalize("wait one second"), "wait 1 second");
    }

    #[test]
    fn okay_and_email_match_their_spellings() {
        assert_eq!(normalize("okay"), normalize("OK"));
        assert_eq!(normalize("okay"), "okay");
        assert_eq!(normalize("e mail"), normalize("email"));
        assert_eq!(normalize("e mail"), "email");
    }

    #[test]
    fn separate_numbers_stay_separate() {
        // "seven thirty" is 7:30, not 37.
        assert_eq!(normalize("at seven thirty"), "at 7 30");
        assert_eq!(normalize("at 7:30"), "at 7 30");
        // "one two three" is a list of digits, not 6.
        assert_eq!(normalize("one two three"), "1 2 3");
        assert_eq!(normalize("1 2 3"), "1 2 3");
        // But a real compound number still joins.
        assert_eq!(normalize("twenty one"), "21");
        assert_eq!(normalize("nine forty five"), "9 45");
        assert_eq!(normalize("at 9:45"), "at 9 45");
        // Two separate digits are not a year.
        assert_eq!(normalize("2 3"), "2 3");
        assert_eq!(normalize("23"), "23");
    }

    #[test]
    fn abbreviations_match_spoken_forms() {
        assert_eq!(normalize("Mr. Smith"), normalize("mister smith"));
        assert_eq!(normalize("Dr. Mensah"), normalize("Doctor Mensah"));
        assert_eq!(normalize("Mrs. Jones"), normalize("missus jones"));
        assert_eq!(normalize("Ms. Lee"), normalize("miss lee"));
        assert_eq!(normalize("Mr. Smith"), "mister smith");
    }

    #[test]
    fn names_and_emails_match_spoken_forms() {
        assert_eq!(normalize("main.rs"), normalize("main dot rs"));
        assert_eq!(normalize("main.rs"), "main dot rs");
        assert_eq!(
            normalize("anastasia.kowalski@example.com"),
            normalize("anastasia dot kowalski at example dot com")
        );
        assert_eq!(
            normalize("feature/hotkey-paste"),
            normalize("feature slash hotkey paste")
        );
        assert_eq!(normalize("Open main.rs now."), "open main dot rs now");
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
}
