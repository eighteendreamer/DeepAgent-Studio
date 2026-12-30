use super::{progress, Environment};
use crate::{
    elevation,
    payload::{hash_file, Manifest},
    platform, InstallOptions, Scope, MAIN_EXE,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

fn manifest() -> Result<Manifest, String> {
    if embedded::MANIFEST.is_empty() {
        return Err("开发模式未嵌入 NSIS 包；界面可预览，但不能执行安装".into());
    }
    Manifest::parse(embedded::MANIFEST)
}

fn embedded_setup(scope: Scope) -> Result<&'static [u8], String> {
    use windows::{
        core::{w, PCWSTR},
        Win32::System::LibraryLoader::{FindResourceW, LoadResource, LockResource, SizeofResource},
    };
    let name = match scope {
        Scope::Personal => w!("DAS_PERSONAL"),
        Scope::Machine => w!("DAS_MACHINE"),
    };
    // RT_RCDATA = MAKEINTRESOURCEW(10). With a null module handle the
    // resource belongs to this executable and stays mapped for its lifetime.
    unsafe {
        let resource = FindResourceW(None, name, PCWSTR(10usize as _));
        if resource.is_invalid() {
            return Err("未找到对应安装范围的 NSIS 包".into());
        }
        let size = SizeofResource(None, resource) as usize;
        let data = LockResource(LoadResource(None, resource).map_err(|e| e.to_string())?);
        if data.is_null() || size == 0 {
            return Err("无法读取内嵌 NSIS 包".into());
        }
        Ok(std::slice::from_raw_parts(data.cast(), size))
    }
}

fn extract_setup(scope: Scope) -> Result<(tempfile::TempDir, PathBuf), String> {
    let meta = manifest()?;
    let payload = embedded_setup(scope)?;
    let (hash, parent) = match scope {
        Scope::Personal => (meta.setup_sha256.as_str(), std::env::temp_dir()),
        Scope::Machine => (embedded::MACHINE_HASH, platform::program_files()?),
    };
    // Never run elevated code out of a user-controlled temporary directory.
    let dir = tempfile::Builder::new()
        .prefix("deepagent-setup-")
        .tempdir_in(parent)
        .map_err(|e| format!("创建安装暂存目录失败：{e}"))?;
    if platform::available_space(dir.path())? < payload.len() as u64 + 64 * 1024 * 1024 {
        return Err("安装暂存目录所在磁盘空间不足".into());
    }
    let exe = dir.path().join("setup.exe");
    fs::write(&exe, payload).map_err(|e| format!("释放 NSIS 安装包失败：{e}"))?;
    if hash_file(&exe)? != hash {
        return Err("内嵌安装包完整性校验失败".into());
    }
    Ok((dir, exe))
}

fn validate_root(
    scope: Scope,
    root: &Path,
    installed: Option<&platform::InstalledVersion>,
) -> Result<(), String> {
    if let Some(previous) = installed {
        if previous.machine != (scope == Scope::Machine)
            || !Path::new(&previous.directory).eq_ignore_ascii_case_path(root)
        {
            return Err("请沿用已有安装范围和位置，或先卸载旧版本。".into());
        }
    }
    if scope == Scope::Machine {
        let program_files = platform::program_files()?;
        if !root
            .ancestors()
            .skip(1)
            .any(|p| p.eq_ignore_ascii_case_path(&program_files))
            || !root
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(std::ffi::OsStr::new(crate::PRODUCT)))
        {
            return Err(format!(
                "所有用户安装请选择 {} 或其子目录。",
                program_files.display()
            ));
        }
    }
    Ok(())
}

