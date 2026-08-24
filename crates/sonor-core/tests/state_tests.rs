use sonor_core::state::{Action, DictationState, Input, RecordMode, StateMachine, TriggerToken};

#[test]
fn test_push_to_talk_flow() {
    let mut sm = StateMachine::new();
    assert_eq!(sm.state(), DictationState::Idle);

    // Press key
    let actions = sm.step(Input::Trigger(TriggerToken::Down { at_ms: 100 }));
    assert!(matches!(
        sm.state(),
        DictationState::Recording {
            mode: RecordMode::PushToTalk,
            ..
        }
    ));
    assert!(actions.contains(&Action::StartCapture));

    // Release key after 500ms
    let actions = sm.step(Input::Trigger(TriggerToken::Up { at_ms: 600 }));
    assert!(matches!(sm.state(), DictationState::Finalizing { .. }));
    assert!(actions.contains(&Action::StopCapture));
}
