//! Toggle Windows logon autostart (HKCU Run value + TeamsCaptionWatchdog Scheduled Task).

use std::path::Path;

pub fn run_key_path() -> &'static str {
    r"Software\Microsoft\Windows\CurrentVersion\Run"
}

pub fn run_value_name() -> &'static str {
    "TeamsCaptionWatchdog"
}

pub fn task_name() -> &'static str {
    "TeamsCaptionWatchdog"
}

/// Format command line for HKCU Run value: always quote the exe path once.
pub fn format_run_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    format!("\"{trimmed}\"")
}

/// Panel toggle button label (explicit state, no ambiguity).
pub fn label_text(enabled: bool) -> &'static str {
    if enabled {
        "开机自启：已开启"
    } else {
        "开机自启：已关闭"
    }
}

/// Tray menu item text (paired with a native checkmark).
pub fn menu_text() -> &'static str {
    "开机自动启动"
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// PowerShell script (single line) to enable or disable the Scheduled Task.
/// Does NOT touch the currently running process — only affects future logons.
pub fn task_ps_script(enable: bool, exe: &Path) -> String {
    let exe_esc = ps_quote(&exe.to_string_lossy());
    let tn = task_name();
    if enable {
        format!(
            "$ErrorActionPreference='Stop'; try {{ \
$t = Get-ScheduledTask -TaskName '{tn}' -ErrorAction SilentlyContinue; \
if ($t) {{ \
Enable-ScheduledTask -TaskName '{tn}' | Out-Null; \
$act = New-ScheduledTaskAction -Execute '{exe_esc}'; \
Set-ScheduledTask -TaskName '{tn}' -Action $act | Out-Null \
}} else {{ \
$act = New-ScheduledTaskAction -Execute '{exe_esc}'; \
$trg = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; \
$set = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
Register-ScheduledTask -TaskName '{tn}' -Action $act -Trigger $trg -Settings $set -Force | Out-Null \
}}; exit 0 }} catch {{ exit 1 }}"
        )
    } else {
        format!(
            "$ErrorActionPreference='Stop'; try {{ \
$t = Get-ScheduledTask -TaskName '{tn}' -ErrorAction SilentlyContinue; \
if ($t) {{ Disable-ScheduledTask -TaskName '{tn}' | Out-Null }}; \
exit 0 }} catch {{ exit 1 }}"
        )
    }
}

#[cfg(windows)]
pub fn is_enabled() -> bool {
    unsafe {
        read_run_value()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    }
}

#[cfg(not(windows))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(windows)]
unsafe fn read_run_value() -> Option<String> {
    use std::ptr;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_SZ,
    };

    let key_w: Vec<u16> = run_key_path()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_w: Vec<u16> = run_value_name()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hk: HKEY = ptr::null_mut();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        key_w.as_ptr(),
        0,
        KEY_QUERY_VALUE,
        &mut hk,
    ) != 0
    {
        return None;
    }
    let mut vtype: u32 = 0;
    let mut cb: u32 = 0;
    let r1 = RegQueryValueExW(
        hk,
        val_w.as_ptr(),
        ptr::null(),
        &mut vtype,
        ptr::null_mut(),
        &mut cb,
    );
    if r1 != 0 || cb == 0 || vtype != REG_SZ {
        RegCloseKey(hk);
        return None;
    }
    let mut buf: Vec<u16> = vec![0u16; (cb as usize) / 2 + 1];
    let r2 = RegQueryValueExW(
        hk,
        val_w.as_ptr(),
        ptr::null(),
        &mut vtype,
        buf.as_mut_ptr() as *mut u8,
        &mut cb,
    );
    RegCloseKey(hk);
    if r2 != 0 {
        return None;
    }
    let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..nul]))
}

#[cfg(windows)]
unsafe fn write_run_value(exe_or_none: Option<&Path>) -> Result<(), String> {
    use std::ptr;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let key_w: Vec<u16> = run_key_path()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_w: Vec<u16> = run_value_name()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hk: HKEY = ptr::null_mut();
    let open_err = RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_SET_VALUE, &mut hk);
    if open_err != 0 {
        return Err(format!("RegOpenKeyExW failed: {open_err}"));
    }
    let result = match exe_or_none {
        Some(exe) => {
            let cmd = format_run_command(exe);
            let data: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let err = RegSetValueExW(
                hk,
                val_w.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            );
            if err != 0 {
                Err(format!("RegSetValueExW failed: {err}"))
            } else {
                Ok(())
            }
        }
        None => {
            let err = RegDeleteValueW(hk, val_w.as_ptr());
            if err == 0 || err == 2 {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed: {err}"))
            }
        }
    };
    RegCloseKey(hk);
    result
}

#[cfg(windows)]
pub fn set_enabled(enable: bool, exe: &Path) -> Result<(), String> {
    if enable && !exe.exists() {
        return Err(format!("program path not found: {}", exe.display()));
    }
    // Update HKCU Run value immediately, then sync the Scheduled Task (non-blocking window).
    unsafe { write_run_value(if enable { Some(exe) } else { None }) }?;

    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = task_ps_script(enable, exe);
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("spawn powershell failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("scheduled task sync exited with {status}"))
    }
}

#[cfg(not(windows))]
pub fn set_enabled(_enable: bool, _exe: &Path) -> Result<(), String> {
    Err("not supported on non-Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn run_command_quoted_once() {
        let p = PathBuf::from(r"C:\Users\Alice\My Tools\teams-caption-watchdog.exe");
        assert_eq!(
            format_run_command(&p),
            r#""C:\Users\Alice\My Tools\teams-caption-watchdog.exe""#
        );
        assert_eq!(
            format_run_command(&PathBuf::from(r#""C:\a b\c.exe""#)),
            r#""C:\a b\c.exe""#
        );
    }

    #[test]
    fn labels_are_explicit() {
        assert_eq!(label_text(true), "开机自启：已开启");
        assert_eq!(label_text(false), "开机自启：已关闭");
    }

    #[test]
    fn task_script_escapes_and_modes() {
        let p = PathBuf::from(r"C:\Users\O'Brien\AppData\app.exe");
        let on = task_ps_script(true, &p);
        assert!(on.contains("Enable-ScheduledTask"));
        assert!(on.contains("-Execute 'C:\\Users\\O''Brien\\AppData\\app.exe'"));
        assert!(on.contains("ExecutionTimeLimit ([TimeSpan]::Zero)"));
        assert!(!on.contains('\n'));
        let off = task_ps_script(false, &p);
        assert!(off.contains("Disable-ScheduledTask"));
        assert!(!off.contains("Enable-ScheduledTask"));
        assert!(!off.contains('\n'));
    }
}
