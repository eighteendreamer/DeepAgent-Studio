//! Managed-runtime manager (office-agent Phase 2).
//!
//! Heavy runtimes (speech models, pdfium, pandoc, LibreOffice) are **not**
//! bundled in the installer. They are downloaded on demand into the configured
//! active runtimes directory, not `PATH`. Downloads with a known SHA-256 are
//! verified before install; otherwise their digest is recorded on first use.
//! Legacy runtime directories can remain as read-only lookup roots so
//! moving resources does not break already-installed capabilities. When a
//! runtime is absent the
//! caller falls back to a pure-Rust Tier C path (handled by the consumer).
//!
//! The core (registry / resolution / install-dir selection / checksum verify /
//! archive extract) is pure Rust and unit-tested with a mock downloader. The
//! actual HTTP fetch is an injected [`Downloader`]; a reqwest-backed
//! implementation lives behind the `runtimes` feature.
//!
//! Registry checksums take precedence over locally recorded checksums. A first
//! download without either establishes a local baseline, not upstream authenticity.
//! Multi-file snapshots retain their explicit immutable-revision policy.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_core::error::{CoreError, Result};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::atomic_file::write_file_atomically;
use crate::install_ledger::LedgerStore;

use crate::dto::{RuntimeProgressDto, RuntimeStatusDto};

pub(crate) mod inspection;
mod migration;
pub(crate) mod process;
pub use migration::{copy_legacy_runtime_dir, import_bundled_runtimes};
pub mod language_servers;
mod msi;
mod status_cache;

#[path = "probe_cache.rs"]
mod probe_cache;
pub mod workspace_tools;
use probe_cache::RuntimeProbeCache;

#[cfg(test)]
#[path = "probe_cache_tests.rs"]
mod probe_cache_tests;

#[cfg(test)]
#[path = "download_integrity_tests.rs"]
mod download_integrity_tests;

/// Target platform of a runtime artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    WindowsX64,
    WindowsArm64,
    #[serde(rename = "macos-x64")]
    MacOsX64,
    #[serde(rename = "macos-arm64")]
    MacOsArm64,
    LinuxX64,
    LinuxArm64,
}

impl Platform {
    /// The platform this binary was built for.
    pub fn current() -> Platform {
        match crate::host_platform::HostPlatform::current() {
            crate::host_platform::HostPlatform::WindowsX64 => Platform::WindowsX64,
            crate::host_platform::HostPlatform::WindowsArm64 => Platform::WindowsArm64,
            crate::host_platform::HostPlatform::MacOsX64 => Platform::MacOsX64,
            crate::host_platform::HostPlatform::MacOsArm64 => Platform::MacOsArm64,
            crate::host_platform::HostPlatform::LinuxX64 => Platform::LinuxX64,
            crate::host_platform::HostPlatform::LinuxArm64 => Platform::LinuxArm64,
            // Preserve the historical fallback for unsupported targets while
            // keeping all supported targets in one canonical match.
            crate::host_platform::HostPlatform::Unsupported => Platform::LinuxX64,
        }
    }
}

/// How a downloaded artifact is materialized into the install dir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ArchiveKind {
    /// A zip archive extracted into the destination subdir.
    Zip,
    /// One named ZIP member, excluding unused editor/debug payloads.
    ZipSingleFile,
    /// Pinned tar.gz packages, each extracted under its declared file path.
    TarGzBundle,
    /// A gzip-compressed tar archive extracted into the destination subdir.
    TarGz,
    /// An xz-compressed tar archive extracted into the destination subdir.
    TarXz,
    /// A bzip2-compressed tar archive extracted into the destination subdir.
    TarBz2,
    /// A single raw file (e.g. a `.bin` model) copied as-is.
    Raw,
    /// An executable installer (e.g. Inno Setup `.exe`) that is run silently
    /// with `/DIR="<dest>" /VERYSILENT` to install into the managed runtime
    /// directory. The installer itself verifies integrity, so SHA-256 is
    /// optional for this type.
    Installer,
    /// A Windows MSI administrative image extracted into the resource directory.
    /// Uses `/a`, never normal system installation (`/i`).
    Msi,
}

/// One downloadable artifact for a specific platform.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RuntimeArtifact {
    /// HTTPS download URL (fixed, trusted source).
    pub url: String,
    /// Optional fallback URLs for networks where the primary host is blocked.
    /// These are tried after `url`; downloaded bytes are still verified.
    pub mirror_urls: Vec<String>,
    /// Optional upstream SHA-256 (lowercase hex). Without one, a successful
    /// download establishes a local checksum in the install ledger.
    pub sha256: Option<String>,
    /// Destination subdir under the install root (e.g. "speech/models").
    pub dest_subdir: String,
    /// For [`ArchiveKind::Raw`], the on-disk file name to write.
    pub file_name: String,
    /// Whether the artifact is a zip to extract or a raw file to copy.
    pub archive: ArchiveKind,
    /// Optional platform-specific probe path relative to `dest_subdir`.
    pub probe: Option<String>,
    /// Optional multi-file payload. When non-empty this artifact is installed
    /// as a directory snapshot instead of a single raw/archive file.
    pub files: Vec<RuntimeFileArtifact>,
    /// Allows files without SHA-256 only for immutable HTTPS snapshots whose
    /// revision is pinned in the URL.
    pub allow_unpinned_files: bool,
}

/// One file inside a multi-file runtime artifact.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RuntimeFileArtifact {
    /// Relative path under the runtime destination directory.
    pub path: String,
    /// HTTPS download URL.
    pub url: String,
    /// Optional fallback URLs.
    pub mirror_urls: Vec<String>,
    /// Optional SHA-256 for this file. Files with a hash are verified.
    pub sha256: Option<String>,
    /// SHA-512 hex, used by npm's published SRI metadata.
    pub sha512: Option<String>,
    /// Optional expected size, used for aggregate progress.
    pub size_bytes: Option<u64>,
}

/// A managed runtime: an id, the capability it provides, and per-platform
/// artifacts. `probe` is a path (relative to `dest_subdir`) whose existence
/// means "installed"; executable SDKs also verify the registered version.
#[derive(Debug, Clone)]
pub struct RuntimeEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub capability: String,
    pub size_bytes: u64,
    pub artifacts: HashMap<Platform, RuntimeArtifact>,
    pub probe: String,
    /// Filesystem paths to probe for system-installed binaries. Checked after
    /// the managed runtime directory so software installed via package manager
    /// or manually is still detected as "installed".
    pub system_probe_paths: Vec<String>,
}

/// Executable SDKs shared by terminals, plugins, hooks and built-in tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeKind {
    Node,
    Python,
    Java,
}

