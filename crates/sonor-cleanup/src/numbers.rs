//! Turns spoken number words into digits: "fifty three" becomes "53" and
//! "seven thirty pm" becomes "7:30 pm".
//!
//! PORTED FROM peel-listen-1 (`peel_listen.py`, function `to_digits` and its
//! helpers and word lists):
//!   source:  https://huggingface.co/BananaPeelLabs/peel-listen-1
//!   revision: 53107e98fa259856a11193e615781767f2d0a968
//!   license: Apache License, Version 2.0
//!            (http://www.apache.org/licenses/LICENSE-2.0)
//!   copyright: the peel-listen-1 authors (BananaPeelLabs)
//!
//! CHANGED for Sonor: rewritten in Rust, and the text is processed line by
//! line so line breaks and Windows line endings are kept. The conversion
//! rules themselves are unchanged. Sonor is distributed under the MIT license;
//! this file remains under the Apache License, Version 2.0.

use std::collections::HashSet;

/// Characters that can end a word; a number never runs on past them.
const TRAILING: &[char] = &['.', ',', '?', '!'];

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];

const ONES_TEN: [&str; 10] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];

const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

const PLACE_WORDS: [&str; 19] = [
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
];

const TENS_ORDINALS: [&str; 8] = [
    "twentieth",
    "thirtieth",
    "fortieth",
    "fiftieth",
    "sixtieth",
    "seventieth",
    "eightieth",
    "ninetieth",
];

const DECADE_WORDS: [&str; 8] = [
    "twenties",
    "thirties",
    "forties",
    "fifties",
    "sixties",
    "seventies",
    "eighties",
    "nineties",
];

const SCALES: [(&str, i64); 3] = [
    ("thousand", 1_000),
    ("million", 1_000_000),
    ("billion", 1_000_000_000),
];

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

const UNITS: [&str; 30] = [
    "seconds",
    "minutes",
    "hours",
    "degrees",
    "miles",
    "kilometers",
    "meters",
    "feet",
    "inches",
    "pounds",
    "ounces",
    "grams",
    "kilograms",
    "cups",
    "tablespoons",
    "teaspoons",
    "liters",
    "litres",
    "gallons",
    "quarts",
    "pints",
    "megabytes",
    "gigabytes",
    "minute",
    "hour",
    "second",
    "cents",
    "degree",
    "percent",
    "dollars",
];

const CLOCK: [&str; 3] = ["am", "pm", "o'clock"];

const BEFORE_TIME: [&str; 13] = [
    "at", "for", "to", "by", "until", "till", "from", "around", "about", "before", "after", "it's",
    "is",
];

const LABELS: [&str; 12] = [
    "number", "chapter", "episode", "season", "page", "room", "channel", "level", "step", "volume",
    "route", "highway",
];

const MATH: [&str; 5] = ["plus", "minus", "times", "divided", "multiplied"];

const LINKS: [&str; 11] = [
    "and",
    "or",
    "to",
    "by",
    "plus",
    "minus",
    "times",
    "over",
    "than",
    "divided by",
    "multiplied by",
];

const NAMES: [&str; 4] = ["pilots", "niners", "something", "somethings"];

fn value(word: &str) -> Option<i64> {
    if let Some(pos) = ONES.iter().position(|w| *w == word) {
        return Some(pos as i64);
    }
    TENS.iter()
        .position(|w| *w == word)
        .map(|pos| 20 + 10 * pos as i64)
}

fn scale_value(word: &str) -> Option<i64> {
    SCALES
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, scale)| *scale)
}

fn place_value(word: &str) -> Option<i64> {
    if let Some(pos) = PLACE_WORDS.iter().position(|w| *w == word) {
        return Some((pos + 1) as i64);
    }
    TENS_ORDINALS
        .iter()
        .position(|w| *w == word)
        .map(|pos| 20 + 10 * pos as i64)
}

fn decade_value(word: &str) -> Option<i64> {
    DECADE_WORDS
        .iter()
        .position(|w| *w == word)
        .map(|pos| 20 + 10 * pos as i64)
}

/// Write numbers the way people type them.
///
/// Numbers under ten stay words unless a unit, a time, or another number
/// beside them calls for digits.
pub fn to_digits(text: &str) -> String {
    to_digits_keeping(text, &[])
}

/// Like [`to_digits`], and `keep` lists phrases to leave as they are, such as
/// `["Ocean's Eleven"]`.
pub fn to_digits_keeping(text: &str, keep: &[&str]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        // Keep Windows line endings intact.
        let (line, has_cr) = match raw_line.strip_suffix('\r') {
            Some(stripped) => (stripped, true),
            None => (raw_line, false),
        };
        let converted = convert_line(line, keep);
        if has_cr {
            lines.push(format!("{converted}\r"));
        } else {
            lines.push(converted);
        }
    }
    lines.join("\n")
}

