use std::collections::HashMap;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use ulvo_core::Ecosystem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogCategory {
    Runtime,
    Compiler,
    PackageManager,
    BuildTool,
    Sdk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallationMethod {
    ArchiveExtract,
    NativeExecutable,
    ScriptProvision,
    PackageInstall,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstalledStatus {
    NotInstalled,
    Installed { version: String, managed_path: String },
    UpdateAvailable { current: String, latest: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceState {
    AvailableRemotely,
    NotAvailable,
    CachedLocally,
    MetadataValidated,
    VerifiedCanonicalResource,
    CompatibleWithSelectedRuntime,
    MaterializedInActiveSession,
    OperationallyVerified,
    Incompatible,
    CorruptOrIncomplete,
    Unknown,
}

impl Default for ResourceState {
    fn default() -> Self {
        Self::Unknown
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamLookupResult {
    /// Upstream registry was not queried (e.g. offline local inventory operation).
    Unchecked,
    /// Authoritative upstream metadata returned the exact set of published versions.
    AuthoritativeVersions {
        versions: Vec<String>,
        source: String,
    },
    /// Upstream registry query failed; availability cannot be inferred.
    RegistryFailure {
        reason: String,
    },
}

fn is_valid_version_constraint(spec: &str) -> bool {
    let s = spec.trim();
    if s.is_empty() || s.len() > 64 {
        return false;
    }
    let bytes = s.as_bytes();
    if !bytes[0].is_ascii_digit() {
        return false;
    }
    if s.contains("..") || s.ends_with('.') || s.ends_with('+') || s.ends_with('-') {
        return false;
    }
    bytes.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_'))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedVariant {
    pub package_name: String,
    pub version: String,
    pub wheel_tag: String,
    pub python_abi: String,
    pub platform: String,
    pub architecture: String,
    pub accelerator_variant: String,
    pub cache_path: String,
    pub verification_level: String,
    pub integrity_verified: bool,
    pub duplicate_cache_records: usize,
    pub resource_state: ResourceState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogProvenance {
    OfficialSource { publisher: String, repository: String },
    TrustedDistributor { distributor: String, signature_fingerprint: Option<String> },
    CryptographicallySigned { signing_key_id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub category: CatalogCategory,
    pub ecosystem: Ecosystem,
    pub available_versions: Vec<String>,
    pub recommended_version: String,
    pub release_channel: String,
    pub platform: String,
    pub architecture: String,
    pub publisher: String,
    pub description: String,
    pub installation_method: InstallationMethod,
    pub expected_download_bytes: Option<u64>,
    pub installed_size_estimate_bytes: Option<u64>,
    pub compatibility_requirements: Vec<String>,
    pub installed_status: InstalledStatus,
    #[serde(default)]
    pub resource_state: ResourceState,
    #[serde(default)]
    pub cached_variants: Vec<CachedVariant>,
    pub verification_status: String,
    pub provenance: CatalogProvenance,
    pub download_url: String,
    pub integrity_sha256: String,
    pub environment_variables: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchIntentKind {
    RuntimeInstallation,
    ToolchainInstallation,
    GlobalToolInstallation,
    ProjectDependency { package_name: String, version_spec: Option<String> },
    PackageCacheOperation,
    Ambiguous { candidates: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResolution {
    pub raw_query: String,
    pub intent: SearchIntentKind,
    pub matched_entries: Vec<CatalogEntry>,
    pub ecosystem_hint: Option<Ecosystem>,
    pub suggested_action: String,
}

pub struct CatalogService {
    vault_root: PathBuf,
    cache_path: PathBuf,
}

impl CatalogService {
    pub fn new<P: AsRef<Path>>(vault_root: P) -> Self {
        let vr = vault_root.as_ref().to_path_buf();
        let cache_path = vr.join("catalog").join("cache.json");
        Self {
            vault_root: vr,
            cache_path,
        }
    }

    /// Returns the comprehensive verified catalog for all supported language runtimes, compilers, and toolchains.
    pub fn list_catalog(&self) -> Vec<CatalogEntry> {
        let mut entries = self.load_cached_catalog().unwrap_or_else(Self::builtin_catalog);
        self.reconcile_installed_statuses(&mut entries);
        entries
    }

    /// Loads optional bounded cached upstream version metadata from `<vault_root>/catalog/upstream_versions.json`.
    /// Never performs implicit network requests during local inventory operations.
    fn load_cached_upstream_versions(&self, canonical_pkg: &str) -> UpstreamLookupResult {
        let path = self.vault_root.join("catalog").join("upstream_versions.json");
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return UpstreamLookupResult::Unchecked;
        };
        let Ok(map) = serde_json::from_str::<HashMap<String, Vec<String>>>(&raw) else {
            return UpstreamLookupResult::RegistryFailure {
                reason: "malformed cached upstream_versions.json".to_string(),
            };
        };
        let key = canonical_pkg.to_lowercase();
        if let Some(versions) = map.get(&key) {
            UpstreamLookupResult::AuthoritativeVersions {
                versions: versions.clone(),
                source: path.to_string_lossy().into_owned(),
            }
        } else {
            UpstreamLookupResult::Unchecked
        }
    }

    /// Resolves user search query into explicit action intent and matched catalog items (strictly local/offline).
    pub fn resolve_query(&self, query: &str) -> SearchResolution {
        self.resolve_query_with_upstream(query, None)
    }

    /// Resolves user search query with an optional explicit upstream lookup result (authoritative versions or failure).
    pub fn resolve_query_with_upstream(&self, query: &str, upstream_override: Option<&UpstreamLookupResult>) -> SearchResolution {
        let trimmed = query.trim();
        let catalog = self.list_catalog();

        if trimmed.is_empty() {
            return SearchResolution {
                raw_query: query.to_string(),
                intent: SearchIntentKind::Ambiguous { candidates: Vec::new() },
                matched_entries: catalog,
                ecosystem_hint: None,
                suggested_action: "Browse available development runtimes and tools".to_string(),
            };
        }

        // 1. Direct name or name@version match
        let (name_part, version_spec) = if let Some((n, v)) = trimmed.split_once('@') {
            (n.trim(), Some(v.trim().to_string()))
        } else if let Some((n, v)) = trimmed.split_once("==") {
            (n.trim(), Some(v.trim().to_string()))
        } else {
            (trimmed, None)
        };

        let lower_name = name_part.to_lowercase();

        // Check if it matches a catalog entry
        let matches: Vec<CatalogEntry> = catalog
            .iter()
            .filter(|e| {
                e.name.to_lowercase() == lower_name
                    || e.display_name.to_lowercase().contains(&lower_name)
                    || e.id.to_lowercase() == lower_name
            })
            .cloned()
            .collect();

        if !matches.is_empty() {
            let primary = matches[0].clone();
            let intent = match primary.category {
                CatalogCategory::Runtime => SearchIntentKind::RuntimeInstallation,
                CatalogCategory::Compiler | CatalogCategory::BuildTool | CatalogCategory::Sdk => {
                    SearchIntentKind::ToolchainInstallation
                }
                CatalogCategory::PackageManager => SearchIntentKind::GlobalToolInstallation,
            };

            let suggested_action = if let Some(ref ver) = version_spec {
                format!("Install {} version {} into ULVO vault", primary.display_name, ver)
            } else {
                format!("Install {} (recommended: {}) into ULVO vault", primary.display_name, primary.recommended_version)
            };

            return SearchResolution {
                raw_query: query.to_string(),
                intent,
                matched_entries: matches,
                ecosystem_hint: Some(primary.ecosystem),
                suggested_action,
            };
        }

        // 2. Ecosystem framework & library discovery (with canonical alias normalization)
        if let Some((canonical_pkg, mut entry)) = self.resolve_known_framework_or_library(&lower_name) {
            let upstream = match upstream_override {
                Some(u) => u.clone(),
                None => self.load_cached_upstream_versions(&canonical_pkg),
            };
            self.reconcile_package_cache_status(&mut entry, version_spec.as_deref(), &upstream);
            let ecosystem = entry.ecosystem.clone();
            let suggested_action = match ecosystem {
                Ecosystem::Python => format!(
                    "Add '{}' to project dependency manifest (.ulvo/manifest.toml or pyproject.toml) and provision via ULVO uv cache",
                    canonical_pkg
                ),
                Ecosystem::NodeJs => format!(
                    "Add '{}' to package.json and provision via ULVO Node/npm cache",
                    canonical_pkg
                ),
                Ecosystem::Rust => format!(
                    "Add '{}' to Cargo.toml and build via ULVO managed Rust toolchain",
                    canonical_pkg
                ),
                _ => format!("Add '{}' to project dependency manifest", canonical_pkg),
            };
            return SearchResolution {
                raw_query: query.to_string(),
                intent: SearchIntentKind::ProjectDependency {
                    package_name: canonical_pkg,
                    version_spec,
                },
                matched_entries: vec![entry],
                ecosystem_hint: Some(ecosystem),
                suggested_action,
            };
        }

        // 3. Fallback partial substring matches
        let partial_matches: Vec<CatalogEntry> = catalog
            .into_iter()
            .filter(|e| {
                e.name.to_lowercase().contains(&lower_name)
                    || e.description.to_lowercase().contains(&lower_name)
            })
            .collect();

        let candidates = partial_matches.iter().map(|e| e.name.clone()).collect();
        SearchResolution {
            raw_query: query.to_string(),
            intent: SearchIntentKind::Ambiguous { candidates },
            matched_entries: partial_matches,
            ecosystem_hint: None,
            suggested_action: "Select a matched runtime or toolchain".to_string(),
        }
    }

    /// Resolves well-known ecosystem frameworks and libraries (including common aliases such as `pytorch` -> `torch`)
    /// into structured `CatalogEntry` metadata so `ulvo catalog search <framework>` returns actionable discovery results.
    fn resolve_known_framework_or_library(&self, query_lower: &str) -> Option<(String, CatalogEntry)> {
        struct PkgSpec {
            canonical: &'static str,
            aliases: &'static [&'static str],
            display_name: &'static str,
            ecosystem: Ecosystem,
            recommended_version: &'static str,
            publisher: &'static str,
            repository: &'static str,
            registry_url: &'static str,
            description: &'static str,
            compat: &'static [&'static str],
        }

        const KNOWN: &[PkgSpec] = &[
            PkgSpec {
                canonical: "torch",
                aliases: &["torch", "pytorch", "torchvision", "torchaudio"],
                display_name: "PyTorch (torch)",
                ecosystem: Ecosystem::Python,
                recommended_version: "2.6.0",
                publisher: "PyTorch Foundation",
                repository: "https://github.com/pytorch/pytorch",
                registry_url: "https://pypi.org/project/torch/",
                description: "Tensors and dynamic neural networks in Python with strong GPU acceleration (CUDA/CPU).",
                compat: &["Python >= 3.9", "Windows 10/11 x64", "Optional NVIDIA CUDA"],
            },
            PkgSpec {
                canonical: "numpy",
                aliases: &["numpy", "np"],
                display_name: "NumPy",
                ecosystem: Ecosystem::Python,
                recommended_version: "2.2.3",
                publisher: "NumPy Developers",
                repository: "https://github.com/numpy/numpy",
                registry_url: "https://pypi.org/project/numpy/",
                description: "Fundamental package for array computing with Python.",
                compat: &["Python >= 3.10", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "scipy",
                aliases: &["scipy"],
                display_name: "SciPy",
                ecosystem: Ecosystem::Python,
                recommended_version: "1.15.2",
                publisher: "SciPy Developers",
                repository: "https://github.com/scipy/scipy",
                registry_url: "https://pypi.org/project/scipy/",
                description: "Fundamental algorithms for scientific computing in Python.",
                compat: &["Python >= 3.10", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "pandas",
                aliases: &["pandas", "pd"],
                display_name: "pandas",
                ecosystem: Ecosystem::Python,
                recommended_version: "2.2.3",
                publisher: "pandas development team",
                repository: "https://github.com/pandas-dev/pandas",
                registry_url: "https://pypi.org/project/pandas/",
                description: "Powerful data structures for data analysis, time series, and statistics.",
                compat: &["Python >= 3.9", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "scikit-learn",
                aliases: &["scikit-learn", "sklearn"],
                display_name: "scikit-learn",
                ecosystem: Ecosystem::Python,
                recommended_version: "1.6.1",
                publisher: "scikit-learn developers",
                repository: "https://github.com/scikit-learn/scikit-learn",
                registry_url: "https://pypi.org/project/scikit-learn/",
                description: "Machine learning in Python built on NumPy, SciPy, and matplotlib.",
                compat: &["Python >= 3.9", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "transformers",
                aliases: &["transformers", "huggingface-transformers"],
                display_name: "Hugging Face Transformers",
                ecosystem: Ecosystem::Python,
                recommended_version: "4.49.0",
                publisher: "Hugging Face",
                repository: "https://github.com/huggingface/transformers",
                registry_url: "https://pypi.org/project/transformers/",
                description: "State-of-the-art machine learning for PyTorch, TensorFlow, and JAX.",
                compat: &["Python >= 3.9", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "tensorflow",
                aliases: &["tensorflow", "tf"],
                display_name: "TensorFlow",
                ecosystem: Ecosystem::Python,
                recommended_version: "2.18.0",
                publisher: "Google / TensorFlow Authors",
                repository: "https://github.com/tensorflow/tensorflow",
                registry_url: "https://pypi.org/project/tensorflow/",
                description: "End-to-end open-source machine learning platform.",
                compat: &["Python 3.9-3.12", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "opencv-python",
                aliases: &["opencv-python", "opencv", "cv2"],
                display_name: "OpenCV Python",
                ecosystem: Ecosystem::Python,
                recommended_version: "4.11.0.86",
                publisher: "OpenCV.org",
                repository: "https://github.com/opencv/opencv-python",
                registry_url: "https://pypi.org/project/opencv-python/",
                description: "Pre-built CPU-only OpenCV packages for Python.",
                compat: &["Python >= 3.8", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "pytest",
                aliases: &["pytest"],
                display_name: "pytest",
                ecosystem: Ecosystem::Python,
                recommended_version: "8.3.5",
                publisher: "pytest-dev",
                repository: "https://github.com/pytest-dev/pytest",
                registry_url: "https://pypi.org/project/pytest/",
                description: "Simple powerful testing framework for Python.",
                compat: &["Python >= 3.8", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "fastapi",
                aliases: &["fastapi"],
                display_name: "FastAPI",
                ecosystem: Ecosystem::Python,
                recommended_version: "0.115.11",
                publisher: "Sebastian Ramirez",
                repository: "https://github.com/fastapi/fastapi",
                registry_url: "https://pypi.org/project/fastapi/",
                description: "High-performance modern web framework for building APIs with Python.",
                compat: &["Python >= 3.8", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "flask",
                aliases: &["flask"],
                display_name: "Flask",
                ecosystem: Ecosystem::Python,
                recommended_version: "3.1.0",
                publisher: "Pallets",
                repository: "https://github.com/pallets/flask",
                registry_url: "https://pypi.org/project/Flask/",
                description: "Lightweight WSGI web application framework for Python.",
                compat: &["Python >= 3.9", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "django",
                aliases: &["django"],
                display_name: "Django",
                ecosystem: Ecosystem::Python,
                recommended_version: "5.1.7",
                publisher: "Django Software Foundation",
                repository: "https://github.com/django/django",
                registry_url: "https://pypi.org/project/Django/",
                description: "High-level Python web framework encouraging rapid development.",
                compat: &["Python >= 3.10", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "pydantic",
                aliases: &["pydantic"],
                display_name: "Pydantic",
                ecosystem: Ecosystem::Python,
                recommended_version: "2.10.6",
                publisher: "Pydantic Services Inc.",
                repository: "https://github.com/pydantic/pydantic",
                registry_url: "https://pypi.org/project/pydantic/",
                description: "Data validation using Python type hints.",
                compat: &["Python >= 3.8", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "react",
                aliases: &["react", "reactjs"],
                display_name: "React",
                ecosystem: Ecosystem::NodeJs,
                recommended_version: "19.0.0",
                publisher: "Meta Open Source",
                repository: "https://github.com/facebook/react",
                registry_url: "https://www.npmjs.com/package/react",
                description: "JavaScript library for building user interfaces.",
                compat: &["Node.js >= 18", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "next",
                aliases: &["next", "nextjs"],
                display_name: "Next.js",
                ecosystem: Ecosystem::NodeJs,
                recommended_version: "15.2.0",
                publisher: "Vercel",
                repository: "https://github.com/vercel/next.js",
                registry_url: "https://www.npmjs.com/package/next",
                description: "The React framework for production web applications.",
                compat: &["Node.js >= 18.18", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "vite",
                aliases: &["vite"],
                display_name: "Vite",
                ecosystem: Ecosystem::NodeJs,
                recommended_version: "6.2.0",
                publisher: "Vite Contributors",
                repository: "https://github.com/vitejs/vite",
                registry_url: "https://www.npmjs.com/package/vite",
                description: "Next-generation frontend build tool.",
                compat: &["Node.js >= 18", "Windows 10/11 x64"],
            },
            PkgSpec {
                canonical: "tokio",
                aliases: &["tokio"],
                display_name: "Tokio",
                ecosystem: Ecosystem::Rust,
                recommended_version: "1.44.0",
                publisher: "Tokio Contributors",
                repository: "https://github.com/tokio-rs/tokio",
                registry_url: "https://crates.io/crates/tokio",
                description: "Event-driven, non-blocking I/O asynchronous runtime for Rust.",
                compat: &["Rust >= 1.70", "Windows 10/11 x64"],
            },
        ];

        let matched = KNOWN.iter().find(|spec| {
            spec.canonical == query_lower || spec.aliases.iter().any(|a| *a == query_lower)
        })?;

        let eco_slug = match &matched.ecosystem {
            Ecosystem::Python => "python",
            Ecosystem::NodeJs => "node",
            Ecosystem::Rust => "rust",
            _ => "pkg",
        };
        // Locally observed and upstream-confirmed versions are populated exclusively during reconciliation.
        // A requested version is a query constraint, never evidence of availability.
        let entry = CatalogEntry {
            id: format!("pkg:{}:{}", eco_slug, matched.canonical),
            name: matched.canonical.to_string(),
            display_name: matched.display_name.to_string(),
            category: CatalogCategory::Sdk,
            ecosystem: matched.ecosystem.clone(),
            available_versions: Vec::new(),
            recommended_version: matched.recommended_version.to_string(),
            release_channel: "stable".into(),
            platform: "windows".into(),
            architecture: "x86_64".into(),
            publisher: matched.publisher.to_string(),
            description: matched.description.to_string(),
            installation_method: InstallationMethod::PackageInstall,
            expected_download_bytes: None,
            installed_size_estimate_bytes: None,
            compatibility_requirements: matched.compat.iter().map(|s| (*s).to_string()).collect(),
            installed_status: InstalledStatus::NotInstalled,
            resource_state: ResourceState::Unknown,
            cached_variants: Vec::new(),
            verification_status: "ECOSYSTEM_CATALOG".into(),
            provenance: CatalogProvenance::OfficialSource {
                publisher: matched.publisher.to_string(),
                repository: matched.repository.to_string(),
            },
            download_url: matched.registry_url.to_string(),
            integrity_sha256: String::new(),
            environment_variables: HashMap::new(),
        };
        Some((matched.canonical.to_string(), entry))
    }

    /// Inspects canonical ULVO vault package caches to reconcile exact cached versions,
    /// ABI tags, platform/architecture, and CPU/CUDA accelerator variants without deduplicating
    /// incompatible variants.
    fn apply_unmatched_availability_semantics(
        entry: &mut CatalogEntry,
        requested_version: Option<&str>,
        upstream: &UpstreamLookupResult,
    ) {
        entry.installed_status = InstalledStatus::NotInstalled;
        match upstream {
            UpstreamLookupResult::AuthoritativeVersions { versions, .. } => {
                for uv in versions {
                    if !entry.available_versions.iter().any(|existing| existing == uv) {
                        entry.available_versions.push(uv.clone());
                    }
                }
                if let Some(req) = requested_version {
                    if versions.iter().any(|v| v.eq_ignore_ascii_case(req)) {
                        entry.resource_state = ResourceState::AvailableRemotely;
                        entry.verification_status = "UPSTREAM_AVAILABLE_NOT_CACHED".into();
                    } else {
                        entry.resource_state = ResourceState::NotAvailable;
                        entry.verification_status = "CONFIRMED_NOT_AVAILABLE_UPSTREAM".into();
                    }
                } else if !versions.is_empty() {
                    entry.resource_state = ResourceState::AvailableRemotely;
                    entry.verification_status = "UPSTREAM_AVAILABLE_NOT_CACHED".into();
                } else {
                    entry.resource_state = ResourceState::NotAvailable;
                    entry.verification_status = "CONFIRMED_NOT_AVAILABLE_UPSTREAM".into();
                }
            }
            UpstreamLookupResult::RegistryFailure { .. } => {
                entry.resource_state = ResourceState::Unknown;
                entry.verification_status = "UPSTREAM_REGISTRY_UNAVAILABLE".into();
            }
            UpstreamLookupResult::Unchecked => {
                entry.resource_state = ResourceState::Unknown;
                entry.verification_status = if requested_version.is_some() {
                    "REQUESTED_VERSION_NOT_CACHED_UPSTREAM_UNCHECKED".into()
                } else {
                    "NOT_CACHED_UPSTREAM_UNCHECKED".into()
                };
            }
        }
    }

    fn reconcile_package_cache_status(
        &self,
        entry: &mut CatalogEntry,
        requested_version: Option<&str>,
        upstream: &UpstreamLookupResult,
    ) {
        if let Some(req) = requested_version {
            if !is_valid_version_constraint(req) {
                entry.installed_status = InstalledStatus::NotInstalled;
                entry.resource_state = ResourceState::Incompatible;
                entry.verification_status = "MALFORMED_VERSION_CONSTRAINT".into();
                return;
            }
        }
        match &entry.ecosystem {
            Ecosystem::Python => {
                let archive_root = self
                    .vault_root
                    .join("packages")
                    .join("python")
                    .join("uv-cache")
                    .join("archive-v0");
                if !archive_root.is_dir() {
                    Self::apply_unmatched_availability_semantics(entry, requested_version, upstream);
                    return;
                }
                let target_norm = entry.name.to_lowercase().replace('-', "_");
                let mut variants: Vec<CachedVariant> = Vec::new();
                if let Ok(buckets) = std::fs::read_dir(&archive_root) {
                    for bucket in buckets.flatten() {
                        let bucket_path = bucket.path();
                        if !bucket_path.is_dir() {
                            continue;
                        }
                        if let Ok(items) = std::fs::read_dir(&bucket_path) {
                            for item in items.flatten() {
                                let item_path = item.path();
                                let fname = item.file_name().to_string_lossy().into_owned();
                                if !fname.ends_with(".dist-info") || !item_path.is_dir() {
                                    continue;
                                }
                                let meta_path = item_path.join("METADATA");
                                let wheel_path = item_path.join("WHEEL");
                                let record_path = item_path.join("RECORD");
                                let meta_txt = std::fs::read_to_string(&meta_path).unwrap_or_default();
                                let mut pkg_name = String::new();
                                let mut pkg_ver = String::new();
                                for line in meta_txt.lines() {
                                    if line.is_empty() {
                                        break;
                                    }
                                    if let Some(rest) = line.strip_prefix("Name:") {
                                        pkg_name = rest.trim().to_string();
                                    } else if let Some(rest) = line.strip_prefix("Version:") {
                                        pkg_ver = rest.trim().to_string();
                                    }
                                }
                                if pkg_name.is_empty() {
                                    continue;
                                }
                                if pkg_name.to_lowercase().replace('-', "_") != target_norm {
                                    continue;
                                }
                                let wheel_txt = std::fs::read_to_string(&wheel_path).unwrap_or_default();
                                let mut wheel_tag = "unknown".to_string();
                                for line in wheel_txt.lines() {
                                    if let Some(rest) = line.strip_prefix("Tag:") {
                                        wheel_tag = rest.trim().to_string();
                                        break;
                                    }
                                }
                                let tag_parts: Vec<&str> = wheel_tag.split('-').collect();
                                let python_abi = if tag_parts.len() >= 2 {
                                    format!("{}-{}", tag_parts[0], tag_parts[1])
                                } else {
                                    "unknown".to_string()
                                };
                                let platform_tag = tag_parts.get(2).copied().unwrap_or("any").to_string();
                                let architecture = if platform_tag.contains("win_amd64") || platform_tag.contains("x86_64") {
                                    "x86_64".to_string()
                                } else if platform_tag.contains("win32") {
                                    "x86".to_string()
                                } else if platform_tag == "any" {
                                    "any".to_string()
                                } else {
                                    platform_tag.clone()
                                };
                                let accelerator_variant = if let Some((_, local_part)) = pkg_ver.split_once('+') {
                                    if local_part.to_lowercase().starts_with("cu") {
                                        format!("cuda:{}", local_part.to_lowercase())
                                    } else {
                                        local_part.to_lowercase()
                                    }
                                } else {
                                    "cpu_or_default".to_string()
                                };
                                let has_metadata_and_wheel = !pkg_ver.is_empty() && wheel_tag != "unknown";
                                let has_record = record_path.is_file()
                                    && std::fs::metadata(&record_path).map(|m| m.len() > 0).unwrap_or(false);
                                // METADATA/WHEEL/RECORD presence validates metadata structure only;
                                // cryptographic file-hash verification of payload files is not performed during discovery.
                                let (verification_level, v_state) = if has_metadata_and_wheel && has_record {
                                    ("metadata_validated".to_string(), ResourceState::MetadataValidated)
                                } else {
                                    ("cache_discovered".to_string(), ResourceState::CachedLocally)
                                };
                                if let Some(existing) = variants.iter_mut().find(|v| {
                                    v.version == pkg_ver
                                        && v.wheel_tag == wheel_tag
                                        && v.accelerator_variant == accelerator_variant
                                }) {
                                    existing.duplicate_cache_records += 1;
                                } else {
                                    variants.push(CachedVariant {
                                        package_name: pkg_name,
                                        version: pkg_ver,
                                        wheel_tag,
                                        python_abi,
                                        platform: platform_tag,
                                        architecture,
                                        accelerator_variant,
                                        cache_path: bucket_path.to_string_lossy().into_owned(),
                                        verification_level,
                                        integrity_verified: false,
                                        duplicate_cache_records: 1,
                                        resource_state: v_state,
                                    });
                                }
                            }
                        }
                    }
                }
                variants.sort_by(|a, b| a.version.cmp(&b.version).then(a.wheel_tag.cmp(&b.wheel_tag)));
                if !variants.is_empty() {
                    let matched_requested: Vec<&CachedVariant> = match requested_version {
                        Some(req) if !req.is_empty() => variants
                            .iter()
                            .filter(|v| v.version.eq_ignore_ascii_case(req))
                            .collect(),
                        _ => variants.iter().collect(),
                    };
                    for v in &variants {
                        if !entry.available_versions.iter().any(|existing| existing == &v.version) {
                            entry.available_versions.insert(0, v.version.clone());
                        }
                    }
                    if !matched_requested.is_empty() {
                        let any_meta = matched_requested.iter().any(|v| v.resource_state == ResourceState::MetadataValidated);
                        entry.resource_state = if any_meta {
                            ResourceState::MetadataValidated
                        } else {
                            ResourceState::CachedLocally
                        };
                        let versions_summary = matched_requested
                            .iter()
                            .map(|v| format!("{} ({})", v.version, v.wheel_tag))
                            .collect::<Vec<_>>()
                            .join(", ");
                        entry.installed_status = InstalledStatus::Installed {
                            version: versions_summary,
                            managed_path: archive_root.to_string_lossy().into_owned(),
                        };
                        entry.verification_status = "CACHE_METADATA_VALIDATED".into();
                    } else {
                        // Requested exact version is NOT cached locally even though other versions exist.
                        Self::apply_unmatched_availability_semantics(entry, requested_version, upstream);
                    }
                    entry.cached_variants = variants;
                } else {
                    Self::apply_unmatched_availability_semantics(entry, requested_version, upstream);
                }
            }
            Ecosystem::NodeJs | Ecosystem::Rust | _ => {
                Self::apply_unmatched_availability_semantics(entry, requested_version, upstream);
            }
        }
    }

    /// Reconciles installed status of catalog entries against the local vault.
    pub fn reconcile_installed_statuses(&self, entries: &mut [CatalogEntry]) {
        for entry in entries.iter_mut() {
            let check_dir = match entry.id.as_str() {
                "python" => self.vault_root.join("runtimes").join("python"),
                "rust" => self.vault_root.join("runtimes").join("rust").join("cargo").join("bin"),
                "msys2" => self.vault_root.join("toolchains").join("msys2"),
                "go" => self.vault_root.join("runtimes").join("go"),
                "ruby" => self.vault_root.join("runtimes").join("ruby"),
                "node" => self.vault_root.join("runtimes").join("node"),
                "java" => self.vault_root.join("runtimes").join("java"),
                _ => self.vault_root.join("toolchains").join(&entry.id),
            };

            if check_dir.is_dir() {
                entry.installed_status = InstalledStatus::Installed {
                    version: entry.recommended_version.clone(),
                    managed_path: check_dir.to_string_lossy().into_owned(),
                };
                entry.resource_state = ResourceState::VerifiedCanonicalResource;
            } else {
                entry.installed_status = InstalledStatus::NotInstalled;
                entry.resource_state = ResourceState::AvailableRemotely;
            }
        }
    }

    fn load_cached_catalog(&self) -> Option<Vec<CatalogEntry>> {
        if !self.cache_path.is_file() {
            return None;
        }
        let data = std::fs::read_to_string(&self.cache_path).ok()?;
        serde_json::from_str(&data).ok()
    }

    pub fn save_cached_catalog(&self, entries: &[CatalogEntry]) -> Result<(), String> {
        if let Some(parent) = self.cache_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let data = serde_json::to_string_pretty(entries)
            .map_err(|e| format!("cannot serialize catalog cache: {e}"))?;
        std::fs::write(&self.cache_path, data)
            .map_err(|e| format!("cannot write catalog cache: {e}"))?;
        Ok(())
    }

    /// Builtin verified catalog metadata for supported ecosystems.
    pub fn builtin_catalog() -> Vec<CatalogEntry> {
        vec![
            CatalogEntry {
                id: "python".into(),
                name: "python".into(),
                display_name: "Python 3 Runtime".into(),
                category: CatalogCategory::Runtime,
                ecosystem: Ecosystem::Python,
                available_versions: vec!["3.10.11".into(), "3.11.9".into(), "3.12.8".into(), "3.13.1".into()],
                recommended_version: "3.12.8".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Python Software Foundation".into(),
                description: "Interpreted, high-level language runtime with comprehensive standard library and ML/data science ecosystem.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(28_311_552),
                installed_size_estimate_bytes: Some(95_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into(), "NTFS volume".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Python Software Foundation".into(),
                    repository: "https://www.python.org/ftp/python".into(),
                },
                download_url: "https://www.python.org/ftp/python/3.12.8/python-3.12.8-embed-amd64.zip".into(),
                integrity_sha256: "b0f7e9ea8e7b30efcf9fb75c7dd884ad2d32db82e70e7e17cb95a32ecbe8c5bc".into(),
                environment_variables: [("PYTHONUTF8".into(), "1".into()), ("PYTHONIOENCODING".into(), "utf-8".into())].into(),
            },
            CatalogEntry {
                id: "uv".into(),
                name: "uv".into(),
                display_name: "uv Package Manager".into(),
                category: CatalogCategory::PackageManager,
                ecosystem: Ecosystem::Python,
                available_versions: vec!["0.5.21".into(), "0.5.20".into()],
                recommended_version: "0.5.21".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Astral Software Inc.".into(),
                description: "Extremely fast Python package installer and resolver, written in Rust. Managed by ULVO for zero-copy package materialization.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(15_200_000),
                installed_size_estimate_bytes: Some(45_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Astral Software".into(),
                    repository: "https://github.com/astral-sh/uv".into(),
                },
                download_url: "https://github.com/astral-sh/uv/releases/download/0.5.21/uv-x86_64-pc-windows-msvc.zip".into(),
                integrity_sha256: "9b4f98129df83ecb2a472901192fa9bd671d17983636fdbda262db8038eb9ee4".into(),
                environment_variables: [("UV_LINK_MODE".into(), "copy".into())].into(),
            },
            CatalogEntry {
                id: "rust".into(),
                name: "rust".into(),
                display_name: "Rust & Cargo Toolchain".into(),
                category: CatalogCategory::Compiler,
                ecosystem: Ecosystem::Rust,
                available_versions: vec!["1.96.0".into(), "1.84.0".into(), "stable".into()],
                recommended_version: "1.96.0".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Rust Foundation".into(),
                description: "Systems programming language that runs blazingly fast, prevents segfaults, and guarantees thread safety.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(185_000_000),
                installed_size_estimate_bytes: Some(950_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into(), "MSYS2 UCRT64 GCC or MSVC Linker".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Rust Foundation".into(),
                    repository: "https://static.rust-lang.org/dist".into(),
                },
                download_url: "https://static.rust-lang.org/dist/rust-1.96.0-x86_64-pc-windows-gnu.tar.gz".into(),
                integrity_sha256: "0c9d784a9e22e921d723fa3cfd9e847385beac43ef1027170889c0a6b7de58a1".into(),
                environment_variables: [("CARGO_HOME".into(), "vault/runtimes/rust/cargo".into()), ("RUSTUP_HOME".into(), "vault/runtimes/rust/rustup".into())].into(),
            },
            CatalogEntry {
                id: "msys2".into(),
                name: "msys2".into(),
                display_name: "MSYS2 UCRT64 C/C++ Toolchain (GCC/G++)".into(),
                category: CatalogCategory::Compiler,
                ecosystem: Ecosystem::Cpp,
                available_versions: vec!["14.2.0".into(), "13.2.0".into()],
                recommended_version: "14.2.0".into(),
                release_channel: "rolling".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "MSYS2 Project".into(),
                description: "Native Windows C and C++ compiler toolchain targeting Universal C Runtime (UCRT), providing GCC, G++, Make, and Binutils.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(110_000_000),
                installed_size_estimate_bytes: Some(1_450_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "MSYS2 Team".into(),
                    repository: "https://repo.msys2.org".into(),
                },
                download_url: "https://repo.msys2.org/distrib/x86_64/msys2-base-x86_64-20240113.tar.xz".into(),
                integrity_sha256: "86cb691ee9ebc829e578c7739502157053e19864230b427845f9dbcd10be1aa7".into(),
                environment_variables: [("MSYSTEM".into(), "UCRT64".into())].into(),
            },
            CatalogEntry {
                id: "go".into(),
                name: "go".into(),
                display_name: "Go Programming Language".into(),
                category: CatalogCategory::Runtime,
                ecosystem: Ecosystem::Go,
                available_versions: vec!["1.23.4".into(), "1.22.10".into()],
                recommended_version: "1.23.4".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Google / Go Authors".into(),
                description: "Open source programming language that makes it easy to build simple, reliable, and efficient software with fast compilation.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(72_000_000),
                installed_size_estimate_bytes: Some(260_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Google LLC".into(),
                    repository: "https://go.dev/dl".into(),
                },
                download_url: "https://go.dev/dl/go1.23.4.windows-amd64.zip".into(),
                integrity_sha256: "679f2fe481c4c81db5c249a5aa9f1bf372a7c473c1ef7e29630c7974cb3bf322".into(),
                environment_variables: [("GOPATH".into(), "vault/packages/go/path".into()), ("GOMODCACHE".into(), "vault/packages/go/mod".into())].into(),
            },
            CatalogEntry {
                id: "ruby".into(),
                name: "ruby".into(),
                display_name: "Ruby Language Runtime".into(),
                category: CatalogCategory::Runtime,
                ecosystem: Ecosystem::Ruby,
                available_versions: vec!["3.3.6".into(), "3.2.6".into()],
                recommended_version: "3.3.6".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Ruby Community".into(),
                description: "Dynamic, open source programming language with a focus on simplicity and productivity.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(25_000_000),
                installed_size_estimate_bytes: Some(110_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Ruby Community".into(),
                    repository: "https://github.com/oneclick/rubyinstaller2".into(),
                },
                download_url: "https://github.com/oneclick/rubyinstaller2/releases/download/RubyInstaller-3.3.6-1/rubyinstaller-3.3.6-1-x64.7z".into(),
                integrity_sha256: "46f334bf402434fa36c4b18df56ec74c10a30ea693d2073998818f0a14fe21da".into(),
                environment_variables: [("GEM_HOME".into(), "vault/packages/ruby/gems".into())].into(),
            },
            CatalogEntry {
                id: "node".into(),
                name: "node".into(),
                display_name: "Node.js JavaScript Runtime".into(),
                category: CatalogCategory::Runtime,
                ecosystem: Ecosystem::NodeJs,
                available_versions: vec!["22.12.0".into(), "20.18.1".into(), "24.15.0".into()],
                recommended_version: "22.12.0".into(),
                release_channel: "lts".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "OpenJS Foundation".into(),
                description: "JavaScript runtime built on Chrome's V8 JavaScript engine for scalable server-side and desktop applications.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(33_000_000),
                installed_size_estimate_bytes: Some(85_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "OpenJS Foundation".into(),
                    repository: "https://nodejs.org/dist".into(),
                },
                download_url: "https://nodejs.org/dist/v22.12.0/node-v22.12.0-win-x64.zip".into(),
                integrity_sha256: "2d17466cfcf05bbdf56073bf9199d91f5313988ce23136a8d6be73b0635e8cb5".into(),
                environment_variables: [("NODE_PATH".into(), "vault/packages/node/node_modules".into())].into(),
            },
            CatalogEntry {
                id: "java".into(),
                name: "java".into(),
                display_name: "Eclipse Temurin OpenJDK 21".into(),
                category: CatalogCategory::Sdk,
                ecosystem: Ecosystem::Java,
                available_versions: vec!["21.0.5".into(), "17.0.13".into()],
                recommended_version: "21.0.5".into(),
                release_channel: "lts".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Eclipse Foundation (Adoptium)".into(),
                description: "High-performance, enterprise-grade, certified OpenJDK binaries for Java development and enterprise runtime execution.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(195_000_000),
                installed_size_estimate_bytes: Some(340_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Eclipse Foundation".into(),
                    repository: "https://github.com/adoptium/temurin21-binaries".into(),
                },
                download_url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.5%2B11/OpenJDK21U-jdk_x64_windows_hotspot_21.0.5_11.zip".into(),
                integrity_sha256: "729ff7ca1b4396a84d436cf0e352936230f8c381c81ef80a56ffdb024e0dae95".into(),
                environment_variables: [("JAVA_HOME".into(), "vault/runtimes/java/current".into())].into(),
            },
            CatalogEntry {
                id: "cmake".into(),
                name: "cmake".into(),
                display_name: "CMake Build System".into(),
                category: CatalogCategory::BuildTool,
                ecosystem: Ecosystem::Cpp,
                available_versions: vec!["3.30.5".into(), "3.29.0".into()],
                recommended_version: "3.30.5".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Kitware Inc.".into(),
                description: "Cross-platform open-source meta-build system to build, test, and package software across multiple languages.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(42_000_000),
                installed_size_estimate_bytes: Some(120_000_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Kitware".into(),
                    repository: "https://github.com/Kitware/CMake".into(),
                },
                download_url: "https://github.com/Kitware/CMake/releases/download/v3.30.5/cmake-3.30.5-windows-x86_64.zip".into(),
                integrity_sha256: "2508930190fa7cebebfad58cf680196720eaecfe85124b896f6424e4cce316d2".into(),
                environment_variables: HashMap::new(),
            },
            CatalogEntry {
                id: "ninja".into(),
                name: "ninja".into(),
                display_name: "Ninja Fast Build Tool".into(),
                category: CatalogCategory::BuildTool,
                ecosystem: Ecosystem::Cpp,
                available_versions: vec!["1.12.1".into()],
                recommended_version: "1.12.1".into(),
                release_channel: "stable".into(),
                platform: "windows".into(),
                architecture: "x86_64".into(),
                publisher: "Ninja Authors".into(),
                description: "Small build system with a focus on speed, designed to have its input files generated by a higher-level build system like CMake.".into(),
                installation_method: InstallationMethod::ArchiveExtract,
                expected_download_bytes: Some(600_000),
                installed_size_estimate_bytes: Some(1_800_000),
                compatibility_requirements: vec!["Windows 10/11 x64".into()],
                installed_status: InstalledStatus::NotInstalled,
                resource_state: ResourceState::AvailableRemotely,
                cached_variants: Vec::new(),
                verification_status: "VERIFIED".into(),
                provenance: CatalogProvenance::OfficialSource {
                    publisher: "Ninja Authors".into(),
                    repository: "https://github.com/ninja-build/ninja".into(),
                },
                download_url: "https://github.com/ninja-build/ninja/releases/download/v1.12.1/ninja-win.zip".into(),
                integrity_sha256: "721a9c382eaec2d5e5e2da8f343a4e9b9cf2a67e5bb979e95ffcf398c8c57b32".into(),
                environment_variables: HashMap::new(),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_catalog_integrity() {
        let catalog = CatalogService::builtin_catalog();
        assert!(catalog.len() >= 8);
        for entry in &catalog {
            assert!(!entry.id.is_empty());
            assert!(!entry.download_url.is_empty());
            assert_eq!(entry.integrity_sha256.len(), 64);
            assert_eq!(entry.platform, "windows");
            assert_eq!(entry.architecture, "x86_64");
        }
    }

    #[test]
    fn test_resolve_query_runtime() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_cat1");
        let svc = CatalogService::new(&temp_dir);
        let res = svc.resolve_query("python@3.12");
        assert_eq!(res.intent, SearchIntentKind::RuntimeInstallation);
        assert_eq!(res.ecosystem_hint, Some(Ecosystem::Python));
        assert!(!res.matched_entries.is_empty());
    }

    #[test]
    fn test_resolve_query_dependency() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_cat2");
        let svc = CatalogService::new(&temp_dir);
        let res = svc.resolve_query("torch==2.6.0+cu124");
        match res.intent {
            SearchIntentKind::ProjectDependency { package_name, version_spec } => {
                assert_eq!(package_name, "torch");
                assert_eq!(version_spec, Some("2.6.0+cu124".to_string()));
            }
            _ => panic!("expected ProjectDependency intent"),
        }
        assert_eq!(res.ecosystem_hint, Some(Ecosystem::Python));
    }

    #[test]
    fn test_resolve_query_pytorch_alias_and_entries() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_cat_pytorch");
        let svc = CatalogService::new(&temp_dir);
        let res = svc.resolve_query("pytorch");
        match res.intent {
            SearchIntentKind::ProjectDependency { package_name, version_spec } => {
                assert_eq!(package_name, "torch");
                assert_eq!(version_spec, None);
            }
            _ => panic!("expected ProjectDependency intent for pytorch"),
        }
        assert_eq!(res.ecosystem_hint, Some(Ecosystem::Python));
        assert!(!res.matched_entries.is_empty(), "pytorch search must return matched_entries");
        assert_eq!(res.matched_entries[0].id, "pkg:python:torch");
        assert_eq!(res.matched_entries[0].name, "torch");

        let react_res = svc.resolve_query("react");
        assert_eq!(react_res.ecosystem_hint, Some(Ecosystem::NodeJs));
        assert!(!react_res.matched_entries.is_empty());
    }

    #[test]
    fn test_reconcile_cached_pytorch_variants_without_deduping_abi_or_cuda() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_cat_variants_p70");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let b1 = temp_dir.join("packages").join("python").join("uv-cache").join("archive-v0").join("b1").join("torch-2.5.1+cu121.dist-info");
        let b2 = temp_dir.join("packages").join("python").join("uv-cache").join("archive-v0").join("b2").join("torch-2.14.1.dist-info");
        std::fs::create_dir_all(&b1).unwrap();
        std::fs::create_dir_all(&b2).unwrap();
        std::fs::write(b1.join("METADATA"), "Metadata-Version: 2.1
Name: torch
Version: 2.5.1+cu121
").unwrap();
        std::fs::write(b1.join("WHEEL"), "Wheel-Version: 1.0
Tag: cp311-cp311-win_amd64
").unwrap();
        std::fs::write(b1.join("RECORD"), "torch/__init__.py,sha256=abc,10
").unwrap();
        std::fs::write(b2.join("METADATA"), "Metadata-Version: 2.4
Name: torch
Version: 2.14.1
").unwrap();
        std::fs::write(b2.join("WHEEL"), "Wheel-Version: 1.0
Tag: cp313-cp313-win_amd64
").unwrap();
        std::fs::write(b2.join("RECORD"), "torch/__init__.py,sha256=def,12
").unwrap();

        let svc = CatalogService::new(&temp_dir);
        let res = svc.resolve_query("pytorch");
        assert_eq!(res.matched_entries.len(), 1);
        let entry = &res.matched_entries[0];
        assert_eq!(entry.resource_state, ResourceState::MetadataValidated);
        assert!(entry.cached_variants.iter().all(|v| !v.integrity_verified && v.verification_level == "metadata_validated"));
        assert_eq!(entry.cached_variants.len(), 2, "must preserve distinct CUDA/ABI variants");

        let miss = svc.resolve_query("torch==9.9.9");
        assert_eq!(miss.matched_entries[0].installed_status, InstalledStatus::NotInstalled);
        assert_eq!(miss.matched_entries[0].resource_state, ResourceState::Unknown);
        assert!(!miss.matched_entries[0].available_versions.iter().any(|v| v == "9.9.9"));
        assert!(entry.cached_variants.iter().any(|v| v.version == "2.5.1+cu121" && v.accelerator_variant == "cuda:cu121" && v.python_abi == "cp311-cp311"));
        assert!(entry.cached_variants.iter().any(|v| v.version == "2.14.1" && v.accelerator_variant == "cpu_or_default" && v.python_abi == "cp313-cp313"));
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_resolve_query_ambiguous() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_cat3");
        let svc = CatalogService::new(&temp_dir);
        let res = svc.resolve_query("unknown_custom_tool");
        match res.intent {
            SearchIntentKind::Ambiguous { .. } => {}
            _ => panic!("expected Ambiguous intent"),
        }
    }

    #[test]
    fn test_phase97_regression_torch_999_not_fabricated_as_available() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_p97_fail_first");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let b1 = temp_dir.join("packages").join("python").join("uv-cache").join("archive-v0").join("b1").join("torch-2.6.0.dist-info");
        std::fs::create_dir_all(&b1).unwrap();
        std::fs::write(b1.join("METADATA"), "Metadata-Version: 2.1\nName: torch\nVersion: 2.6.0\n").unwrap();
        std::fs::write(b1.join("WHEEL"), "Wheel-Version: 1.0\nTag: cp312-cp312-win_amd64\n").unwrap();
        std::fs::write(b1.join("RECORD"), "torch/__init__.py,sha256=abc,10\n").unwrap();

        let svc = CatalogService::new(&temp_dir);
        let miss = svc.resolve_query("torch==9.9.9");
        let entry = &miss.matched_entries[0];
        assert_eq!(entry.installed_status, InstalledStatus::NotInstalled);
        assert!(!entry.available_versions.iter().any(|v| v == "9.9.9"), "requested version must not be inserted into available_versions");
        assert_eq!(entry.resource_state, ResourceState::Unknown, "unchecked missing version must report unknown, not available_remotely");
        let _ = std::fs::remove_dir_all(&temp_dir);
    }


    #[test]
    fn test_phase97_all_nine_catalog_semantics() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_p97_nine_cases");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let root = temp_dir.join("packages").join("python").join("uv-cache").join("archive-v0");
        // Seed CUDA variant, CPU variant, and duplicate cache metadata record
        for (bucket, pkg, ver, tag) in [
            ("b1", "torch", "2.5.1+cu121", "cp311-cp311-win_amd64"),
            ("b2", "torch", "2.6.0", "cp312-cp312-win_amd64"),
            ("b3", "numpy", "2.4.6", "cp311-cp311-win_amd64"),
            ("b4", "numpy", "2.4.6", "cp311-cp311-win_amd64"),
        ] {
            let d = root.join(bucket).join(format!("{}-{}.dist-info", pkg, ver));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("METADATA"), format!("Metadata-Version: 2.1\nName: {}\nVersion: {}\n", pkg, ver)).unwrap();
            std::fs::write(d.join("WHEEL"), format!("Wheel-Version: 1.0\nTag: {}\n", tag)).unwrap();
            std::fs::write(d.join("RECORD"), format!("{}/__init__.py,sha256=abc,10\n", pkg)).unwrap();
        }
        let svc = CatalogService::new(&temp_dir);

        // 1. Existing cached exact version
        let r1 = svc.resolve_query("torch==2.6.0");
        assert!(matches!(r1.matched_entries[0].installed_status, InstalledStatus::Installed { .. }));
        assert_eq!(r1.matched_entries[0].resource_state, ResourceState::MetadataValidated);

        // 2. Existing uncached upstream version
        let upstream_ok = UpstreamLookupResult::AuthoritativeVersions {
            versions: vec!["2.6.0".into(), "2.7.0".into()],
            source: "https://pypi.org/pypi/torch/json".into(),
        };
        let r2 = svc.resolve_query_with_upstream("torch==2.7.0", Some(&upstream_ok));
        assert_eq!(r2.matched_entries[0].installed_status, InstalledStatus::NotInstalled);
        assert_eq!(r2.matched_entries[0].resource_state, ResourceState::AvailableRemotely);
        assert!(r2.matched_entries[0].available_versions.iter().any(|v| v == "2.7.0"));

        // 3. Deliberately nonexistent version (confirmed absent upstream -> not_available)
        let r3 = svc.resolve_query_with_upstream("torch==9.9.9", Some(&upstream_ok));
        assert_eq!(r3.matched_entries[0].installed_status, InstalledStatus::NotInstalled);
        assert_eq!(r3.matched_entries[0].resource_state, ResourceState::NotAvailable);
        assert!(!r3.matched_entries[0].available_versions.iter().any(|v| v == "9.9.9"));

        // 4. Offline unknown version
        let r4 = svc.resolve_query("torch==2.7.0");
        assert_eq!(r4.matched_entries[0].installed_status, InstalledStatus::NotInstalled);
        assert_eq!(r4.matched_entries[0].resource_state, ResourceState::Unknown);
        assert!(!r4.matched_entries[0].available_versions.iter().any(|v| v == "2.7.0"));

        // 5. Registry failure must never produce false availability
        let upstream_err = UpstreamLookupResult::RegistryFailure {
            reason: "connection timed out".into(),
        };
        let r5 = svc.resolve_query_with_upstream("torch==2.7.0", Some(&upstream_err));
        assert_eq!(r5.matched_entries[0].installed_status, InstalledStatus::NotInstalled);
        assert_eq!(r5.matched_entries[0].resource_state, ResourceState::Unknown);
        assert_eq!(r5.matched_entries[0].verification_status, "UPSTREAM_REGISTRY_UNAVAILABLE");

        // 6. Malformed version constraint
        let r6 = svc.resolve_query("torch==not_a_version!");
        assert_eq!(r6.matched_entries[0].installed_status, InstalledStatus::NotInstalled);
        assert_eq!(r6.matched_entries[0].resource_state, ResourceState::Incompatible);
        assert_eq!(r6.matched_entries[0].verification_status, "MALFORMED_VERSION_CONSTRAINT");
        assert!(!r6.matched_entries[0].available_versions.iter().any(|v| v == "not_a_version!"));

        // 7. Framework alias resolution (pytorch -> torch) & 8. CPU/CUDA/ABI variant separation
        let r7 = svc.resolve_query("pytorch");
        assert_eq!(r7.matched_entries[0].name, "torch");
        assert_eq!(r7.matched_entries[0].cached_variants.len(), 2);
        assert!(r7.matched_entries[0].cached_variants.iter().any(|v| v.accelerator_variant == "cuda:cu121" && v.python_abi == "cp311-cp311"));
        assert!(r7.matched_entries[0].cached_variants.iter().any(|v| v.accelerator_variant == "cpu_or_default" && v.python_abi == "cp312-cp312"));

        // 9. Duplicate cache metadata records & metadata validation vs cryptographic integrity
        let r9 = svc.resolve_query("numpy");
        assert_eq!(r9.matched_entries[0].cached_variants.len(), 1);
        let nv = &r9.matched_entries[0].cached_variants[0];
        assert_eq!(nv.version, "2.4.6");
        assert_eq!(nv.duplicate_cache_records, 2);
        assert_eq!(nv.verification_level, "metadata_validated");
        assert!(!nv.integrity_verified);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

}