impl RuntimeKind {
    fn from_capability(capability: &str) -> Option<Self> {
        match capability {
            "node" => Some(Self::Node),
            "python" => Some(Self::Python),
            "java" => Some(Self::Java),
            _ => None,
        }
    }
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Python => "python",
            Self::Java => "java",
        }
    }

    fn managed_id(self) -> &'static str {
        match self {
            Self::Node => "node-24",
            Self::Python => "python-3.11",
            Self::Java => "jdk-17",
        }
    }

    fn env_key(self) -> &'static str {
        match self {
            Self::Node => "DEEPAGENT_NODE",
            Self::Python => "DEEPAGENT_PYTHON",
            Self::Java => "DEEPAGENT_JAVA",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimePreference {
    PreferLocal,
    LocalOnly,
    ManagedOnly,
}

impl RuntimePreference {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "prefer_local" | "local" => Some(Self::PreferLocal),
            "local_only" => Some(Self::LocalOnly),
            "managed_only" => Some(Self::ManagedOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeRequirement {
    pub kind: RuntimeKind,
    pub version: Option<String>,
    pub preference: RuntimePreference,
}

impl RuntimeRequirement {
    pub fn prefer_local(kind: RuntimeKind, version: impl Into<String>) -> Self {
        Self {
            kind,
            version: Some(version.into()),
            preference: RuntimePreference::PreferLocal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeSource {
    Local,
    Managed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeResolution {
    pub kind: RuntimeKind,
    pub source: RuntimeSource,
    pub executable: PathBuf,
    pub version: String,
    pub root: PathBuf,
    pub reason: String,
}

/// One runtime probe result returned by [`RuntimeBroker::diagnostics`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDiagnostic {
    pub kind: RuntimeKind,
    pub requirement: String,
    pub resolution: Option<RuntimeResolution>,
    pub error: Option<String>,
}

/// Global runtime resolver shared by every DeepAgent-owned process entry.
///
/// Installation and registry ownership remain in [`RuntimeService`]. The
/// broker only centralizes project-aware resolution and child environments so
/// callers cannot accidentally implement a second runtime selection policy.
#[derive(Clone)]
pub struct RuntimeBroker {
    service: Arc<RuntimeService>,
}

impl RuntimeBroker {
    pub fn new(service: Arc<RuntimeService>) -> Self {
        Self { service }
    }

    pub fn service(&self) -> &Arc<RuntimeService> {
        &self.service
    }

    pub fn resolve(
        &self,
        requirement: &RuntimeRequirement,
        project_root: Option<&Path>,
        explicit: Option<&Path>,
    ) -> Result<RuntimeResolution> {
        let result = self
            .service
            .resolve_runtime(requirement, project_root, explicit);
        match &result {
            Ok(runtime) => tracing::debug!(
                runtime = requirement.kind.command(),
                source = ?runtime.source,
                version = runtime.version,
                executable = %runtime.executable.display(),
                reason = runtime.reason,
                "runtime resolved"
            ),
            Err(error) => tracing::warn!(
                runtime = requirement.kind.command(),
                requirement = requirement.version.as_deref().unwrap_or("any"),
                preference = ?requirement.preference,
                project_root = project_root.map(|path| path.display().to_string()),
                error = %error,
                "runtime resolution failed"
            ),
        }
        result
    }

    pub fn resolve_command(&self, command: &str, project_root: Option<&Path>) -> Result<PathBuf> {
        self.service.resolve_command(command, project_root)
    }

    pub fn build_process_environment(
        &self,
        project_root: Option<&Path>,
    ) -> BTreeMap<String, String> {
        self.service.build_process_environment(project_root)
    }

    pub fn diagnostics(&self, project_root: Option<&Path>) -> Vec<RuntimeDiagnostic> {
        workspace_tools::requirements()
            .into_iter()
            .map(
                |requirement| match self.resolve(&requirement, project_root, None) {
                    Ok(resolution) => RuntimeDiagnostic {
                        kind: requirement.kind,
                        requirement: requirement.version.unwrap_or_default(),
                        resolution: Some(resolution),
                        error: None,
                    },
                    Err(error) => RuntimeDiagnostic {
                        kind: requirement.kind,
                        requirement: requirement.version.unwrap_or_default(),
                        resolution: None,
                        error: Some(error.to_string()),
                    },
                },
            )
            .collect()
    }
}

impl RuntimeEntry {
    fn artifact(&self) -> Option<&RuntimeArtifact> {
        self.artifacts.get(&Platform::current())
    }

    fn probe_is_compatible(&self, probe: &Path, probes: &RuntimeProbeCache) -> bool {
        let sdk = [RuntimeKind::Node, RuntimeKind::Python, RuntimeKind::Java]
            .into_iter()
            .find(|kind| {
                kind.managed_id() == self.id
                    || RuntimeKind::from_capability(&self.capability) == Some(*kind)
            });
        match sdk {
            Some(_) => probes.inspect(probe, &Some(self.version.clone())).is_some(),
            None if self.id == language_servers::LanguageServer::Rust.resource_id() => {
                probes.inspect(probe, &None).is_some()
            }
            None => probe.exists(),
        }
    }
}

/// Progress callback: `(downloaded_bytes, total_bytes_when_known)`.
pub type ProgressFn = dyn Fn(u64, Option<u64>) + Send + Sync;

/// Abstracts the HTTP fetch so the core is testable without a network. The
/// real implementation lives behind the `runtimes` feature.
#[async_trait]
pub trait Downloader: Send + Sync {
    /// Download `url` to `dest`, honoring `cancel`, reporting via `progress`.
    async fn download(
        &self,
        url: &str,
        dest: &Path,
        cancel: &CancellationToken,
        progress: &ProgressFn,
    ) -> Result<()>;
}

/// A downloader that always errors: the default when no real downloader is
/// injected (e.g. the kernel workspace without the `runtimes` feature).
pub struct UnavailableDownloader;

#[async_trait]
impl Downloader for UnavailableDownloader {
    async fn download(
        &self,
        _url: &str,
        _dest: &Path,
        _cancel: &CancellationToken,
        _progress: &ProgressFn,
    ) -> Result<()> {
        Err(CoreError::Other(
            "runtime downloading is not enabled in this build".to_string(),
        ))
    }
}

/// Manages download + verified install of optional runtimes.
pub struct RuntimeService {
    registry: Vec<RuntimeEntry>,
    plugin_registry: std::sync::RwLock<Vec<RuntimeEntry>>,
    /// The writable target for downloads, installs, and uninstalls.
    active_root: PathBuf,
    /// Read-only lookup roots used for compatibility with older installs.
    lookup_roots: Vec<PathBuf>,
    downloader: Arc<dyn Downloader>,
    /// One writer per resource, including its cleanup and final install.
    downloads: Mutex<HashMap<String, Arc<RuntimeDownload>>>,
    /// Set by a host that keeps an install ledger (`with_state_root`).
    ledger: Option<LedgerStore>,
    /// User-selected managed runtime IDs, persisted below the app state root.
    /// This is deliberately separate from the registry so a registry update
    /// cannot silently overwrite the user's choice.
    default_selections: Mutex<BTreeMap<String, String>>,
    selection_path: Option<PathBuf>,
    status_cache: status_cache::StatusCache,
    probes: RuntimeProbeCache,
    workspace_enabled: std::sync::atomic::AtomicBool,
    workspace_change: Mutex<()>,
}

#[derive(Clone)]
enum DownloadState {
    Downloading,
    Cancelling,
    Installing,
    Cancelled,
    CleanupFailed(String),
    Finished,
}

struct RuntimeDownload {
    token: CancellationToken,
    state: watch::Sender<DownloadState>,
}

impl RuntimeDownload {
    fn begin_installing(&self) -> Result<()> {
        if self.state.send_if_modified(|state| {
            if matches!(state, DownloadState::Downloading) {
                *state = DownloadState::Installing;
                true
            } else {
                false
            }
        }) {
            Ok(())
        } else {
            Err(download_cancelled())
        }
    }
}

struct DownloadRegistration<'a> {
    service: &'a RuntimeService,
    id: &'a str,
    download: Arc<RuntimeDownload>,
}

impl Drop for DownloadRegistration<'_> {
    fn drop(&mut self) {
        if let Ok(mut downloads) = self.service.downloads.lock() {
            if downloads
                .get(self.id)
                .is_some_and(|op| Arc::ptr_eq(op, &self.download))
            {
                downloads.remove(self.id);
            }
        }
        // A dropped install future must also wake cancel waiters, without claiming successful cleanup.
        self.download.state.send_if_modified(|state| match state {
            DownloadState::Cancelled
            | DownloadState::CleanupFailed(_)
            | DownloadState::Finished => false,
            _ => {
                *state = DownloadState::Finished;
                true
            }
        });
    }
}

fn download_cancelled() -> CoreError {
    CoreError::Other("download cancelled".to_string())
}

fn safe_plugin_path_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// Stable, collision-resistant-enough runtime identifier scoped to the plugin
/// installation identity and its manifest-local resource ID.
pub fn plugin_resource_runtime_id(plugin_id: &str, resource_id: &str) -> String {
    let digest = Sha256::digest(plugin_id.as_bytes());
    let suffix = digest[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!(
        "{}-{}__{}",
        safe_plugin_path_component(plugin_id),
        suffix,
        safe_plugin_path_component(resource_id)
    )
}

#[cfg(feature = "runtimes")]
async fn interruptible<T>(
    cancel: &CancellationToken,
    work: impl std::future::Future<Output = T>,
) -> Result<T> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(download_cancelled()),
        result = work => Ok(result),
    }
}

impl RuntimeService {
    /// The registry owns managed SDK pins. Confined code execution must not
    /// independently invent a version or probe project/PATH executables.
    pub(crate) fn managed_requirement(&self, kind: RuntimeKind) -> Result<RuntimeRequirement> {
        let selected_id = self.selected_id(kind);
        let entries = self.catalog_entries();
        let entry = entries
            .iter()
            .find(|entry| entry.id == selected_id)
            .ok_or_else(|| {
                CoreError::invalid("CodeRuntimeUnavailable: managed SDK is not registered")
            })?;
        Ok(RuntimeRequirement {
            kind,
            // The resolver treats an unprefixed requirement as a numeric
            // prefix. Confined execution requests the registry pin exactly.
            version: Some(format!("={}", entry.version)),
            preference: RuntimePreference::ManagedOnly,
        })
    }

    /// Build with the default registry. The first candidate is the preferred
    /// active root; later candidates are read-only fallback roots.
    pub fn new(candidates: &[PathBuf], downloader: Arc<dyn Downloader>) -> Self {
        Self::with_registry(candidates, downloader, default_registry())
    }

    /// Build with an explicit registry (used by tests).
    pub fn with_registry(
        candidates: &[PathBuf],
        downloader: Arc<dyn Downloader>,
        registry: Vec<RuntimeEntry>,
    ) -> Self {
        Self::with_registry_and_lookup(candidates, &[], downloader, registry)
    }

    /// Build with explicit active-root candidates and read-only lookup roots.
    /// Downloads only target the resolved active root; lookup roots are used to
    /// keep older app-data/exe runtime installs usable until the user migrates.
    pub fn with_lookup_roots(
        active_candidates: &[PathBuf],
        lookup_roots: &[PathBuf],
        downloader: Arc<dyn Downloader>,
    ) -> Self {
        Self::with_registry_and_lookup(
            active_candidates,
            lookup_roots,
            downloader,
            default_registry(),
        )
    }

    /// Build with an explicit registry and split active/read-only roots.
    pub fn with_registry_and_lookup(
        active_candidates: &[PathBuf],
        read_only_roots: &[PathBuf],
        downloader: Arc<dyn Downloader>,
        registry: Vec<RuntimeEntry>,
    ) -> Self {
        let active_root = resolve_active_root(active_candidates);
        let lookup_roots = normalize_lookup_roots(&active_root, active_candidates, read_only_roots);
        let probes = RuntimeProbeCache::new(active_root.join(".probe-cache"));
        Self {
            registry,
            plugin_registry: std::sync::RwLock::new(Vec::new()),
            active_root,
            lookup_roots,
            downloader,
            downloads: Mutex::new(HashMap::new()),
            ledger: None,
            default_selections: Mutex::new(BTreeMap::new()),
            selection_path: None,
            status_cache: status_cache::StatusCache::default(),
            probes,
            workspace_enabled: std::sync::atomic::AtomicBool::new(true),
            workspace_change: Mutex::new(()),
        }
    }

    /// Record installs against the ledger anchored at `state_root` (the data root),
    /// so an uninstall can delete exactly what a download put on disk instead of
    /// re-deriving the path from the compiled-in registry.
    pub fn with_state_root(mut self, state_root: &Path) -> Self {
        self.probes = RuntimeProbeCache::new(state_root.join("cache/runtime-probes"));
        self.ledger = Some(LedgerStore::at(
            state_root,
            state_root.join(crate::install_ledger::LEDGER_FILE),
        ));
        let path = state_root.join("runtime-selections.json");
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(selections) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) {
                if let Ok(mut current) = self.default_selections.lock() {
                    *current = selections;
                }
            }
        }
        self.selection_path = Some(path);
        self.status_cache = status_cache::StatusCache::at(state_root);
        self
    }

    /// Persist the preferred managed runtime for one capability.
    ///
    /// The ID must belong to the capability being selected. This prevents a
    /// stale UI or malformed IPC request from making Node resolve to a Python
    /// installation. The selected version may be installed later, so choosing
    /// a default is independent from downloading it.
    pub fn set_default(&self, id: &str) -> Result<()> {
        let entry = self
            .find_entry(id)
            .ok_or_else(|| CoreError::invalid("unknown runtime resource"))?;
        if RuntimeKind::from_capability(&entry.capability).is_none() {
            return Err(CoreError::invalid(
                "only executable runtimes support a default version",
            ));
        }
        let mut selections = self
            .default_selections
            .lock()
            .map_err(|_| CoreError::Other("runtime selections lock poisoned".into()))?;
        let mut candidate = selections.clone();
        candidate.insert(entry.capability.clone(), entry.id.clone());
        if let Some(path) = &self.selection_path {
            let bytes = serde_json::to_vec_pretty(&candidate).map_err(|error| {
                CoreError::Persistence(format!("serialize runtime selections: {error}"))
            })?;
            write_file_atomically(path, &bytes)?;
        }
        *selections = candidate;
        Ok(())
    }

    fn selected_id(&self, kind: RuntimeKind) -> String {
        self.default_selections
            .lock()
            .ok()
            .and_then(|selections| selections.get(kind.command()).cloned())
            .filter(|id| {
                self.registry.iter().any(|entry| {
                    entry.id == *id && RuntimeKind::from_capability(&entry.capability) == Some(kind)
                })
            })
            .unwrap_or_else(|| kind.managed_id().to_string())
    }

    /// Replace resources projected from the currently enabled plugin snapshot.
    pub fn set_plugin_resources(&self, entries: Vec<RuntimeEntry>) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        for entry in &entries {
            if self.registry.iter().any(|current| current.id == entry.id)
                || !ids.insert(entry.id.as_str())
            {
                return Err(CoreError::invalid(format!(
                    "duplicate plugin runtime resource id '{}'",
                    entry.id
                )));
            }
        }
        *self
            .plugin_registry
            .write()
            .map_err(|_| CoreError::Other("plugin runtime registry poisoned".into()))? = entries;
        Ok(())
    }

    /// Refresh managed downloads from enabled plugin declarations. Resource
    /// availability follows configured plugin enablement and does not wait for
    /// MCP or skill preparation to finish.
    pub fn sync_plugin_resources(
        &self,
        plugins: &crate::plugin_service::PluginService,
    ) -> Result<()> {
        let projection = plugins.configured_projection()?;
        self.set_plugin_resources(Self::plugin_resource_entries(&projection))
    }

    /// Convert validated declarations from an enabled plugin projection into
    /// the host runtime download registry.
    pub fn plugin_resource_entries(
        projection: &crate::plugin_runtime::PluginRuntimeProjection,
    ) -> Vec<RuntimeEntry> {
        use crate::plugin::contributions::{DownloadArchive, PluginContribution};

        projection
            .contributions
            .iter()
            .filter_map(|entry| {
                let PluginContribution::DownloadResource {
                    id,
                    title,
                    version,
                    artifacts,
                } = &entry.declaration
                else {
                    return None;
                };
                let size_bytes = artifacts
                    .iter()
                    .find(|artifact| artifact.platform == Platform::current())
                    .map(|artifact| artifact.size_bytes)
                    .unwrap_or_default();
                let artifacts = artifacts
                    .iter()
                    .map(|artifact| {
                        (
                            artifact.platform,
                            RuntimeArtifact {
                                url: artifact.url.clone(),
                                mirror_urls: Vec::new(),
                                sha256: Some(artifact.sha256.to_ascii_lowercase()),
                                dest_subdir: format!(
                                    "plugins/{}/{}/{}",
                                    safe_plugin_path_component(&entry.plugin_id),
                                    safe_plugin_path_component(id),
                                    safe_plugin_path_component(version),
                                ),
                                file_name: format!(
                                    "{id}.{}",
                                    match artifact.archive {
                                        DownloadArchive::Zip => "zip",
                                        DownloadArchive::Raw => "bin",
                                    }
                                ),
                                archive: match artifact.archive {
                                    DownloadArchive::Zip => ArchiveKind::Zip,
                                    DownloadArchive::Raw => ArchiveKind::Raw,
                                },
                                probe: Some(artifact.probe.clone()),
                                files: Vec::new(),
                                allow_unpinned_files: false,
                            },
                        )
                    })
                    .collect();
                Some(RuntimeEntry {
                    id: plugin_resource_runtime_id(&entry.plugin_id, id),
                    name: title.clone(),
                    version: version.clone(),
                    capability: format!("plugin:{}:{}", entry.plugin_id, id),
                    size_bytes,
                    artifacts,
                    probe: "resource.probe".into(),
                    system_probe_paths: Vec::new(),
                })
            })
            .collect()
    }

    fn find_entry(&self, id: &str) -> Option<RuntimeEntry> {
        self.registry
            .iter()
            .chain(self.plugin_registry.read().ok()?.iter())
            .find(|entry| entry.id == id)
            .cloned()
    }

    /// Prefer an upstream pin, otherwise reuse the observation for this exact
    /// runtime version and download source. A corrupt ledger must not silently
    /// replace an existing baseline with a new observation.
    fn expected_checksum(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
    ) -> Result<Option<String>> {
        if let Some(expected) = &artifact.sha256 {
            return Ok(Some(expected.clone()));
        }
        let Some(ledger) = self.ledger.as_ref() else {
            return Ok(None);
        };
        Ok(ledger.entries()?.into_iter().find_map(|record| {
            (record.kind == crate::install_ledger::InstallKind::Runtime
                && record.id == entry.id
                && record.version.as_ref() == Some(&entry.version)
                && (record.source.spec == artifact.url
                    || artifact.mirror_urls.contains(&record.source.spec)))
            .then_some(record.sha256)
            .flatten()
        }))
    }

    /// Record the actual downloaded digest and source after installation.
    /// Persistence failures are reported so the caller cannot assume a checksum
    /// was saved when it was not.
    fn record_install(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
        source_url: &str,
        sha256: Option<&str>,
    ) -> Result<()> {
        let Some(ledger) = self.ledger.as_ref() else {
            return Ok(());
        };
        let installed = if artifact.archive == ArchiveKind::Raw && artifact.files.is_empty() {
            self.active_root
                .join(&artifact.dest_subdir)
                .join(&artifact.file_name)
        } else {
            self.active_root.join(&artifact.dest_subdir)
        };
        let Some(relative) = installed.strip_prefix(ledger.root()).ok() else {
            return Err(CoreError::invalid(format!(
                "cannot record runtime install outside the data root: {}",
                installed.display()
            )));
        };
        ledger.record(crate::install_ledger::LedgerEntry {
            id: entry.id.clone(),
            kind: crate::install_ledger::InstallKind::Runtime,
            version: Some(entry.version.clone()),
            source: crate::install_ledger::InstallSource {
                kind: crate::install_ledger::InstallSourceKind::Registry,
                spec: source_url.to_string(),
            },
            path: relative.display().to_string(),
            sidecars: Vec::new(),
            sha256: sha256.map(str::to_string),
            installed_at: String::new(),
            last_updated: None,
        })?;
        Ok(())
    }

    /// The active install root. Downloads and uninstalls only touch this root.
    pub fn install_root(&self) -> &Path {
        &self.active_root
    }

    /// All lookup roots in precedence order. The active root is always first.
    pub fn lookup_roots(&self) -> &[PathBuf] {
        &self.lookup_roots
    }

    /// True iff the runtime `id` has a compatible installed probe.
    pub fn is_installed(&self, id: &str) -> bool {
        self.installed_path(id).is_some()
    }

    /// Absolute install dir for `id` when installed, else `None`.
    pub fn installed_path(&self, id: &str) -> Option<PathBuf> {
        self.installed_location(id).map(|(path, _source)| path)
    }

    /// Resolve the probe for the installation actually selected by the registry.
    pub fn installed_executable(&self, id: &str) -> Option<PathBuf> {
        let entry = self.find_entry(id)?;
        let (root, source) = self.installed_location(id)?;
        let probe = if source == "system" {
            &entry.probe
        } else {
            entry.artifact()?.probe.as_deref().unwrap_or(&entry.probe)
        };
        Some(root.join(probe))
    }

    /// Existing user installations, without adopting a managed directory as local.
    pub fn system_resource_dir(&self, id: &str) -> Option<PathBuf> {
        self.system_resource_info(id).map(|(path, _)| path)
    }

    fn system_resource_info(&self, id: &str) -> Option<(PathBuf, String)> {
        let entry = self.find_entry(id)?;
        if entry.capability.starts_with("plugin:") {
            return None;
        }
        let inspect = |probe: &Path| {
            if RuntimeKind::from_capability(&entry.capability).is_some() {
                self.probes
                    .inspect(probe, &None)
                    .map(|runtime| runtime.version)
            } else {
                probe.exists().then(|| entry.version.clone())
            }
        };
        let usable = |probe: &Path| inspect(probe).is_some();
        let directory = find_in_system_paths(&entry.probe, &entry.system_probe_paths, &usable)
            .or_else(|| find_binary_on_path(&entry.probe, &usable))?;
        let executable = directory.join(&entry.probe);
        Some((directory, inspect(&executable)?))
    }

    fn installed_location(&self, id: &str) -> Option<(PathBuf, &'static str)> {
        let entry = self.find_entry(id)?;

        self.managed_location(&entry).or_else(|| {
            self.system_resource_info(id)
                .map(|(dir, _)| (dir, "system"))
        })
    }

    fn managed_location(&self, entry: &RuntimeEntry) -> Option<(PathBuf, &'static str)> {
        // 1. Check managed runtime directories first. On-demand resources
        // should prefer the app-controlled runtime directory over any manual
        // system install.
        if let Some(artifact) = entry.artifact() {
            for root in &self.lookup_roots {
                let dir = root.join(&artifact.dest_subdir);
                let probe = dir.join(artifact.probe.as_deref().unwrap_or(&entry.probe));
                if entry.probe_is_compatible(&probe, &self.probes) {
                    let source = if same_path(root, &self.active_root) {
                        "active"
                    } else {
                        "fallback"
                    };
                    return Some((dir, source));
                }
                if artifact.archive == ArchiveKind::Installer {
                    if let Some(parent) = dir.parent() {
                        let parent_probe =
                            parent.join(artifact.probe.as_deref().unwrap_or(&entry.probe));
                        if entry.probe_is_compatible(&parent_probe, &self.probes) {
                            let source = if same_path(root, &self.active_root) {
                                "active"
                            } else {
                                "fallback"
                            };
                            return Some((parent.to_path_buf(), source));
                        }
                    }
                }
            }
        }

        None
    }

    /// Resolve a capability to its installed runtime dir (Tier R), or `None`
    /// when no providing runtime is installed (caller falls back to Tier C).
    pub fn resolve(&self, capability: &str) -> Option<PathBuf> {
        if matches!(capability, "node" | "python") && !self.workspace_tools_enabled() {
            let kind = RuntimeKind::from_capability(capability)?;
            return self
                .resolve_command(kind.command(), None)
                .ok()?
                .parent()
                .map(Path::to_owned);
        }
        if let Some(kind) = RuntimeKind::from_capability(capability) {
            if let Some(path) = self.installed_path(&self.selected_id(kind)) {
                return Some(path);
            }
        }
        self.registry
            .iter()
            .filter(|e| e.capability == capability)
            .find_map(|e| self.installed_path(&e.id))
    }

    /// Resolve an SDK executable. Project and PATH runtimes win by default;
    /// managed runtimes are a compatibility fallback and never alter the
    /// user's machine-level environment.
    pub fn resolve_runtime(
        &self,
        requirement: &RuntimeRequirement,
        project_root: Option<&Path>,
        explicit: Option<&Path>,
    ) -> Result<RuntimeResolution> {
        let mut rejected = Vec::new();
        let disabled = requirement.kind != RuntimeKind::Java && !self.workspace_tools_enabled();
        if disabled && requirement.preference == RuntimePreference::ManagedOnly {
            return Err(CoreError::Other(
                "managed workspace tools are disabled".into(),
            ));
        }
        if requirement.preference != RuntimePreference::ManagedOnly {
            if let Some(path) = explicit.filter(|p| !disabled || !self.workspace_path(p)) {
                if let Some(found) = self.probes.inspect_local(path, &requirement.version) {
                    return Ok(resolution(
                        found,
                        requirement.kind,
                        RuntimeSource::Local,
                        "explicit executable",
                    ));
                }
                rejected.push(format!(
                    "explicit executable '{}' is unavailable or incompatible",
                    path.display()
                ));
            }
            if let Some(root) = project_root {
                for candidate in project_runtime_candidates(requirement.kind, root) {
                    if disabled && self.workspace_path(&candidate) {
                        continue;
                    }
                    if let Some(found) = self.probes.inspect_local(&candidate, &requirement.version)
                    {
                        return Ok(resolution(
                            found,
                            requirement.kind,
                            RuntimeSource::Local,
                            "project runtime",
                        ));
                    }
                }
            }
            for path in self.local_runtime_candidates(requirement.kind, disabled) {
                if let Some(found) = self.probes.inspect_local(&path, &requirement.version) {
                    return Ok(resolution(
                        found,
                        requirement.kind,
                        RuntimeSource::Local,
                        "user PATH",
                    ));
                }
                rejected.push(format!(
                    "{} on PATH does not satisfy the version requirement",
                    path.display()
                ));
            }
        }

        if !disabled && requirement.preference != RuntimePreference::LocalOnly {
            for path in self.managed_runtime_candidates(requirement.kind) {
                if let Some(found) = self.probes.inspect(&path, &requirement.version) {
                    return Ok(resolution(
                        found,
                        requirement.kind,
                        RuntimeSource::Managed,
                        "DeepAgent managed fallback",
                    ));
                }
                rejected.push(format!("managed {} is incompatible", path.display()));
            }
        }

        let detail = if rejected.is_empty() {
            String::new()
        } else {
            format!(": {}", rejected.join("; "))
        };
        Err(CoreError::Other(format!(
            "no compatible {} runtime was found{}",
            requirement.kind.command(),
            detail
        )))
    }

    /// Resolve a well-known command to an absolute executable path.
    pub fn resolve_command(&self, command: &str, project_root: Option<&Path>) -> Result<PathBuf> {
        let kind = match command.trim().to_ascii_lowercase().as_str() {
            "node" | "node.exe" => RuntimeKind::Node,
            "python" | "python.exe" | "python3" => RuntimeKind::Python,
            "java" | "java.exe" => RuntimeKind::Java,
            other => {
                return find_executable_on_path(other).ok_or_else(|| {
                    CoreError::Other(format!("command '{command}' was not found on PATH"))
                })
            }
        };
        self.resolve_runtime(
            &RuntimeRequirement {
                kind,
                version: None,
                preference: RuntimePreference::PreferLocal,
            },
            project_root,
            None,
        )
        .map(|runtime| runtime.executable)
    }

    /// Reports whether a capability exists locally for first-run setup.
    /// Initialization is presence-based. Version constraints remain owned by
    /// `resolve_runtime` when a concrete task starts.
    pub fn has_local_capability(&self, capability: &str) -> bool {
        let Some(kind) = RuntimeKind::from_capability(capability) else {
            return false;
        };
        let usable = |probe: &Path| self.probes.inspect(probe, &None).is_some();

        if self
            .managed_runtime_candidates(kind)
            .iter()
            .any(|p| usable(p))
        {
            return true;
        }
        for entry in self
            .registry
            .iter()
            .filter(|entry| entry.capability == capability)
        {
            if find_in_system_paths(&entry.probe, &entry.system_probe_paths, &usable).is_some() {
                return true;
            }
        }
        executables_on_path(kind.command())
            .into_iter()
            .any(|candidate| usable(&candidate))
    }

    pub fn is_sdk(&self, id: &str) -> bool {
        self.registry.iter().any(|entry| {
            entry.id == id && RuntimeKind::from_capability(&entry.capability).is_some()
        })
    }

    pub fn missing_sdks(&self) -> Vec<RuntimeStatusDto> {
        self.missing_sdks_where(|cap| self.has_local_capability(cap))
    }

    fn missing_sdks_where(&self, present: impl Fn(&str) -> bool) -> Vec<RuntimeStatusDto> {
        workspace_tools::requirements()
            .into_iter()
            .filter_map(|req| {
                if present(req.kind.command()) {
                    return None;
                }
                let selected = self.selected_id(req.kind);
                self.registry
                    .iter()
                    .filter(|e| e.capability == req.kind.command() && e.artifact().is_some())
                    .min_by_key(|e| e.id != selected)
                    .map(|e| self.describe(e, None, None))
            })
            .collect()
    }

    pub fn plugin_environment(&self) -> Result<BTreeMap<String, String>> {
        let env = self.build_process_environment(None);
        if !env
            .get(RuntimeKind::Node.env_key())
            .is_some_and(|s| !s.is_empty())
        {
            let mut req = workspace_tools::node_requirement();
            let required = req.version.take().unwrap_or_default();
            if let Ok(found) = self.resolve_runtime(&req, None, None) {
                return Err(CoreError::other(format!(
                    "当前 Node.js {} 不满足插件要求 {}",
                    found.version, required
                )));
            }
            if !self.workspace_tools_enabled() && self.has_local_capability("node") {
                return Err(CoreError::other(
                    "托管 Node.js 已停用，请启用工作区工具或配置系统 Node.js",
                ));
            }
            return Err(CoreError::other("未找到可用的 Node.js"));
        }
        Ok(env)
    }

    /// Environment inherited by every DeepAgent-owned local process. Validated
    /// project/user runtimes win, with managed SDKs selected only as fallback.
    /// Selected SDK bins precede rejected shims for shell commands and sibling
    /// launchers (npm/npx, pip, javac), matching the absolute runtime variables.
    pub fn build_process_environment(
        &self,
        project_root: Option<&Path>,
    ) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        let requirements = workspace_tools::requirements();
        let disabled = !self.workspace_tools_enabled();
        let mut selected_bins: Vec<PathBuf> = Vec::new();
        let mut fallback_bins: Vec<PathBuf> = Vec::new();
        let mut sources = Vec::new();
        for requirement in requirements {
            if let Ok(runtime) = self.resolve_runtime(&requirement, project_root, None) {
                env.insert(
                    requirement.kind.env_key().to_string(),
                    runtime.executable.display().to_string(),
                );
                sources.push(match runtime.source {
                    RuntimeSource::Local => "local",
                    RuntimeSource::Managed => "managed",
                });
                if let Some(parent) = runtime.executable.parent() {
                    if !selected_bins.iter().any(|path| same_path(path, parent)) {
                        selected_bins.push(parent.to_path_buf());
                    }
                }
            }
            if disabled && requirement.kind != RuntimeKind::Java {
                if !env.contains_key(requirement.kind.env_key())
                    && std::env::var_os(requirement.kind.env_key())
                        .is_some_and(|p| self.workspace_path(Path::new(&p)))
                {
                    env.insert(requirement.kind.env_key().to_string(), String::new());
                }
                continue;
            }
            for candidate in self.managed_runtime_candidates(requirement.kind) {
                if self
                    .probes
                    .inspect(&candidate, &requirement.version)
                    .is_some()
                {
                    if let Some(parent) = candidate.parent() {
                        if !fallback_bins.iter().any(|path| same_path(path, parent)) {
                            fallback_bins.push(parent.to_path_buf());
                        }
                    }
                    break;
                }
            }
        }
        // A standalone local interpreter need not ship its package manager.
        // Keep usable user companion tools ahead of internal fallbacks, while
        // rejecting wrappers whose --version invocation itself fails.
        for companion in ["npm", "npx", "pip", "pip3", "javac"] {
            for candidate in executables_on_path(companion) {
                let Some(parent) = candidate.parent() else {
                    continue;
                };
                if (disabled && self.workspace_path(&candidate))
                    || fallback_bins.iter().any(|path| same_path(path, parent))
                {
                    continue;
                }
                if self.probes.inspect_local(&candidate, &None).is_some() {
                    if !selected_bins.iter().any(|path| same_path(path, parent)) {
                        selected_bins.push(parent.to_path_buf());
                    }
                    break;
                }
            }
        }
        for path in fallback_bins {
            if !selected_bins
                .iter()
                .any(|selected| same_path(selected, &path))
            {
                selected_bins.push(path);
            }
        }
        let mut paths = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
            .unwrap_or_default();
        // Move even existing entries: appending or leaving the selected SDK
        // behind an unusable version-manager shim makes the fallback ineffective.
        if disabled {
            paths.retain(|path| !self.workspace_path(path));
        }
        for path in selected_bins.into_iter().rev() {
            paths.retain(|existing| !same_path(existing, &path));
            paths.insert(0, path);
        }
        if let Ok(path) = std::env::join_paths(paths) {
            env.insert("PATH".to_string(), path.to_string_lossy().into_owned());
        }
        env.insert(
            "DEEPAGENT_RUNTIME_ROOT".to_string(),
            self.active_root.display().to_string(),
        );
        env.insert(
            "DEEPAGENT_RUNTIME_SOURCE".to_string(),
            if sources.is_empty() {
                "unavailable"
            } else if sources.iter().all(|source| *source == "local") {
                "local"
            } else if sources.iter().all(|source| *source == "managed") {
                "managed"
            } else {
                "mixed"
            }
            .to_string(),
        );
        if let Some(root) = project_root {
            env.insert(
                "DEEPAGENT_PROJECT_ROOT".to_string(),
                root.display().to_string(),
            );
        }
        env
    }

    // A managed bin inherited on PATH must not shadow a user installation.
    fn local_runtime_candidates(
        &self,
        kind: RuntimeKind,
        disabled: bool,
    ) -> impl Iterator<Item = PathBuf> + '_ {
        let managed = self.managed_runtime_candidates(kind);
        executables_on_path(kind.command())
            .into_iter()
            .filter(move |path| {
                !managed.iter().any(|candidate| same_path(candidate, path))
                    && !(disabled && self.workspace_path(path))
            })
    }

    fn managed_runtime_candidates(&self, kind: RuntimeKind) -> Vec<PathBuf> {
        let selected_id = self.selected_id(kind);
        let mut entries: Vec<_> = self
            .registry
            .iter()
            .filter(|entry| {
                entry.id == selected_id
                    || RuntimeKind::from_capability(&entry.capability) == Some(kind)
            })
            .collect();
        entries.sort_by_key(|entry| if entry.id == selected_id { 0 } else { 1 });
        entries
            .into_iter()
            .flat_map(|entry| {
                entry.artifact().into_iter().flat_map(move |artifact| {
                    self.lookup_roots.iter().filter_map(move |root| {
                        let executable = root
                            .join(&artifact.dest_subdir)
                            .join(artifact.probe.as_deref().unwrap_or(&entry.probe));
                        executable.is_file().then_some(executable)
                    })
                })
            })
            .collect()
    }

    fn catalog_entries(&self) -> Vec<RuntimeEntry> {
        let mut entries = self.registry.clone();
        if let Ok(plugin_entries) = self.plugin_registry.read() {
            entries.extend(plugin_entries.iter().cloned());
        }
        entries
    }

    fn available_catalog_entries(&self) -> Vec<RuntimeEntry> {
        self.catalog_entries()
            .into_iter()
            .filter(|entry| entry.artifact().is_some())
            .collect()
    }

    /// Display metadata only. Installation fields are placeholders until list() completes.
    pub fn catalog(&self) -> Vec<RuntimeStatusDto> {
        self.available_catalog_entries()
            .iter()
            .map(|entry| self.describe(entry, None, None))
            .collect()
    }

    /// Live inspection for callers such as onboarding. Only the resources UI
    /// may use persisted snapshots.
    pub fn list(&self) -> Vec<RuntimeStatusDto> {
        self.available_catalog_entries()
            .iter()
            .map(|entry| self.status_of(entry))
            .collect()
    }

    /// Status of one runtime by id.
    pub fn status(&self, id: &str) -> Option<RuntimeStatusDto> {
        self.find_entry(id).map(|entry| self.status_of(&entry))
    }

    pub(crate) fn language_server_resource(
        &self,
        kind: language_servers::LanguageServer,
    ) -> Option<(PathBuf, bool)> {
        let family = kind.resource_id();
        if let Some(local) = self.system_resource_dir(family) {
            if kind != language_servers::LanguageServer::TypeScript
                || local.parent()?.join("typescript/lib/tsserver.js").is_file()
            {
                return Some((local, true));
            }
        }
        self.registry
            .iter()
            .filter(|e| e.capability == "language-server" && runtime_family(e) == family)
            .filter_map(|e| self.managed_location(e))
            .find(|(dir, _)| {
                kind != language_servers::LanguageServer::TypeScript
                    || dir.join("compiler/package/lib/tsserver.js").is_file()
            })
            .map(|(dir, _)| (dir, false))
    }

    fn status_of(&self, entry: &RuntimeEntry) -> RuntimeStatusDto {
        let system = self.system_resource_info(&entry.id);
        let installed = self
            .managed_location(entry)
            .or_else(|| system.as_ref().map(|(dir, _)| (dir.clone(), "system")));
        self.describe(entry, installed, system.map(|(_, version)| version))
    }

    fn describe(
        &self,
        entry: &RuntimeEntry,
        installed: Option<(PathBuf, &str)>,
        system_version: Option<String>,
    ) -> RuntimeStatusDto {
        let artifact = entry.artifact();

        // Keep the existing integrity metadata for callers. Missing pins do not
        // determine platform availability or prevent a single-file download.
        let has_installer = artifact
            .map(|a| a.archive == ArchiveKind::Installer)
            .unwrap_or(false);

        let available_for_platform = artifact.is_some();
        let checksum_pinned = if has_installer {
            true
        } else {
            artifact.map(artifact_integrity_pinned).unwrap_or(false)
        };
        let managed_installed = installed
            .as_ref()
            .is_some_and(|(_, source)| *source != "system");
        let system_available = system_version.is_some();
        let (maintenance, installed_version) = self.maintenance_for(entry, installed.as_ref());
        // Do not walk a system installation here. A PATH entry such as Python
        // or Java can point at a large shared directory, and that directory is
        // outside DeepAgent's ownership. Managed installs are safe to measure
        // because their bytes live below the app runtime root.
        let actual_size_bytes = installed
            .as_ref()
            .filter(|(_, source)| *source != "system")
            .map(|(path, _)| match artifact {
                Some(a) if a.archive == ArchiveKind::Raw && a.files.is_empty() => {
                    runtime_path_size(&path.join(&a.file_name))
                }
                _ => runtime_path_size(path),
            });
        let is_default = RuntimeKind::from_capability(&entry.capability)
            .is_some_and(|kind| self.selected_id(kind) == entry.id);

        RuntimeStatusDto {
            id: entry.id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            capability: entry.capability.clone(),
            family: runtime_family(entry),
            size_bytes: entry.size_bytes,
            installed: installed.is_some(),
            is_default,
            managed_installed,
            system_available,
            system_version,
            available_for_platform,
            checksum_pinned,
            install_path: installed
                .as_ref()
                .map(|(p, _)| p.to_string_lossy().into_owned()),
            install_source: installed.map(|(_, source)| source.to_string()),
            maintenance,
            installed_version,
            actual_size_bytes,
        }
    }

    fn maintenance_for(
        &self,
        entry: &RuntimeEntry,
        installed: Option<&(PathBuf, &str)>,
    ) -> (Option<String>, Option<String>) {
        let Some((_, source)) = installed else {
            return (Some("missing".into()), None);
        };
        if *source != "active" {
            return (Some("external".into()), None);
        }
        let Some(ledger) = &self.ledger else {
            return (Some("unknown".into()), None);
        };
        let record = match ledger.entries() {
            Ok(entries) => entries.into_iter().find(|item| {
                item.kind == crate::install_ledger::InstallKind::Runtime && item.id == entry.id
            }),
            Err(error) => {
                tracing::warn!(%error, id = %entry.id, "runtime ledger unavailable while reading maintenance status");
                return (Some("unknown".into()), None);
            }
        };
        let Some(record) = record else {
            return (Some("unknown".into()), None);
        };
        let version = record.version.clone();
        let state = match version.as_deref() {
            Some(value) if value == entry.version => "current",
            Some(value)
                if !numeric_version(value).is_empty()
                    && !numeric_version(&entry.version).is_empty()
                    && compare_versions(
                        &numeric_version(value),
                        &numeric_version(&entry.version),
                    )
                    .is_lt() =>
            {
                "update"
            }
            Some(_) => "different",
            None => "unknown",
        };
        (Some(state.into()), version)
    }

    /// Interrupt the active download and wait for its temporary files to be removed.
    /// An installation that has already started writing its final destination is not interrupted.
    pub async fn cancel(&self, id: &str) -> Result<bool> {
        let download = self
            .downloads
            .lock()
            .map_err(|_| CoreError::Other("runtime download registry poisoned".into()))?
            .get(id)
            .cloned();
        let Some(download) = download else {
            return Ok(false);
        };
        let mut state = download.state.subscribe();
        download.state.send_if_modified(|state| {
            if matches!(state, DownloadState::Downloading) {
                *state = DownloadState::Cancelling;
                true
            } else {
                false
            }
        });
        loop {
            let phase = state.borrow_and_update().clone();
            match phase {
                DownloadState::Cancelling => download.token.cancel(),
                DownloadState::Cancelled => return Ok(true),
                DownloadState::CleanupFailed(error) => return Err(CoreError::Other(error)),
                _ => return Ok(false),
            }
            if state.changed().await.is_err() {
                return Ok(false);
            }
        }
    }

    /// Where the install ledger says this runtime's bytes live, if it recorded one.
    fn recorded_path(&self, id: &str) -> Option<PathBuf> {
        let ledger = self.ledger.as_ref()?;
        let entry = ledger.entries().ok()?.into_iter().find(|entry| {
            entry.kind == crate::install_ledger::InstallKind::Runtime && entry.id == id
        })?;
        entry.absolute_path(ledger.root()).ok()
    }

    /// Uninstall a runtime from the managed root. Idempotent.
    ///
    /// The ledger's recorded location wins over re-deriving it from the registry:
    /// a registry change (`dest_subdir`, URL) used to make old downloads undeletable
    /// or delete the wrong directory. A failed delete is reported instead of
    /// swallowed, so a half-removed runtime does not read as success.
    pub fn uninstall(&self, id: &str) -> Result<bool> {
        let downloads = self
            .downloads
            .lock()
            .map_err(|_| CoreError::Other("runtime download registry poisoned".into()))?;
        if downloads.contains_key(id) {
            return Err(CoreError::Other(format!("runtime '{id}' is busy")));
        }
        let Some(entry) = self.find_entry(id) else {
            return Ok(false);
        };

        let Some(artifact) = entry.artifact() else {
            return Ok(false);
        };
        let dir = self
            .recorded_path(id)
            .unwrap_or_else(|| self.active_root.join(&artifact.dest_subdir));
        let probe = if dir.is_file() {
            dir.clone()
        } else {
            dir.join(artifact.probe.as_deref().unwrap_or(&entry.probe))
        };
        if !probe.exists() {
            return Ok(false);
        }
        // For raw single-file artifacts, only remove the file; for zip/tar and
        // multi-file installs, remove the whole destination directory.
        if dir.is_file() {
            std::fs::remove_file(&dir).map_err(|error| {
                CoreError::Other(format!("remove runtime file {}: {error}", dir.display()))
            })?;
        } else if !artifact.files.is_empty() || artifact.archive != ArchiveKind::Raw {
            std::fs::remove_dir_all(&dir).map_err(|error| {
                CoreError::Other(format!(
                    "remove runtime directory {}: {error}",
                    dir.display()
                ))
            })?;
        } else {
            let file = dir.join(&artifact.file_name);
            std::fs::remove_file(&file).map_err(|error| {
                CoreError::Other(format!("remove runtime file {}: {error}", file.display()))
            })?;
        }
        if let Some(ledger) = self.ledger.as_ref() {
            ledger.forget(crate::install_ledger::InstallKind::Runtime, id)?;
        }
        Ok(true)
    }

    /// Download + verify + install the runtime `id`. Reports progress through
    /// `progress` (downloaded/total). Known checksum mismatches remove the temp
    /// file and return an error. Without a known checksum, save the downloaded
    /// digest in the install ledger as a first-use observation.
    ///
    /// For [`ArchiveKind::Installer`] artifacts, the downloaded installer is
    /// run silently into the managed runtime directory (same as other
    /// resources). Installers follow the same checksum and recording policy.
    pub async fn install(&self, id: &str, progress: Arc<ProgressFn>) -> Result<RuntimeStatusDto> {
        let entry = self
            .find_entry(id)
            .ok_or_else(|| CoreError::Other(format!("unknown runtime '{id}'")))?;

        let artifact = entry
            .artifact()
            .ok_or_else(|| CoreError::Other(format!("'{id}' has no artifact for this platform")))?
            .clone();
        let op = Arc::new(RuntimeDownload {
            token: CancellationToken::new(),
            state: watch::channel(DownloadState::Downloading).0,
        });
        {
            let mut downloads = self
                .downloads
                .lock()
                .map_err(|_| CoreError::Other("runtime download registry poisoned".into()))?;
            if downloads.contains_key(id) {
                return Err(CoreError::Other(format!(
                    "runtime '{id}' already has an active download"
                )));
            }
            downloads.insert(id.to_string(), op.clone());
        }
        let registration = DownloadRegistration {
            service: self,
            id,
            download: op.clone(),
        };
        progress(0, None); // The host can now cancel, including before the HTTP headers arrive.
        let mut cleanup_error = None;
        let result = async {
            std::fs::create_dir_all(&self.active_root)
                .map_err(|e| CoreError::Other(format!("create runtimes dir: {e}")))?;
            let staging = tempfile::Builder::new()
                .prefix(".download-")
                .tempdir_in(&self.active_root)
                .map_err(|e| CoreError::Other(format!("create download staging directory: {e}")))?;
            let result = self
                .install_staged(&entry, &artifact, staging.path(), &op, progress)
                .await;
            let path = staging.path().to_path_buf();
            if let Err(error) = staging.close() {
                let error = format!(
                    "clean runtime '{id}' download staging '{}': {error}",
                    path.display()
                );
                cleanup_error = Some(error.clone());
                return Err(CoreError::Other(error));
            }
            result
        }
        .await;
        // Publish completion only after the staging directory has been removed.
        let mut cancelled = false;
        {
            let mut downloads = self
                .downloads
                .lock()
                .map_err(|_| CoreError::Other("runtime download registry poisoned".into()))?;
            downloads.remove(id);
            op.state.send_modify(|state| {
                if let Some(error) = cleanup_error {
                    *state = DownloadState::CleanupFailed(error);
                } else {
                    cancelled = matches!(state, DownloadState::Cancelling);
                    *state = if cancelled {
                        DownloadState::Cancelled
                    } else {
                        DownloadState::Finished
                    };
                }
            });
        }
        drop(registration);
        if cancelled {
            Err(download_cancelled())
        } else {
            result
        }
    }

    async fn install_staged(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
        staging: &Path,
        op: &RuntimeDownload,
        progress: Arc<ProgressFn>,
    ) -> Result<RuntimeStatusDto> {
        let id = &entry.id;
        let cancel = &op.token;
        if !artifact.files.is_empty() {
            return self
                .install_multi_file_artifact(entry, artifact, staging, op, progress)
                .await;
        }
        let expected = self.expected_checksum(entry, artifact)?;

        let tmp = staging.join(download_filename(artifact));

        // Download. Try the canonical URL first, then configured mirrors.
        let mut urls = Vec::with_capacity(1 + artifact.mirror_urls.len());
        urls.push(artifact.url.clone());
        urls.extend(artifact.mirror_urls.clone());
        let mut last_error = None;
        let mut downloaded_url = artifact.url.as_str();
        for url in &urls {
            let dl_progress = progress.clone();
            match self
                .downloader
                .download(url, &tmp, cancel, &move |d, t| dl_progress(d, t))
                .await
            {
                Ok(()) => {
                    last_error = None;
                    downloaded_url = url;
                    break;
                }
                Err(e) => {
                    if cancel.is_cancelled() {
                        return Err(e);
                    }
                    let _ = std::fs::remove_file(&tmp);
                    last_error = Some(format!("{url}: {e}"));
                }
            }
        }
        if let Some(e) = last_error {
            return Err(CoreError::Other(format!(
                "download failed for '{id}' after trying {} URL(s): {e}",
                urls.len()
            )));
        }

        // Always calculate the digest. First use without a known value records
        // an observation; it does not claim upstream verification.
        let actual = sha256_file(&tmp)?;
        if let Some(ref expected_hash) = expected {
            if actual != expected_hash.to_lowercase() {
                let _ = std::fs::remove_file(&tmp);
                return Err(CoreError::Other(format!(
                    "checksum mismatch for '{id}': expected {expected_hash}, got {actual}"
                )));
            }
        }

        op.begin_installing()?;
        if entry.is_workspace_tool()
            && matches!(artifact.archive, ArchiveKind::Zip | ArchiveKind::TarGz)
        {
            if artifact.sha256.is_none() {
                return Err(CoreError::invalid(
                    "workspace archive requires a pinned digest",
                ));
            }
            return self.activate_workspace_archive(
                entry,
                artifact,
                &tmp,
                staging,
                downloaded_url,
                &actual,
            );
        }
        // Install.
        let dest_dir = self.active_root.join(&artifact.dest_subdir);
        let staged_dir = staging.join("payload-dir");
        let install_result = match artifact.archive {
            ArchiveKind::Zip => extract_zip_into(&tmp, &staged_dir),
            ArchiveKind::TarGz => extract_tar_gz_into(&tmp, &staged_dir),
            ArchiveKind::TarXz => extract_tar_xz_into(&tmp, &staged_dir),
            ArchiveKind::TarBz2 => extract_tar_bz2_into(&tmp, &staged_dir),
            ArchiveKind::Raw => {
                let stage_file = staging.join("payload");
                std::fs::copy(&tmp, &stage_file)
                    .map(|_| ())
                    .map_err(|error| CoreError::Other(format!("stage runtime file: {error}")))
            }
            ArchiveKind::Installer => run_installer_silent(&tmp, &staged_dir),
            ArchiveKind::Msi => {
                let package = tmp.clone();
                let payload = staged_dir.clone();
                tokio::task::spawn_blocking(move || msi::extract_into(&package, &payload))
                    .await
                    .map_err(|error| {
                        CoreError::Other(format!("MSI extraction task failed: {error}"))
                    })?
            }
            ArchiveKind::ZipSingleFile => {
                extract_zip_member(&tmp, &staged_dir, &artifact.file_name)
            }
            ArchiveKind::TarGzBundle => Err(CoreError::invalid("tar bundle requires pinned parts")),
        };
        install_result?;
        if artifact.archive == ArchiveKind::Raw {
            let destination = dest_dir.join(&artifact.file_name);
            replace_managed_file(
                &staging.join("payload"),
                &destination,
                &self.active_root,
                || {
                    self.verify_payload(entry, artifact, &dest_dir)?;
                    self.record_install(entry, artifact, downloaded_url, Some(&actual))
                },
            )?;
            return Ok(self.describe(entry, Some((dest_dir, "active")), None));
        }
        self.activate_directory(entry, artifact, &staged_dir, downloaded_url, Some(&actual))
    }

    fn verify_payload(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
        dir: &Path,
    ) -> Result<()> {
        let probe = dir.join(artifact.probe.as_deref().unwrap_or(&entry.probe));
        if matches!(
            artifact.archive,
            ArchiveKind::Installer | ArchiveKind::Msi | ArchiveKind::ZipSingleFile
        ) && !probe.is_file()
            || !entry.probe_is_compatible(&probe, &self.probes)
        {
            return Err(CoreError::other(format!(
                "runtime '{}' probe was not found or incompatible: {}",
                entry.id,
                probe.display()
            )));
        }
        Ok(())
    }

    fn activate_directory(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
        stage: &Path,
        source: &str,
        checksum: Option<&str>,
    ) -> Result<RuntimeStatusDto> {
        self.verify_payload(entry, artifact, stage)?;
        let dest = self.active_root.join(&artifact.dest_subdir);
        crate::plugin_service::replace_managed_dir(stage, &dest, &self.active_root, || {
            self.verify_payload(entry, artifact, &dest)?;
            self.record_install(entry, artifact, source, checksum)
        })?;
        Ok(self.describe(entry, Some((dest, "active")), None))
    }

    async fn install_multi_file_artifact(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
        staging: &Path,
        op: &RuntimeDownload,
        progress: Arc<ProgressFn>,
    ) -> Result<RuntimeStatusDto> {
        let id = &entry.id;
        if !artifact_integrity_pinned(artifact) {
            return Err(CoreError::Other(format!(
                "'{id}' does not have a pinned runtime snapshot - refusing to install"
            )));
        }
        if !artifact.allow_unpinned_files
            && artifact
                .files
                .iter()
                .any(|file| file.sha256.is_none() && file.sha512.is_none())
        {
            return Err(CoreError::Other(format!(
                "'{id}' has unpinned files - refusing to install unverified runtime"
            )));
        }

        let stage_dir = staging.join("files");
        let cancel = &op.token;
        std::fs::create_dir(&stage_dir)
            .map_err(|e| CoreError::Other(format!("create staging dir: {e}")))?;

        let total = aggregate_file_size(&artifact.files);
        let mut completed = 0u64;
        for file in &artifact.files {
            if cancel.is_cancelled() {
                return Err(download_cancelled());
            }

            let rel = safe_relative_path(&file.path)?;
            let out = if artifact.archive == ArchiveKind::TarGzBundle {
                staging.join(format!("part-{}.tgz", completed))
            } else {
                stage_dir.join(&rel)
            };
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| CoreError::Other(format!("create model file parent: {e}")))?;
            }

            download_with_mirrors(
                self.downloader.as_ref(),
                file,
                &out,
                cancel,
                progress.clone(),
                completed,
                total,
            )
            .await?;

            if let Some(expected) = file.sha256.as_ref() {
                let actual = sha256_file(&out)?;
                if actual != expected.to_lowercase() {
                    return Err(CoreError::Other(format!(
                        "checksum mismatch for '{id}' file '{}': expected {expected}, got {actual}",
                        file.path
                    )));
                }
            }
            if let Some(expected) = file.sha512.as_ref() {
                use sha2::{Digest, Sha512};
                use std::io::Read;
                let mut input = std::fs::File::open(&out)
                    .map_err(|e| CoreError::other(format!("open runtime for SHA-512: {e}")))?;
                let mut hash = Sha512::new();
                let mut buffer = [0u8; 65536];
                loop {
                    let count = input
                        .read(&mut buffer)
                        .map_err(|e| CoreError::other(format!("read runtime for SHA-512: {e}")))?;
                    if count == 0 {
                        break;
                    }
                    hash.update(&buffer[..count]);
                }
                if format!("{:x}", hash.finalize()) != expected.to_lowercase() {
                    return Err(CoreError::other(format!(
                        "SHA-512 checksum mismatch for '{id}' file '{}'",
                        file.path
                    )));
                }
            }

            let downloaded_bytes = std::fs::metadata(&out)
                .map(|meta| meta.len())
                .map_err(|e| CoreError::other(format!("inspect downloaded runtime part: {e}")))?;
            if artifact.archive == ArchiveKind::TarGzBundle {
                extract_tar_gz_into(&out, &stage_dir.join(&rel))?;
                std::fs::remove_file(&out)
                    .map_err(|e| CoreError::other(format!("clean downloaded runtime part: {e}")))?;
            }
            completed = completed.saturating_add(file.size_bytes.unwrap_or(downloaded_bytes));
            progress(completed, total);
        }

        if artifact.archive == ArchiveKind::TarGzBundle {
            let probe = safe_relative_path(artifact.probe.as_deref().unwrap_or(&entry.probe))?;
            if !stage_dir.join(probe).is_file() {
                return Err(CoreError::other(format!("language bundle '{id}' is missing its launch entry; previous installation preserved")));
            }
        }
        op.begin_installing()?;
        self.activate_directory(
            entry,
            artifact,
            &stage_dir,
            &artifact.url,
            artifact.sha256.as_deref(),
        )
    }
}

