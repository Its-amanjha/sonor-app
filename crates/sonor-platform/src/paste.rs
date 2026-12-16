use std::{
    mem::size_of,
    slice, thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use windows::{
    core::w,
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
            ProcessStatus::GetModuleBaseNameW,
            Threading::{
                GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
                VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetForegroundWindow, GetGUIThreadInfo,
                GetWindowThreadProcessId, GUITHREADINFO, HWND_MESSAGE, WINDOW_EX_STYLE,
                WINDOW_STYLE,
            },
        },
    },
};

use crate::engine::Recording;

const TEXT_FORMAT: u32 = CF_UNICODETEXT.0 as u32;

#[derive(PartialEq, Eq)]
pub(crate) struct Foreground {
    window: usize,
    focus: usize,
    thread: u32,
    pid: u32,
}

impl Foreground {
    pub(crate) fn current() -> Self {
        unsafe {
            let window = GetForegroundWindow();
            let mut pid = 0;
            let thread = if window.0.is_null() {
                0
            } else {
                GetWindowThreadProcessId(window, Some(&mut pid))
            };
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let focus = if thread != 0 && GetGUIThreadInfo(thread, &mut info).is_ok() {
                info.hwndFocus
            } else {
                HWND::default()
            };
            Self {
                window: window.0 as usize,
                focus: focus.0 as usize,
                thread,
                pid,
            }
        }
    }

    pub(crate) fn app(&self) -> Option<String> {
        foreground_app(self.pid)
    }

    pub(crate) fn paste(self, text: &str, recording: &Recording) -> Result<()> {
        if self.pid == unsafe { GetCurrentProcessId() } {
            return Ok(());
        }
        // Publish this before Unicode text so no unmarked dictation is exposed.
        let private_format = clipboard_privacy_format()?;
        let privacy_marker = ClipboardData::copy(private_format, &[0])?;
        let owner = ClipboardWindow::new()?;
        let text = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let replacement = ClipboardData::copy(TEXT_FORMAT, &text)?;
        let (saved, sequence) = {
            let clipboard = OpenClipboardGuard::new(&owner)?;
            let saved = clipboard.snapshot(private_format);
            clipboard.empty()?;
            if let Err(error) = privacy_marker
                .publish()
                .and_then(|()| replacement.publish())
            {
                clipboard.empty()?;
                saved.publish()?;
                return Err(error).context("could not copy dictation to clipboard");
            }
            (saved, clipboard.sequence())
        };

        send_and_restore(
            || {
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    if self.thread == 0 || self != Self::current() {
                        bail!("dictation target changed. Text is on the clipboard");
                    }
                    if unsafe { GetClipboardSequenceNumber() } != sequence {
                        bail!("clipboard changed before paste");
                    }
                    let sent = recording
                        .while_idle(|| {
                            if paste_keys_blocked(key_down) {
                                return Ok(false);
                            }
                            send_paste()?;
                            Ok::<_, anyhow::Error>(true)
                        })
                        .transpose()?;
                    if sent == Some(true) {
                        return Ok(());
                    }
                    if Instant::now() >= deadline {
                        bail!("release held keys to paste dictation. Text is on the clipboard");
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            },
            || {
                // Paste is asynchronous. Give the receiving app time to read the text.
                thread::sleep(Duration::from_millis(200));
                let clipboard = OpenClipboardGuard::new(&owner)?;
                restore_if_current(sequence, clipboard.sequence(), || {
                    clipboard.empty()?;
                    saved.publish()
                })
            },
        )
    }
}

fn clipboard_privacy_format() -> Result<u32> {
    let format =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    if format == 0 {
        return Err(windows::core::Error::from_win32())
            .context("could not mark dictation clipboard data as private");
    }
    Ok(format)
}

fn foreground_app(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut name = [0u16; 260];
        let length = GetModuleBaseNameW(process, None, &mut name) as usize;
        let _ = CloseHandle(process);
        (length != 0).then(|| String::from_utf16_lossy(&name[..length]))
    }
}

struct ClipboardWindow(HWND);

impl ClipboardWindow {
    fn new() -> Result<Self> {
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
        }
        .map(Self)
        .context("could not create clipboard owner")
    }
}

impl Drop for ClipboardWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct OpenClipboardGuard<'a> {
    _owner: &'a ClipboardWindow,
}

