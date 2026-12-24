//! Pinned `gozd` daemon binary version and bundled binary discovery.

use std::path::PathBuf;

/// Pinned `goz` release version compatible with Ramen.
pub const PINNED_GOZ_VERSION: &str = "0.7.2";
/// Pinned `goz` Git tag.
pub const PINNED_GOZ_TAG: &str = "v0.7.2";

/// Locates the bundled pinned `gozd.exe` binary on disk.
///
/// Search order:
/// 1. `RAMEN_GOZD_PATH` environment override (when pointing to an existing file)
/// 2. NSH 0.11.0 `windows.assets` layout (`<exe_dir>\nsh\assets\gozd-stage\gozd.exe`)
/// 3. Sibling `gozd.exe` beside the current executable (legacy layout)
pub fn locate_gozd_binary() -> Option<PathBuf> {
    if let Some(override_path) = std::env::var_os("RAMEN_GOZD_PATH") {
        let candidate = PathBuf::from(override_path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for candidate in packaged_gozd_candidates(dir) {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn packaged_gozd_candidates(exe_dir: &std::path::Path) -> [PathBuf; 3] {
    [
        exe_dir
            .join("nsh")
            .join("assets")
            .join("gozd-stage")
            .join("gozd.exe"),
        exe_dir.join("gozd.exe"),
        exe_dir.join("nsh").join("assets").join("gozd.exe"),
    ]
}

/// Returns the bundled `gozd.exe` path or a clear error if it is missing.
pub fn require_gozd_binary() -> Result<PathBuf, String> {
    locate_gozd_binary().ok_or_else(|| {
        format!(
            "未找到随包捆绑的 gozd.exe ({PINNED_GOZ_TAG})，请重新安装 Ramen 或通过 RAMEN_GOZD_PATH 指定路径。"
        )
    })
}

/// Returns `true` if a `Response::Hello` `server` banner matches [`PINNED_GOZ_VERSION`].
///
/// Accepts banners formatted like `"gozd 0.7.2"` or `"gozd v0.7.2"` (with optional trailing build
/// metadata or whitespace) and rejects mismatched versions such as `"gozd 0.7.0"` or `"gozd 0.7.20"`.
pub fn server_matches_pinned(banner: &str) -> bool {
    let mut parts = banner.split_whitespace();
    let Some(name) = parts.next() else {
        return false;
    };
    if !name.eq_ignore_ascii_case("gozd") {
        return false;
    }
    let Some(raw_ver) = parts.next() else {
        return false;
    };
    let ver = raw_ver
        .strip_prefix('v')
        .or_else(|| raw_ver.strip_prefix('V'))
        .unwrap_or(raw_ver);
    let base_ver = ver.split('+').next().unwrap_or(ver);
    base_ver == PINNED_GOZ_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_banner_matching() {
        assert!(server_matches_pinned("gozd 0.7.2"));
        assert!(server_matches_pinned("gozd v0.7.2"));
        assert!(server_matches_pinned("  GOZD   0.7.2  "));
        assert!(server_matches_pinned("gozd 0.7.2+git"));
        assert!(server_matches_pinned("gozd 0.7.2 (windows)"));

        assert!(!server_matches_pinned(""));
        assert!(!server_matches_pinned("0.7.2"));
        assert!(!server_matches_pinned("gozd"));
        assert!(!server_matches_pinned("gozd 0.7.0"));
        assert!(!server_matches_pinned("gozd 0.7.20"));
        assert!(!server_matches_pinned("gozd 0.7.2-rc1"));
        assert!(!server_matches_pinned("everything 0.7.2"));
    }

    #[test]
    fn packaged_gozd_candidates_prioritize_nsh_assets_layout() {
        let dir = std::path::Path::new("C:\\Apps\\Ramen");
        let candidates = packaged_gozd_candidates(dir);
        assert_eq!(
            candidates[0],
            dir.join("nsh")
                .join("assets")
                .join("gozd-stage")
                .join("gozd.exe")
        );
        assert_eq!(candidates[1], dir.join("gozd.exe"));
    }
}