struct InspectedRuntime {
    executable: PathBuf,
    version: String,
}

fn resolution(
    found: InspectedRuntime,
    kind: RuntimeKind,
    source: RuntimeSource,
    reason: &str,
) -> RuntimeResolution {
    let root = found
        .executable
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    RuntimeResolution {
        kind,
        source,
        executable: found.executable,
        version: found.version,
        root,
        reason: reason.to_string(),
    }
}

fn probe_runtime_version(executable: &Path) -> Option<String> {
    probe_runtime_version_with_timeout(executable, std::time::Duration::from_secs(3))
}

/// Non-interactive runtime setup and health checks must never allocate a
/// visible console in a Windows GUI host. Keep stdout and stderr available.
pub(crate) fn background_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn probe_runtime_version_with_timeout(
    executable: &Path,
    timeout: std::time::Duration,
) -> Option<String> {
    if !executable.is_file() {
        return None;
    }
    let mut command = background_command(executable);
    command.arg("--version");
    use std::io::{Seek, SeekFrom};
    use std::process::Stdio;
    let mut stdout = tempfile::tempfile().ok()?;
    let mut stderr = tempfile::tempfile().ok()?;
    command
        .stdout(Stdio::from(stdout.try_clone().ok()?))
        .stderr(Stdio::from(stderr.try_clone().ok()?));
    let mut child = command.spawn().ok()?;
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::warn!("runtime version probe timed out or failed; candidate rejected");
                return None;
            }
        }
    };
    // Version managers can include a perfectly valid version in an error such
    // as "Node v24.18.1 is not installed". Failure is never version evidence.
    if !status.success() {
        return None;
    }
    stdout.seek(SeekFrom::Start(0)).ok()?;
    stderr.seek(SeekFrom::Start(0)).ok()?;
    let mut text = String::new();
    stdout.take(64 * 1024).read_to_string(&mut text).ok()?;
    stderr.take(64 * 1024).read_to_string(&mut text).ok()?;
    extract_version(&text)
}

