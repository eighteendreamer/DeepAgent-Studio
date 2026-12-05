// Prevent a console window on Windows for both debug and release installers.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    if deepagent_app_core::git_service::network_worker_entry() {
        return;
    }
    deepagent_desktop_lib::run();
}