pub(super) fn check_env(
    scope: Option<Scope>,
    directory: Option<String>,
) -> Result<Environment, String> {
    let installed = platform::installed_version()?;
    let scope = scope.unwrap_or_else(|| {
        if installed.as_ref().is_some_and(|i| i.machine) {
            Scope::Machine
        } else {
            Scope::Personal
        }
    });
    let root = match directory
        .as_deref()
        .or_else(|| installed.as_ref().map(|i| i.directory.as_str()))
    {
        Some(path) => platform::destination(path)?,
        None => platform::destination(&platform::default_directory(scope)?.to_string_lossy())?,
    };
    validate_root(scope, &root, installed.as_ref())?;
    let meta = if embedded::MANIFEST.is_empty() {
        None
    } else {
        Some(manifest()?)
    };
    Ok(Environment {
        destination_error: None,
        platform: "windows",
        arch: std::env::consts::ARCH,
        scope,
        directory: root.to_string_lossy().into_owned(),
        available_bytes: platform::available_space(&root)?,
        required_bytes: meta
            .as_ref()
            .map_or(0, |m| m.installed_bytes.saturating_add(64 * 1024 * 1024)),
        webview_version: platform::webview_version(),
        installed,
        target_version: meta
            .as_ref()
            .map_or(env!("CARGO_PKG_VERSION").into(), |m| m.version.clone()),
        payload_available: meta.is_some(),
    })
}

pub(super) fn run_install(app: &tauri::AppHandle, options: &InstallOptions) -> Result<(), String> {
    let meta = manifest()?;
    let root = platform::destination(&options.directory)?;
    validate_root(
        options.scope,
        &root,
        platform::installed_version()?.as_ref(),
    )?;
    if platform::available_space(&root)? < meta.installed_bytes.saturating_add(64 * 1024 * 1024) {
        return Err("安装磁盘空间不足".into());
    }
    progress(app, "preparing", 0, 0, meta.installed_bytes);
    if options.scope == Scope::Machine {
        elevation::run_machine(options, || {
            progress(app, "installing", 0, 0, meta.installed_bytes)
        })?;
        progress(
            app,
            "verifying",
            96,
            meta.installed_bytes,
            meta.installed_bytes,
        );
        meta.ensure_files_present(&root)?;
    } else {
        platform::check_writable(&root)?;
        let (_temporary, setup) = extract_setup(Scope::Personal)?;
        crate::engine::run_nsis(&setup, &meta, &root, |value| {
            progress(
                app,
                value.phase,
                value.percent,
                value.written_bytes,
                value.total_bytes,
            )
        })?;
    }
    progress(
        app,
        "options",
        98,
        meta.installed_bytes,
        meta.installed_bytes,
    );
    Ok(())
}

trait WindowsPathEq {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}
impl WindowsPathEq for Path {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .trim_end_matches('\\')
            .replace('/', "\\")
            .eq_ignore_ascii_case(
                &other
                    .to_string_lossy()
                    .trim_end_matches('\\')
                    .replace('/', "\\"),
            )
    }
}

pub(super) fn apply(_app: &tauri::AppHandle, options: &InstallOptions) -> Result<u64, String> {
    if options.scope == Scope::Personal {
        platform::shortcuts(
            Path::new(&options.directory),
            options.desktop_shortcut,
            options.start_menu_shortcut,
            options.scope,
        )?;
    }
    crate::options::apply(
        &platform::UserRegistry,
        &options.directory,
        options.add_to_path,
        options.autostart,
    )?;
    platform::broadcast_environment();
    Ok(manifest()?.installed_bytes)
}
pub(super) fn launch(options: &InstallOptions) -> Result<(), String> {
    let meta = manifest()?;
    let root = platform::destination(&options.directory)?;
    let exe = root.join(MAIN_EXE);
    crate::payload::reject_links(&exe)?;
    meta.ensure_files_present(&root)?;
    let mut child = Command::new(exe)
        .current_dir(&root)
        .spawn()
        .map_err(|e| format!("启动主程序失败：{e}"))?;
    std::thread::sleep(Duration::from_millis(250));
    if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
        return Err(format!("主程序启动后立即退出：{status}"));
    }
    Ok(())
}

