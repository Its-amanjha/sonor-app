use std::{mem::size_of, slice, thread, time::Duration};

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
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU,
                VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetForegroundWindow, GetGUIThreadInfo,
                GetWindowThreadProcessId, GUITHREADINFO, HWND_MESSAGE, WINDOW_EX_STYLE,
                WINDOW_STYLE,
            },
        },
    },
};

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

    pub(crate) fn paste(self, text: &str) -> Result<()> {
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
            let saved = clipboard.snapshot(private_format)?;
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
                if self.thread == 0 || self != Self::current() {
                    bail!("dictation target changed. Text is on the clipboard");
                }
                if unsafe { GetClipboardSequenceNumber() } != sequence {
                    bail!("clipboard changed before paste");
                }
                send_paste()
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

    fn snapshot(&self, private_format: u32) -> Result<ClipboardSnapshot> {
        let mut data = Vec::new();
        // These formats use movable global memory. Other clipboard formats can
        // contain GDI handles or owner-defined data and require different handling.
        for format in [
            private_format,
            TEXT_FORMAT,
            CF_DIBV5.0 as u32,
            CF_DIB.0 as u32,
            CF_HDROP.0 as u32,
        ] {
            unsafe {
                if IsClipboardFormatAvailable(format).is_err() {
                    continue;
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
                data.push(copy?);
            }
        }
        Ok(ClipboardSnapshot(data))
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

const MODIFIERS_TO_RELEASE: [VIRTUAL_KEY; 6] =
    [VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN];

fn key_event(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up {
        KEYEVENTF_KEYUP
    } else {
        Default::default()
    };
    if [VK_RMENU, VK_LWIN, VK_RWIN].contains(&key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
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
    for key in MODIFIERS_TO_RELEASE.into_iter().filter(|&key| is_down(key)) {
        inputs.push(key_event(key, true));
    }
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
    let inputs = paste_keys(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0);
    let size = size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&inputs, size) } as usize;
    if sent == inputs.len() {
        return Ok(());
    }

    // Release any synthetic downstroke accepted before a partial failure.
    for input in &inputs[..sent] {
        let key = unsafe { input.Anonymous.ki };
        if !key.dwFlags.contains(KEYEVENTF_KEYUP) {
            let _ = unsafe { SendInput(&[key_event(key.wVk, true)], size) };
        }
    }
    Err(anyhow!("could not send Ctrl+V. Text is on the clipboard"))
}

#[cfg(test)]
mod tests;
