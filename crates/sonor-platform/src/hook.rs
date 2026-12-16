use std::{cell::RefCell, sync::mpsc::{self, Sender}, thread::{self, JoinHandle}, time::Duration};

use anyhow::{Context, Result};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{VK_F8, VK_LCONTROL, VK_LMENU, VK_RCONTROL, VK_RMENU},
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
            SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
            LLKHF_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
            WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

use crate::engine::{Command, Source};

pub(crate) struct KeyboardHook {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl KeyboardHook {
    pub(crate) fn install(commands: Sender<Command>) -> Result<Self> {
        let (ready, installed) = mpsc::sync_channel(1);
        let thread = thread::Builder::new().name("sonor-keyboard".into()).spawn(move || unsafe {
            // A thread must create its queue before PostThreadMessage can reach it.
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            CALLBACK.with(|slot| *slot.borrow_mut() = Some((Keys::default(), commands)));
            let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                Ok(hook) => hook,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            if ready.send(Ok(GetCurrentThreadId())).is_ok() {
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let _ = UnhookWindowsHookEx(hook);
            // Release a held hotkey if the message loop ended unexpectedly.
            CALLBACK.with(|slot| {
                if let Some((keys, commands)) = slot.borrow_mut().take() {
                    if keys.active() {
                        let _ = commands.send(Command::Hold(Source::Keyboard, false));
                    }
                }
            });
        })?;

        match installed.recv().context("keyboard hook thread exited during startup")? {
            Ok(id) => Ok(Self { id, thread: Some(thread) }),
            Err(error) => {
                let _ = thread.join();
                Err(error).context("could not install keyboard hook")
            }
        }
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            // Retry if the live thread's message queue is temporarily full.
            while !thread.is_finished() {
                if unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            let _ = thread.join();
        }
    }
}

thread_local! {
    static CALLBACK: RefCell<Option<(Keys, Sender<Command>)>> = const { RefCell::new(None) };
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let down = match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
            WM_KEYUP | WM_SYSKEYUP => Some(false),
            _ => None,
        };
        if let Some(down) = down {
            let _ = CALLBACK.try_with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some((keys, commands)) = slot.as_mut() {
                        if let Some(active) = keys.update(
                            event.vkCode as u16, down, event.flags.contains(LLKHF_INJECTED),
                        ) {
                            let _ = commands.send(Command::Hold(Source::Keyboard, active));
                        }
                    }
                }
            });
        }
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

#[derive(Default)]
struct Keys {
    left_ctrl: bool,
    right_ctrl: bool,
    left_alt: bool,
    right_alt: bool,
    f8: bool,
}

impl Keys {
    fn active(&self) -> bool {
        self.f8 || ((self.left_ctrl || self.right_ctrl) && self.left_alt && !self.right_alt)
    }

    fn update(&mut self, key: u16, down: bool, injected: bool) -> Option<bool> {
        if injected {
            return None;
        }
        let was_active = self.active();
        match key {
            key if key == VK_LCONTROL.0 => self.left_ctrl = down,
            key if key == VK_RCONTROL.0 => self.right_ctrl = down,
            key if key == VK_LMENU.0 => self.left_alt = down,
            key if key == VK_RMENU.0 => self.right_alt = down,
            key if key == VK_F8.0 => self.f8 = down,
            _ => return None,
        }
        let active = self.active();
        (active != was_active).then_some(active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altgr_does_not_start_dictation_even_if_ctrl_is_reported_as_physical() {
        let mut keys = Keys::default();
        assert_eq!(keys.update(VK_LCONTROL.0, true, false), None);
        assert_eq!(keys.update(VK_RMENU.0, true, false), None);
        assert_eq!(keys.update(VK_RMENU.0, false, false), None);
        assert_eq!(keys.update(VK_LCONTROL.0, false, false), None);
    }

    #[test]
    fn injected_events_and_repeats_do_not_change_physical_hold() {
        let mut keys = Keys::default();
        assert_eq!(keys.update(VK_F8.0, true, true), None);
        assert_eq!(keys.update(VK_RCONTROL.0, true, false), None);
        assert_eq!(keys.update(VK_LMENU.0, true, false), Some(true));
        assert_eq!(keys.update(VK_LMENU.0, true, false), None);
        assert_eq!(keys.update(VK_RCONTROL.0, false, true), None);
        assert_eq!(keys.update(VK_RCONTROL.0, false, false), Some(false));
    }

    #[test]
    fn either_physical_control_key_keeps_the_chord_held() {
        let mut keys = Keys::default();
        keys.update(VK_LCONTROL.0, true, false);
        keys.update(VK_RCONTROL.0, true, false);
        assert_eq!(keys.update(VK_LMENU.0, true, false), Some(true));
        assert_eq!(keys.update(VK_LCONTROL.0, false, false), None);
        assert_eq!(keys.update(VK_RCONTROL.0, false, false), Some(false));
    }
}
