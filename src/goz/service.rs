//! Cross-platform `goz` Windows Service Control Manager (SCM) inspection and UAC lifecycle helpers.

use std::path::{Path, PathBuf};

/// Lifecycle state of the `goz` background indexing Windows service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonServiceState {
    NotInstalled,
    Disabled,
    Stopped,
    Starting,
    Running,
    Stopping,
    Paused,
    UnsupportedPlatform,
}

impl DaemonServiceState {
    /// Human-readable status label suitable for UI display and accessibility text.
    pub fn label(self) -> &'static str {
        match self {
            Self::NotInstalled => "Not Installed",
            Self::Disabled => "Disabled",
            Self::Stopped => "Stopped",
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Stopping => "Stopping",
            Self::Paused => "Paused",
            Self::UnsupportedPlatform => "Windows Only",
        }
    }

    /// Returns `true` when the service is registered in the Windows SCM.
    pub fn is_installed(self) -> bool {
        !matches!(self, Self::NotInstalled | Self::UnsupportedPlatform)
    }

    /// Returns `true` when the service is actively running.
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

/// Returns the expected installed location of the elevated service executable (`%ProgramFiles%\goz\gozd.exe`).
pub fn installed_gozd_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        goz_winfs::program_files_dir()
            .ok()
            .map(|pf| pf.join("goz").join("gozd.exe"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Queries the Windows SCM for the `goz` service state without requiring elevation.
///
/// On non-Windows platforms, returns [`DaemonServiceState::UnsupportedPlatform`].
pub fn query_service_state() -> Result<DaemonServiceState, String> {
    #[cfg(target_os = "windows")]
    {
        use goz_core::proto::SERVICE_NAME;
        use goz_winfs::ServiceState;

        let state = goz_winfs::service_state(SERVICE_NAME)
            .map_err(|e| format!("Failed to query Windows service '{SERVICE_NAME}': {e}"))?;
        Ok(match state {
            ServiceState::NotInstalled => DaemonServiceState::NotInstalled,
            ServiceState::Disabled => DaemonServiceState::Disabled,
            ServiceState::Stopped => DaemonServiceState::Stopped,
            ServiceState::Starting => DaemonServiceState::Starting,
            ServiceState::Running => DaemonServiceState::Running,
            ServiceState::Stopping => DaemonServiceState::Stopping,
            ServiceState::Paused => DaemonServiceState::Paused,
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(DaemonServiceState::UnsupportedPlatform)
    }
}

/// Installs or upgrades and starts the `goz` Windows service via UAC elevation using `gozd_exe`.
pub fn install_or_upgrade_service(gozd_exe: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if !gozd_exe.is_file() {
            return Err(format!("gozd.exe does not exist at {}", gozd_exe.display()));
        }
        run_elevated_exe(gozd_exe, "install")
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = gozd_exe;
        Err("The goz Windows service is only supported on Windows.".to_owned())
    }
}

/// Enables (if disabled) and starts the already-installed `goz` Windows service via UAC elevation.
pub fn start_service() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use goz_core::proto::SERVICE_NAME;
        let inner = format!(
            "Set-Service -Name {svc} -StartupType Automatic -ErrorAction Stop; Start-Service -Name {svc} -ErrorAction Stop",
            svc = ps_single_quote(SERVICE_NAME)
        );
        run_elevated_powershell_script(&inner)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("The goz Windows service is only supported on Windows.".to_owned())
    }
}

/// Stops and removes the `goz` Windows service and its `Program Files\goz\gozd.exe` copy via UAC.
pub fn uninstall_service(gozd_exe: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if gozd_exe.is_file() {
            return run_elevated_exe(gozd_exe, "uninstall");
        }
        if let Some(installed) = installed_gozd_path()
            && installed.is_file()
        {
            return run_elevated_exe(&installed, "uninstall");
        }
        use goz_core::proto::SERVICE_NAME;
        let sc_exe = ps_single_quote(&system_sc_exe().to_string_lossy());
        let inner = format!(
            "Stop-Service -Name {svc} -Force -ErrorAction SilentlyContinue; & {sc} delete {svc} | Out-Null",
            svc = ps_single_quote(SERVICE_NAME),
            sc = sc_exe,
        );
        run_elevated_powershell_script(&inner)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = gozd_exe;
        Err("The goz Windows service is only supported on Windows.".to_owned())
    }
}

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(target_os = "windows")]
fn system32_dir() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32")
}

