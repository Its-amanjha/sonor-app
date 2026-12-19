use sonor_cleanup::numbers::to_digits;

#[test]
fn the_examples_from_the_plan() {
    assert_eq!(to_digits("fifty three"), "53");
    assert_eq!(to_digits("seven thirty pm"), "7:30 pm");
    assert_eq!(to_digits("twenty twenty six"), "2026");
    assert_eq!(to_digits("one hundred and five"), "105");
    assert_eq!(to_digits("twelve percent"), "12%");
    assert_eq!(to_digits("three point five"), "3.5");
    assert_eq!(to_digits("no one knows"), "no one knows");
    assert_eq!(to_digits("one of them"), "one of them");
    assert_eq!(to_digits("Twenty One Pilots"), "Twenty One Pilots");
}

#[test]
fn matches_the_real_python_output() {
    let data = include_str!("data/number_pairs.tsv");
    let mut checked = 0usize;
    let mut mismatches: Vec<String> = Vec::new();

    for line in data.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut cols = line.splitn(2, '\t');
        let input = cols.next().unwrap_or("");
        let expected = cols.next().unwrap_or("");
        checked += 1;
        let got = to_digits(input);
        if got != expected {
            mismatches.push(format!("{:?}: got {:?}, python {:?}", input, got, expected));
        }
    }

    assert!(checked >= 40, "expected at least 40 pairs, got {}", checked);
    assert!(
        mismatches.is_empty(),
        "{} of {} sentences differ from the Python function:\n{}",
        mismatches.len(),
        checked,
        mismatches.join("\n")
    );
}

#[test]
fn text_with_digits_is_left_alone() {
    assert_eq!(to_digits("room 302 at 5pm"), "room 302 at 5pm");
    assert_eq!(to_digits("version 1.2.3"), "version 1.2.3");
}

#[test]
fn line_breaks_are_kept() {
    assert_eq!(to_digits("page twenty\nline two"), "page 20\nline two");
    assert_eq!(to_digits("page twenty\r\nline two"), "page 20\r\nline two");
    assert_eq!(to_digits("[Music]\npage twenty"), "[Music]\npage 20");
}

#[test]
fn empty_and_odd_input_do_not_panic() {
    assert_eq!(to_digits(""), "");
    assert_eq!(to_digits("   "), "");
    assert_eq!(to_digits("😀 नमस्ते İstanbul"), "😀 नमस्ते İstanbul");
    assert_eq!(to_digits("..."), "...");
}
