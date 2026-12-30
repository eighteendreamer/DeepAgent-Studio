//! The WebView always runs as the desktop user. Only the fixed installation
//! operation may run as root. The worker revalidates both destination and bytes.
use super::{progress, Environment};
use crate::{
    payload::{hash_file, reject_links},
    InstallOptions, Scope,
};
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;
use std::{
    env, fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path, PathBuf},
    process::Command,
};
use tauri::Manager;

#[cfg(target_os = "linux")]
const LEAF: &str = "DeepAgent Studio";
#[cfg(target_os = "macos")]
const LEAF: &str = "DeepAgent Studio.app";
#[cfg(target_os = "linux")]
const SYSTEM: &str = "/opt";
#[cfg(target_os = "macos")]
const SYSTEM: &str = "/Applications";
#[cfg(target_os = "linux")]
const APPIMAGE: &str = "DeepAgent Studio.AppImage";
const DIGEST: &str = env!("DAS_PAYLOAD_HASH");
const WORKER: &str = "--install-machine";
const VERSION: &str = env!("DAS_VERSION");

#[derive(Serialize)]
pub(super) struct InstalledVersion {
    directory: String,
    machine: bool,
    version: String,
}

fn io_error(e: io::Error) -> String {
    format!("安装文件操作失败：{e}")
}
fn size() -> u64 {
    env!("DAS_REQUIRED_BYTES")
        .parse()
        .expect("validated by build.rs")
}
fn user_home() -> Result<PathBuf, String> {
    env::home_dir()
        .filter(|p| p.is_absolute() && p.parent().is_some())
        .ok_or_else(|| "无法定位当前用户目录".into())
}
fn source() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(io_error)?;
    let folder = exe.parent().ok_or("无法定位安装器目录")?;
    #[cfg(target_os = "macos")]
    let folder = folder
        .parent()
        .ok_or("无法定位安装器资源")?
        .join("Resources");
    Ok(folder.join("desktop.payload"))
}
pub(super) fn selected_directory(path: PathBuf) -> PathBuf {
    if path.file_name().is_some_and(|name| name == LEAF) {
        path
    } else {
        path.join(LEAF)
    }
}
pub(super) fn destination(text: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(text);
    if !p.is_absolute()
        || text.chars().any(char::is_control)
        || p.file_name().is_none_or(|n| n != LEAF)
        || p.components().count() < 3
        || p.components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("请选择有效的安装文件夹".into());
    }
    reject_links(&p)?;
    Ok(p)
}
fn validate(scope: Scope, text: &str) -> Result<PathBuf, String> {
    let root = destination(text)?;
    if scope == Scope::Machine {
        if !root.starts_with(SYSTEM) {
            return Err(format!("所有用户安装请选择 {SYSTEM} 或其受保护的子目录。"));
        }
        trusted_parents(&root)?;
    } else if root.starts_with(SYSTEM) {
        return Err(format!("安装至 {SYSTEM} 请切换为所有用户。"));
    }
    Ok(root)
}
fn trusted_parents(path: &Path) -> Result<(), String> {
    reject_links(path)?;
    for parent in path.ancestors().skip(1) {
        match fs::symlink_metadata(parent) {
            Ok(meta) => {
                let admin_group = cfg!(target_os = "macos") && meta.gid() == 80;
                if !meta.is_dir()
                    || meta.uid() != 0
                    || meta.mode() & 0o002 != 0
                    || (!admin_group && meta.mode() & 0o020 != 0)
                {
                    return Err("全用户安装路径必须由系统管理员管理".into());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(io_error(e)),
        }
    }
    Ok(())
}
fn free_space(root: &Path) -> Result<u64, String> {
    let existing = root
        .ancestors()
        .skip(1)
        .find(|d| d.is_dir())
        .ok_or("找不到目标磁盘")?;
    fs2::available_space(existing).map_err(io_error)
}
#[cfg(target_os = "linux")]
fn identity(root: &Path) -> Result<String, String> {
    // Do not replace a directory containing unrelated content during upgrade.
    let record = root.join(".deepagent-version");
    let image = root.join(APPIMAGE);
    reject_links(&record)?;
    reject_links(&image)?;
    if !image.is_file() || !record.is_file() || fs::read_dir(root).map_err(io_error)?.count() != 2 {
        return Err("目标位置已有其他文件，请更换安装位置。".into());
    }
    let data = fs::read_to_string(record).map_err(io_error)?;
    data.strip_prefix("com.deepagent.studio\n")
        .map(str::to_owned)
        .ok_or_else(|| "无法识别已有安装".into())
}
#[cfg(target_os = "macos")]
fn identity(root: &Path) -> Result<String, String> {
    let plist = root.join("Contents/Info.plist");
    reject_links(&plist)?;
    let field = |key: &str| -> Result<String, String> {
        let out = Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print :{key}")])
            .arg(&plist)
            .output()
            .map_err(io_error)?;
        if !out.status.success() {
            return Err("无法识别已有的应用包，请选择其他位置。".into());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let binary = root.join("Contents/MacOS/deepagent-desktop");
    reject_links(&binary)?;
    if field("CFBundleIdentifier")? != "com.deepagent.studio" || !binary.is_file() {
        return Err("应用包标识不匹配，已停止安装。".into());
    }
    field("CFBundleShortVersionString")
}
fn existing(root: &Path, scope: Scope) -> Result<Option<InstalledVersion>, String> {
    if !root.try_exists().map_err(io_error)? {
        return Ok(None);
    }
    if scope == Scope::Machine && fs::symlink_metadata(root).map_err(io_error)?.uid() != 0 {
        return Err("不能覆盖非系统所有的应用，请更换安装位置。".into());
    }
    Ok(Some(InstalledVersion {
        directory: root.display().to_string(),
        machine: scope == Scope::Machine,
        version: identity(root)?,
    }))
}
pub(super) fn check_env(
    scope: Option<Scope>,
    directory: Option<String>,
) -> Result<Environment, String> {
    let scope = scope.unwrap_or_default();
    let default = match scope {
        Scope::Personal => user_home()?.join("Applications"),
        Scope::Machine => PathBuf::from(SYSTEM),
    }
    .join(LEAF);
    let directory = directory.unwrap_or_else(|| default.display().to_string());
    let root = destination(&directory)?;
    let (installed, destination_error) =
        match validate(scope, &directory).and_then(|p| existing(&p, scope)) {
            Ok(installation) => (installation, None),
            Err(e) => (None, Some(e)),
        };
    Ok(Environment {
        destination_error,
        platform: env::consts::OS,
        arch: env::consts::ARCH,
        scope,
        directory,
        available_bytes: free_space(&root)?,
        required_bytes: size().saturating_add(64 * 1024 * 1024),
        webview_version: None,
        installed,
        target_version: VERSION.into(),
        payload_available: !DIGEST.is_empty() && source()?.is_file(),
    })
}

// Commit on the target filesystem. A fresh install cannot clobber a racing
// destination. An upgrade atomically exchanges the two complete directories.
fn publish(staged: &Path, root: &Path, upgrade: bool) -> Result<(), String> {
    let name =
        |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string());
    let (from, to) = (name(staged)?, name(root)?);
    // SAFETY: both paths are live, NUL-terminated strings for the entire call.
    #[cfg(target_os = "linux")]
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            if upgrade {
                libc::RENAME_EXCHANGE
            } else {
                libc::RENAME_NOREPLACE
            },
        )
    };
    #[cfg(target_os = "macos")]
    let rc = unsafe {
        libc::renamex_np(
            from.as_ptr(),
            to.as_ptr(),
            if upgrade {
                libc::RENAME_SWAP
            } else {
                libc::RENAME_EXCL
            },
        )
    };
    if rc != 0 {
        return Err(io_error(io::Error::last_os_error()));
    }
    Ok(())
}
fn stage_and_install(
    root: &Path,
    scope: Scope,
    payload: &Path,
    expected: &str,
) -> Result<(), String> {
    if expected.is_empty() || !fs::symlink_metadata(payload).map_err(io_error)?.is_file() {
        return Err("安装包缺失或类型无效".into());
    }
    let parent = root.parent().ok_or("安装位置无效")?;
    let upgrade = existing(root, scope)?.is_some();
    if free_space(root)? < size().saturating_add(64 * 1024 * 1024) {
        return Err("目标磁盘空间不足".into());
    }
    fs::create_dir_all(parent).map_err(io_error)?;
    let temp = tempfile::Builder::new()
        .prefix(".deepagent-setup-")
        .tempdir_in(parent)
        .map_err(io_error)?;
    let staged = temp.path().join(LEAF);
    #[cfg(target_os = "linux")]
    fs::create_dir(&staged).map_err(io_error)?;
    #[cfg(target_os = "linux")]
    let copy = staged.join(APPIMAGE);
    #[cfg(target_os = "macos")]
    let copy = temp.path().join("desktop.zip");
    // Never inherit setuid bits or trust a separately writable sidecar after checking it.
    io::copy(
        &mut fs::File::open(payload).map_err(io_error)?,
        &mut fs::File::create_new(&copy).map_err(io_error)?,
    )
    .map_err(io_error)?;
    if hash_file(&copy)? != expected {
        return Err("安装包完整性校验失败，请重新下载安装包。".into());
    }
    #[cfg(target_os = "linux")]
    {
        for path in [&copy, &staged] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(io_error)?;
        }
        let record = staged.join(".deepagent-version");
        fs::write(&record, format!("com.deepagent.studio\n{VERSION}")).map_err(io_error)?;
        fs::set_permissions(record, fs::Permissions::from_mode(0o644)).map_err(io_error)?;
    }
    #[cfg(target_os = "macos")]
    {
        if !Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&copy)
            .arg(temp.path())
            .status()
            .map_err(io_error)?
            .success()
        {
            return Err("展开 macOS 应用包失败".into());
        }
    }
    identity(&staged)?;
    if existing(root, scope)?.is_some() != upgrade {
        return Err("安装过程中目标位置已变化，请重新检查。".into());
    }
    publish(&staged, root, upgrade)?;
    if let Err(e) = verify(root, expected) {
        if let Err(rollback) = publish(root, &staged, upgrade) {
            // A failed exchange must not drop the only copy of the previous app.
            let backup = temp.keep();
            return Err(format!(
                "{e}。回滚失败（{rollback}），已保留暂存目录 {}",
                backup.display()
            ));
        }
        return Err(e);
    }
    Ok(())
}
fn verify(root: &Path, _expected: &str) -> Result<(), String> {
    reject_links(root)?;
    identity(root)?;
    #[cfg(target_os = "linux")]
    if hash_file(&root.join(APPIMAGE))? != _expected {
        return Err("AppImage 安装校验失败".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn authorize(exe: &Path, root: &Path, menu: bool) -> Result<(), String> {
    let output = Command::new("/usr/bin/pkexec")
        .arg(exe)
        .arg(WORKER)
        .arg(root)
        .arg(menu.to_string())
        .output()
        .map_err(|e| format!("无法启动 pkexec，请检查 PolicyKit 和桌面授权代理：{e}"))?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err("AUTH_CANCELLED".into()),
        Some(127) => Err("无法取得管理员权限，请检查 PolicyKit 授权代理。".into()),
        _ => Err(format!(
            "全用户安装失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}
#[cfg(target_os = "macos")]
fn authorize(exe: &Path, root: &Path, _menu: bool) -> Result<(), String> {
    // Arguments are data. AppleScript quotes each for the privileged shell.
    let script = r#"on run argv
        try
            do shell script (quoted form of (item 1 of argv) & " --install-machine " & quoted form of (item 2 of argv) & " false") with administrator privileges
        on error number -128
            return "AUTH_CANCELLED"
        end try
    end run"#;
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .arg(exe)
        .arg(root)
        .output()
        .map_err(io_error)?;
    if String::from_utf8_lossy(&out.stdout).trim() == "AUTH_CANCELLED" {
        return Err("AUTH_CANCELLED".into());
    }
    if !out.status.success() {
        return Err(format!(
            "全用户安装失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}
pub(super) fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    // SAFETY: geteuid has no preconditions.
    let admin = unsafe { libc::geteuid() == 0 };
    if args.first().is_some_and(|a| a == WORKER) {
        let [_, directory, menu] = &args[..] else {
            return Err("全用户安装参数无效".into());
        };
        if !admin {
            return Err("全用户安装需要管理员授权".into());
        }
        let _menu = menu.parse::<bool>().map_err(|e| e.to_string())?;
        let root = validate(Scope::Machine, directory)?;
        stage_and_install(&root, Scope::Machine, &source()?, DIGEST)?;
        #[cfg(target_os = "linux")]
        {
            let entry = Path::new("/usr/share/applications/com.deepagent.studio.setup.desktop");
            trusted_parents(entry)?;
            launcher(entry, &root, _menu)?;
        }
        return Ok(());
    }
    if admin {
        return Err("请以普通桌面用户启动，选择所有用户后将由系统请求管理员授权。".into());
    }
    super::open_window()
}
pub(super) fn run_install(app: &tauri::AppHandle, options: &InstallOptions) -> Result<(), String> {
    let root = validate(options.scope, &options.directory)?;
    let total = size();
    progress(app, "preparing", 0, 0, total);
    if DIGEST.is_empty() || !source()?.is_file() {
        return Err("缺少安装包，请保留完整的安装器文件。".into());
    }
    existing(&root, options.scope)?;
    progress(app, "installing", 0, 0, total);
    match options.scope {
        Scope::Machine => authorize(
            &env::current_exe().map_err(io_error)?,
            &root,
            options.start_menu_shortcut,
        )?,
        Scope::Personal => stage_and_install(&root, options.scope, &source()?, DIGEST)?,
    }
    progress(app, "verifying", 96, total, total);
    verify(&root, DIGEST)?;
    progress(app, "options", 98, total, total);
    Ok(())
}

#[cfg(target_os = "linux")]
fn launcher(file: &Path, root: &Path, enabled: bool) -> Result<(), String> {
    use std::io::Write;
    // Desktop Entry Exec has two escaping layers and expands % field codes.
    let exe = root.join(APPIMAGE);
    let mut quoted = String::new();
    for ch in exe.to_str().ok_or("路径编码无效")?.chars() {
        match ch {
            '%' => quoted.push_str("%%"),
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(ch);
            }
            _ => quoted.push(ch),
        }
    }
    let content = format!("[Desktop Entry]\nType=Application\nName=DeepAgent Studio\nExec=\"{quoted}\"\nTerminal=false\nCategories=Development;\n");
    reject_links(file)?;
    if file.try_exists().map_err(io_error)? {
        if !file.is_file() || fs::read_to_string(file).map_err(io_error)? != content {
            return if enabled {
                Err("已有其他启动项，已保留原文件。".into())
            } else {
                Ok(())
            };
        }
        if !enabled {
            fs::remove_file(file).map_err(io_error)?;
        }
    } else if enabled {
        let parent = file.parent().ok_or("快捷方式目录无效")?;
        fs::create_dir_all(parent).map_err(io_error)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
        temp.write_all(content.as_bytes()).map_err(io_error)?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(io_error)?;
        temp.persist_noclobber(file)
            .map_err(|e| io_error(e.error))?;
    }
    Ok(())
}
pub(super) fn apply(app: &tauri::AppHandle, options: &InstallOptions) -> Result<u64, String> {
    let root = validate(options.scope, &options.directory)?;
    let paths = app.path();
    #[cfg(target_os = "linux")]
    {
        let name = "com.deepagent.studio.setup.desktop";
        if options.scope == Scope::Personal {
            launcher(
                &paths
                    .data_dir()
                    .map_err(|e| e.to_string())?
                    .join("applications")
                    .join(name),
                &root,
                options.start_menu_shortcut,
            )?;
        }
        launcher(
            &paths
                .config_dir()
                .map_err(|e| e.to_string())?
                .join("autostart")
                .join(name),
            &root,
            options.autostart,
        )?;
        if let Ok(folder) = paths.desktop_dir() {
            launcher(&folder.join(name), &root, options.desktop_shortcut)?;
        } else if options.desktop_shortcut {
            return Err("无法定位当前账户的桌面目录".into());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let link = paths.desktop_dir().map_err(|e| e.to_string())?.join(LEAF);
        if fs::read_link(&link).is_ok_and(|p| p == root) {
            if !options.desktop_shortcut {
                fs::remove_file(link).map_err(io_error)?;
            }
        } else if options.desktop_shortcut {
            std::os::unix::fs::symlink(root, link).map_err(io_error)?;
        }
    }
    Ok(size())
}
pub(super) fn launch(options: &InstallOptions) -> Result<(), String> {
    let root = validate(options.scope, &options.directory)?;
    verify(&root, DIGEST)?;
    #[cfg(target_os = "linux")]
    {
        let mut child = Command::new(root.join(APPIMAGE))
            .current_dir(&root)
            .spawn()
            .map_err(io_error)?;
        std::thread::sleep(std::time::Duration::from_millis(350));
        if let Some(status) = child.try_wait().map_err(io_error)? {
            return Err(format!(
                "AppImage 启动后退出（{status}），请检查 FUSE 环境。"
            ));
        }
    }
    #[cfg(target_os = "macos")]
    if !Command::new("/usr/bin/open")
        .arg(root)
        .status()
        .map_err(io_error)?
        .success()
    {
        return Err("无法打开已安装的应用".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_preserves_product_leaf_and_scope_boundaries() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let root = selected_directory(dir.join("含 空格"));
        assert_eq!(selected_directory(root.clone()), root);
        assert_eq!(
            validate(Scope::Personal, root.to_str().unwrap()).unwrap(),
            root
        );
        assert!(validate(Scope::Machine, root.to_str().unwrap()).is_err());
        assert!(validate(Scope::Personal, &format!("{SYSTEM}/{LEAF}")).is_err());
        for path in [
            format!("{SYSTEM}/../{LEAF}"),
            format!("{SYSTEM}/bad\npath/{LEAF}"),
            format!("{SYSTEM}/Other"),
            format!("{SYSTEM}2/{LEAF}"),
        ] {
            assert!(validate(Scope::Machine, &path).is_err());
        }
        let alias = dir.join("alias");
        std::os::unix::fs::symlink(&dir, &alias).unwrap();
        assert!(destination(alias.join(LEAF).to_str().unwrap()).is_err());
    }

    #[test]
    fn publishing_is_exclusive_and_upgrade_keeps_previous_copy_until_verified() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("staging");
        let b = temp.path().join(LEAF);
        fs::create_dir(&a).unwrap();
        fs::write(a.join("fixture"), "v1").unwrap();
        publish(&a, &b, false).unwrap();
        fs::create_dir(&a).unwrap();
        fs::write(a.join("fixture"), "v2").unwrap();
        assert!(publish(&a, &b, false).is_err());
        publish(&a, &b, true).unwrap();
        assert_eq!(fs::read_to_string(a.join("fixture")).unwrap(), "v1");
        assert_eq!(fs::read_to_string(b.join("fixture")).unwrap(), "v2");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn appimage_digest_and_directory_ownership_guard_install_and_upgrade() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(LEAF);
        let file = temp.path().join("fixture");
        fs::write(&file, "first").unwrap();
        let install = |hash: &str| stage_and_install(&root, Scope::Personal, &file, hash);
        assert!(install("wrong").is_err());
        assert!(!root.exists());
        let digest = hash_file(&file).unwrap();
        install(&digest).unwrap();
        assert_eq!(
            fs::metadata(root.join(APPIMAGE)).unwrap().mode() & 0o7777,
            0o755
        );
        fs::write(&file, "second").unwrap();
        assert!(install(&digest).is_err());
        assert_eq!(fs::read_to_string(root.join(APPIMAGE)).unwrap(), "first");
        install(&hash_file(&file).unwrap()).unwrap();
        assert_eq!(fs::read_to_string(root.join(APPIMAGE)).unwrap(), "second");
        fs::write(root.join("unrelated"), "keep").unwrap();
        assert!(install(&hash_file(&file).unwrap()).is_err());
        assert_eq!(fs::read_to_string(root.join("unrelated")).unwrap(), "keep");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_quotes_exec_and_preserves_other_launchers() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("apps/test.desktop");
        let root = temp.path().join("100% $HOME \"测试\"").join(LEAF);
        launcher(&file, &root, true).unwrap();
        let data = fs::read_to_string(&file).unwrap();
        assert!(data.contains(r#"100%% \\$HOME \\"测试\\""#));
        launcher(&file, &root, false).unwrap();
        assert!(!file.exists());
        fs::write(&file, "personal").unwrap();
        assert!(launcher(&file, &root, true).is_err());
        launcher(&file, &root, false).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), "personal");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_archive_round_trip_uses_real_ditto_and_bundle_identifier() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let app = dir.join(LEAF);
        let contents = app.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::write(contents.join("MacOS/deepagent-desktop"), "fixture").unwrap();
        fs::write(contents.join("Info.plist"), r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.deepagent.studio</string><key>CFBundleShortVersionString</key><string>1.0.0</string></dict></plist>"#).unwrap();
        let zip = dir.join("fixture.zip");
        assert!(Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&zip)
            .status()
            .unwrap()
            .success());
        let root = dir.join("测试 目录").join(LEAF);
        stage_and_install(&root, Scope::Personal, &zip, &hash_file(&zip).unwrap()).unwrap();
        assert_eq!(identity(&root).unwrap(), "1.0.0");
    }
}