fn extract_version(text: &str) -> Option<String> {
    text.split_whitespace()
        .find_map(|part| {
            let trimmed = part.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            let starts_numeric = trimmed
                .as_bytes()
                .first()
                .map(|byte| byte.is_ascii_digit())
                .unwrap_or(false);
            starts_numeric.then(|| trimmed.trim_end_matches('.').to_string())
        })
        .filter(|version| !version.is_empty())
}

fn version_matches(version: &str, requirement: Option<&str>) -> bool {
    let Some(requirement) = requirement.map(str::trim).filter(|value| !value.is_empty()) else {
        return true;
    };
    let (operator, expected) = if let Some(value) = requirement.strip_prefix(">=") {
        (">=", value.trim())
    } else if let Some(value) = requirement.strip_prefix('=') {
        ("=", value.trim())
    } else {
        ("prefix", requirement)
    };
    let actual = numeric_version(version);
    let expected_numeric = numeric_version(expected);
    match operator {
        ">=" => compare_versions(&actual, &expected_numeric) != std::cmp::Ordering::Less,
        "=" => compare_versions(&actual, &expected_numeric) == std::cmp::Ordering::Equal,
        _ => actual.starts_with(&expected_numeric),
    }
}

fn numeric_version(version: &str) -> Vec<u32> {
    version
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or_default()
        })
        .collect()
}

fn compare_versions(left: &[u32], right: &[u32]) -> std::cmp::Ordering {
    let count = left.len().max(right.len());
    (0..count)
        .map(|index| {
            left.get(index)
                .copied()
                .unwrap_or_default()
                .cmp(&right.get(index).copied().unwrap_or_default())
        })
        .find(|ordering| *ordering != std::cmp::Ordering::Equal)
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn project_runtime_candidates(kind: RuntimeKind, root: &Path) -> Vec<PathBuf> {
    let names: &[&str] = match kind {
        RuntimeKind::Node => {
            #[cfg(target_os = "windows")]
            {
                &["node.exe"]
            }
            #[cfg(not(target_os = "windows"))]
            {
                &["node"]
            }
        }
        RuntimeKind::Python => {
            #[cfg(target_os = "windows")]
            {
                &[".venv/Scripts/python.exe", "venv/Scripts/python.exe"]
            }
            #[cfg(not(target_os = "windows"))]
            {
                &[".venv/bin/python", "venv/bin/python"]
            }
        }
        RuntimeKind::Java => {
            #[cfg(target_os = "windows")]
            {
                &[".jdk/bin/java.exe", "jdk/bin/java.exe"]
            }
            #[cfg(not(target_os = "windows"))]
            {
                &[".jdk/bin/java", "jdk/bin/java"]
            }
        }
    };
    names.iter().map(|name| root.join(name)).collect()
}

fn find_executable_on_path(command: &str) -> Option<PathBuf> {
    executables_on_path(command).into_iter().next()
}

fn executables_on_path(command: &str) -> Vec<PathBuf> {
    let command_path = Path::new(command);
    if command_path.is_absolute() {
        return command_path
            .is_file()
            .then(|| command_path.to_path_buf())
            .into_iter()
            .collect();
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for candidate in path_candidates(command) {
        if !candidates.iter().any(|path| same_path(path, &candidate)) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// Only search absolute PATH entries. Never implicitly search the app's cwd.
/// A dot in a command name (e.g. a version suffix) is not a Windows extension.
fn path_candidates(command: &str) -> impl Iterator<Item = PathBuf> {
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::env::split_paths(&paths)
        .filter(|dir| dir.is_absolute())
        .collect::<Vec<_>>();
    let mut names = vec![command.to_owned()];
    if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let suffixes = pathext
            .split(';')
            .filter(|ext| {
                ext.strip_prefix('.')
                    .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
            })
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>();
        let lower = command.to_ascii_lowercase();
        if !suffixes.iter().any(|ext| lower.ends_with(ext)) {
            names = suffixes
                .iter()
                .map(|ext| format!("{command}{ext}"))
                .collect();
        }
    }
    dirs.into_iter()
        .flat_map(move |dir| names.clone().into_iter().map(move |name| dir.join(name)))
        .filter(|path| path.is_file())
}

/// Run an installer silently into `dest_dir` (the managed runtime directory).
///
/// NSIS-based installers use `/S` for silent mode and `/D=...` for the target
/// directory, with `/D` as the final argument. We intentionally do not elevate
/// with `runas`: resource installs must stay background-only and must not show
/// UAC or installer wizard prompts.
fn run_installer_silent(installer: &Path, dest_dir: &Path) -> Result<()> {
    if !cfg!(target_os = "windows") {
        return Err(CoreError::Other(
            "installer-type artifacts are only supported on Windows".to_string(),
        ));
    }
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| CoreError::Other(format!("create dest dir: {e}")))?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let installer = shell_execute_path(installer);
        let dest = shell_execute_path(dest_dir);
        let status = std::process::Command::new(&installer)
            .arg("/S")
            // NSIS requires /D to be the last argument.
            .arg(format!("/D={}", dest.to_string_lossy()))
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| {
                if e.raw_os_error() == Some(740) {
                    CoreError::Other(
                        "silent installer requires elevation; use a portable runtime package or an installer that supports per-user silent install"
                            .to_string(),
                    )
                } else {
                    CoreError::Other(format!("run silent installer: {e}"))
                }
            })?;

        if !status.success() {
            return Err(CoreError::Other(format!(
                "silent installer exited with status {status}"
            )));
        }
    }

    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(dead_code)]
fn run_elevated_installer(installer: &Path, args: &str) -> Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    // SHELLEXECUTEINFOW structure (simplified).
    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut u32, // HWND (we pass null)
        lp_verb: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show: i32,
        h_inst_app: *mut u32, // HINSTANCE
        lp_id_list: *mut u32,
        lp_class: *const u16,
        hkey_class: *mut u32,
        dw_hot_key: u32,
        h_icon_or_monitor: *mut u32,
        h_process: *mut u32, // HANDLE
    }

    const SEE_MASK_NOCLOSEPROCESS: u32 = 0x00000040;
    const SW_HIDE: i32 = 0;
    const INFINITE: u32 = 0xFFFFFFFF;
    const WAIT_OBJECT_0: u32 = 0;
    const STILL_ACTIVE: u32 = 259;

    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
        fn WaitForSingleObject(handle: *mut u32, ms: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut u32, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut u32) -> i32;
    }

    fn to_wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    let shell_installer = shell_execute_path(installer);
    let installer_wide = to_wide(shell_installer.as_os_str());
    let args_wide = to_wide(OsStr::new(args));
    let directory_wide = shell_installer
        .parent()
        .map(|dir| to_wide(dir.as_os_str()))
        .unwrap_or_else(|| vec![0]);
    let verb_wide: Vec<u16> = "runas\0".encode_utf16().collect();

    let mut info = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: ptr::null_mut(),
        lp_verb: verb_wide.as_ptr(),
        lp_file: installer_wide.as_ptr(),
        lp_parameters: args_wide.as_ptr(),
        lp_directory: directory_wide.as_ptr(),
        n_show: SW_HIDE,
        h_inst_app: ptr::null_mut(),
        lp_id_list: ptr::null_mut(),
        lp_class: ptr::null(),
        hkey_class: ptr::null_mut(),
        dw_hot_key: 0,
        h_icon_or_monitor: ptr::null_mut(),
        h_process: ptr::null_mut(),
    };

    let success = unsafe { ShellExecuteExW(&mut info) };
    if success == 0 {
        return Err(CoreError::Other(
            "failed to launch installer with elevation (UAC prompt may have been declined)"
                .to_string(),
        ));
    }

    if info.h_process.is_null() {
        // No process handle — nothing to wait for.
        return Ok(());
    }

    // Wait for the installer to finish.
    let wait_result = unsafe { WaitForSingleObject(info.h_process, INFINITE) };

    if wait_result != WAIT_OBJECT_0 {
        let _ = unsafe { CloseHandle(info.h_process) };
        return Err(CoreError::Other(
            "installer process wait failed unexpectedly".to_string(),
        ));
    }

    // Check exit code.
    let mut exit_code: u32 = 0;
    let got_code = unsafe { GetExitCodeProcess(info.h_process, &mut exit_code) };
    let _ = unsafe { CloseHandle(info.h_process) };
    // If we couldn't get the code, treat as success (installer ran to completion).
    if got_code != 0 && exit_code != 0 && exit_code != STILL_ACTIVE {
        return Err(CoreError::Other(format!(
            "installer exited with code {exit_code}"
        )));
    }

    Ok(())
}

#[cfg(target_os = "windows")]
fn shell_execute_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(stripped);
    }
    path.to_path_buf()
}

/// Search for a binary on the system PATH by iterating the PATH environment
/// variable directly (no subprocess — avoids console window flashing on
/// Windows). Returns the parent directory of the found binary.
fn find_binary_on_path(binary_name: &str, usable: &impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        let candidate = dir.join(binary_name);
        if candidate.is_file() && usable(&candidate) {
            return Some(dir);
        }
        // On Windows also try with `.exe` extension if not already present.
        #[cfg(target_os = "windows")]
        if !binary_name.ends_with(".exe") {
            let candidate_exe = dir.join(format!("{binary_name}.exe"));
            if candidate_exe.is_file() && usable(&candidate_exe) {
                return Some(dir);
            }
        }
    }
    None
}

/// Search for a binary in a list of explicit filesystem paths.
/// Returns the first directory that contains the probe file.
fn find_in_system_paths(
    probe: &str,
    paths: &[String],
    usable: &impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    for path_str in paths {
        let dir = expand_system_probe_path(path_str);
        if dir.join(probe).is_file() && usable(&dir.join(probe)) {
            return Some(dir);
        }
    }
    None
}

fn expand_system_probe_path(path: &str) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(rest) = path.strip_prefix("%LOCALAPPDATA%") {
            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                return PathBuf::from(base).join(rest.trim_start_matches(['\\', '/']));
            }
        }
        if let Some(rest) = path.strip_prefix("%ProgramFiles%") {
            if let Some(base) = std::env::var_os("ProgramFiles") {
                return PathBuf::from(base).join(rest.trim_start_matches(['\\', '/']));
            }
        }
        if let Some(rest) = path.strip_prefix("%ProgramFiles(x86)%") {
            if let Some(base) = std::env::var_os("ProgramFiles(x86)") {
                return PathBuf::from(base).join(rest.trim_start_matches(['\\', '/']));
            }
        }
    }

    PathBuf::from(path)
}

/// Pick the writable active root. The first candidate is preferred; later
/// candidates are fallbacks only when the preferred target cannot be written.
fn resolve_active_root(candidates: &[PathBuf]) -> PathBuf {
    for c in candidates {
        if std::fs::create_dir_all(c).is_ok() && is_writable_dir(c) {
            return c.clone();
        }
    }
    candidates
        .first()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("deepagent-runtimes"))
}

fn normalize_lookup_roots(
    active_root: &Path,
    active_candidates: &[PathBuf],
    read_only_roots: &[PathBuf],
) -> Vec<PathBuf> {
    let mut roots = vec![active_root.to_path_buf()];
    for candidate in active_candidates.iter().chain(read_only_roots.iter()) {
        if !same_path(active_root, candidate)
            && !roots.iter().any(|root| same_path(root, candidate))
        {
            roots.push(candidate.clone());
        }
    }
    roots
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn download_filename(artifact: &RuntimeArtifact) -> &str {
    if matches!(artifact.archive, ArchiveKind::Installer | ArchiveKind::Msi) {
        return Path::new(&artifact.file_name)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("installer.exe");
    }
    "payload.tmp"
}

fn runtime_path_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() || crate::plugin_storage::is_link(&meta) {
        return 0;
    }
    std::fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|item| item.ok())
        .map(|item| runtime_path_size(&item.path()))
        .sum()
}

fn artifact_integrity_pinned(artifact: &RuntimeArtifact) -> bool {
    if artifact.files.is_empty() {
        artifact.sha256.is_some()
    } else {
        artifact
            .files
            .iter()
            .all(|file| file.sha256.is_some() || file.sha512.is_some())
            || (artifact.allow_unpinned_files
                && artifact.files.iter().all(file_url_revision_pinned))
    }
}

fn file_url_revision_pinned(file: &RuntimeFileArtifact) -> bool {
    std::iter::once(&file.url)
        .chain(file.mirror_urls.iter())
        .all(|url| url.starts_with("https://") && !url.contains("/resolve/main/"))
}

/// Stable grouping key for versioned resources. Executable SDKs and models
/// use their capability. Language-server IDs use `family@version` so multiple
/// releases of the same server render as one selectable resource family.
fn runtime_family(entry: &RuntimeEntry) -> String {
    if let Some((family, _)) = entry.id.split_once('@') {
        return family.to_string();
    }
    match entry.capability.as_str() {
        "node" | "python" | "java" => entry
            .id
            .split_once('@')
            .map(|(family, _)| family.to_string())
            .unwrap_or_else(|| entry.capability.clone()),
        "language-server" => entry
            .id
            .split_once('@')
            .map(|(family, _)| family.to_string())
            .unwrap_or_else(|| entry.id.clone()),
        _ => entry.id.clone(),
    }
}

/// Add a Windows x64 release variant while keeping the existing resource
/// contract. The variant has its own destination directory and ID, so two
/// versions can be installed side by side without overwriting one another.
fn windows_release_variant(
    base: &RuntimeEntry,
    id: &str,
    version: &str,
    url: &str,
    dest: &str,
    file_name: &str,
    probe: &str,
) -> RuntimeEntry {
    let mut entry = base.clone();
    entry.id = id.to_string();
    entry.version = version.to_string();
    let mut artifacts = HashMap::new();
    if let Some(base_artifact) = base.artifacts.get(&Platform::WindowsX64) {
        let mut artifact = base_artifact.clone();
        artifact.url = url.to_string();
        artifact.mirror_urls.clear();
        artifact.sha256 = None;
        artifact.dest_subdir = dest.to_string();
        artifact.file_name = file_name.to_string();
        artifact.probe = Some(probe.to_string());
        artifacts.insert(Platform::WindowsX64, artifact);
    }
    entry.artifacts = artifacts;
    entry.probe = probe.to_string();
    entry
}

fn aggregate_file_size(files: &[RuntimeFileArtifact]) -> Option<u64> {
    files
        .iter()
        .try_fold(0u64, |sum, file| file.size_bytes.map(|size| sum + size))
}

fn safe_relative_path(path: &str) -> Result<PathBuf> {
    let p = Path::new(path);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(CoreError::Other(format!(
            "unsafe runtime file path '{path}'"
        )));
    }
    Ok(p.to_path_buf())
}

async fn download_with_mirrors(
    downloader: &dyn Downloader,
    file: &RuntimeFileArtifact,
    dest: &Path,
    cancel: &CancellationToken,
    progress: Arc<ProgressFn>,
    completed: u64,
    total: Option<u64>,
) -> Result<()> {
    let mut urls = Vec::with_capacity(1 + file.mirror_urls.len());
    urls.push(file.url.clone());
    urls.extend(file.mirror_urls.clone());
    let mut last_error = None;
    for url in &urls {
        let dl_progress = progress.clone();
        let file_size = file.size_bytes;
        let report_total = total;
        match downloader
            .download(url, dest, cancel, &move |downloaded, downloaded_total| {
                let current_total = report_total.or_else(|| {
                    downloaded_total.map(|inner_total| completed.saturating_add(inner_total))
                });
                let current_downloaded = completed
                    .saturating_add(file_size.map_or(downloaded, |size| downloaded.min(size)));
                dl_progress(current_downloaded, current_total);
            })
            .await
        {
            Ok(()) => return Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(dest);
                if cancel.is_cancelled() {
                    return Err(e);
                }
                last_error = Some(format!("{url}: {e}"));
            }
        }
    }
    Err(CoreError::Other(format!(
        "download failed for file '{}' after trying {} URL(s): {}",
        file.path,
        urls.len(),
        last_error.unwrap_or_else(|| "unknown error".to_string())
    )))
}

/// Probe writability by creating and removing a marker file.
fn is_writable_dir(dir: &Path) -> bool {
    let probe = dir.join(".write-probe");
    match std::fs::write(&probe, b"") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Stream a file through SHA-256, returning the lowercase hex digest.
pub(crate) fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        std::fs::File::open(path).map_err(|e| CoreError::Other(format!("open for hash: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| CoreError::Other(format!("read for hash: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

/// Lowercase hex of a byte slice.
fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Extract a zip file into `dest_dir` (created if missing).
fn extract_zip_into(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| CoreError::Other(format!("create dest dir: {e}")))?;
    let file =
        std::fs::File::open(zip_path).map_err(|e| CoreError::Other(format!("open zip: {e}")))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| CoreError::Other(format!("read zip: {e}")))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| CoreError::Other(format!("zip entry {i}: {e}")))?;
        let Some(rel) = entry.enclosed_name() else {
            continue; // skip unsafe paths (zip-slip guard)
        };
        let out = dest_dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)
                .map_err(|e| CoreError::Other(format!("create dir: {e}")))?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| CoreError::Other(format!("create parent: {e}")))?;
            }
            let mut outfile = std::fs::File::create(&out)
                .map_err(|e| CoreError::Other(format!("create file: {e}")))?;
            std::io::copy(&mut entry, &mut outfile)
                .map_err(|e| CoreError::Other(format!("write file: {e}")))?;
        }
    }
    Ok(())
}

fn extract_zip_member(zip_path: &Path, dest_dir: &Path, file_name: &str) -> Result<()> {
    let relative = safe_relative_path(file_name)?;
    let file = std::fs::File::open(zip_path)
        .map_err(|e| CoreError::other(format!("open language server archive: {e}")))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| CoreError::other(format!("read language server archive: {e}")))?;
    let mut entry = archive
        .by_name(file_name)
        .map_err(|e| CoreError::other(format!("language server member missing: {e}")))?;
    if entry.is_dir() || entry.enclosed_name().as_deref() != Some(relative.as_path()) {
        return Err(CoreError::invalid("invalid language server archive member"));
    }
    let target = dest_dir.join(relative);
    std::fs::create_dir_all(
        target
            .parent()
            .ok_or_else(|| CoreError::invalid("language server destination missing"))?,
    )
    .map_err(|e| CoreError::other(format!("create language server destination: {e}")))?;
    let mut file = std::fs::File::create(&target)
        .map_err(|e| CoreError::other(format!("create language server executable: {e}")))?;
    std::io::copy(&mut entry, &mut file)
        .map_err(|e| CoreError::other(format!("extract language server executable: {e}")))?;
    Ok(())
}

fn replace_managed_file(
    stage: &Path,
    destination: &Path,
    install_root: &Path,
    accept: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| CoreError::invalid("runtime destination has no parent"))?;
    if !parent.starts_with(install_root) {
        return Err(CoreError::invalid(
            "runtime destination is outside install root",
        ));
    }
    std::fs::create_dir_all(parent)
        .map_err(|e| CoreError::Other(format!("create runtime destination: {e}")))?;
    let backup = destination.with_extension("deepagent-backup");
    let had_previous = destination.exists();
    if had_previous {
        std::fs::rename(destination, &backup)
            .map_err(|e| CoreError::Other(format!("backup runtime file: {e}")))?;
    }
    if let Err(error) = std::fs::rename(stage, destination)
        .map_err(|e| CoreError::Other(format!("activate runtime file: {e}")))
        .and_then(|_| accept())
    {
        let _ = std::fs::remove_file(destination);
        if had_previous {
            let _ = std::fs::rename(&backup, destination);
        }
        return Err(error);
    }
    if had_previous {
        let _ = std::fs::remove_file(backup);
    }
    Ok(())
}

