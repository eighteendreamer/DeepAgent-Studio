//! Official Windows Installer administrative extraction, not system installation.
//! https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/msiexec

use std::path::Path;

use deepagent_core::error::{CoreError, Result};

#[cfg(windows)]
pub(super) fn extract_into(package: &Path, destination: &Path) -> Result<()> {
    use std::ffi::OsString;
    use std::os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    std::fs::create_dir_all(destination)
        .map_err(|error| CoreError::Other(format!("create MSI resource directory: {error}")))?;
    // Resolve the OS binary without trusting the workspace or PATH.
    let mut buffer = [0u16; 260];
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(CoreError::Other(format!(
            "locate Windows Installer: {}",
            std::io::Error::last_os_error()
        )));
    }
    let executable =
        std::path::PathBuf::from(OsString::from_wide(&buffer[..length])).join("msiexec.exe");
    let package = super::shell_execute_path(package);
    let destination =
        super::shell_execute_path(&std::fs::canonicalize(destination).map_err(|error| {
            CoreError::Other(format!("resolve MSI resource directory: {error}"))
        })?);
    if destination
        .as_os_str()
        .encode_wide()
        .any(|unit| unit == u16::from(b'"'))
    {
        return Err(CoreError::invalid(
            "MSI resource directory contains a quotation mark",
        ));
    }
    // MSI parses PROPERTY="value with spaces" itself. Command::arg would
    // quote the entire PROPERTY=value token instead, which MSI rejects (1639).
    // The validated path stays data inside quotes; no shell is involved.
    let mut target_directory = OsString::from("TARGETDIR=\"");
    target_directory.push(destination.as_os_str());
    target_directory.push("\"");
    let status = std::process::Command::new(executable)
        .arg("/a")
        .arg(package)
        .arg("/qn")
        .arg("/norestart")
        .raw_arg(target_directory)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW; no runas or UAC.
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| CoreError::Other(format!("extract MSI resource: {error}")))?;
    if !status.success() {
        return Err(CoreError::Other(format!(
            "MSI resource extraction exited with {status}"
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn extract_into(_package: &Path, _destination: &Path) -> Result<()> {
    Err(CoreError::invalid(
        "MSI extraction is supported only on Windows",
    ))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn invalid_package_reports_the_windows_installer_failure() {
        let root = tempfile::tempdir().unwrap();
        let package = root.path().join("invalid.msi");
        std::fs::write(&package, b"not an MSI").unwrap();
        let error = extract_into(&package, &root.path().join("payload")).unwrap_err();
        assert!(error.to_string().contains("MSI resource extraction exited"));
    }

    #[tokio::test]
    #[ignore = "requires DEEPAGENT_LIBREOFFICE_TEST_PACKAGE pointing to the verified upstream MSI"]
    async fn libreoffice_real_package_installs_through_the_managed_runtime_service() {
        use std::os::windows::process::CommandExt;
        use std::path::PathBuf;
        use std::sync::Arc;

        use crate::runtime_service::{default_registry, Downloader, ProgressFn, RuntimeService};

        struct LocalPackage(PathBuf);
        #[async_trait::async_trait]
        impl Downloader for LocalPackage {
            async fn download(
                &self,
                _url: &str,
                destination: &Path,
                _cancel: &tokio_util::sync::CancellationToken,
                progress: &ProgressFn,
            ) -> Result<()> {
                let bytes = std::fs::copy(&self.0, destination).map_err(|error| {
                    CoreError::Other(format!("copy acceptance package: {error}"))
                })?;
                progress(bytes, Some(bytes));
                Ok(())
            }
        }

        let package = std::env::var_os("DEEPAGENT_LIBREOFFICE_TEST_PACKAGE")
            .expect("provide the verified upstream MSI path");
        let root = tempfile::Builder::new()
            .prefix("libreoffice acceptance ")
            .tempdir()
            .unwrap();
        let mut entry = default_registry()
            .into_iter()
            .find(|entry| entry.id == "libreoffice")
            .unwrap();
        entry.system_probe_paths.clear();
        let service = RuntimeService::with_registry(
            &[root.path().join("runtimes")],
            Arc::new(LocalPackage(package.into())),
            vec![entry],
        )
        .with_state_root(root.path());
        let installed = service
            .install("libreoffice", Arc::new(|_, _| {}))
            .await
            .unwrap();
        assert!(installed.installed);
        assert!(installed.checksum_pinned);
        let installed_dir = service.installed_path("libreoffice").unwrap();
        assert!(installed_dir.ends_with("office/libreoffice-26.2.4.2"));
        assert!(installed_dir.join("program/soffice.exe").is_file());
        let version = std::process::Command::new(installed_dir.join("program/soffice.com"))
            .args(["--headless", "--version"])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(version.status.success());
        let version = String::from_utf8_lossy(&version.stdout);
        assert!(version.contains("LibreOffice 26.2.4.2"), "{version}");
        println!("Managed-runtime acceptance passed: {}", version.trim());
        drop(service);
        root.close().unwrap();
    }
}
