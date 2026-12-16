//! One-click Claude Code setup for "Set up Claude usage…": finds or
//! installs Claude Code (Anthropic's official installer), makes sure its
//! folder is on the user's PATH, and opens it so the user can sign in.

use crate::http::wide;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, WM_SETTINGCHANGE,
};
use windows_sys::core::w;

/// Where Anthropic's installer puts Claude Code, as written in PATH.
const BIN_DIR_VAR: &str = "%USERPROFILE%\\.local\\bin";
const INSTALLER_URL: &str = "https://claude.ai/install.cmd";

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// The folder Anthropic's installer puts `claude.exe` in.
pub fn bin_dir() -> Option<PathBuf> {
    Some(home()?.join(".local").join("bin"))
}

/// Claude Code's `claude.exe`: where the installer puts it, or on the PATH.
pub fn find_claude() -> Option<PathBuf> {
    let default = bin_dir().map(|d| d.join("claude.exe"));
    let on_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).map(|d| d.join("claude.exe")).collect::<Vec<_>>())
        .unwrap_or_default();
    default.into_iter().chain(on_path).find(|p| p.is_file())
}

/// Same folder, ignoring case, a trailing backslash and `%VARIABLES%`.
fn same_dir(entry: &str, dir: &Path) -> bool {
    let norm = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_lowercase();
    let home = home().map(|h| h.display().to_string()).unwrap_or_default();
    let expanded = entry.replace("%USERPROFILE%", &home).replace("%userprofile%", &home);
    norm(&expanded) == norm(&dir.display().to_string())
}

/// Adds the installer's folder to the user's PATH (as Claude Code's own
/// setup notes ask), so `claude` works in new terminals. Returns whether it
/// changed anything.
pub fn add_to_path() -> bool {
    let Some(dir) = bin_dir() else { return false };
    let key = w!("Environment");
    let name = w!("Path");
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let current = unsafe {
        let mut size = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, key, name, flags, null_mut(), null_mut(), &mut size) == ERROR_SUCCESS {
            let mut buf = vec![0u16; size as usize / 2 + 1];
            size = (buf.len() * 2) as u32;
            if RegGetValueW(HKEY_CURRENT_USER, key, name, flags, null_mut(), buf.as_mut_ptr() as *mut _, &mut size)
                != ERROR_SUCCESS
            {
                return false;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len])
        } else {
            String::new() // no user PATH yet
        }
    };
    if current.split(';').any(|e| same_dir(e, &dir)) {
        return false;
    }
    let new = if current.trim().is_empty() {
        BIN_DIR_VAR.to_string()
    } else {
        format!("{};{BIN_DIR_VAR}", current.trim_end_matches(';'))
    };
    let v = wide(&new);
    let ok = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_EXPAND_SZ, v.as_ptr() as *const _, (v.len() * 2) as u32)
    } == ERROR_SUCCESS;
    if ok {
        // Tell Explorer, so terminals opened from now on see it.
        unsafe {
            SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, w!("Environment") as isize,
                SMTO_ABORTIFHUNG, 2000, null_mut());
        }
    }
    ok
}

/// Opens Claude Code in its own window, in the home folder, so the user
/// can sign in.
pub fn open_claude(exe: &Path) {
    let dir = home().map(|h| wide(&h.display().to_string()));
    unsafe {
        ShellExecuteW(null_mut(), w!("open"), wide(&exe.display().to_string()).as_ptr(), null(),
            dir.as_ref().map_or(null(), |d| d.as_ptr()), SW_SHOWNORMAL);
    }
}

/// Runs Anthropic's official installer in a Command Prompt window, then
/// starts Claude Code there so the user can sign in.
pub fn install_and_open() {
    let script = "\"%TEMP%\\claude-install.cmd\"";
    let params = format!(
        "/k curl -fsSL {INSTALLER_URL} -o {script} && {script} && del {script} \
         && echo. && echo Starting Claude Code: sign in with your Claude account. && echo. \
         && \"%USERPROFILE%\\.local\\bin\\claude.exe\""
    );
    let dir = std::env::var("TEMP").ok().map(|t| wide(&t));
    unsafe {
        ShellExecuteW(null_mut(), w!("open"), w!("cmd.exe"), wide(&params).as_ptr(),
            dir.as_ref().map_or(null(), |d| d.as_ptr()), SW_SHOWNORMAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_entries() {
        let dir = PathBuf::from("C:\\Users\\Chris and Smough\\.local\\bin");
        assert!(same_dir("C:\\Users\\Chris and Smough\\.local\\bin\\", &dir));
        assert!(same_dir(" c:\\users\\chris and smough\\.LOCAL\\bin", &dir));
        assert!(!same_dir("C:\\Users\\Chris and Smough\\.local", &dir));
    }
}