/// Extract a gzip-compressed tar archive into `dest_dir` (created if missing).
/// The `tar` crate guards against path traversal via `Entry::unpack_in`.
fn extract_tar_gz_into(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| CoreError::Other(format!("create dest dir: {e}")))?;
    let file = std::fs::File::open(archive_path)
        .map_err(|e| CoreError::Other(format!("open tar.gz: {e}")))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    archive
        .unpack(dest_dir)
        .map_err(|e| CoreError::Other(format!("extract tar.gz: {e}")))?;
    Ok(())
}

/// Extract an xz-compressed tar archive into `dest_dir` (created if missing).
fn extract_tar_xz_into(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| CoreError::Other(format!("create dest dir: {e}")))?;
    let file = std::fs::File::open(archive_path)
        .map_err(|e| CoreError::Other(format!("open tar.xz: {e}")))?;
    let decoder = xz2::read::XzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    archive
        .unpack(dest_dir)
        .map_err(|e| CoreError::Other(format!("extract tar.xz: {e}")))?;
    Ok(())
}

/// Extract a bzip2-compressed tar archive into `dest_dir`.
fn extract_tar_bz2_into(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| CoreError::Other(format!("create dest dir: {e}")))?;
    let file = std::fs::File::open(archive_path)
        .map_err(|e| CoreError::Other(format!("open tar.bz2: {e}")))?;
    let decoder = bzip2::read::BzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    archive
        .unpack(dest_dir)
        .map_err(|e| CoreError::Other(format!("extract tar.bz2: {e}")))?;
    Ok(())
}

