//! Runs Ramen directly on the machine's native desktop backend.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(target_os = "windows")]
fn main() -> impl std::process::Termination {
    env_logger::init();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<nsh_app_ramen::App>()),
        platform::AppOptions {
            title: "Ramen".to_owned(),
            app_id: "com.xcmm.ramen".to_owned(),
            single_instance: true,
            size: (1040, 680),
            ..Default::default()
        },
    )
}

#[cfg(not(target_os = "windows"))]
compile_error!("Ramen is a Windows-only NTFS search app.");
