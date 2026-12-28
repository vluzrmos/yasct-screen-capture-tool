//! Thin safe wrappers over the Win32 registry API (single place for `Reg*` calls).

use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};

use crate::win_util::to_wide;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    CurrentUser,
    LocalMachine,
}

/// A registry location. Keys are opened per operation, so this is free to copy and store.
#[derive(Debug, Clone, Copy)]
pub struct RegKey {
    root: Root,
    path: &'static str,
}

/// Where YASCT persists its own settings.
pub const APP_KEY: RegKey = RegKey::new(Root::CurrentUser, r"Software\YASCT");

struct OpenKey(HKEY);

impl Drop for OpenKey {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

impl RegKey {
    pub const fn new(root: Root, path: &'static str) -> Self {
        Self { root, path }
    }

    fn root_handle(self) -> HKEY {
        match self.root {
            Root::CurrentUser => HKEY_CURRENT_USER,
            Root::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }

    fn open(self, access: u32) -> Option<OpenKey> {
        let path = to_wide(self.path);
        let mut key: HKEY = null_mut();
        let rc = unsafe { RegOpenKeyExW(self.root_handle(), path.as_ptr(), 0, access, &mut key) };
        (rc == 0).then_some(OpenKey(key))
    }

    fn create(self) -> Option<OpenKey> {
        let path = to_wide(self.path);
        let mut key: HKEY = null_mut();
        let rc = unsafe {
            RegCreateKeyExW(
                self.root_handle(),
                path.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                null(),
                &mut key,
                null_mut(),
            )
        };
        (rc == 0).then_some(OpenKey(key))
    }

    /// Raw value bytes, or `None` when missing or of a type other than `expected_type`.
    fn read(self, name: &str, expected_type: u32) -> Option<Vec<u8>> {
        let key = self.open(KEY_READ)?;
        let name = to_wide(name);
        let mut buf = vec![0u8; 1024];
        let mut value_type = 0u32;
        let mut len = buf.len() as u32;
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                null_mut(),
                &mut value_type,
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        if rc != 0 || value_type != expected_type {
            return None;
        }
        buf.truncate(len as usize);
        Some(buf)
    }

    fn write(self, name: &str, value_type: u32, data: &[u8]) -> bool {
        let Some(key) = self.create() else {
            return false;
        };
        let name = to_wide(name);
        let len = data.len() as u32;
        unsafe { RegSetValueExW(key.0, name.as_ptr(), 0, value_type, data.as_ptr(), len) == 0 }
    }

    pub fn read_dword(self, name: &str) -> Option<u32> {
        let bytes = self.read(name, REG_DWORD)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    pub fn write_dword(self, name: &str, value: u32) -> bool {
        self.write(name, REG_DWORD, &value.to_le_bytes())
    }

    pub fn read_bool(self, name: &str) -> Option<bool> {
        self.read_dword(name).map(|v| v != 0)
    }

    pub fn write_bool(self, name: &str, value: bool) -> bool {
        self.write_dword(name, value as u32)
    }

    /// Trimmed string value; empty strings are reported as `None`.
    pub fn read_string(self, name: &str) -> Option<String> {
        let bytes = self.read(name, REG_SZ)?;
        let units: Vec<u16> = bytes
            .chunks(2)
            .filter(|pair| pair.len() == 2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|&unit| unit != 0)
            .collect();
        let text = String::from_utf16_lossy(&units).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    pub fn write_string(self, name: &str, value: &str) -> bool {
        let bytes: Vec<u8> = to_wide(value)
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        self.write(name, REG_SZ, &bytes)
    }

    pub fn delete_value(self, name: &str) {
        if let Some(key) = self.open(KEY_WRITE) {
            let name = to_wide(name);
            unsafe {
                RegDeleteValueW(key.0, name.as_ptr());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::RegDeleteKeyW;

    #[test]
    fn roundtrips_values_and_rejects_type_mismatch() {
        // Separate key: never touches the settings of an installed YASCT
        const PATH: &str = r"Software\YASCT-Tests";
        let key = RegKey::new(Root::CurrentUser, PATH);

        assert!(key.write_dword("Number", 0x000C_00DB));
        assert!(key.write_bool("Flag", false));
        assert!(key.write_string("Text", "ação ✂"));

        assert_eq!(key.read_dword("Number"), Some(0x000C_00DB));
        assert_eq!(key.read_bool("Flag"), Some(false));
        assert_eq!(key.read_string("Text").as_deref(), Some("ação ✂"));
        assert_eq!(key.read_string("Number"), None);
        assert_eq!(key.read_dword("Text"), None);

        key.delete_value("Number");
        assert_eq!(key.read_dword("Number"), None);

        unsafe {
            RegDeleteKeyW(HKEY_CURRENT_USER, to_wide(PATH).as_ptr());
        }
        assert_eq!(key.read_bool("Flag"), None);
    }
}
