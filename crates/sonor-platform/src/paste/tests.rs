use std::cell::Cell;

use super::*;

#[test]
fn restore_requires_unchanged_clipboard_sequence() {
    let restored = Cell::new(false);
    restore_if_current(100, 101, || {
        restored.set(true);
        Ok(())
    })
    .unwrap();
    assert!(!restored.get());

    restore_if_current(100, 100, || {
        restored.set(true);
        Ok(())
    })
    .unwrap();
    assert!(restored.get());
}

#[test]
fn send_or_focus_failure_leaves_dictation_on_clipboard() {
    for message in ["SendInput failed", "focus changed"] {
        let result = send_and_restore(
            || Err(anyhow!("{message}")),
            || panic!("failed paste must leave text on the clipboard"),
        );
        assert_eq!(result.unwrap_err().to_string(), message);
    }
}

#[test]
fn paste_does_not_release_a_physical_alt_key() {
    assert!(paste_keys_blocked(|key| key == VK_RMENU));
    let inputs = paste_keys(|key| key == VK_RMENU || key == VK_RCONTROL);
    let keys: Vec<_> = inputs
        .iter()
        .map(|input| {
            let event = unsafe { input.Anonymous.ki };
            (event.wVk, event.dwFlags.contains(KEYEVENTF_KEYUP))
        })
        .collect();
    assert_eq!(keys, [(VK_V, false), (VK_V, true)]);
}

#[test]
fn self_target_skips_clipboard_entirely() {
    let target = Foreground {
        window: 0,
        focus: 0,
        thread: 0,
        pid: unsafe { GetCurrentProcessId() },
    };
    target
        .paste(
            "Sonor receives this through Completed",
            &Recording::default(),
        )
        .unwrap();
}

#[test]
fn private_clipboard_marker_can_be_registered() {
    assert!(clipboard_privacy_format().unwrap() >= 0xC000);
}

#[test]
fn unreadable_clipboard_format_does_not_discard_readable_formats() {
    let backups = snapshot_formats([1, 2, 3, 4], |format| match format {
        2 => Err(anyhow!("unreadable clipboard format")),
        3 => Ok(None),
        _ => Ok(Some(format)),
    });
    assert_eq!(backups, [1, 4]);
}