#[cfg(target_os = "windows")]
fn system_powershell_exe() -> PathBuf {
    system32_dir()
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

#[cfg(target_os = "windows")]
fn system_sc_exe() -> PathBuf {
    system32_dir().join("sc.exe")
}

#[cfg(target_os = "windows")]
use bento::ps_single_quote;

#[cfg(target_os = "windows")]
fn decode_ansi_cp_acp(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    let len = i32::try_from(bytes.len()).ok()?;
    const CP_ACP: u32 = 0;

    unsafe extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            dw_flags: u32,
            lp_multi_byte_str: *const u8,
            cb_multi_byte: i32,
            lp_wide_char_str: *mut u16,
            cch_wide_char: i32,
        ) -> i32;
    }

    // SAFETY: `bytes` is a live non-empty slice of length `len`; null/0 queries required UTF-16 length.
    let needed =
        unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return None;
    }
    let mut wide = vec![0u16; needed as usize];
    // SAFETY: `wide` has length `needed` as reported by the sizing call above.
    let written =
        unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), needed) };
    if written <= 0 {
        return None;
    }
    wide.truncate(written as usize);
    Some(String::from_utf16_lossy(&wide))
}

#[cfg(target_os = "windows")]
fn decode_stderr_bytes(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(utf8) => utf8.to_owned(),
        Err(_) => {
            decode_ansi_cp_acp(bytes).unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
        }
    }
}

#[cfg(target_os = "windows")]
fn run_elevated_exe(exe: &Path, subcommand: &str) -> Result<(), String> {
    let exe_lit = ps_single_quote(&exe.to_string_lossy());
    let arg_lit = ps_single_quote(subcommand);
    let script = format!(
        concat!(
            "$ErrorActionPreference = 'Stop'; ",
            "try {{ ",
            "  $p = Start-Process -FilePath {exe} -ArgumentList {arg} -Verb RunAs -WindowStyle Hidden -Wait -PassThru; ",
            "  if ($null -eq $p) {{ exit 1 }}; ",
            "  exit $p.ExitCode ",
            "}} catch [System.ComponentModel.Win32Exception] {{ ",
            "  if ($_.Exception.NativeErrorCode -eq 1223) {{ exit 1223 }}; ",
            "  [Console]::Error.WriteLine($_.Exception.Message); ",
            "  exit 1 ",
            "}} catch {{ ",
            "  [Console]::Error.WriteLine($_.Exception.Message); ",
            "  exit 1 ",
            "}}"
        ),
        exe = exe_lit,
        arg = arg_lit,
    );
    execute_hidden_powershell(&script)
}

#[cfg(target_os = "windows")]
fn run_elevated_powershell_script(inner_script: &str) -> Result<(), String> {
    let encoded_inner = encode_utf16le_base64(inner_script);
    let ps_exe = ps_single_quote(&system_powershell_exe().to_string_lossy());
    let outer = format!(
        concat!(
            "$ErrorActionPreference = 'Stop'; ",
            "try {{ ",
            "  $p = Start-Process -FilePath {ps_exe} ",
            "    -ArgumentList @('-NoProfile','-NonInteractive','-WindowStyle','Hidden','-EncodedCommand','{encoded}') ",
            "    -Verb RunAs -WindowStyle Hidden -Wait -PassThru; ",
            "  if ($null -eq $p) {{ exit 1 }}; ",
            "  exit $p.ExitCode ",
            "}} catch [System.ComponentModel.Win32Exception] {{ ",
            "  if ($_.Exception.NativeErrorCode -eq 1223) {{ exit 1223 }}; ",
            "  [Console]::Error.WriteLine($_.Exception.Message); ",
            "  exit 1 ",
            "}} catch {{ ",
            "  [Console]::Error.WriteLine($_.Exception.Message); ",
            "  exit 1 ",
            "}}"
        ),
        ps_exe = ps_exe,
        encoded = encoded_inner,
    );
    execute_hidden_powershell(&outer)
}