fn machine_install(args: &[String]) -> Result<(), String> {
    let [desktop, menu, directory] = args else {
        return Err("全用户安装参数无效".into());
    };
    let desktop = desktop.parse::<bool>().map_err(|e| e.to_string())?;
    let menu = menu.parse::<bool>().map_err(|e| e.to_string())?;
    let meta = manifest()?;
    let root = platform::destination(directory)?;
    let previous = platform::installed_for(true)?;
    validate_root(Scope::Machine, &root, previous.as_ref())?;
    if previous.is_none()
        && root.try_exists().map_err(|e| e.to_string())?
        && fs::read_dir(&root)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("全用户安装目录已包含其他文件，请选择空目录。".into());
    }
    // Reject pre-existing junctions in the tree before NSIS writes through
    // them, including files outside Tauri's resource list.
    if root.exists() {
        for entry in &meta.files {
            crate::payload::reject_links(&root.join(&entry.path))?;
        }
        crate::payload::reject_links(&root.join("uninstall.exe"))?;
    }
    let (_temporary, setup) = extract_setup(Scope::Machine)?;
    if platform::available_space(&root)? < meta.installed_bytes.saturating_add(64 * 1024 * 1024) {
        return Err("安装磁盘空间不足".into());
    }
    crate::engine::run_nsis(&setup, &meta, &root, |_| {})?;
    let record = platform::installed_for(true)?.ok_or("未检测到全用户安装记录")?;
    validate_root(Scope::Machine, &root, Some(&record))?;
    if record.version != meta.version {
        return Err("全用户安装版本不匹配".into());
    }
    platform::shortcuts(&root, desktop, menu, Scope::Machine)
}

pub(super) fn run() -> Result<(), String> {
    let elevated = unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() };
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == elevation::WORKER) {
        if !elevated {
            return Err("全用户安装需要管理员授权".into());
        }
        return machine_install(&args[1..]);
    }
    if elevated {
        return elevation::relaunch_as_user()
            .map_err(|e| format!("无法以桌面用户身份打开安装界面，请从普通桌面重新运行：{e}"));
    }
    // This branch runs before Builder/build creates any WebView.
    if platform::webview_version().is_none() {
        if platform::installed_for(true)?.is_some() {
            return Err("请先安装 WebView2，再升级所有用户版本。".into());
        }
        let (_temporary, setup) = extract_setup(Scope::Personal)?;
        let status = Command::new(setup)
            .status()
            .map_err(|e| format!("打开原生安装向导失败：{e}"))?;
        if !status.success() {
            return Err(format!("原生安装向导未成功完成：{status}"));
        }
        return Ok(());
    }
    super::open_window()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_cannot_change_scope_or_directory() {
        let existing = platform::InstalledVersion {
            version: "1.0".into(),
            directory: r"G:\Apps\DeepAgent Studio".into(),
            machine: false,
        };
        let same = Path::new(r"g:\apps\DeepAgent Studio");
        assert!(validate_root(Scope::Personal, same, Some(&existing)).is_ok());
        assert!(validate_root(Scope::Machine, same, Some(&existing)).is_err());
        assert!(validate_root(Scope::Personal, Path::new(r"G:\New"), Some(&existing)).is_err());
    }

    #[test]
    fn machine_worker_restricts_the_target_to_the_product_under_program_files() {
        let parent = platform::program_files().unwrap();
        let default = platform::default_directory(Scope::Machine).unwrap();
        assert!(validate_root(Scope::Machine, &default, None).is_ok());
        assert!(validate_root(Scope::Machine, &parent.join("Other"), None).is_err());
        assert!(validate_root(
            Scope::Machine,
            &parent
                .with_file_name("Program Files Fake")
                .join(crate::PRODUCT),
            None
        )
        .is_err());
        assert!(validate_root(
            Scope::Machine,
            &std::env::temp_dir().join(crate::PRODUCT),
            None
        )
        .is_err());
        assert!(machine_install(&[]).is_err());
    }
}
