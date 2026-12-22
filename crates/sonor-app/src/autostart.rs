//! Starts Sonor when the user signs in to Windows, through the user's own "Run" list.
//! Windows itself is the only place this is stored.

use std::ffi::c_void;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::HSTRING;

/// Tells Sonor to stay in the tray instead of opening its window.
pub const IN_BACKGROUND: &str = "background";

pub struct Autostart {
    /// The programs Windows starts.
    list: HSTRING,
    /// Where Task Manager remembers which of them the user switched off.
    choices: HSTRING,
    name: HSTRING,
    command: String,
}

impl Autostart {
    /// `None` when Windows can't say where this program is.
    pub fn new() -> Option<Self> {
        let program = std::env::current_exe().ok()?;
        Some(Self::at(r"Software\Microsoft\Windows\CurrentVersion", &program))
    }

    fn at(root: &str, program: &std::path::Path) -> Self {
        Self {
            list: HSTRING::from(format!(r"{root}\Run")),
            choices: HSTRING::from(format!(r"{root}\Explorer\StartupApproved\Run")),
            name: HSTRING::from("Sonor"),
            command: format!("\"{}\" {IN_BACKGROUND}", program.display()),
        }
    }

    pub fn is_on(&self) -> bool {
        let mut text = [0u16; 1024];
        let Some(size) = self.read(&self.list, RRF_RT_REG_SZ, &mut text) else { return false };
        let saved = String::from_utf16_lossy(&text[..size / 2]);
        // An odd first number means "switched off in Task Manager".
        let mut choice = [0u8; 64];
        let switched_off = self.read(&self.choices, RRF_RT_REG_BINARY, &mut choice).is_some() && choice[0] % 2 == 1;
        saved.trim_end_matches('\0') == self.command && !switched_off
    }

    pub fn set(&self, on: bool) -> windows::core::Result<()> {
        // SAFETY: the names and the text live until the calls return.
        unsafe {
            gone_is_fine(RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.choices, &self.name))?;
            if !on {
                return gone_is_fine(RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.list, &self.name));
            }
            let text: Vec<u16> = self.command.encode_utf16().chain([0]).collect();
            let size = size_of_val(text.as_slice()) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, &self.list, &self.name, REG_SZ.0, Some(text.as_ptr().cast()), size).ok()
        }
    }

    /// The size in bytes of what was read.
    fn read<T>(
        &self,
        key: &HSTRING,
        kind: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
        into: &mut [T],
    ) -> Option<usize> {
        let mut size = size_of_val(into) as u32;
        let data: *mut c_void = into.as_mut_ptr().cast();
        // SAFETY: `size` is the space behind `data`.
        let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, &self.name, kind, None, Some(data), Some(&mut size)) };
        result.is_ok().then_some(size as usize)
    }
}

fn gone_is_fine(result: WIN32_ERROR) -> windows::core::Result<()> {
    if result == ERROR_FILE_NOT_FOUND { Ok(()) } else { result.ok() }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    /// A place of its own in the registry, removed at the end. The real list is never touched.
    pub struct TestList(pub String);

    impl TestList {
        pub fn new(name: &str) -> Self {
            Self(format!(r"Software\SonorTest-{}-{name}", std::process::id()))
        }

        pub fn autostart(&self) -> Autostart {
            Autostart::at(&self.0, std::path::Path::new(r"C:\Some folder\sonor.exe"))
        }
    }

    impl Drop for TestList {
        fn drop(&mut self) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str())) };
        }
    }

    #[test]
    fn it_turns_on_and_off() {
        let list = TestList::new("switch");
        let autostart = list.autostart();
        assert_eq!(autostart.command, r#""C:\Some folder\sonor.exe" background"#);
        assert!(!autostart.is_on());
        autostart.set(false).unwrap();
        autostart.set(true).unwrap();
        assert!(autostart.is_on());
        let moved = Autostart::at(&list.0, std::path::Path::new(r"D:\sonor.exe"));
        assert!(!moved.is_on(), "another copy of Sonor is not this one");
        autostart.set(false).unwrap();
        assert!(!autostart.is_on());
    }

    #[test]
    fn switching_it_off_in_task_manager_counts() {
        let list = TestList::new("task-manager");
        let autostart = list.autostart();
        autostart.set(true).unwrap();
        let off = [3u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, &autostart.choices, &autostart.name, REG_BINARY.0, Some(off.as_ptr().cast()), 12)
                .ok()
                .unwrap();
        }
        assert!(!autostart.is_on());
        autostart.set(true).unwrap();
        assert!(autostart.is_on(), "Sonor's switch turns it on again");
    }
}
