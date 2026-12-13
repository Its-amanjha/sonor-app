use sonor_cleanup::{CleanupProvider, RuleBasedProvider};

#[test]
fn test_rule_based_filler_stripping() {
    let provider = RuleBasedProvider::new();
    let raw = "Um, hello there, like, let's test this audio, uh, dictation.";
    let cleaned = provider.cleanup(raw).unwrap();
    assert_eq!(cleaned, "Hello there, let's test this audio, dictation.");
}

#[test]
fn um_and_uh_inside_words_are_untouched() {
    let provider = RuleBasedProvider::new();
    // Old code: "Send the docent to my nber" (deleted "um" inside document and number).
    let cleaned = provider.cleanup("Send the document to my number").unwrap();
    assert_eq!(cleaned, "Send the document to my number");
}

#[test]
fn umbrella_and_album_are_untouched() {
    let provider = RuleBasedProvider::new();
    // Old code: "Bring an brella and the alb".
    let cleaned = provider
        .cleanup("Bring an umbrella and the album")
        .unwrap();
    assert_eq!(cleaned, "Bring an umbrella and the album");
}

#[test]
fn leading_um_is_removed_and_next_word_is_capitalized() {
    let provider = RuleBasedProvider::new();
    let cleaned = provider.cleanup("Um, hello there").unwrap();
    assert_eq!(cleaned, "Hello there");
}

#[test]
fn standalone_uh_is_removed() {
    let provider = RuleBasedProvider::new();
    let cleaned = provider.cleanup("I think uh we should go").unwrap();
    assert_eq!(cleaned, "I think we should go");
}

#[test]
fn like_after_a_comma_only_is_kept() {
    let provider = RuleBasedProvider::new();
    // Old code: "I like, totally agree" lost "like,".
    let cleaned = provider.cleanup("I like, totally agree").unwrap();
    assert_eq!(cleaned, "I like, totally agree");
}

#[test]
fn like_set_off_by_two_commas_is_removed() {
    let provider = RuleBasedProvider::new();
    let cleaned = provider.cleanup("That is, like, the plan").unwrap();
    assert_eq!(cleaned, "That is, the plan");
}

#[test]
fn line_breaks_are_kept() {
    let provider = RuleBasedProvider::new();
    let raw = "Um, first line.\nSecond line, uh, here.\n\nFourth line.";
    let cleaned = provider.cleanup(raw).unwrap();
    assert_eq!(cleaned, "First line.\nSecond line, here.\n\nFourth line.");
}

#[test]
fn indentation_is_kept() {
    let provider = RuleBasedProvider::new();
    let raw = "- first item\n  - um, second item\n  - third item";
    let cleaned = provider.cleanup(raw).unwrap();
    assert_eq!(cleaned, "- first item\n  - second item\n  - third item");
}

#[test]
fn windows_line_endings_are_kept() {
    let provider = RuleBasedProvider::new();
    let raw = "Um, first.\r\nSecond, uh, line.";
    let cleaned = provider.cleanup(raw).unwrap();
    assert_eq!(cleaned, "First.\r\nSecond, line.");
}

#[test]
fn empty_and_whitespace_input_do_not_panic() {
    let provider = RuleBasedProvider::new();
    assert_eq!(provider.cleanup("").unwrap(), "");
    assert_eq!(provider.cleanup("   ").unwrap(), "   ");
    assert_eq!(provider.cleanup("um").unwrap(), "um");
}

#[test]
fn unicode_letters_before_the_first_word_survive() {
    let provider = RuleBasedProvider::new();
    let cleaned = provider.cleanup("İstanbul, um, is lovely").unwrap();
    assert_eq!(cleaned, "İstanbul, is lovely");
}

#[test]
fn ordinary_words_containing_um_uh_or_like_are_untouched() {
    let provider = RuleBasedProvider::new();
    let list = include_str!("data/common_words.txt");
    let mut checked = 0usize;
    let mut changed: Vec<String> = Vec::new();

    for word in list.split_whitespace() {
        checked += 1;
        let input = format!("a {} b", word);
        let expected = format!("A {} b", word);
        match provider.cleanup(&input) {
            Ok(got) if got == expected => {}
            Ok(got) => changed.push(format!("{}: {:?}", word, got)),
            Err(e) => changed.push(format!("{}: error {}", word, e)),
        }
    }

    assert!(
        checked >= 1000,
        "expected at least 1000 words, got {}",
        checked
    );
    assert!(
        changed.is_empty(),
        "cleanup changed {} ordinary words, first few: {:?}",
        changed.len(),
        &changed[..changed.len().min(10)]
    );
}

// --- Round 2: cases reported after testing the first fix ---

#[test]
fn filler_punctuation_ends_the_sentence_it_was_spoken_in() {
    let provider = RuleBasedProvider::new();
    assert_eq!(
        provider
            .cleanup("That is all, um. Next topic.")
            .unwrap(),
        "That is all. Next topic."
    );
    assert_eq!(
        provider.cleanup("Are you coming, uh?").unwrap(),
        "Are you coming?"
    );
}

#[test]
fn word_after_a_removed_filler_starts_a_new_sentence() {
    let provider = RuleBasedProvider::new();
    assert_eq!(
        provider.cleanup("Okay. Um, we should go.").unwrap(),
        "Okay. We should go."
    );
    assert_eq!(
        provider.cleanup("Done! uh, what next?").unwrap(),
        "Done! What next?"
    );
}

#[test]
fn longer_hesitation_spellings_are_removed() {
    let provider = RuleBasedProvider::new();
    assert_eq!(provider.cleanup("Umm, I think so").unwrap(), "I think so");
    assert_eq!(provider.cleanup("Ummm I think so").unwrap(), "I think so");
    assert_eq!(provider.cleanup("well uhh maybe").unwrap(), "Well maybe");
    assert_eq!(provider.cleanup("well uhm maybe").unwrap(), "Well maybe");
    assert_eq!(provider.cleanup("Uhh, okay then").unwrap(), "Okay then");
}

#[test]
fn uh_huh_is_not_a_filler() {
    let provider = RuleBasedProvider::new();
    assert_eq!(
        provider.cleanup("Uh-huh, sure").unwrap(),
        "Uh-huh, sure"
    );
    assert_eq!(
        provider.cleanup("I said uh-huh twice").unwrap(),
        "I said uh-huh twice"
    );
}
