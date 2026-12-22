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
fn newer_clipboard_content_is_never_replaced_by_the_old_one() {
    let result = send_and_restore(
        || Ok(Delivery::ClipboardTaken),
        || panic!("the newer content must stay"),
    );
    assert_eq!(result.unwrap(), Delivery::ClipboardTaken);
}

#[test]
fn the_same_text_from_another_app_does_not_stop_the_paste() {
    let sequence = Cell::new(7);
    assert!(still_ours(&sequence, 7, || panic!("nothing changed")).unwrap());
    assert!(still_ours(&sequence, 9, || Ok(Some(9))).unwrap());
    assert_eq!(sequence.get(), 9, "the clipboard is restored later");
    assert!(!still_ours(&sequence, 12, || Ok(None)).unwrap());
}

#[test]
fn clipboard_text_is_compared_by_its_start() {
    let data = ClipboardData::copy(TEXT_FORMAT, b"H\0i\0\0\0").unwrap();
    assert!(data.starts_with(b"H\0i\0\0\0"));
    assert!(!data.starts_with(b"H\0o\0\0\0"));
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