/// One line: words split on whitespace, each split into the word and the
/// punctuation that follows it.
fn convert_line(line: &str, keep: &[&str]) -> String {
    let parts: Vec<(String, String)> = line
        .split_whitespace()
        .map(|token| {
            let core_len = token.trim_end_matches(TRAILING).len();
            (token[..core_len].to_string(), token[core_len..].to_string())
        })
        .collect();
    let n = parts.len();
    if n == 0 {
        return String::new();
    }

    let mut w: Vec<String> = parts.iter().map(|(core, _)| core.to_lowercase()).collect();
    w.resize(n + 4, String::new());
    let mut end: Vec<bool> = parts.iter().map(|(_, tail)| !tail.is_empty()).collect();
    end.resize(n + 4, true);

    let mut kept: HashSet<usize> = HashSet::new();
    for phrase in keep {
        let words: Vec<String> = phrase
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .collect();
        if words.is_empty() {
            continue;
        }
        for i in 0..n {
            if i + words.len() <= n && (0..words.len()).all(|k| w[i + k] == words[k]) {
                for k in 0..words.len() {
                    kept.insert(i + k);
                }
            }
        }
    }

    // [text, first word, next word, sure]
    struct Found {
        text: String,
        first: usize,
        next: usize,
        sure: Option<bool>,
    }

    let mut found: Vec<Found> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let got = if kept.contains(&i) {
            None
        } else {
            find(&parts, &mut w, &end, i)
        };
        match got {
            Some((text, next, sure)) => found.push(Found {
                text,
                first: i,
                next,
                sure,
            }),
            None => found.push(Found {
                text: parts[i].0.clone(),
                first: i,
                next: i + 1,
                sure: None,
            }),
        }
        i = match found.last() {
            Some(last) => last.next,
            None => i + 1,
        };
    }

    // "five or fifteen" should not become "five or 15": an unsure number next
    // to a sure one through "or", "to", a unit, ... becomes sure as well.
    let numbers: Vec<usize> = found
        .iter()
        .enumerate()
        .filter(|(_, f)| f.sure.is_some())
        .map(|(idx, _)| idx)
        .collect();

    for pass in 0..2 {
        let order: Vec<usize> = if pass == 0 {
            numbers.clone()
        } else {
            numbers.iter().rev().cloned().collect()
        };
        for pair in order.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (first, last) = if found[a].first < found[b].first {
                (a, b)
            } else {
                (b, a)
            };
            let from = found[first].next;
            let to = found[last].first;
            let between: Vec<&str> = if from <= to {
                w[from..to].iter().map(|s| s.as_str()).collect()
            } else {
                Vec::new()
            };
            let joined = between.join(" ");
            let linked = LINKS.contains(&joined.as_str())
                || (!between.is_empty()
                    && UNITS.contains(&between[0])
                    && (between.len() == 1 || (between.len() == 2 && between[1] == "and")));
            let window_start = from.saturating_sub(1);
            let any_end = window_start < to
                && end[window_start..to].iter().any(|e| *e);
            if found[a].sure == Some(true)
                && found[b].sure == Some(false)
                && linked
                && !any_end
            {
                found[b].sure = Some(true);
            }
        }
    }

    let mut out_parts: Vec<String> = Vec::with_capacity(found.len());
    for f in &found {
        let body = if f.sure == Some(false) {
            parts[f.first..f.next]
                .iter()
                .map(|(core, _)| core.clone())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            f.text.clone()
        };
        let tail = if f.next >= 1 && f.next <= n {
            parts[f.next - 1].1.clone()
        } else {
            String::new()
        };
        out_parts.push(format!("{}{}", body, tail));
    }
    out_parts.join(" ")
}

/// The word after word `j`, or "" when word `j - 1` ended a clause.
fn follows<'a>(w: &'a [String], end: &[bool], j: usize) -> &'a str {
    if j == 0 || end[j - 1] {
        ""
    } else {
        w[j].as_str()
    }
}

/// 0 to 99.
fn small(w: &[String], end: &[bool], i: usize) -> Option<(i64, usize)> {
    let v = value(&w[i])?;
    if v >= 20 {
        let next = value(follows(w, end, i + 1)).unwrap_or(0);
        if next > 0 && next < 10 {
            return Some((v + next, i + 2));
        }
    }
    Some((v, i + 1))
}

