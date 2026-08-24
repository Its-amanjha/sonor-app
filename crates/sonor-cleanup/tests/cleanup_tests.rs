use sonor_cleanup::{CleanupProvider, RuleBasedProvider};

#[test]
fn test_rule_based_filler_stripping() {
    let provider = RuleBasedProvider::new();
    let raw = "Um, hello there, like, let's test this audio, uh, dictation.";
    let cleaned = provider.cleanup(raw).unwrap();
    assert_eq!(cleaned, "Hello there, let's test this audio, dictation.");
}
