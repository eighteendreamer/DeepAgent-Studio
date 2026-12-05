// Match Tauri's Windows GUI subsystem while retaining explicit redirected pipes.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    if !deepagent_workspace::git_sdk::network::worker_entry() {
        std::process::exit(2);
    }
}