/// The small number that continues one ending before `j`, with or without "and".
fn after(w: &[String], end: &[bool], j: usize) -> Option<(i64, usize)> {
    let a = if follows(w, end, j) == "and" && !end[j] {
        j + 1
    } else {
        j
    };
    let more = if end[j - 1] { None } else { small(w, end, a) };
    match more {
        Some((v, k)) if v != 0 && follows(w, end, k) != "hundred" => Some((v, k)),
        _ => None,
    }
}

fn number(w: &[String], end: &[bool], i: usize) -> Option<(i64, usize)> {
    let mut total: i64 = 0;
    let mut j = i;
    let mut limit: i64 = 1_000_000_000_000;
    loop {
        let mut part = if j == i || !end[j - 1] {
            small(w, end, j)
        } else {
            None
        };
        if j > i && part.is_none() && follows(w, end, j) == "and" && !end[j] {
            part = small(w, end, j + 1);
            if let Some((_, k)) = part {
                if follows(w, end, k) == "hundred" {
                    part = None;
                }
            }
        }
        let (mut v, mut k) = match part {
            Some(part) => part,
            None => {
                return if j > i { Some((total, j)) } else { None };
            }
        };
        if v != 0 && follows(w, end, k) == "hundred" {
            v *= 100;
            k += 1;
            if let Some((more, more_end)) = after(w, end, k) {
                v += more;
                k = more_end;
            }
        }
        let scale = scale_value(follows(w, end, k)).unwrap_or(0);
        if v != 0 && scale > 0 && scale < limit {
            total += v * scale;
            j = k + 1;
            limit = scale;
            continue;
        }
        return if v < limit && (v != 0 || total == 0) {
            Some((total + v, k))
        } else {
            Some((total, j))
        };
    }
}

fn write_number(v: i64) -> String {
    for (name, scale) in [("billion", 1_000_000_000i64), ("million", 1_000_000i64)] {
        if v >= scale && v % scale == 0 {
            return format!("{} {}", v / scale, name);
        }
    }
    if v >= 10_000 {
        let digits = v.to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3);
        let len = digits.len();
        for (idx, ch) in digits.chars().enumerate() {
            if idx > 0 && (len - idx) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    } else {
        v.to_string()
    }
}

