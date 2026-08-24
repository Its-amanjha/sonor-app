use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordMode {
    PushToTalk,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DictationState {
    Idle,
    Recording {
        mode: RecordMode,
        session_id: u64,
        started_ms: u64,
    },
    Finalizing {
        session_id: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerToken {
    Down { at_ms: u64 },
    Up { at_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Input {
    Trigger(TriggerToken),
    Tick { now_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    StartCapture,
    StopCapture,
    ShowBar(String),
}

pub struct StateMachine {
    state: DictationState,
    next_session_id: u64,
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl StateMachine {
    pub fn new() -> Self {
        Self {
            state: DictationState::Idle,
            next_session_id: 1,
        }
    }

    pub fn state(&self) -> DictationState {
        self.state
    }

    pub fn step(&mut self, input: Input) -> Vec<Action> {
        match (self.state, input) {
            (DictationState::Idle, Input::Trigger(TriggerToken::Down { at_ms })) => {
                let session_id = self.next_session_id;
                self.next_session_id += 1;
                self.state = DictationState::Recording {
                    mode: RecordMode::PushToTalk,
                    session_id,
                    started_ms: at_ms,
                };
                vec![Action::StartCapture, Action::ShowBar("recording".to_string())]
            }
            (
                DictationState::Recording {
                    mode: RecordMode::PushToTalk,
                    session_id,
                    ..
                },
                Input::Trigger(TriggerToken::Up { at_ms: _ }),
            ) => {
                self.state = DictationState::Finalizing { session_id };
                vec![Action::StopCapture, Action::ShowBar("processing".to_string())]
            }
            _ => vec![],
        }
    }
}
