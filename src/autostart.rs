//! Toggle Windows logon autostart (HKCU Run value + TeamsCaptionWatchdog Scheduled Task).

use std::path::Path;

pub fn run_key_path() -> &'static str {
    r"Software\Microsoft\Windows\CurrentVersion\Run"
}

pub fn run_value_name() -> String {
    std::env::var("TCR_RUN_VALUE_NAME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "TeamsCaptionWatchdog".to_string())
}

pub fn task_name() -> String {
    std::env::var("TCR_TASK_NAME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "TeamsCaptionWatchdog".to_string())
}

/// Format command line for HKCU Run value: quote exe path once and pass `--background`
/// so login autostart stays quietly in the tray instead of popping the panel on every boot.
pub fn format_run_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    format!("\"{trimmed}\" --background")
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

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Task Scheduler XML for logon autostart of an interactive user (runs without PowerShell).
/// InteractiveToken avoids needing a password; battery/idle/time-limit restrictions disabled.
pub fn task_xml(exe: &Path) -> String {
    let cmd = xml_escape(&exe.to_string_lossy());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>\r\n  <Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\r\n  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable><AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><RunOnlyIfIdle>false</RunOnlyIfIdle><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>7</Priority></Settings>\r\n  <Actions Context=\"Author\"><Exec><Command>{cmd}</Command><Arguments>--background</Arguments></Exec></Actions>\r\n</Task>"
    )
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
pub unsafe fn read_run_value() -> Option<String> {
    use std::ptr;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_SZ,
    };

    let key_w: Vec<u16> = run_key_path()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let rn = run_value_name();
    let val_w: Vec<u16> = rn
        .as_str()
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
pub unsafe fn write_run_value_raw(raw: Option<&str>) -> Result<(), String> {
    use std::ptr;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };
    let key_w: Vec<u16> = run_key_path()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let rn = run_value_name();
    let val_w: Vec<u16> = rn
        .as_str()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hk: HKEY = ptr::null_mut();
    let open_err = RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_SET_VALUE, &mut hk);
    if open_err != 0 {
        return Err(format!("RegOpenKeyExW failed: {open_err}"));
    }
    let res = match raw {
        Some(cmd) => {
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
    res
}

#[cfg(windows)]
unsafe fn write_run_value(exe_or_none: Option<&Path>) -> Result<(), String> {
    unsafe { write_run_value_raw(exe_or_none.map(|p| format_run_command(p)).as_deref()) }
}

#[cfg(windows)]
pub fn run_schtasks(args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

/// Remove autostart entirely: HKCU Run value + Scheduled Task (for uninstall).
#[cfg(windows)]
pub fn clear_autostart() -> Result<(), String> {
    unsafe { write_run_value_raw(None)? };
    let tn = task_name();
    let _ = run_schtasks(&["/Delete", "/TN", tn.as_str(), "/F"]);
    Ok(())
}

#[cfg(not(windows))]
pub fn clear_autostart() -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn set_enabled(enable: bool, exe: &Path) -> Result<(), String> {
    if enable && !exe.exists() {
        return Err(format!("program path not found: {}", exe.display()));
    }
    // 1) HKCU Run value via Win32 registry directly.
    unsafe { write_run_value(if enable { Some(exe) } else { None })? };

    // 2) Scheduled Task synced via native schtasks.exe (no PowerShell, no execution policy prompts).
    if enable {
        let xml = task_xml(exe);
        let mut bytes = vec![0xFFu8, 0xFEu8]; // UTF-16 LE BOM required by schtasks /XML
        for u in xml.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let tmp = std::env::temp_dir().join(format!("tcr_task_{}.xml", std::process::id()));
        std::fs::write(&tmp, &bytes).map_err(|e| format!("write task xml failed: {e}"))?;
        let tmp_s = tmp.to_string_lossy().to_string();
        let tn = task_name();
        let status = run_schtasks(&["/Create", "/TN", tn.as_str(), "/XML", &tmp_s, "/F"]);
        let _ = std::fs::remove_file(&tmp);
        let status = status.map_err(|e| format!("run schtasks failed: {e}"))?;
        if !status.success() {
            return Err(format!("scheduled task sync exited with {status}"));
        }
    } else {
        // Disabling a non-existent task is a no-op.
        let tn = task_name();
        let _ = run_schtasks(&["/Change", "/TN", tn.as_str(), "/DISABLE"]);
    }
    Ok(())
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
        let p = PathBuf::from(r"C:\Users\Alice\My Tools\TeamsCaptionAssistant.exe");
        assert_eq!(
            format_run_command(&p),
            r#""C:\Users\Alice\My Tools\TeamsCaptionAssistant.exe" --background"#
        );
        assert_eq!(
            format_run_command(&PathBuf::from(r#""C:\a b\c.exe""#)),
            r#""C:\a b\c.exe" --background"#
        );
    }

    #[test]
    fn labels_are_explicit() {
        assert_eq!(label_text(true), "开机自启：已开启");
        assert_eq!(label_text(false), "开机自启：已关闭");
    }

    #[test]
    fn task_xml_escapes_and_has_no_powershell_dependency() {
        let p = PathBuf::from(r"C:\Users\O'Brien\A & B\<app>\app.exe");
        let xml = task_xml(&p);
        assert!(xml.contains("<LogonTrigger><Enabled>true</Enabled></LogonTrigger>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<Arguments>--background</Arguments>"));
        assert!(xml.contains("O&apos;Brien\\A &amp; B\\&lt;app&gt;\\app.exe"));
        assert!(!xml.to_lowercase().contains("powershell"));
    }
}
