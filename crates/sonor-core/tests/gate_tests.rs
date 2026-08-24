use sonor_core::cleanup::gates::{evaluate_gates, GateReason, GateVerdict};

#[test]
fn test_gate_preserves_numbers_and_blocks_ai_chat() {
    // Must preserve 4+ digit numbers
    let raw = "Call me at 9876543210 tomorrow.";
    let bad_cleaned = "Call me tomorrow.";
    assert!(matches!(
        evaluate_gates(raw, bad_cleaned),
        GateVerdict::Fail(GateReason::LostEntity(_))
    ));

    // Must block AI chatter
    let raw = "Hello world";
    let bad_cleaned = "Sure, here is your text: Hello world";
    assert!(matches!(
        evaluate_gates(raw, bad_cleaned),
        GateVerdict::Fail(GateReason::BannedPattern(_))
    ));

    // Valid cleanup
    let valid_cleaned = "Call me at 9876543210 tomorrow.";
    assert_eq!(evaluate_gates(raw, valid_cleaned), GateVerdict::Pass);
}