#[cfg(target_os = "windows")]
fn execute_hidden_powershell(script: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    let encoded = encode_utf16le_base64(script);
    let output = Command::new(system_powershell_exe())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to launch PowerShell elevation helper: {e}"))?;

    match output.status.code() {
        Some(0) => Ok(()),
        Some(1223) => Err("Administrator permission prompt (UAC) was cancelled.".to_owned()),
        other => {
            let stderr = decode_stderr_bytes(&output.stderr).trim().to_owned();
            if stderr.is_empty() {
                Err(format!(
                    "Elevated service command failed (exit code: {})",
                    other.map_or_else(|| "unknown".to_owned(), |c| c.to_string())
                ))
            } else {
                Err(stderr)
            }
        }
    }
}

/// Encodes `script` as UTF-16LE Base64 for PowerShell `-EncodedCommand` (no external crate needed).
fn encode_utf16le_base64(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();

    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;

        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((b1 & 0x0F) << 2) | (b2 >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[b2 & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16le_base64_matches_powershell_encoding() {
        // UTF-16LE of "abc" is [0x61, 0x00, 0x62, 0x00, 0x63, 0x00] -> "YQBiAGMA"
        assert_eq!(encode_utf16le_base64("abc"), "YQBiAGMA");
        assert_eq!(encode_utf16le_base64(""), "");
        assert_eq!(encode_utf16le_base64("A"), "QQA=");
    }

    #[test]
    fn service_state_predicates_are_consistent() {
        assert!(!DaemonServiceState::NotInstalled.is_installed());
        assert!(!DaemonServiceState::UnsupportedPlatform.is_installed());
        assert!(DaemonServiceState::Stopped.is_installed());
        assert!(DaemonServiceState::Running.is_installed());
        assert!(DaemonServiceState::Running.is_running());
        assert!(!DaemonServiceState::Stopped.is_running());
        assert_eq!(DaemonServiceState::NotInstalled.label(), "Not Installed");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn system_sc_exe_is_qualified_under_system32() {
        let sc = system_sc_exe();
        assert!(sc.is_absolute());
        assert!(
            sc.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(r"\system32\sc.exe"),
            "expected qualified System32\\sc.exe path, got {}",
            sc.display()
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn scm_query_succeeds_without_elevation() {
        let state = query_service_state().expect("SCM query should succeed for any user");
        assert_ne!(state, DaemonServiceState::UnsupportedPlatform);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn ps_single_quote_hardens_ascii_and_curly_quotes() {
        assert_eq!(ps_single_quote("C:\\goz\\gozd.exe"), "'C:\\goz\\gozd.exe'");
        assert_eq!(ps_single_quote("O'Brien"), "'O''Brien'");
        assert_eq!(
            ps_single_quote("C:\\O\u{2019}Brien\\gozd.exe"),
            "$('C:\\O' + [string][char]0x2019 + 'Brien\\gozd.exe')"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn decode_stderr_bytes_handles_utf8_and_non_utf8() {
        assert_eq!(decode_stderr_bytes("访问被拒绝".as_bytes()), "访问被拒绝");
        let non_utf8 = b"err: \xb0\xa1 end";
        let decoded = decode_stderr_bytes(non_utf8);
        assert!(decoded.starts_with("err: "));
        assert!(decoded.ends_with(" end"));
    }
}