impl<'a> OpenClipboardGuard<'a> {
    fn new(owner: &'a ClipboardWindow) -> Result<Self> {
        for attempt in 0..10 {
            match unsafe { OpenClipboard(owner.0) } {
                Ok(()) => return Ok(Self { _owner: owner }),
                Err(error) if attempt == 9 => {
                    return Err(error).context("could not open clipboard")
                }
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
        bail!("could not open clipboard")
    }

    fn sequence(&self) -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn snapshot(&self, private_format: u32) -> ClipboardSnapshot {
        // These formats use movable global memory. Other formats may contain
        // GDI handles or owner-defined data that require different handling.
        let formats = [
            private_format,
            TEXT_FORMAT,
            CF_DIBV5.0 as u32,
            CF_DIB.0 as u32,
            CF_HDROP.0 as u32,
        ];
        ClipboardSnapshot(snapshot_formats(formats, read_clipboard_format))
    }

    fn empty(&self) -> Result<()> {
        unsafe { EmptyClipboard() }.context("could not clear clipboard")
    }
}

impl Drop for OpenClipboardGuard<'_> {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn snapshot_formats<T>(
    formats: impl IntoIterator<Item = u32>,
    mut read: impl FnMut(u32) -> Result<Option<T>>,
) -> Vec<T> {
    formats
        .into_iter()
        .filter_map(|format| read(format).ok().flatten())
        .collect()
}

fn read_clipboard_format(format: u32) -> Result<Option<ClipboardData>> {
    unsafe {
        if IsClipboardFormatAvailable(format).is_err() {
            return Ok(None);
        }
        let source = HGLOBAL(GetClipboardData(format)?.0);
        let len = GlobalSize(source);
        if len == 0 || len > isize::MAX as usize {
            bail!("could not determine clipboard data size");
        }
        let ptr = GlobalLock(source).cast::<u8>();
        if ptr.is_null() {
            bail!("could not read clipboard data");
        }
        let copy = ClipboardData::copy(format, slice::from_raw_parts(ptr, len));
        let _ = GlobalUnlock(source);
        copy.map(Some)
    }
}

struct ClipboardSnapshot(Vec<ClipboardData>);

impl ClipboardSnapshot {
    fn publish(self) -> Result<()> {
        let mut result = Ok(());
        for data in self.0 {
            if let Err(error) = data.publish() {
                result = Err(error).context("could not restore clipboard");
            }
        }
        result
    }
}

struct ClipboardData {
    format: u32,
    handle: HGLOBAL,
}

impl ClipboardData {
    fn copy(format: u32, bytes: &[u8]) -> Result<Self> {
        unsafe {
            let data = Self {
                format,
                handle: GlobalAlloc(GMEM_MOVEABLE, bytes.len())?,
            };
            let ptr = GlobalLock(data.handle).cast::<u8>();
            if ptr.is_null() {
                bail!("could not allocate clipboard data");
            }
            ptr.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(data.handle);
            Ok(data)
        }
    }

    fn publish(mut self) -> Result<()> {
        unsafe { SetClipboardData(self.format, HANDLE(self.handle.0)) }?;
        self.handle = HGLOBAL::default(); // Windows owns the memory now.
        Ok(())
    }
}

impl Drop for ClipboardData {
    fn drop(&mut self) {
        if !self.handle.0.is_null() {
            let _ = unsafe { GlobalFree(self.handle) };
        }
    }
}

fn send_and_restore(
    send: impl FnOnce() -> Result<()>,
    restore: impl FnOnce() -> Result<()>,
) -> Result<()> {
    send()?;
    restore()
}

fn restore_if_current(
    expected: u32,
    current: u32,
    restore: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if current == expected {
        restore()?;
    }
    Ok(())
}

// Do not synthesize key-up for a held modifier. It can also belong to a
// push-to-talk chord that started after transcription was ready to paste.
fn paste_keys_blocked(is_down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    [
        VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN, VK_V,
    ]
    .into_iter()
    .any(is_down)
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(key.0.into()) }) < 0
}

fn key_event(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let flags = if up {
        KEYEVENTF_KEYUP
    } else {
        Default::default()
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn paste_keys(is_down: impl Fn(VIRTUAL_KEY) -> bool) -> Vec<INPUT> {
    let mut inputs = Vec::new();
    let insert_ctrl = !is_down(VK_LCONTROL) && !is_down(VK_RCONTROL);
    if insert_ctrl {
        inputs.push(key_event(VK_LCONTROL, false));
    }
    inputs.extend([key_event(VK_V, false), key_event(VK_V, true)]);
    if insert_ctrl {
        inputs.push(key_event(VK_LCONTROL, true));
    }
    inputs
}

fn send_paste() -> Result<()> {
    let inputs = paste_keys(key_down);
    let size = size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&inputs, size) } as usize;
    if sent == inputs.len() {
        return Ok(());
    }

    // Release only synthetic downstrokes whose matching upstroke was not sent.
    let accepted = &inputs[..sent];
    for (index, input) in accepted.iter().enumerate() {
        let key = unsafe { input.Anonymous.ki };
        let released = accepted[index + 1..].iter().any(|input| {
            let event = unsafe { input.Anonymous.ki };
            event.wVk == key.wVk && event.dwFlags.contains(KEYEVENTF_KEYUP)
        });
        if !key.dwFlags.contains(KEYEVENTF_KEYUP) && !released {
            let _ = unsafe { SendInput(&[key_event(key.wVk, true)], size) };
        }
    }
    Err(anyhow!("could not send Ctrl+V. Text is on the clipboard"))
}

#[cfg(test)]
mod tests;