fn place_number(v: i64) -> String {
    let last_two = v % 100;
    let suffix = if (11..=13).contains(&last_two) {
        "th"
    } else {
        match v % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{}{}", v, suffix)
}

/// Whatever starts at word `i`: (text, next word, sure).
///
/// When `sure` is `None` the words are left as they are; when it is
/// `Some(false)` a neighbour may still turn them into digits.
fn find(
    parts: &[(String, String)],
    w: &mut [String],
    end: &[bool],
    i: usize,
) -> Option<(String, usize, Option<bool>)> {
    let before: String = if i == 0 || end[i - 1] {
        String::new()
    } else {
        w[i - 1].clone()
    };
    let dated = MONTHS.contains(&before.as_str())
        || (before == "the"
            && place_value(&w[i]).is_some()
            && follows(w, end, i + 1) == "of"
            && MONTHS.contains(&w[i + 2].as_str()));

    if let Some(place) = place_value(&w[i]) {
        if dated || place >= 10 {
            return Some((place_number(place), i + 1, Some(true)));
        }
    }

    if TENS.contains(&w[i].as_str()) {
        if let Some(following) = place_value(follows(w, end, i + 1)) {
            if following > 0 && following < 10 {
                let allowed = w[i + 1] != "second"
                    || MONTHS.contains(&before.as_str())
                    || (before == "the" && (end[i + 1] || w[i + 2] == "of"));
                if allowed {
                    let v = value(&w[i]).unwrap_or(0) + following;
                    return Some((place_number(v), i + 2, Some(true)));
                }
            }
        }
    }

    let mut run = i;
    while ONES_TEN.contains(&w[run].as_str()) || (run > i && w[run] == "oh") {
        run += 1;
        if end[run - 1] {
            break;
        }
    }
    let said: Vec<i64> = w[i..run]
        .iter()
        .map(|x| {
            if x == "oh" {
                0
            } else {
                value(x).unwrap_or(0)
            }
        })
        .collect();
    let sums =
        MATH.contains(&before.as_str()) || (before == "by" && i > 1 && MATH.contains(&w[i - 2].as_str()));
    let sequential = said.len() > 3
        && said != (said[0]..said[0] + said.len() as i64).collect::<Vec<i64>>();
    if said.len() > 2
        && (said == vec![9, 1, 1]
            || UNITS.contains(&follows(w, end, run))
            || sequential)
    {
        let text: String = said.iter().map(|v| v.to_string()).collect();
        return Some((text, run, Some(true)));
    }

    let few = w[i] == "a"
        && (follows(w, end, i + 1) == "hundred" || scale_value(follows(w, end, i + 1)).is_some());
    if few {
        w[i] = "one".to_string();
    }
    let got = number(w, end, i);
    if few {
        w[i] = "a".to_string();
    }
    let (mut v, mut j) = got?;

    let mut nxt: &str = follows(w, end, j);
    let mut two: Option<(i64, usize)> = if end[j - 1] { None } else { small(w, end, j) };
    if w[j] == "oh"
        && !end[j - 1]
        && !end[j]
        && value(&w[j + 1]).is_some_and(|x| x > 0 && x < 10)
    {
        two = Some((value(&w[j + 1]).unwrap_or(0), j + 2));
    }

    if (17..=20).contains(&v) && j == i + 1 {
        if let Some(decade) = decade_value(nxt) {
            return Some((format!("{}{}s", v, decade), j + 1, Some(true)));
        }
    }
    if (11..=20).contains(&v) && nxt == "hundreds" {
        return Some((format!("{}00s", v), j + 1, Some(true)));
    }

    if let Some((two_v, two_end)) = two {
        if j == i + 1
            && (two_v >= 10 || w[j] == "oh")
            && value(follows(w, end, two_end)).is_none()
        {
            let clock = CLOCK.contains(&follows(w, end, two_end));
            let measured = UNITS.contains(&follows(w, end, two_end));
            if (1..=12).contains(&v)
                && two_v < 60
                && (clock || (BEFORE_TIME.contains(&before.as_str()) && !(measured || sums)))
            {
                return Some((format!("{}:{:02}", v, two_v), two_end, Some(true)));
            }
            if (1..=9).contains(&v)
                && (measured || sums || MATH.contains(&follows(w, end, two_end)))
            {
                // "one seventy eight meters" is 178
                v = v * 100 + two_v;
                j = two_end;
                two = None;
                nxt = follows(w, end, j);
            } else if (17..=20).contains(&v) && !measured {
                return Some((format!("{}{:02}", v, two_v), two_end, Some(true)));
            }
        }
    }

    if two.is_some() || NAMES.contains(&nxt) {
        // "three fifty" could mean many things, so leave the words.
        let mut jj = j;
        let mut t = two;
        while let Some((_, te)) = t {
            jj = te;
            t = if end[jj - 1] { None } else { small(w, end, jj) };
        }
        let text = parts[i..jj]
            .iter()
            .map(|(core, _)| core.clone())
            .collect::<Vec<_>>()
            .join(" ");
        return Some((text, jj, None));
    }

    let mut out = write_number(v);
    let mut sure = v >= 10
        || LABELS.contains(&before.as_str())
        || CLOCK.contains(&nxt)
        || (UNITS.contains(&nxt) && v != 1);

    if (nxt == "point" || nxt == "dot") && !end[j] {
        let mut k = j + 1;
        let mut tail = String::new();
        while ONES_TEN.contains(&w[k].as_str()) || w[k] == "oh" {
            if w[k] == "oh" {
                tail.push('0');
            } else {
                tail.push_str(&value(&w[k]).unwrap_or(0).to_string());
            }
            k += 1;
            if end[k - 1] {
                break;
            }
        }
        if tail.is_empty() {
            if let Some((sv, se)) = small(w, end, k) {
                tail = sv.to_string();
                k = se;
            }
        }
        if !tail.is_empty() {
            out = format!("{}.{}", out, tail);
            j = k;
            sure = true;
            if scale_value(follows(w, end, j)).is_some() {
                out = format!("{} {}", out, w[j]);
                j += 1;
            }
        }
    }

    if follows(w, end, j) == "percent" {
        return Some((format!("{}%", out), j + 1, Some(true)));
    }

    if follows(w, end, j) == "dollars" || follows(w, end, j) == "dollar" {
        j += 1;
        if let Some((more_v, more_end)) = after(w, end, j) {
            let after_more = follows(w, end, more_end);
            let plain_amount = !out.is_empty()
                && out.chars().all(|c| c.is_ascii_digit() || c == ',');
            if (after_more == "cents" || after_more == "cent") && plain_amount {
                return Some((format!("${}.{:02}", out, more_v), more_end + 1, Some(true)));
            }
        }
        return Some((format!("${}", out), j, Some(true)));
    }

    if few && j == i + 2 {
        return Some((
            format!("{} {}", parts[i].0, parts[i + 1].0),
            j,
            None,
        ));
    }

    Some((out, j, Some(sure)))
}