/// The default runtime registry. Entries are listed in the UI catalog so users
/// can see what's available. Single-file artifacts without an upstream checksum
/// record their downloaded digest after installation.
pub fn default_registry() -> Vec<RuntimeEntry> {
    // Data models can be shared across OSes. Upstream pins, when available,
    // remain preferred over first-use observations.
    fn all_platforms(
        url: &str,
        mirror_urls: &[&str],
        sha256: Option<&str>,
        dest: &str,
        file: &str,
        archive: ArchiveKind,
    ) -> HashMap<Platform, RuntimeArtifact> {
        // Speech models are platform-independent data; office binaries differ
        // per platform. For now we register the common (data) artifacts for all
        // platforms and leave OS-specific binaries to be filled per platform.
        let mut m = HashMap::new();
        for p in [
            Platform::WindowsX64,
            Platform::WindowsArm64,
            Platform::MacOsX64,
            Platform::MacOsArm64,
            Platform::LinuxX64,
            Platform::LinuxArm64,
        ] {
            m.insert(
                p,
                RuntimeArtifact {
                    url: url.to_string(),
                    mirror_urls: mirror_urls.iter().map(|u| (*u).to_string()).collect(),
                    sha256: sha256.map(str::to_string),
                    dest_subdir: dest.to_string(),
                    file_name: file.to_string(),
                    archive,
                    probe: None,
                    files: Vec::new(),
                    allow_unpinned_files: false,
                },
            );
        }
        m
    }

    #[allow(dead_code)]
    fn all_platforms_files(
        dest: &str,
        files: Vec<RuntimeFileArtifact>,
        allow_unpinned_files: bool,
    ) -> HashMap<Platform, RuntimeArtifact> {
        let mut m = HashMap::new();
        for p in [
            Platform::WindowsX64,
            Platform::WindowsArm64,
            Platform::MacOsX64,
            Platform::MacOsArm64,
            Platform::LinuxX64,
            Platform::LinuxArm64,
        ] {
            m.insert(
                p,
                RuntimeArtifact {
                    url: String::new(),
                    mirror_urls: Vec::new(),
                    sha256: None,
                    dest_subdir: dest.to_string(),
                    file_name: String::new(),
                    archive: ArchiveKind::Raw,
                    probe: None,
                    files: files.clone(),
                    allow_unpinned_files,
                },
            );
        }
        m
    }

    #[allow(dead_code)]
    fn hf_file(
        repo: &str,
        revision: &str,
        path: &str,
        size_bytes: Option<u64>,
        sha256: Option<&str>,
    ) -> RuntimeFileArtifact {
        RuntimeFileArtifact {
            path: path.to_string(),
            url: format!("https://huggingface.co/{repo}/resolve/{revision}/{path}"),
            mirror_urls: vec![format!(
                "https://hf-mirror.com/{repo}/resolve/{revision}/{path}"
            )],
            sha256: sha256.map(str::to_string),
            size_bytes,
            sha512: None,
        }
    }

    let sherpa_artifacts = per_platform_pinned([
        (Platform::WindowsX64,
         "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-win-x64-shared-MD-Release.tar.bz2",
         &["https://gh.llkk.cc/https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-win-x64-shared-MD-Release.tar.bz2"],
         "27efaed17a64a40fd3059ac24195dcf4ec0521c999906d288cc5107cbbf4cedc",
         "speech/sherpa-onnx", "sherpa-onnx-win-x64.tar.bz2", ArchiveKind::TarBz2,
         "sherpa-onnx-v1.13.6-win-x64-shared-MD-Release/bin/sherpa-onnx-offline.exe"),
        (Platform::WindowsArm64,
         "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-win-arm64-shared-MD-Release.tar.bz2",
         &[],
         "833488fec6fbdcc221b600d2304d0af1ebd8bb7dbbeebd111e00da6a8da4cf4d",
         "speech/sherpa-onnx", "sherpa-onnx-win-arm64.tar.bz2", ArchiveKind::TarBz2,
         "sherpa-onnx-v1.13.6-win-arm64-shared-MD-Release/bin/sherpa-onnx-offline.exe"),
        (Platform::MacOsX64,
         "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-osx-universal2-shared.tar.bz2",
         &[] as &[&str],
         "05ed5839bbdfb2da36bb9095961e6b4cfa470d55e29a9795100627dbc36df2ba",
         "speech/sherpa-onnx", "sherpa-onnx-osx.tar.bz2", ArchiveKind::TarBz2,
         "sherpa-onnx-v1.13.6-osx-universal2-shared/bin/sherpa-onnx-offline"),
        (Platform::MacOsArm64,
         "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-osx-universal2-shared.tar.bz2",
         &[] as &[&str],
         "05ed5839bbdfb2da36bb9095961e6b4cfa470d55e29a9795100627dbc36df2ba",
         "speech/sherpa-onnx", "sherpa-onnx-osx.tar.bz2", ArchiveKind::TarBz2,
         "sherpa-onnx-v1.13.6-osx-universal2-shared/bin/sherpa-onnx-offline"),
        (Platform::LinuxX64,
         "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-linux-x64-shared.tar.bz2",
         &[] as &[&str],
         "58cc7d360fdedf9702954e8b585eb400bbee8668484bf25e4461d5d22ba439d8",
         "speech/sherpa-onnx", "sherpa-onnx-linux-x64.tar.bz2", ArchiveKind::TarBz2,
         "sherpa-onnx-v1.13.6-linux-x64-shared/bin/sherpa-onnx-offline"),
        (Platform::LinuxArm64,
         "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-linux-aarch64-shared-cpu.tar.bz2",
         &[],
         "3a11e89b5a12cd1f8809e385087df7194e8463ab240cf530e5d7cc6d7b27fae7",
         "speech/sherpa-onnx", "sherpa-onnx-linux-arm64.tar.bz2", ArchiveKind::TarBz2,
         "sherpa-onnx-v1.13.6-linux-aarch64-shared-cpu/bin/sherpa-onnx-offline"),
    ]);
    let node_artifacts = per_platform_pinned([
        (
            Platform::WindowsX64,
            "https://nodejs.org/dist/v24.21.0/node-v24.21.0-win-x64.zip",
            &[] as &[&str],
            "158f7685b44de51f6c0df1d153526cbcd3e1bc739a8dfc607721cef75de9e541",
            "sdk/node-24",
            "node-v24.21.0-win-x64.zip",
            ArchiveKind::Zip,
            "node-v24.21.0-win-x64/node.exe",
        ),
        (
            Platform::WindowsArm64,
            "https://nodejs.org/dist/v24.21.0/node-v24.21.0-win-arm64.zip",
            &[],
            "8779b1bde1d39f8d420e3b57aa657b39891af434d3de44a919044cec06785921",
            "sdk/node-24",
            "node-v24.21.0-win-arm64.zip",
            ArchiveKind::Zip,
            "node-v24.21.0-win-arm64/node.exe",
        ),
        (
            Platform::MacOsX64,
            "https://nodejs.org/dist/v24.21.0/node-v24.21.0-darwin-x64.tar.gz",
            &[],
            "1462cb3b3046b815cf8ea436d3da450ec1a9f11dac7e5a46b0ada5305d7e8097",
            "sdk/node-24",
            "node-v24.21.0-darwin-x64.tar.gz",
            ArchiveKind::TarGz,
            "node-v24.21.0-darwin-x64/bin/node",
        ),
        (
            Platform::MacOsArm64,
            "https://nodejs.org/dist/v24.21.0/node-v24.21.0-darwin-arm64.tar.gz",
            &[],
            "bed7eea5325e1108f32ce5228ddd6a5f0f08a499ee42aa7442aea583702f6057",
            "sdk/node-24",
            "node-v24.21.0-darwin-arm64.tar.gz",
            ArchiveKind::TarGz,
            "node-v24.21.0-darwin-arm64/bin/node",
        ),
        (
            Platform::LinuxX64,
            "https://nodejs.org/dist/v24.21.0/node-v24.21.0-linux-x64.tar.gz",
            &[],
            "6e1db87ef58b8819e5d5402eff1536491b18edd8eb7bee5ef7897876e88dc5ff",
            "sdk/node-24",
            "node-v24.21.0-linux-x64.tar.gz",
            ArchiveKind::TarGz,
            "node-v24.21.0-linux-x64/bin/node",
        ),
        (
            Platform::LinuxArm64,
            "https://nodejs.org/dist/v24.21.0/node-v24.21.0-linux-arm64.tar.gz",
            &[],
            "724282c3b43aec998aa9527380465b45d229e021b58035f5f4f63095eabfe5d5",
            "sdk/node-24",
            "node-v24.21.0-linux-arm64.tar.gz",
            ArchiveKind::TarGz,
            "node-v24.21.0-linux-arm64/bin/node",
        ),
    ]);
    let node_26_artifacts = node_artifacts_for_version(
        "26.15.1",
        [
            "d2547f11d5f9b9d227c73ae32ce7c47ea9acfdf1fe77421268909c5e0c37de1e",
            "41319cc1ed09ff2ec785fcc23343867d03e9479c5ebed3546a7fa50fb220729a",
            "e03baed9ebdf74d98987bff133984d3546458ace517fe6669c6e995ff0c61a32",
            "61736b6519adcc3142aba5a7cffe0763cd750f96b58a27ea4c95f109d9fe6515",
            "1866b4e5a0116e006cdffd40c32980429760613406df18fa5e8900efd0a662cd",
            "445cbe20f8dd106dabd470c81bcb0f7758684dac81dc2b68dffcb8af6de927b5",
        ],
    );
    let node_22_artifacts = node_artifacts_for_version(
        "22.22.2",
        [
            "7c93e9d92bf68c07182b471aa187e35ee6cd08ef0f24ab060dfff605fcc1c57c",
            "380d375cf650c5a7f2ef3ce29ac6ea9a1c9d2ec8ea8e8391e1a34fd543886ab3",
            "12a6abb9c2902cf48a21120da13f87fde1ed1b71a13330712949e8db818708ba",
            "db4b275b83736df67533529a18cc55de2549a8329ace6c7bcc68f8d22d3c9000",
            "978978a635eef872fa68beae09f0aad0bbbae6757e444da80b570964a97e62a3",
            "b2f3a96f31486bfc365192ad65ced14833ad2a3c2e1bcefec4846902f264fa28",
        ],
    );
    let node_20_artifacts = node_artifacts_for_version(
        "20.19.5",
        [
            "c48159529572a5a947eef2d55d6485dfdc4ce8e67216402e2f6de52ad5d95695",
            "5010e32f6b40699b27dc5fa1d8bb9d77bdcd55e9f62d2baa5d83833d20fa41c6",
            "f9cff058f2766d4d0631dc69b5f7f27664b3a42ff186e25ac7e1ac269af7e696",
            "cfed7503d8d99fbcf2f52e408ec52f616058eb0867b34dbc3437259993ef5cba",
            "4eba5fbe1fb10753bc06e42f001a91c5cec16798b7764a3e9257adc59af47fe1",
            "a08b513de673853ca16395ec461a104a99bf0e941ebb7baedb98b30cd221d8cc",
        ],
    );
    let python_artifacts = per_platform_pinned([(
        Platform::WindowsX64,
        "https://www.python.org/ftp/python/3.11.9/python-3.11.9-embed-amd64.zip",
        &[] as &[&str],
        "009d6bf7e3b2ddca3d784fa09f90fe54336d5b60f0e0f305c37f400bf83cfd3b",
        "sdk/python-3.11",
        "python-3.11.9-embed-amd64.zip",
        ArchiveKind::Zip,
        "python.exe",
    )]);
    let python_313_artifacts = python_artifacts_for_version(
        "3.13.11",
        "1ec066fb61ba5e8c73e29e048cd07c26850f74585e3a116005135b31b8004890",
    );
    let python_312_artifacts = python_artifacts_for_version(
        "3.12.10",
        "4acbed6dd1c744b0376e3b1cf57ce906f9dc9e95e68824584c8099a63025a3c3",
    );
    let jdk_artifacts = per_platform_pinned([
        (Platform::WindowsX64, "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20%2B8/OpenJDK17U-jdk_x64_windows_hotspot_17.0.20_8.zip", &[] as &[&str], "418497be5cf585bdd2203d6486a565d66d3f5e992d5630d45104cb873fab8122", "sdk/jdk-17", "OpenJDK17U-jdk_x64_windows_hotspot_17.0.20_8.zip", ArchiveKind::Zip, "jdk-17.0.20+8/bin/java.exe"),
        (Platform::MacOsX64, "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20%2B8/OpenJDK17U-jdk_x64_mac_hotspot_17.0.20_8.tar.gz", &[], "3710c3131c5d7c090582b357f1310133a90bf701183d065223f1a0b90b9ed5ae", "sdk/jdk-17", "OpenJDK17U-jdk_x64_mac_hotspot_17.0.20_8.tar.gz", ArchiveKind::TarGz, "jdk-17.0.20+8/Contents/Home/bin/java"),
        (Platform::MacOsArm64, "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20%2B8/OpenJDK17U-jdk_aarch64_mac_hotspot_17.0.20_8.tar.gz", &[], "524850138c742324fb21fca4ff6ef68ea25f25bf59366a864e45b4a0c45ed0df", "sdk/jdk-17", "OpenJDK17U-jdk_aarch64_mac_hotspot_17.0.20_8.tar.gz", ArchiveKind::TarGz, "jdk-17.0.20+8/Contents/Home/bin/java"),
        (Platform::LinuxX64, "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20%2B8/OpenJDK17U-jdk_x64_linux_hotspot_17.0.20_8.tar.gz", &[], "be7668bc030d578b83d6d5ef9221d6d6729bbbca8cf94a7d52e16ac68b5a5a35", "sdk/jdk-17", "OpenJDK17U-jdk_x64_linux_hotspot_17.0.20_8.tar.gz", ArchiveKind::TarGz, "jdk-17.0.20+8/bin/java"),
        (Platform::LinuxArm64, "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20%2B8/OpenJDK17U-jdk_aarch64_linux_hotspot_17.0.20_8.tar.gz", &[], "d143936f473a4cb24e3b0e247d6d0775769d55ec9775c339540e753059a8d77a", "sdk/jdk-17", "OpenJDK17U-jdk_aarch64_linux_hotspot_17.0.20_8.tar.gz", ArchiveKind::TarGz, "jdk-17.0.20+8/bin/java"),
    ]);
    let jdk_21_artifacts = jdk_windows_artifact(
        "21.0.13+2",
        "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13%2B2/OpenJDK21U-jdk_x64_windows_hotspot_21.0.13_2.zip",
        "bbebea1469996b276683c9299c227b294f85c847039c82633218186a4ad4fbf2",
    );
    let mut jdk_25_artifacts = jdk_windows_artifact(
        "25.0.5.1+2",
        "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip",
        "849d380ab0a64d9098e7d3a2de28beb73841c3b255c8284f019ccd8748c5eb5b",
    );
    // Keep the directory and ledger ID used by the original JDT prerequisite.
    if let Some(jdk) = jdk_25_artifacts.get_mut(&Platform::WindowsX64) {
        jdk.dest_subdir = "sdk/jdk-25".into();
    }
    // BtbN publishes versioned LGPL archives with a per-release SHA-256
    // manifest. Pin the exact release snapshot instead of a moving "latest"
    // URL. The upstream retains the last build of each month for two years.
    // These archives contain both ffmpeg and ffprobe under bin/.
    let ffmpeg_artifacts = per_platform_pinned([
        (
            Platform::WindowsX64,
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-10-31-12-59/ffmpeg-n9.0.2-39-g7adfbe40dc-win64-lgpl-9.0.zip",
            &[] as &[&str],
            "9d37c564e0d01c18cde184a079fa6ef04d7d2783ada41da81d04165cc8f1a650",
            "video/ffmpeg",
            "ffmpeg-win64-lgpl.zip",
            ArchiveKind::Zip,
            "ffmpeg-n9.0.2-39-g7adfbe40dc-win64-lgpl-9.0/bin/ffmpeg.exe",
        ),
        (
            Platform::WindowsArm64,
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-10-31-12-59/ffmpeg-n9.0.2-39-g7adfbe40dc-winarm64-lgpl-9.0.zip",
            &[] as &[&str],
            "d1981518b99a1c05d6b864200b1ac9459b09e2ee174feffe84b6e6bb0bfa79e2",
            "video/ffmpeg",
            "ffmpeg-winarm64-lgpl.zip",
            ArchiveKind::Zip,
            "ffmpeg-n9.0.2-39-g7adfbe40dc-winarm64-lgpl-9.0/bin/ffmpeg.exe",
        ),
        (
            Platform::LinuxX64,
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-10-31-12-59/ffmpeg-n9.0.2-39-g7adfbe40dc-linux64-lgpl-9.0.tar.xz",
            &[] as &[&str],
            "6046d6731b26f58887e953561551d254a6eec9fbca4100dfeab56e19af8328d5",
            "video/ffmpeg",
            "ffmpeg-linux64-lgpl.tar.xz",
            ArchiveKind::TarXz,
            "ffmpeg-n9.0.2-39-g7adfbe40dc-linux64-lgpl-9.0/bin/ffmpeg",
        ),
        (
            Platform::LinuxArm64,
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-10-31-12-59/ffmpeg-n9.0.2-39-g7adfbe40dc-linuxarm64-lgpl-9.0.tar.xz",
            &[] as &[&str],
            "3d1f66827a73ce5a446312bc4924234dc1515726d3743e2df35c0177e1f82128",
            "video/ffmpeg",
            "ffmpeg-linuxarm64-lgpl.tar.xz",
            ArchiveKind::TarXz,
            "ffmpeg-n9.0.2-39-g7adfbe40dc-linuxarm64-lgpl-9.0/bin/ffmpeg",
        ),
    ]);

    let mut entries=vec![
        RuntimeEntry {
            id: "node-24".to_string(),
            name: "Node.js".to_string(),
            version: "24.21.0".to_string(),
            capability: "node".to_string(),
            size_bytes: 55 * 1024 * 1024,
            artifacts: node_artifacts,
            probe: if cfg!(target_os = "windows") { "node.exe" } else { "node" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "node-26.15".to_string(),
            name: "Node.js".to_string(),
            version: "26.15.1".to_string(),
            capability: "node".to_string(),
            size_bytes: 60 * 1024 * 1024,
            artifacts: node_26_artifacts,
            probe: if cfg!(target_os = "windows") { "node.exe" } else { "node" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "node-22.22".to_string(),
            name: "Node.js".to_string(),
            version: "22.22.2".to_string(),
            capability: "node".to_string(),
            size_bytes: 56 * 1024 * 1024,
            artifacts: node_22_artifacts,
            probe: if cfg!(target_os = "windows") { "node.exe" } else { "node" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "node-20.19".to_string(),
            name: "Node.js".to_string(),
            version: "20.19.5".to_string(),
            capability: "node".to_string(),
            size_bytes: 50 * 1024 * 1024,
            artifacts: node_20_artifacts,
            probe: if cfg!(target_os = "windows") { "node.exe" } else { "node" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "python-3.11".to_string(),
            name: "Python".to_string(),
            version: "3.11.9".to_string(),
            capability: "python".to_string(),
            size_bytes: 11 * 1024 * 1024,
            artifacts: python_artifacts,
            probe: if cfg!(target_os = "windows") { "python.exe" } else { "python" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "python-3.13".to_string(),
            name: "Python".to_string(),
            version: "3.13.11".to_string(),
            capability: "python".to_string(),
            size_bytes: 11 * 1024 * 1024,
            artifacts: python_313_artifacts,
            probe: if cfg!(target_os = "windows") { "python.exe" } else { "python" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "python-3.12".to_string(),
            name: "Python".to_string(),
            version: "3.12.10".to_string(),
            capability: "python".to_string(),
            size_bytes: 11 * 1024 * 1024,
            artifacts: python_312_artifacts,
            probe: if cfg!(target_os = "windows") { "python.exe" } else { "python" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "jdk-17".to_string(),
            name: "Eclipse Temurin JDK".to_string(),
            version: "17.0.20+8".to_string(),
            capability: "java".to_string(),
            size_bytes: 190 * 1024 * 1024,
            artifacts: jdk_artifacts,
            probe: if cfg!(target_os = "windows") { "java.exe" } else { "java" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "jdk-21".to_string(),
            name: "Eclipse Temurin JDK".to_string(),
            version: "21.0.13+2".to_string(),
            capability: "java".to_string(),
            size_bytes: 205 * 1024 * 1024,
            artifacts: jdk_21_artifacts,
            probe: if cfg!(target_os = "windows") { "java.exe" } else { "java" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "jdk-25".to_string(),
            name: "Eclipse Temurin JDK".to_string(),
            version: "25.0.5.1+2".to_string(),
            capability: "java".to_string(),
            size_bytes: 141 * 1024 * 1024,
            artifacts: jdk_25_artifacts,
            probe: if cfg!(target_os = "windows") { "java.exe" } else { "java" }.to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "ffmpeg".to_string(),
            name: "FFmpeg / FFprobe".to_string(),
            version: "9.0.2".to_string(),
            capability: "video-media-tools".to_string(),
            size_bytes: 100 * 1024 * 1024,
            artifacts: ffmpeg_artifacts,
            probe: if cfg!(target_os = "windows") {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            }
            .to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "speech-sherpa-onnx".to_string(),
            name: "Sherpa-ONNX 本地语音引擎".to_string(),
            version: "1.13.6".to_string(),
            capability: "speech-engine".to_string(),
            size_bytes: 42 * 1024 * 1024,
            probe: sherpa_artifacts[&Platform::current()]
                .probe.clone().expect("each Sherpa build has an executable probe"),
            artifacts: sherpa_artifacts,
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "speech-sensevoice-small".to_string(),
            name: "SenseVoiceSmall 多语言模型".to_string(),
            version: "2024-07-17 int8".to_string(),
            capability: "speech-model".to_string(),
            size_bytes: 156 * 1024 * 1024,
            artifacts: all_platforms(
                "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2",
                &["https://gh.llkk.cc/https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2"],
                Some("7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e"),
                "speech/sensevoice",
                "sensevoice.tar.bz2",
                ArchiveKind::TarBz2,
            ),
            probe: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17/model.int8.onnx".to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "speech-vad-silero".to_string(),
            name: "Silero VAD 语音活动检测".to_string(),
            version: "1.0".to_string(),
            capability: "speech-vad".to_string(),
            size_bytes: 2 * 1024 * 1024,
            artifacts: all_platforms(
                "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
                &["https://gh.llkk.cc/https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx"],
                None,
                "speech/vad",
                "silero_vad.onnx",
                ArchiveKind::Raw,
            ),
            probe: "silero_vad.onnx".to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "speech-speaker-cam".to_string(),
            name: "CAM++ 说话人特征模型".to_string(),
            version: "3D-Speaker advanced".to_string(),
            capability: "speech-speaker".to_string(),
            size_bytes: 30 * 1024 * 1024,
            artifacts: all_platforms(
                "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx",
                &["https://gh.llkk.cc/https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx"],
                None,
                "speech/speaker",
                "campplus.onnx",
                ArchiveKind::Raw,
            ),
            probe: "campplus.onnx".to_string(),
            system_probe_paths: vec![],
        },
        RuntimeEntry {
            id: "speech-speaker-segmentation".to_string(),
            name: "Pyannote 说话人分段模型".to_string(),
            version: "3.0".to_string(),
            capability: "speech-speaker-segmentation".to_string(),
            size_bytes: 24 * 1024 * 1024,
            artifacts: all_platforms(
                "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2",
                &["https://gh.llkk.cc/https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2"],
                None,
                "speech/speaker-segmentation",
                "pyannote-segmentation.tar.bz2",
                ArchiveKind::TarBz2,
            ),
            probe: "sherpa-onnx-pyannote-segmentation-3-0/model.onnx".to_string(),
            system_probe_paths: vec![],
        },
        // pandoc — high-fidelity Markdown↔docx conversion (Tier R doc-convert).
        RuntimeEntry {
            id: "pandoc".to_string(),
            name: "Pandoc".to_string(),
            version: "3.1.11".to_string(),
            capability: "doc-convert".to_string(),
            size_bytes: 180 * 1024 * 1024,
            artifacts: per_platform([
                (
                    Platform::WindowsX64,
                    "https://github.com/jgm/pandoc/releases/download/3.1.11/pandoc-3.1.11-windows-x86_64.zip",
                    "office/pandoc",
                    "pandoc.zip",
                    ArchiveKind::Zip,
                ),
                (
                    Platform::MacOsX64,
                    "https://github.com/jgm/pandoc/releases/download/3.1.11/pandoc-3.1.11-x86_64-macOS.zip",
                    "office/pandoc",
                    "pandoc.zip",
                    ArchiveKind::Zip,
                ),
                (
                    Platform::LinuxX64,
                    "https://github.com/jgm/pandoc/releases/download/3.1.11/pandoc-3.1.11-linux-amd64.tar.gz",
                    "office/pandoc",
                    "pandoc.tar.gz",
                    ArchiveKind::TarGz,
                ),
            ]),
            // Pandoc archives extract to a versioned `pandoc-<ver>/bin/pandoc`;
            // OfficeService probes for the executable recursively at use time.
            probe: ".".to_string(),
            system_probe_paths: vec![
                "C:\\Program Files\\Pandoc".to_string(),
            ],
        },
        // pdfium — PDF page rasterization (Tier R pdf-render).
        RuntimeEntry {
            id: "pdfium".to_string(),
            name: "PDFium".to_string(),
            version: "chromium/6666".to_string(),
            capability: "pdf-render".to_string(),
            size_bytes: 12 * 1024 * 1024,
            artifacts: per_platform([
                (
                    Platform::WindowsX64,
                    "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F6666/pdfium-win-x64.tgz",
                    "office/pdfium",
                    "pdfium.tgz",
                    ArchiveKind::TarGz,
                ),
                (
                    Platform::MacOsX64,
                    "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F6666/pdfium-mac-x64.tgz",
                    "office/pdfium",
                    "pdfium.tgz",
                    ArchiveKind::TarGz,
                ),
                (
                    Platform::LinuxX64,
                    "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F6666/pdfium-linux-x64.tgz",
                    "office/pdfium",
                    "pdfium.tgz",
                    ArchiveKind::TarGz,
                ),
            ]),
            probe: "lib".to_string(),
            system_probe_paths: vec![],
        },
        // LibreOffice — legacy formats (.doc/.xls/.ppt) + high-fidelity PDF
        // export (Tier R office-suite). PortableApps disables standalone silent
        // installation. Use TDF's documented parallel-install MSI extraction:
        // https://wiki.documentfoundation.org/Installing_in_parallel/Windows
        // Windows is updated independently of the legacy Linux package.
        RuntimeEntry {
            id: "libreoffice".to_string(),
            name: "LibreOffice".to_string(),
            version: if cfg!(windows) { "26.2.4.2" } else { "24.8" }.to_string(),
            capability: "office-suite".to_string(),
            size_bytes: if cfg!(windows) { 372_539_392 } else { 380 * 1024 * 1024 },
            artifacts: per_platform_pinned([(
                Platform::WindowsX64,
                "https://downloadarchive.documentfoundation.org/libreoffice/old/26.2.4.2/win/x86_64/LibreOffice_26.2.4.2_Win_x86-64.msi",
                &[] as &[&str],
                // Official .msi.mirrorlist SHA-256, checked against the real download.
                "202f26cda071c5aa4996a5a28412fddceb3891dceb0366982c62650456c0730f",
                "office/libreoffice-26.2.4.2",
                "LibreOffice_26.2.4.2_Win_x86-64.msi",
                ArchiveKind::Msi,
                "program/soffice.exe",
            )])
            .into_iter()
            .chain(per_platform([(
                    Platform::LinuxX64,
                    "https://download.documentfoundation.org/libreoffice/stable/24.8.0/deb/x86_64/LibreOffice_24.8.0_Linux_x86-64_deb.tar.gz",
                    "office/libreoffice",
                    "libreoffice.tar.gz",
                    ArchiveKind::TarGz,
            )]))
            .collect(),
            probe: ".".to_string(),
            system_probe_paths: vec![
                "C:\\Program Files\\LibreOffice\\program".to_string(),
            ],
        },
    ];
    // Keep older pinned releases available while exposing a second selectable
    // version for every large optional resource. Newer catalog discovery can
    // append more entries using the same ID@version convention.
    let release_variants = [
        ("ffmpeg", "ffmpeg@8.1.4", "8.1.4", "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-20-12-53/ffmpeg-n8.1.4-43-gfc652537fd-win64-lgpl-8.1.zip", "video/ffmpeg-8.1.4", "ffmpeg-n8.1.4-43-gfc652537fd-win64-lgpl-8.1.zip", "ffmpeg-n8.1.4-43-gfc652537fd-win64-lgpl-8.1/bin/ffmpeg.exe"),
        ("pandoc", "pandoc@3.12", "3.12", "https://github.com/jgm/pandoc/releases/download/3.12/pandoc-3.12-windows-x86_64.zip", "office/pandoc-3.12", "pandoc-3.12-windows-x86_64.zip", "pandoc-3.12/bin/pandoc"),
        ("pdfium", "pdfium@chromium-8206", "chromium/8206", "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8206/pdfium-win-x64.tgz", "office/pdfium-8206", "pdfium-8206.tgz", "lib"),
        ("libreoffice", "libreoffice@26.8.4", "26.8.4", "https://download.documentfoundation.org/libreoffice/stable/26.8.4/win/x86_64/LibreOffice_26.8.4_Win_x86-64.msi", "office/libreoffice-26.8.4", "LibreOffice_26.8.4_Win_x86-64.msi", "program/soffice.exe"),
    ];
    for (base_id, id, version, url, dest, file_name, probe) in release_variants {
        if let Some(base) = entries.iter().find(|entry| entry.id == base_id).cloned() {
            entries.push(windows_release_variant(
                &base, id, version, url, dest, file_name, probe,
            ));
        }
    }
    entries.extend(language_servers::entries());
    entries
}

/// Build a per-platform artifact map from `(platform, url, dest, file, archive)`
/// tuples. Used for OS-specific binary runtimes (pandoc / pdfium).
fn per_platform<const N: usize>(
    entries: [(Platform, &str, &str, &str, ArchiveKind); N],
) -> HashMap<Platform, RuntimeArtifact> {
    let mut m = HashMap::new();
    for (platform, url, dest, file, archive) in entries {
        m.insert(
            platform,
            RuntimeArtifact {
                url: url.to_string(),
                mirror_urls: Vec::new(),
                sha256: None, // Calculated and recorded on first successful install.
                dest_subdir: dest.to_string(),
                file_name: file.to_string(),
                archive,
                probe: None,
                files: Vec::new(),
                allow_unpinned_files: false,
            },
        );
    }
    m
}

type PinnedPlatformArtifact<'a> = (
    Platform,
    &'a str,
    &'a [&'a str],
    &'a str,
    &'a str,
    &'a str,
    ArchiveKind,
    &'a str,
);

fn per_platform_pinned<const N: usize>(
    entries: [PinnedPlatformArtifact<'_>; N],
) -> HashMap<Platform, RuntimeArtifact> {
    let mut m = HashMap::new();
    for (platform, url, mirrors, sha256, dest, file, archive, probe) in entries {
        insert_platform_artifact(
            &mut m,
            platform,
            url,
            mirrors,
            Some(sha256),
            dest,
            file,
            archive,
            probe,
        );
    }
    m
}

fn node_artifacts_for_version(
    version: &str,
    checksums: [&str; 6],
) -> HashMap<Platform, RuntimeArtifact> {
    let targets = [
        (Platform::WindowsX64, "win-x64", "zip", "node.exe"),
        (Platform::WindowsArm64, "win-arm64", "zip", "node.exe"),
        (Platform::MacOsX64, "darwin-x64", "tar.gz", "bin/node"),
        (Platform::MacOsArm64, "darwin-arm64", "tar.gz", "bin/node"),
        (Platform::LinuxX64, "linux-x64", "tar.gz", "bin/node"),
        (Platform::LinuxArm64, "linux-arm64", "tar.gz", "bin/node"),
    ];
    let mut artifacts = HashMap::new();
    for ((platform, target, extension, probe), sha256) in targets.into_iter().zip(checksums) {
        let archive_name = format!("node-v{version}-{target}.{extension}");
        insert_platform_artifact(
            &mut artifacts,
            platform,
            &format!("https://nodejs.org/dist/v{version}/{archive_name}"),
            &[],
            Some(sha256),
            &format!("sdk/node-{version}"),
            &archive_name,
            if extension == "zip" {
                ArchiveKind::Zip
            } else {
                ArchiveKind::TarGz
            },
            &format!("node-v{version}-{target}/{probe}"),
        );
    }
    artifacts
}

fn python_artifacts_for_version(version: &str, sha256: &str) -> HashMap<Platform, RuntimeArtifact> {
    let mut artifacts = HashMap::new();
    let archive_name = format!("python-{version}-embed-amd64.zip");
    insert_platform_artifact(
        &mut artifacts,
        Platform::WindowsX64,
        &format!("https://www.python.org/ftp/python/{version}/{archive_name}"),
        &[],
        Some(sha256),
        &format!("sdk/python-{version}"),
        &archive_name,
        ArchiveKind::Zip,
        "python.exe",
    );
    artifacts
}

fn jdk_windows_artifact(
    version: &str,
    url: &str,
    sha256: &str,
) -> HashMap<Platform, RuntimeArtifact> {
    let mut artifacts = HashMap::new();
    let archive_name = format!("OpenJDKU-jdk-{version}-windows-x64.zip");
    insert_platform_artifact(
        &mut artifacts,
        Platform::WindowsX64,
        url,
        &[],
        Some(sha256),
        &format!("sdk/jdk-{version}"),
        &archive_name,
        ArchiveKind::Zip,
        &format!("jdk-{version}/bin/java.exe"),
    );
    artifacts
}

#[allow(clippy::too_many_arguments)]
fn insert_platform_artifact(
    artifacts: &mut HashMap<Platform, RuntimeArtifact>,
    platform: Platform,
    url: &str,
    mirrors: &[&str],
    sha256: Option<&str>,
    dest: &str,
    file: &str,
    archive: ArchiveKind,
    probe: &str,
) {
    artifacts.insert(
        platform,
        RuntimeArtifact {
            url: url.to_string(),
            mirror_urls: mirrors.iter().map(|u| (*u).to_string()).collect(),
            sha256: sha256.map(str::to_string),
            dest_subdir: dest.to_string(),
            file_name: file.to_string(),
            archive,
            probe: Some(probe.to_string()),
            files: Vec::new(),
            allow_unpinned_files: false,
        },
    );
}

// ---- reqwest-backed downloader (behind the `runtimes` feature) ------------

/// Real HTTP downloader. Streams the body to disk in chunks, honoring
/// cancellation and reporting progress. Only compiled with `--features runtimes`.
#[cfg(feature = "runtimes")]
pub struct ReqwestDownloader {
    client: reqwest::Client,
}

#[cfg(feature = "runtimes")]
impl Default for ReqwestDownloader {
    fn default() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }
}

#[cfg(feature = "runtimes")]
#[async_trait]
impl Downloader for ReqwestDownloader {
    async fn download(
        &self,
        url: &str,
        dest: &Path,
        cancel: &CancellationToken,
        progress: &ProgressFn,
    ) -> Result<()> {
        if !url.starts_with("https://") {
            return Err(CoreError::Other(format!("refusing non-HTTPS url: {url}")));
        }
        // GitHub's release metadata API rejects requests without an application
        // User-Agent. Payload and metadata requests share this transport.
        stream_runtime_download(
            self.client.get(url).header(
                reqwest::header::USER_AGENT,
                "DeepAgent-Studio/runtime-resources",
            ),
            dest,
            cancel,
            progress,
        )
        .await
    }
}

#[cfg(feature = "runtimes")]
async fn stream_runtime_download(
    request: reqwest::RequestBuilder,
    dest: &Path,
    cancel: &CancellationToken,
    progress: &ProgressFn,
) -> Result<()> {
    use tokio::io::AsyncWriteExt;

    let mut resp = interruptible(cancel, request.send())
        .await?
        .map_err(|e| CoreError::Other(format!("request failed: {e}")))?
        .error_for_status()
        .map_err(|e| CoreError::Other(format!("download failed: {e}")))?;
    let total = resp.content_length();
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| CoreError::Other(format!("create temp file: {e}")))?;
    let mut downloaded = 0u64;
    let result = async {
        while let Some(chunk) = interruptible(cancel, resp.chunk())
            .await?
            .map_err(|e| CoreError::Other(format!("download stream error: {e}")))?
        {
            file.write_all(&chunk)
                .await
                .map_err(|e| CoreError::Other(format!("write temp file: {e}")))?;
            downloaded += chunk.len() as u64;
            progress(downloaded, total);
        }
        Ok(())
    }
    .await;
    drop(resp);
    // Tokio may still have a buffered file write in flight. Drain it before
    // returning so the installer can close and delete the directory on Windows.
    let flush = file
        .flush()
        .await
        .map_err(|e| CoreError::Other(format!("flush temp file: {e}")));
    result.and(flush)
}

/// Build a [`RuntimeProgressDto`] (convenience for the command layer).
pub fn progress_dto(
    id: &str,
    downloaded: u64,
    total: Option<u64>,
    phase: &str,
) -> RuntimeProgressDto {
    RuntimeProgressDto {
        id: id.to_string(),
        downloaded,
        total,
        phase: phase.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[cfg(windows)]
    #[test]
    fn background_runtime_child_has_no_console_window() {
        const CHILD: &str = "DEEPAGENT_TEST_RUNTIME_CONSOLE_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // SAFETY: this only inspects the calling process's console.
            assert!(unsafe { windows_sys::Win32::System::Console::GetConsoleWindow() }.is_null());
            println!("runtime-stdout");
            eprintln!("runtime-stderr");
            return;
        }
        let output = background_command(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .args([
                "--exact",
                "runtime_service::tests::background_runtime_child_has_no_console_window",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("runtime-stdout"));
        assert!(String::from_utf8_lossy(&output.stderr).contains("runtime-stderr"));
    }

    /// A downloader that writes fixed bytes (no network).
    pub(super) struct BytesDownloader {
        pub(super) bytes: Vec<u8>,
    }

    #[async_trait]
    impl Downloader for BytesDownloader {
        async fn download(
            &self,
            _url: &str,
            dest: &Path,
            _cancel: &CancellationToken,
            progress: &ProgressFn,
        ) -> Result<()> {
            std::fs::write(dest, &self.bytes).unwrap();
            progress(self.bytes.len() as u64, Some(self.bytes.len() as u64));
            Ok(())
        }
    }

    pub(super) struct MirrorFallbackDownloader {
        pub(super) bytes: Vec<u8>,
        pub(super) seen_urls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Downloader for MirrorFallbackDownloader {
        async fn download(
            &self,
            url: &str,
            dest: &Path,
            _cancel: &CancellationToken,
            progress: &ProgressFn,
        ) -> Result<()> {
            let mut seen = self.seen_urls.lock().unwrap();
            seen.push(url.to_string());
            if seen.len() == 1 {
                return Err(CoreError::Other("primary blocked".to_string()));
            }
            drop(seen);
            std::fs::write(dest, &self.bytes).unwrap();
            progress(self.bytes.len() as u64, Some(self.bytes.len() as u64));
            Ok(())
        }
    }

    pub(super) fn sha256_of(bytes: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(bytes);
        hex_lower(&h.finalize())
    }

    pub(super) fn raw_entry(sha: Option<String>) -> RuntimeEntry {
        let mut artifacts = HashMap::new();
        artifacts.insert(
            Platform::current(),
            RuntimeArtifact {
                url: "https://example.com/model.bin".to_string(),
                mirror_urls: Vec::new(),
                sha256: sha,
                dest_subdir: "speech/models".to_string(),
                file_name: "model.bin".to_string(),
                archive: ArchiveKind::Raw,
                probe: None,
                files: Vec::new(),
                allow_unpinned_files: false,
            },
        );
        RuntimeEntry {
            id: "test-model".to_string(),
            name: "Test model".to_string(),
            version: "v1".to_string(),
            capability: "speech-model".to_string(),
            size_bytes: 3,
            artifacts,
            probe: "model.bin".to_string(),
            system_probe_paths: vec![],
        }
    }

    pub(super) fn runtime_binary_name(name: &str) -> String {
        if cfg!(target_os = "windows") {
            format!("{name}.exe")
        } else {
            name.to_string()
        }
    }

    pub(super) fn compile_fake_runtime(dir: &Path, name: &str, version: &str) -> PathBuf {
        let source = dir.join(format!("{name}.rs"));
        let executable = dir.join(runtime_binary_name(name));
        std::fs::write(
            &source,
            format!(
                r#"
fn main() {{
    use std::io::Write;
    let calls = std::env::current_exe().unwrap().with_extension("calls");
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(calls).unwrap();
    writeln!(file, "probe").unwrap();
    println!("{version}");
}}
"#
            ),
        )
        .unwrap();

        let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
        let status = std::process::Command::new(rustc)
            .arg("--edition=2021")
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .status()
            .unwrap();
        assert!(status.success(), "failed to compile fake runtime");

        #[cfg(not(target_os = "windows"))]
        {
            use std::os::unix::fs::PermissionsExt;

            let mut perms = std::fs::metadata(&executable).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&executable, perms).unwrap();
        }

        executable
    }

    pub(super) fn multi_file_entry() -> RuntimeEntry {
        let files = vec![
            RuntimeFileArtifact {
                path: "config.json".to_string(),
                url: "https://example.com/resolve/abc123/config.json".to_string(),
                mirror_urls: Vec::new(),
                sha256: None,
                size_bytes: Some(3),
                sha512: None,
            },
            RuntimeFileArtifact {
                path: "nested/tokenizer.json".to_string(),
                url: "https://example.com/resolve/abc123/nested/tokenizer.json".to_string(),
                mirror_urls: Vec::new(),
                sha256: None,
                size_bytes: Some(3),
                sha512: None,
            },
        ];
        let mut artifacts = HashMap::new();
        artifacts.insert(
            Platform::current(),
            RuntimeArtifact {
                url: String::new(),
                mirror_urls: Vec::new(),
                sha256: None,
                dest_subdir: "vision/model".to_string(),
                file_name: String::new(),
                archive: ArchiveKind::Raw,
                probe: None,
                files,
                allow_unpinned_files: true,
            },
        );
        RuntimeEntry {
            id: "vision-test".to_string(),
            name: "Vision Test".to_string(),
            version: "v1".to_string(),
            capability: "vision-image-to-text".to_string(),
            size_bytes: 6,
            artifacts,
            probe: "config.json".to_string(),
            system_probe_paths: vec![],
        }
    }

    pub(super) fn noop_progress() -> Arc<ProgressFn> {
        Arc::new(|_d, _t| {})
    }

    #[test]
    fn local_capability_detection_does_not_require_the_managed_version() {
        let dir = tempfile::tempdir().unwrap();
        let executable = compile_fake_runtime(dir.path(), "python", "Python 3.14.10");
        let mut entry = raw_entry(None);
        entry.id = "python-3.11".into();
        entry.name = "Python".into();
        entry.version = "3.11.9".into();
        entry.capability = "python".into();
        entry.probe = executable
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        entry.system_probe_paths = vec![dir.path().to_string_lossy().into_owned()];
        entry.artifacts.clear();

        let service = RuntimeService::with_registry(
            &[dir.path().join("managed")],
            Arc::new(UnavailableDownloader),
            vec![entry],
        );

        assert!(service.has_local_capability("python"));
    }

    // The server never sends the remaining bytes. Cancellation must wake both a
    // pending request (headers) and an open response (body), not just poll after a chunk.
    #[cfg(feature = "runtimes")]
    #[tokio::test]
    async fn cancel_interrupts_stalled_http_and_removes_single_and_multi_file_staging() {
        use std::time::Duration;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::Notify;
        use tokio::time::timeout;

        struct LoopbackDownload {
            url: String,
        }
        #[async_trait]
        impl Downloader for LoopbackDownload {
            async fn download(
                &self,
                _: &str,
                dest: &Path,
                cancel: &CancellationToken,
                progress: &ProgressFn,
            ) -> Result<()> {
                let client = reqwest::Client::builder().no_proxy().build().unwrap();
                stream_runtime_download(client.get(&self.url), dest, cancel, progress).await
            }
        }

        for multi_file in [false, true] {
            for send_partial_body in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
                    .await
                    .unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let received = Arc::new(Notify::new());
                let partial = Arc::new(Notify::new());
                let server = tokio::spawn({
                    let received = received.clone();
                    async move {
                        let (mut socket, _) = listener.accept().await.unwrap();
                        let mut request = Vec::new();
                        while !request.ends_with(b"\r\n\r\n") {
                            request.push(socket.read_u8().await.unwrap());
                        }
                        if send_partial_body {
                            socket
                                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\nabc")
                                .await
                                .unwrap();
                        }
                        received.notify_one();
                        assert_eq!(
                            socket.read(&mut [0u8; 1]).await.unwrap(),
                            0,
                            "request socket was closed"
                        );
                    }
                });
                let entry = if multi_file {
                    multi_file_entry()
                } else {
                    raw_entry(Some(sha256_of(b"abc")))
                };
                let id = entry.id.clone();
                let service = Arc::new(RuntimeService::with_registry(
                    &[dir.path().to_path_buf()],
                    Arc::new(LoopbackDownload { url }),
                    vec![entry],
                ));
                let install = tokio::spawn({
                    let service = service.clone();
                    let partial = partial.clone();
                    let id = id.clone();
                    async move {
                        service
                            .install(
                                &id,
                                Arc::new(move |bytes, _| {
                                    if bytes > 0 {
                                        partial.notify_one();
                                    }
                                }),
                            )
                            .await
                    }
                });
                let deadline = Duration::from_secs(5);
                timeout(deadline, received.notified()).await.unwrap();
                if send_partial_body {
                    timeout(deadline, partial.notified()).await.unwrap();
                }
                let stages = || {
                    std::fs::read_dir(dir.path())
                        .unwrap()
                        .flatten()
                        .filter(|entry| {
                            entry
                                .file_name()
                                .to_string_lossy()
                                .starts_with(".download-")
                        })
                        .count()
                };
                assert_eq!(stages(), 1);
                assert!(service
                    .install(&id, noop_progress())
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("active download"));
                assert!(timeout(deadline, service.cancel(&id))
                    .await
                    .unwrap()
                    .unwrap());
                assert_eq!(stages(), 0, "cancel must wait for staging cleanup");
                assert_eq!(
                    install.await.unwrap().unwrap_err().to_string(),
                    "download cancelled"
                );
                assert!(!service.is_installed(&id));
                assert!(!service.cancel(&id).await.unwrap());
                timeout(deadline, server).await.unwrap().unwrap();
            }
        }
    }

    #[tokio::test]
    async fn install_verifies_and_places_raw_file() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"abc".to_vec();
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader {
                bytes: bytes.clone(),
            }),
            vec![raw_entry(Some(sha256_of(&bytes)))],
        );
        assert!(!svc.is_installed("test-model"));
        let status = svc.install("test-model", noop_progress()).await.unwrap();
        assert!(status.installed);
        assert!(svc.is_installed("test-model"));
        assert!(svc.resolve("speech-model").is_some());
        // The file landed under <root>/speech/models/model.bin.
        assert!(dir.path().join("speech/models/model.bin").exists());
    }

    #[tokio::test]
    async fn install_falls_back_to_mirror_url() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"abc".to_vec();
        let mut entry = raw_entry(Some(sha256_of(&bytes)));
        let artifact = entry.artifacts.get_mut(&Platform::current()).unwrap();
        artifact.mirror_urls = vec!["https://mirror.example.com/model.bin".to_string()];
        let downloader = Arc::new(MirrorFallbackDownloader {
            bytes: bytes.clone(),
            seen_urls: Mutex::new(Vec::new()),
        });
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            downloader.clone(),
            vec![entry],
        );
        let status = svc.install("test-model", noop_progress()).await.unwrap();
        assert!(status.installed);
        let seen = downloader.seen_urls.lock().unwrap();
        assert_eq!(
            seen.as_slice(),
            [
                "https://example.com/model.bin".to_string(),
                "https://mirror.example.com/model.bin".to_string()
            ]
        );
    }

    #[tokio::test]
    async fn install_places_multi_file_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader {
                bytes: b"abc".to_vec(),
            }),
            vec![multi_file_entry()],
        );
        let status = svc.install("vision-test", noop_progress()).await.unwrap();
        assert!(status.installed);
        assert!(status.checksum_pinned);
        assert!(dir.path().join("vision/model/config.json").exists());
        assert!(dir
            .path()
            .join("vision/model/nested/tokenizer.json")
            .exists());
    }

    #[tokio::test]
    async fn install_rejects_checksum_mismatch_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader {
                bytes: b"abc".to_vec(),
            }),
            vec![raw_entry(Some("deadbeef".to_string()))],
        );
        let err = svc
            .install("test-model", noop_progress())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"));
        assert!(!svc.is_installed("test-model"));
        // Temp file cleaned up.
        assert!(!dir.path().join(".dl-test-model.tmp").exists());
    }

    #[tokio::test]
    async fn install_allowed_without_pinned_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader {
                bytes: b"abc".to_vec(),
            }),
            vec![raw_entry(None)],
        );
        let status = svc.install("test-model", noop_progress()).await.unwrap();
        assert!(status.installed);
        assert!(!status.checksum_pinned);
    }

    #[tokio::test]
    async fn install_extracts_zip() {
        // Build a tiny zip in memory.
        let dir = tempfile::tempdir().unwrap();
        let zip_bytes = {
            let mut buf = Vec::new();
            {
                let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
                let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
                w.start_file("bin/tool.txt", opts).unwrap();
                w.write_all(b"hello").unwrap();
                w.finish().unwrap();
            }
            buf
        };
        let mut artifacts = HashMap::new();
        artifacts.insert(
            Platform::current(),
            RuntimeArtifact {
                url: "https://example.com/tool.zip".to_string(),
                mirror_urls: Vec::new(),
                sha256: Some(sha256_of(&zip_bytes)),
                dest_subdir: "tool".to_string(),
                file_name: "tool.zip".to_string(),
                archive: ArchiveKind::Zip,
                probe: None,
                files: Vec::new(),
                allow_unpinned_files: false,
            },
        );
        let entry = RuntimeEntry {
            id: "tool".to_string(),
            name: "Tool".to_string(),
            version: "v1".to_string(),
            capability: "doc-convert".to_string(),
            size_bytes: zip_bytes.len() as u64,
            artifacts,
            probe: "bin/tool.txt".to_string(),
            system_probe_paths: vec![],
        };
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader { bytes: zip_bytes }),
            vec![entry],
        );
        let status = svc.install("tool", noop_progress()).await.unwrap();
        assert!(status.installed);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("tool/bin/tool.txt")).unwrap(),
            "hello"
        );
    }

    #[tokio::test]
    async fn install_extracts_tar_gz() {
        let dir = tempfile::tempdir().unwrap();
        // Build a .tar.gz containing bin/tool.txt = "hello".
        let mut targz: Vec<u8> = Vec::new();
        {
            let enc = flate2::write::GzEncoder::new(&mut targz, flate2::Compression::default());
            let mut builder = tar::Builder::new(enc);
            let data = b"hello";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "bin/tool.txt", &data[..])
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        let mut artifacts = HashMap::new();
        artifacts.insert(
            Platform::current(),
            RuntimeArtifact {
                url: "https://example.com/tool.tgz".to_string(),
                mirror_urls: Vec::new(),
                sha256: Some(sha256_of(&targz)),
                dest_subdir: "tool".to_string(),
                file_name: "tool.tgz".to_string(),
                archive: ArchiveKind::TarGz,
                probe: None,
                files: Vec::new(),
                allow_unpinned_files: false,
            },
        );
        let entry = RuntimeEntry {
            id: "tgztool".to_string(),
            name: "TgzTool".to_string(),
            version: "v1".to_string(),
            capability: "doc-convert".to_string(),
            size_bytes: targz.len() as u64,
            artifacts,
            probe: "bin/tool.txt".to_string(),
            system_probe_paths: vec![],
        };
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader { bytes: targz }),
            vec![entry],
        );
        let status = svc.install("tgztool", noop_progress()).await.unwrap();
        assert!(status.installed);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("tool/bin/tool.txt")).unwrap(),
            "hello"
        );
    }

    #[tokio::test]
    async fn install_extracts_tar_xz() {
        let dir = tempfile::tempdir().unwrap();
        let mut tar_xz: Vec<u8> = Vec::new();
        {
            let enc = xz2::write::XzEncoder::new(&mut tar_xz, 6);
            let mut builder = tar::Builder::new(enc);
            let data = b"ffmpeg tools";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "bin/ffmpeg", &data[..])
                .unwrap();
            let encoder = builder.into_inner().unwrap();
            encoder.finish().unwrap();
        }
        let mut artifacts = HashMap::new();
        artifacts.insert(
            Platform::current(),
            RuntimeArtifact {
                url: "https://example.com/tool.tar.xz".to_string(),
                mirror_urls: Vec::new(),
                sha256: Some(sha256_of(&tar_xz)),
                dest_subdir: "video/ffmpeg".to_string(),
                file_name: "tool.tar.xz".to_string(),
                archive: ArchiveKind::TarXz,
                probe: Some("bin/ffmpeg".to_string()),
                files: Vec::new(),
                allow_unpinned_files: false,
            },
        );
        let entry = RuntimeEntry {
            id: "ffmpeg-test".to_string(),
            name: "FFmpeg test".to_string(),
            version: "9.0.2".to_string(),
            capability: "video-media-tools".to_string(),
            size_bytes: tar_xz.len() as u64,
            artifacts,
            probe: "bin/ffmpeg".to_string(),
            system_probe_paths: vec![],
        };
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(BytesDownloader { bytes: tar_xz }),
            vec![entry],
        );
        let status = svc.install("ffmpeg-test", noop_progress()).await.unwrap();
        assert!(status.installed);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("video/ffmpeg/bin/ffmpeg")).unwrap(),
            "ffmpeg tools"
        );
        assert_eq!(
            svc.installed_executable("ffmpeg-test").as_deref(),
            Some(dir.path().join("video/ffmpeg/bin/ffmpeg").as_path()),
            "native media commands must resolve the pinned installed probe, not PATH"
        );
    }

    #[test]
    fn libreoffice_windows_uses_the_latest_portable_release_with_verified_msi_extraction() {
        let entry = default_registry()
            .into_iter()
            .find(|entry| entry.id == "libreoffice")
            .unwrap();
        let artifact = &entry.artifacts[&Platform::WindowsX64];
        assert_eq!(
            artifact.url,
            "https://downloadarchive.documentfoundation.org/libreoffice/old/26.2.4.2/win/x86_64/LibreOffice_26.2.4.2_Win_x86-64.msi"
        );
        assert_eq!(artifact.archive, ArchiveKind::Msi);
        assert_eq!(
            artifact.sha256.as_deref(),
            Some("202f26cda071c5aa4996a5a28412fddceb3891dceb0366982c62650456c0730f")
        );
        assert_eq!(artifact.dest_subdir, "office/libreoffice-26.2.4.2");
        assert_eq!(artifact.probe.as_deref(), Some("program/soffice.exe"));
        assert!(download_filename(artifact).ends_with(".msi"));
        #[cfg(windows)]
        {
            assert_eq!(entry.version, "26.2.4.2");
            assert_eq!(entry.size_bytes, 372_539_392);
        }
    }

    #[cfg(windows)]
    #[test]
    fn libreoffice_upgrade_rejects_old_files_and_an_empty_destination() {
        let root = tempfile::tempdir().unwrap();
        let mut entry = default_registry()
            .into_iter()
            .find(|entry| entry.id == "libreoffice")
            .unwrap();
        entry.system_probe_paths.clear();
        let old = root
            .path()
            .join("office/libreoffice/App/libreoffice/program");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("soffice.exe"), b"old version").unwrap();
        let dest = root.path().join(&entry.artifact().unwrap().dest_subdir);
        std::fs::create_dir_all(&dest).unwrap();
        let service = RuntimeService::with_registry(
            &[root.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            vec![entry],
        );
        assert!(!service.is_installed("libreoffice"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn libreoffice_failed_msi_extraction_preserves_existing_resource() {
        let root = tempfile::tempdir().unwrap();
        let mut entry = default_registry()
            .into_iter()
            .find(|entry| entry.id == "libreoffice")
            .unwrap();
        entry.system_probe_paths.clear();
        let artifact = entry.artifacts.get_mut(&Platform::WindowsX64).unwrap();
        artifact.sha256 = Some(sha256_of(b"not an MSI"));
        let probe = root
            .path()
            .join(&artifact.dest_subdir)
            .join(artifact.probe.as_ref().unwrap());
        std::fs::create_dir_all(probe.parent().unwrap()).unwrap();
        std::fs::write(&probe, b"existing runtime").unwrap();
        let service = RuntimeService::with_registry(
            &[root.path().to_path_buf()],
            Arc::new(BytesDownloader {
                bytes: b"not an MSI".to_vec(),
            }),
            vec![entry],
        )
        .with_state_root(root.path());
        assert!(service
            .install("libreoffice", noop_progress())
            .await
            .is_err());
        assert_eq!(std::fs::read(&probe).unwrap(), b"existing runtime");
        assert!(service.is_installed("libreoffice"));
    }

    #[test]
    fn sherpa_has_a_pinned_native_cli_for_every_desktop_target() {
        let registry = default_registry();
        let engine = registry
            .iter()
            .find(|r| r.id == "speech-sherpa-onnx")
            .unwrap();
        let model = registry
            .iter()
            .find(|r| r.id == "speech-sensevoice-small")
            .unwrap();
        for (platform, suffix, exe) in [
            (
                Platform::WindowsX64,
                "win-x64-shared-MD-Release",
                "sherpa-onnx-offline.exe",
            ),
            (
                Platform::WindowsArm64,
                "win-arm64-shared-MD-Release",
                "sherpa-onnx-offline.exe",
            ),
            (
                Platform::MacOsX64,
                "osx-universal2-shared",
                "sherpa-onnx-offline",
            ),
            (
                Platform::MacOsArm64,
                "osx-universal2-shared",
                "sherpa-onnx-offline",
            ),
            (
                Platform::LinuxX64,
                "linux-x64-shared",
                "sherpa-onnx-offline",
            ),
            (
                Platform::LinuxArm64,
                "linux-aarch64-shared-cpu",
                "sherpa-onnx-offline",
            ),
        ] {
            let asset = &engine.artifacts[&platform];
            let root = format!("sherpa-onnx-v{}-{suffix}", engine.version);
            assert!(asset.url.ends_with(&format!("/{root}.tar.bz2")));
            assert_eq!(asset.probe.as_ref().unwrap(), &format!("{root}/bin/{exe}"));
            for file in [asset, &model.artifacts[&platform]] {
                let digest = file.sha256.as_ref().unwrap();
                assert_eq!(digest.len(), 64);
                assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
            }
        }
        assert_eq!(
            engine.artifact().unwrap().probe.as_ref(),
            Some(&engine.probe)
        );
    }

    #[test]
    fn default_registry_lists_tier_r_runtimes() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::new(&[dir.path().to_path_buf()], Arc::new(UnavailableDownloader));
        let ids: Vec<String> = svc.list().into_iter().map(|s| s.id).collect();
        assert!(ids.contains(&"pandoc".to_string()));
        assert!(ids.contains(&"pdfium".to_string()));
        assert!(ids.contains(&"ffmpeg".to_string()));
        assert!(!ids.contains(&crate::computer_control::resource::ID.to_string()));
        let ffmpeg_entry = default_registry()
            .into_iter()
            .find(|entry| entry.id == "ffmpeg")
            .unwrap();
        for platform in [
            Platform::WindowsX64,
            Platform::WindowsArm64,
            Platform::LinuxX64,
            Platform::LinuxArm64,
        ] {
            let artifact = ffmpeg_entry.artifacts.get(&platform).unwrap();
            assert!(
                artifact.sha256.is_some(),
                "missing pinned checksum for {platform:?}"
            );
            assert!(artifact.url.contains("autobuild-2026-10-31-12-59"));
            assert!(artifact.url.contains("lgpl"));
            assert!(artifact.probe.as_deref().unwrap().contains("ffmpeg"));
        }
        let ffmpeg = svc.status("ffmpeg").unwrap();
        if matches!(
            Platform::current(),
            Platform::WindowsX64
                | Platform::WindowsArm64
                | Platform::LinuxX64
                | Platform::LinuxArm64
        ) {
            assert!(ffmpeg.checksum_pinned);
            assert!(ffmpeg.available_for_platform);
        } else {
            assert!(!ffmpeg.available_for_platform);
            assert!(!ffmpeg.checksum_pinned);
        }
        let sensevoice = svc.status("speech-sensevoice-small").unwrap();
        let sherpa = svc.status("speech-sherpa-onnx").unwrap();
        assert!(sensevoice.checksum_pinned);
        assert_eq!(sherpa.capability, "speech-engine");
        assert!(sherpa.checksum_pinned);
        // Tier R binaries: pandoc / pdfium / libreoffice are fail-closed
        // until a checksum is pinned (no winget_id fallback on this platform).
        let pandoc = svc.status("pandoc").unwrap();
        assert!(!pandoc.checksum_pinned);
        let node_versions: Vec<_> = svc
            .list()
            .into_iter()
            .filter(|runtime| runtime.capability == "node")
            .map(|runtime| runtime.version)
            .collect();
        assert!(node_versions.iter().any(|version| version == "24.21.0"));
        assert!(node_versions.iter().any(|version| version == "22.22.2"));
        assert!(node_versions.iter().any(|version| version == "20.19.5"));
        let python_versions: Vec<_> = svc
            .list()
            .into_iter()
            .filter(|runtime| runtime.capability == "python")
            .map(|runtime| runtime.version)
            .collect();
        assert!(python_versions.iter().any(|version| version == "3.13.11"));
        assert!(python_versions.iter().any(|version| version == "3.12.10"));
        assert!(python_versions.iter().any(|version| version == "3.11.9"));
        let language_server_families: std::collections::HashSet<_> = svc
            .list()
            .into_iter()
            .filter(|runtime| runtime.capability == "language-server")
            .map(|runtime| runtime.family)
            .collect();
        assert!(language_server_families.contains("lsp-typescript"));
        assert!(language_server_families.contains("lsp-python"));
        for id in [
            "ffmpeg@8.1.4",
            "pandoc@3.12",
            "pdfium@chromium-8206",
            "libreoffice@26.8.4",
        ] {
            assert!(svc.status(id).is_some(), "missing release variant {id}");
        }
        assert_ne!(
            default_registry()
                .into_iter()
                .find(|entry| entry.id == "node-24")
                .unwrap()
                .artifact()
                .unwrap()
                .dest_subdir,
            default_registry()
                .into_iter()
                .find(|entry| entry.id == "node-22.22")
                .unwrap()
                .artifact()
                .unwrap()
                .dest_subdir
        );
    }

    #[test]
    fn runtime_catalog_hides_entries_without_a_host_artifact() {
        let dir = tempfile::tempdir().unwrap();
        let mut entry = raw_entry(None);
        entry.id = "unsupported-platform-model".to_string();
        let artifact = entry.artifacts.remove(&Platform::current()).unwrap();
        let other_platform = if matches!(Platform::current(), Platform::WindowsX64) {
            Platform::LinuxX64
        } else {
            Platform::WindowsX64
        };
        entry.artifacts.insert(other_platform, artifact);
        let service = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            vec![entry],
        );

        assert!(service.list().is_empty());
        assert!(service.catalog().is_empty());
        assert!(
            !service
                .status("unsupported-platform-model")
                .unwrap()
                .available_for_platform
        );
    }

    #[test]
    fn selected_runtime_default_is_persisted_and_used_by_managed_requirement() {
        let state = tempfile::tempdir().unwrap();
        let roots = tempfile::tempdir().unwrap();
        let service = RuntimeService::new(
            &[roots.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
        )
        .with_state_root(state.path());
        service.set_default("node-22.22").unwrap();
        assert!(service.status("node-22.22").unwrap().is_default);
        assert_eq!(
            service
                .managed_requirement(RuntimeKind::Node)
                .unwrap()
                .version
                .as_deref(),
            Some("=22.22.2")
        );

        let restored = RuntimeService::new(
            &[roots.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
        )
        .with_state_root(state.path());
        assert!(restored.status("node-22.22").unwrap().is_default);
        assert!(!restored.status("node-24").unwrap().is_default);
    }

    #[test]
    fn failed_default_write_does_not_change_the_in_memory_selection() {
        let state = tempfile::tempdir().unwrap();
        // A directory at the selection path makes the atomic replacement fail
        // after the candidate has been prepared.
        std::fs::create_dir(state.path().join("runtime-selections.json")).unwrap();
        let roots = tempfile::tempdir().unwrap();
        let service = RuntimeService::new(
            &[roots.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
        )
        .with_state_root(state.path());

        assert!(service.set_default("node-22.22").is_err());
        assert_eq!(service.selected_id(RuntimeKind::Node), "node-24");
    }

    #[test]
    fn runtime_catalog_has_unique_ids_including_language_prerequisites() {
        let ids: std::collections::HashSet<_> = default_registry()
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        let all = default_registry();
        assert_eq!(ids.len(), all.len());
        let jdk = all.iter().find(|entry| entry.id == "jdk-25").unwrap();
        let artifact = &jdk.artifacts[&Platform::WindowsX64];
        assert_eq!(artifact.dest_subdir, "sdk/jdk-25");
        assert_eq!(
            artifact.probe,
            Some(format!("jdk-{}/bin/java.exe", jdk.version))
        );
        assert!(artifact.url.contains(&jdk.version.replace('+', "%2B")));
    }

    #[test]
    fn language_server_resource_discovers_an_installed_alternate_version() {
        let root = tempfile::tempdir().unwrap();
        let entries: Vec<_> = language_servers::entries()
            .into_iter()
            .filter(|e| e.id.contains('@'))
            .collect();
        let alternate = entries
            .iter()
            .find(|entry| entry.id == "lsp-typescript@6.0.3")
            .unwrap()
            .clone();
        let artifact = alternate.artifact().unwrap();
        let probe = root
            .path()
            .join(&artifact.dest_subdir)
            .join(artifact.probe.as_deref().unwrap());
        std::fs::create_dir_all(probe.parent().unwrap()).unwrap();
        std::fs::write(&probe, b"server").unwrap();
        let compiler = root
            .path()
            .join(&artifact.dest_subdir)
            .join("compiler/package/lib/tsserver.js");
        std::fs::create_dir_all(compiler.parent().unwrap()).unwrap();
        std::fs::write(compiler, b"compiler").unwrap();

        let service = RuntimeService::with_registry(
            &[root.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            entries,
        );
        let (directory, system) = service
            .language_server_resource(language_servers::LanguageServer::TypeScript)
            .unwrap();

        assert_eq!(
            directory,
            root.path().join("language-servers/typescript-6.0.3")
        );
        assert!(!system);
    }

    #[test]
    fn onboarding_prefers_the_selected_platform_sdk_once() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::new(&[dir.path().to_owned()], Arc::new(UnavailableDownloader));
        svc.set_default("node-22.22").unwrap();
        let missing = svc.missing_sdks_where(|cap| cap != "node");
        assert_eq!(
            missing
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["node-22.22"]
        );
        assert!(svc.missing_sdks_where(|_| true).is_empty());
        assert!(svc
            .workspace_tools(None, false)
            .tools
            .iter()
            .any(|t| t.id == "node-22.22"));
    }

    #[test]
    fn enabled_plugin_resource_snapshot_controls_runtime_visibility() {
        use crate::plugin::contributions::{DownloadArchive, DownloadArtifact, PluginContribution};
        use crate::plugin_runtime::{PluginContributionEntry, PluginRuntimeProjection};

        let dir = tempfile::tempdir().unwrap();
        let service =
            RuntimeService::new(&[dir.path().to_path_buf()], Arc::new(UnavailableDownloader));
        let declaration = PluginContribution::DownloadResource {
            id: "fixture-resource".into(),
            title: "Fixture resource".into(),
            version: "1.2.3".into(),
            artifacts: vec![DownloadArtifact {
                platform: Platform::WindowsX64,
                url: "https://example.invalid/fixture.zip".into(),
                sha256: "a".repeat(64),
                archive: DownloadArchive::Zip,
                size_bytes: 12,
                probe: "bin/probe.exe".into(),
            }],
        };
        let projection = PluginRuntimeProjection {
            contributions: vec![PluginContributionEntry {
                plugin_id: "fixture@personal".into(),
                origin: "personal".into(),
                contract_version: 1,
                declaration,
            }],
            ..Default::default()
        };
        let entries = RuntimeService::plugin_resource_entries(&projection);
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].artifacts[&Platform::WindowsX64]
                .sha256
                .as_deref(),
            Some("a".repeat(64).as_str())
        );
        service.set_plugin_resources(entries).unwrap();
        let id = plugin_resource_runtime_id("fixture@personal", "fixture-resource");
        assert!(service.status(&id).is_some());
        assert!(service.catalog().iter().any(|entry| entry.id == id));
        service.set_plugin_resources(Vec::new()).unwrap();
        assert!(service.status(&id).is_none());
        assert!(!service.catalog().iter().any(|entry| entry.id == id));
    }

    #[test]
    fn configured_plugin_resources_are_available_before_runtime_preparation() {
        use crate::plugin_loader::PluginRoots;

        let dir = tempfile::tempdir().unwrap();
        let plugin_root = dir.path().join("builtin");
        let plugin = plugin_root.join("resource-plugin");
        std::fs::create_dir_all(plugin.join(".codex-plugin")).unwrap();
        let platform = serde_json::to_value(Platform::current()).unwrap();
        std::fs::write(
            plugin.join(".codex-plugin/plugin.json"),
            serde_json::json!({
                "name": "resource-plugin",
                "version": "1.0.0",
                "extensions": {
                    "com.deepagent.studio": {
                        "version": 1,
                        "contributions": [{
                            "kind": "download_resource",
                            "id": "driver",
                            "title": "Plugin Driver",
                            "version": "1.0.0",
                            "artifacts": [{
                                "platform": platform,
                                "url": "https://example.invalid/driver.zip",
                                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                                "archive": "zip",
                                "sizeBytes": 12,
                                "probe": "bin/driver.exe"
                            }]
                        }]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let plugins = crate::plugin_service::PluginService::new(
            PluginRoots {
                session: Vec::new(),
                builtin: plugin_root,
                workspace: None,
                personal: dir.path().join("personal"),
            },
            dir.path(),
        );
        let runtime = RuntimeService::new(
            &[dir.path().join("runtime")],
            Arc::new(UnavailableDownloader),
        );
        let runtime_id = plugin_resource_runtime_id("resource-plugin@builtin", "driver");

        runtime.sync_plugin_resources(&plugins).unwrap();
        assert!(runtime.status(&runtime_id).is_some());

        plugins
            .set_enabled("resource-plugin@builtin", false)
            .unwrap();
        runtime.sync_plugin_resources(&plugins).unwrap();
        assert!(runtime.status(&runtime_id).is_none());
    }

    #[test]
    fn install_root_falls_back_to_writable_candidate() {
        let good = tempfile::tempdir().unwrap();
        // First candidate is a file path (cannot be a dir) → falls through.
        let bad = good.path().join("not-a-dir-marker");
        std::fs::write(&bad, b"x").unwrap();
        let svc = RuntimeService::with_registry(
            &[bad.clone(), good.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            vec![],
        );
        assert_eq!(svc.install_root(), good.path());
    }

    #[test]
    fn lookup_roots_keep_legacy_runtime_available() {
        let active = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        let svc = RuntimeService::with_registry_and_lookup(
            &[active.path().to_path_buf()],
            &[legacy.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            vec![raw_entry(Some("x".to_string()))],
        );
        let legacy_models = legacy.path().join("speech/models");
        std::fs::create_dir_all(&legacy_models).unwrap();
        std::fs::write(legacy_models.join("model.bin"), b"data").unwrap();

        assert!(svc.is_installed("test-model"));
        assert_eq!(
            svc.resolve("speech-model").unwrap(),
            legacy.path().join("speech/models")
        );
        assert_eq!(svc.install_root(), active.path());
    }

    #[test]
    fn node_24_upgrade_does_not_reuse_node_22_installation() {
        let active = tempfile::tempdir().unwrap();
        let svc = RuntimeService::new(
            &[active.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
        );
        let entry = svc
            .registry
            .iter()
            .find(|entry| entry.id == RuntimeKind::Node.managed_id())
            .unwrap();
        let artifact = entry.artifact().unwrap();
        let legacy_node_path = active
            .path()
            .join(artifact.dest_subdir.replace("node-24", "node-22"))
            .join(
                artifact
                    .probe
                    .as_ref()
                    .unwrap()
                    .replace("24.21.0", "22.23.2"),
            );
        let legacy_node_dir = legacy_node_path.parent().unwrap();
        std::fs::create_dir_all(legacy_node_dir).unwrap();
        let legacy_node = compile_fake_runtime(legacy_node_dir, "node", "22.23.2");
        assert!(!entry.probe_is_compatible(&legacy_node, &svc.probes));
        let requirement = RuntimeRequirement {
            kind: RuntimeKind::Node,
            version: Some("24".to_string()),
            preference: RuntimePreference::ManagedOnly,
        };
        assert!(svc.resolve_runtime(&requirement, None, None).is_err());

        let node_path = active
            .path()
            .join(&artifact.dest_subdir)
            .join(artifact.probe.as_ref().unwrap());
        let node_dir = node_path.parent().unwrap();
        std::fs::create_dir_all(node_dir).unwrap();
        compile_fake_runtime(node_dir, "node", "22.23.2");
        assert_ne!(
            svc.status("node-24").unwrap().install_source.as_deref(),
            Some("active")
        );
        let managed_node = compile_fake_runtime(node_dir, "node", &entry.version);
        assert_eq!(managed_node, node_path);
        assert_eq!(
            svc.status("node-24").unwrap().install_source.as_deref(),
            Some("active")
        );

        let runtime = svc.resolve_runtime(&requirement, None, None).unwrap();
        assert_eq!(runtime.source, RuntimeSource::Managed);
        assert_eq!(runtime.version, "24.21.0");
        assert_eq!(runtime.executable, node_path);
        assert!(legacy_node.is_file());
    }

    #[tokio::test]
    async fn project_runtime_wins_over_managed_fallback() {
        let root = tempfile::tempdir().unwrap();
        for name in [
            "active",
            "project",
            "managed/managed/node",
            "path22",
            "path24",
            "empty",
        ] {
            std::fs::create_dir_all(root.path().join(name)).unwrap();
        }
        // Compile before restricting only the child's PATH; the compiler still
        // needs the host toolchain, but resolution must not see the host Node.
        compile_fake_runtime(&root.path().join("project"), "node", "22.1.0");
        compile_fake_runtime(&root.path().join("managed/managed/node"), "node", "24.21.0");
        compile_fake_runtime(&root.path().join("path22"), "node", "22.1.0");
        compile_fake_runtime(&root.path().join("path24"), "node", "24.1.0");
        for case in ["empty", "path22", "path24"] {
            let output = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                tokio::process::Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "runtime_service::tests::runtime_resolution_controlled_path",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env("DEEPAGENT_RUNTIME_TEST_ROOT", root.path())
                    .env("DEEPAGENT_RUNTIME_TEST_CASE", case)
                    .env("PATH", root.path().join(case))
                    .kill_on_drop(true)
                    .output(),
            )
            .await
            .expect("runtime-resolution child must settle")
            .unwrap();
            assert!(
                output.status.success(),
                "case {case}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    #[ignore = "child entry: launched with controlled PATH by the parent regression"]
    fn runtime_resolution_controlled_path() {
        let root = PathBuf::from(std::env::var_os("DEEPAGENT_RUNTIME_TEST_ROOT").unwrap());
        let case = std::env::var("DEEPAGENT_RUNTIME_TEST_CASE").unwrap();
        let active = root.join("active");
        let project = root.join("project");
        let managed_root = root.join("managed");
        let project_node = project.join(runtime_binary_name("node"));
        let managed_bin_dir = managed_root.join("managed/node");
        let managed_node = managed_bin_dir.join(runtime_binary_name("node"));

        let mut artifacts = HashMap::new();
        artifacts.insert(
            Platform::current(),
            RuntimeArtifact {
                url: "https://example.com/node.exe".to_string(),
                mirror_urls: Vec::new(),
                sha256: None,
                dest_subdir: "managed/node".to_string(),
                file_name: runtime_binary_name("node"),
                archive: ArchiveKind::Raw,
                probe: Some(runtime_binary_name("node")),
                files: Vec::new(),
                allow_unpinned_files: false,
            },
        );
        let entry = RuntimeEntry {
            id: "node-24".to_string(),
            name: "Managed Node".to_string(),
            version: "24.21.0".to_string(),
            capability: "node-runtime".to_string(),
            size_bytes: 1,
            artifacts,
            probe: runtime_binary_name("node"),
            system_probe_paths: vec![],
        };
        let svc = RuntimeService::with_registry_and_lookup(
            &[active],
            &[managed_root],
            Arc::new(UnavailableDownloader),
            vec![entry],
        );
        let requirement = RuntimeRequirement::prefer_local(RuntimeKind::Node, ">=20.19");
        let local = svc
            .resolve_runtime(&requirement, Some(&project), None)
            .unwrap();
        assert_eq!(local.source, RuntimeSource::Local);
        assert_eq!(local.reason, "project runtime");
        assert_eq!(local.executable, project_node);

        let managed_only = RuntimeRequirement {
            kind: RuntimeKind::Node,
            version: Some(">=20.19".to_string()),
            preference: RuntimePreference::ManagedOnly,
        };
        let managed = svc
            .resolve_runtime(&managed_only, Some(&project), None)
            .unwrap();
        assert_eq!(managed.source, RuntimeSource::Managed);
        assert_eq!(managed.reason, "DeepAgent managed fallback");
        assert_eq!(managed.executable, managed_node);
        assert_eq!(managed.version, "24.21.0");

        let node_24_requirement = RuntimeRequirement::prefer_local(RuntimeKind::Node, "24");
        let compatible = svc
            .resolve_runtime(&node_24_requirement, Some(&project), Some(&project_node))
            .unwrap();
        if case == "path24" {
            assert_eq!(compatible.source, RuntimeSource::Local);
            assert_eq!(compatible.reason, "user PATH");
            assert_eq!(
                std::fs::canonicalize(compatible.executable).unwrap(),
                std::fs::canonicalize(root.join("path24").join(runtime_binary_name("node")))
                    .unwrap()
            );
        } else {
            assert_eq!(compatible.source, RuntimeSource::Managed);
            assert_eq!(compatible.executable, managed_node);
        }

        let env = svc.build_process_environment(Some(&project));
        assert!(svc.missing_sdks().is_empty());
        let project_node_display = project_node.display().to_string();
        assert_eq!(
            env.get("DEEPAGENT_NODE").map(String::as_str),
            Some(project_node_display.as_str())
        );
        assert_eq!(
            env.get("DEEPAGENT_RUNTIME_SOURCE").map(String::as_str),
            Some("local")
        );
        svc.apply_workspace_tools_enabled(false);
        assert!(svc.resolve_runtime(&managed_only, None, None).is_err());
        assert_eq!(
            svc.resolve_runtime(&node_24_requirement, None, Some(&managed_node))
                .is_ok(),
            case == "path24"
        );
        let env = svc.build_process_environment(Some(&project));
        assert_eq!(env["DEEPAGENT_NODE"], project_node_display);
        assert!(!std::env::split_paths(&env["PATH"]).any(|p| same_path(&p, &managed_bin_dir)));
        assert!(managed_node.is_file());
        svc.apply_workspace_tools_enabled(true);
        assert!(svc.resolve_runtime(&managed_only, None, None).is_ok());
    }

    #[test]
    fn uninstall_removes_installed_raw_file() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            vec![raw_entry(Some("x".to_string()))],
        );
        // Place the file manually.
        let models = dir.path().join("speech/models");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(models.join("model.bin"), b"data").unwrap();
        assert!(svc.is_installed("test-model"));
        assert!(svc.uninstall("test-model").unwrap());
        assert!(!svc.is_installed("test-model"));
    }

    #[tokio::test]
    async fn uninstall_follows_the_recorded_path_not_the_current_registry() {
        let dir = tempfile::tempdir().unwrap();
        let state_root = dir.path().to_path_buf();
        let active = state_root.join("files").join("runtimes");
        let bytes = b"abc".to_vec();
        let downloader = Arc::new(BytesDownloader {
            bytes: bytes.clone(),
        });

        let installed = RuntimeService::with_registry(
            std::slice::from_ref(&active),
            downloader.clone(),
            vec![raw_entry(Some(sha256_of(&bytes)))],
        )
        .with_state_root(&state_root);
        installed
            .install("test-model", noop_progress())
            .await
            .unwrap();

        let ledger = LedgerStore::at(
            &state_root,
            state_root.join(crate::install_ledger::LEDGER_FILE),
        );
        let entries = ledger.entries().unwrap();
        assert_eq!(entries.len(), 1, "the download left one record");
        assert_eq!(entries[0].kind, crate::install_ledger::InstallKind::Runtime);
        assert_eq!(
            entries[0].source.spec, "https://example.com/model.bin",
            "the ledger keeps the URL the bytes came from"
        );

        // The registry now points the same id at a different subdirectory.
        // Re-deriving the path from it would leave the first download on disk forever.
        let mut relocated = raw_entry(Some(sha256_of(&bytes)));
        if let Some(artifact) = relocated.artifacts.get_mut(&Platform::current()) {
            artifact.dest_subdir = "speech/models-v2".to_string();
        }
        let after_move = RuntimeService::with_registry(
            std::slice::from_ref(&active),
            downloader,
            vec![relocated],
        )
        .with_state_root(&state_root);

        assert!(after_move.uninstall("test-model").unwrap());
        assert!(
            !active
                .join("speech")
                .join("models")
                .join("model.bin")
                .exists(),
            "the recorded location is what gets deleted"
        );
        assert!(
            ledger.entries().unwrap().is_empty(),
            "the record goes with the asset"
        );
    }

    #[test]
    fn list_reports_pinned_and_platform_flags() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RuntimeService::with_registry(
            &[dir.path().to_path_buf()],
            Arc::new(UnavailableDownloader),
            vec![raw_entry(None)],
        );
        let list = svc.list();
        assert_eq!(list.len(), 1);
        assert!(!list[0].checksum_pinned);
        assert!(list[0].available_for_platform);
        assert!(!list[0].installed);
        assert_eq!(svc.catalog(), list);
        let entry = raw_entry(None);
        let artifact = entry.artifact().unwrap();
        let folder = dir.path().join(&artifact.dest_subdir);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(&entry.probe), b"installed").unwrap();
        assert!(svc.list()[0].installed);
        assert_eq!(
            svc.catalog(),
            list,
            "catalog must not resolve installations"
        );
    }
}
