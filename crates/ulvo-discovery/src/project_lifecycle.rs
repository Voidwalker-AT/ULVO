use std::path::{Path, PathBuf};
use std::time::SystemTime;
use serde::{Deserialize, Serialize};
use ulvo_core::*;
use ulvo_adapters::{
    bounded_read, is_reparse_point, sha256_hex, UvManager,
};

pub struct ProjectOrchestrator {
    uv: UvManager,
    vault_root: PathBuf,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CapacityReservationEntry {
    reservation_id: String,
    pid: u32,
    pid_creation_time: Option<u64>,
    estimated_bytes: u64,
}

pub struct CapacityReservationGuard {
    lock_path: PathBuf,
    ledger_path: PathBuf,
    reservation_id: String,
}

impl Drop for CapacityReservationGuard {
    fn drop(&mut self) {
        if let Ok(_lock) = ulvo_adapters::EnvironmentFileLock::acquire(&self.lock_path, 3000) {
            if let Ok(raw) = std::fs::read_to_string(&self.ledger_path) {
                if let Ok(mut entries) = serde_json::from_str::<Vec<CapacityReservationEntry>>(&raw) {
                    entries.retain(|e| e.reservation_id != self.reservation_id);
                    if let Ok(bytes) = serde_json::to_vec(&entries) {
                        let _ = ulvo_adapters::write_atomic(&self.ledger_path, &bytes);
                    }
                }
            }
        }
    }
}

impl ProjectOrchestrator {
    pub fn new(vault_root: PathBuf) -> Result<Self, String> {
        let canon_vault = vault_root.canonicalize().unwrap_or(vault_root);
        let uv = UvManager::new(canon_vault.clone())?;
        Ok(Self { uv, vault_root: canon_vault })
    }

    pub fn uv_manager(&self) -> &UvManager {
        &self.uv
    }

    pub fn resolve_project_root(&self, path: &Path) -> Result<PathBuf, String> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| e.to_string())?
                .join(path)
        };

        if abs.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err("parent traversal is not accepted; supply a normalized path".into());
        }

        let canonical = abs.canonicalize().map_err(|e| format!("project path '{}': {e}", abs.display()))?;
        if !canonical.is_dir() {
            return Err(format!("project path is not a directory: {}", canonical.display()));
        }
        Ok(canonical)
    }

    pub fn load_manifest(&self, project_root: &Path) -> Result<ProjectManifest, String> {
        let manifest_path = project_root.join(".ulvo").join("manifest.toml");
        if !manifest_path.is_file() {
            return Err(format!(
                "ULVO project manifest not found at {}. Run 'ulvo project init' or create .ulvo/manifest.toml",
                manifest_path.display()
            ));
        }

        let content = bounded_read(&manifest_path)?;
        let manifest: ProjectManifest = toml::from_str(&content)
            .map_err(|e| format!("invalid ULVO project manifest: {e}"))?;

        if manifest.schema_version != 1 {
            return Err("unsupported manifest schema_version (expected 1)".into());
        }

        Ok(manifest)
    }

    pub fn audit_connector(&self, path: &Path) -> Result<ConnectorContract, String> {
        let root = self.resolve_project_root(path)?;
        crate::connector::audit_project_connector(&root)
    }

    pub fn enforce_connector_contract(&self, path: &Path) -> Result<ConnectorContract, String> {
        let contract = self.audit_connector(path)?;
        match contract.compliance_verdict {
            ConnectorComplianceVerdict::MissingManifest => {
                return Err("CONNECTOR_CONTRACT_VIOLATION: Missing .ulvo/manifest.toml connector contract. Run 'ulvo migrate apply' or create .ulvo/manifest.toml.".into());
            }
            ConnectorComplianceVerdict::InvalidManifest => {
                return Err("CONNECTOR_CONTRACT_VIOLATION: Invalid .ulvo/manifest.toml syntax or unsupported schema_version.".into());
            }
            ConnectorComplianceVerdict::MaxBudgetExceeded => {
                return Err(format!(
                    "CONNECTOR_CONTRACT_VIOLATION: .ulvo directory exceeded maximum metadata budget of 10 MiB (current: {} bytes). The .ulvo folder is a connector, not an environment.",
                    contract.total_bytes
                ));
            }
            ConnectorComplianceVerdict::ProhibitedArtifactDetected => {
                return Err(format!(
                    "CONNECTOR_CONTRACT_VIOLATION: Prohibited environment artifacts detected inside .ulvo: {}. Runtimes, virtual environments, and caches must live in the vault.",
                    contract.prohibited_entries_detected.join(", ")
                ));
            }
            ConnectorComplianceVerdict::TargetBudgetExceeded => {
                eprintln!(
                    "Warning: .ulvo directory ({} bytes) exceeds recommended 100 KiB target budget.",
                    contract.total_bytes
                );
            }
            ConnectorComplianceVerdict::Compliant => {}
        }
        Ok(contract)
    }

    pub fn compute_environment_id(&self, project_root: &Path) -> String {
        let canonical_str = project_root.to_string_lossy().to_lowercase();
        let hash = sha256_hex(canonical_str.as_bytes());
        format!("env_{}", &hash[..16])
    }

    pub fn compute_environment_id_with_spec(&self, project_root: &Path, spec_hash: &str) -> String {
        let slug: String = project_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect();
        format!("env_{}_{}", slug, &spec_hash[..12])
    }

    pub fn compute_specification(
        &self,
        project_root: &Path,
        manifest: &ProjectManifest,
        resolved_py: &str,
    ) -> Result<(EnvironmentSpecification, String), String> {
        let manifest_path = project_root.join(".ulvo").join("manifest.toml");
        let manifest_content = bounded_read(&manifest_path)?;
        let manifest_hash = sha256_hex(manifest_content.as_bytes());

        let py_req = manifest.runtimes.get("python")
            .cloned()
            .unwrap_or_else(|| ">=3.8".to_string());

        let mut dep_fingerprints = Vec::new();
        let mut dep_paths = manifest.referenced_native_manifests();

        if let Some(ref pm) = manifest.package_manager {
            for r in &pm.requirements {
                if !dep_paths.contains(r) {
                    dep_paths.push(r.clone());
                }
            }
        }
        if dep_paths.is_empty() {
            for fallback in &[
                "requirements.txt",
                "pyproject.toml",
                "uv.lock",
                "package.json",
                "pnpm-lock.yaml",
                "Cargo.toml",
                "Cargo.lock",
                "go.mod",
                "pom.xml",
                "Gemfile",
            ] {
                if project_root.join(fallback).is_file() {
                    dep_paths.push(fallback.to_string());
                }
            }
        }

        for rel in &dep_paths {
            let full = project_root.join(rel);
            if full.is_file() {
                let content = bounded_read(&full)?;
                let hash = sha256_hex(content.as_bytes());
                let meta = std::fs::metadata(&full).map_err(|e| e.to_string())?;
                dep_fingerprints.push(DependencyManifestFingerprint {
                    relative_path: rel.clone(),
                    content_sha256: hash,
                    size_bytes: meta.len(),
                });
            }
        }

        dep_fingerprints.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

        let (abi, build_variant, mut extras, mut dependency_groups, install_project) = match manifest.python.as_ref() {
            Some(py) => (
                py.abi.clone(),
                py.build_variant.clone(),
                py.extras.clone(),
                py.dependency_groups.clone(),
                py.install_project.unwrap_or(false),
            ),
            None => (None, None, Vec::new(), Vec::new(), false),
        };
        extras.sort();
        extras.dedup();
        dependency_groups.sort();
        dependency_groups.dedup();

        // Portable specification hash strictly excludes machine-local absolute paths
        let portable_payload = serde_json::json!({
            "runtime_ecosystem": "python",
            "runtime_constraint": &py_req,
            "package_manager": "uv",
            "manifest_hash": &manifest_hash,
            "dependency_manifests": &dep_fingerprints,
            "platform": std::env::consts::OS,
            "architecture": std::env::consts::ARCH,
            "abi": &abi,
            "build_variant": &build_variant,
            "extras": &extras,
            "dependency_groups": &dependency_groups,
            "install_project": install_project,
        });
        let portable_spec_hash = sha256_hex(portable_payload.to_string().as_bytes());

        let spec = EnvironmentSpecification {
            project_canonical_path: project_root.canonicalize().unwrap_or_else(|_| project_root.to_path_buf()).to_string_lossy().into_owned(),
            runtime_ecosystem: "python".to_string(),
            runtime_constraint: py_req,
            // Normalize verbatim prefixes so `run` (vault_paths-joined runtime)
            // and `resolve` (uv python find) compute the same specification hash.
            runtime_resolved_path: strip_unc_prefix(Path::new(resolved_py)).to_string_lossy().into_owned(),
            package_manager: "uv".to_string(),
            manifest_hash,
            dependency_manifests: dep_fingerprints,
            platform: std::env::consts::OS.to_string(),
            architecture: std::env::consts::ARCH.to_string(),
            abi,
            build_variant,
            extras,
            dependency_groups,
            install_project,
            portable_spec_hash,
        };

        let spec_json = serde_json::to_string(&spec).map_err(|e| e.to_string())?;
        let spec_hash = sha256_hex(spec_json.as_bytes());

        Ok((spec, spec_hash))
    }

    pub fn environment_path(&self, project_root: &Path) -> PathBuf {
        if let Ok(manifest) = self.load_manifest(project_root) {
            let py_req = manifest.runtimes.get("python").cloned().unwrap_or_else(|| ">=3.8".to_string());
            if let Ok(resolved_py) = self.uv.resolve_python_runtime(&py_req) {
                if let Ok((_spec, spec_hash)) = self.compute_specification(project_root, &manifest, &resolved_py) {
                    let env_id = self.compute_environment_id_with_spec(project_root, &spec_hash);
                    return self.uv.vault_paths().environments_dir.join(env_id);
                }
            }
        }
        let env_id = self.compute_environment_id(project_root);
        self.uv.vault_paths().environments_dir.join(env_id)
    }

    pub fn inspect(&self, path: &Path) -> Result<ProjectInspection, String> {
        let root = self.resolve_project_root(path)?;
        crate::inspect(&root)
    }

    pub fn resolve(&self, path: &Path) -> Result<ProjectResolveReport, String> {
        let root = self.resolve_project_root(path)?;
        let manifest = self.load_manifest(&root)?;

        let py_req = manifest.runtimes.get("python")
            .cloned()
            .unwrap_or_else(|| ">=3.8".to_string());

        let resolved_py = self.uv.resolve_python_runtime(&py_req)?;
        let (spec, spec_hash) = self.compute_specification(&root, &manifest, &resolved_py)?;
        let env_id = self.compute_environment_id_with_spec(&root, &spec_hash);
        let env_path = self.uv.vault_paths().environments_dir.join(env_id);

        let req_files = spec.dependency_manifests.iter().map(|d| d.relative_path.clone()).collect();
        let state = self.get_current_state(&env_path);

        Ok(ProjectResolveReport {
            schema_version: 1,
            project_path: root.to_string_lossy().into_owned(),
            project_name: manifest.project_name().unwrap_or("unnamed").to_string(),
            runtime_requested: py_req,
            runtime_resolved: resolved_py,
            package_manager: "uv".to_string(),
            requirement_files: req_files,
            environment_target_path: env_path.to_string_lossy().into_owned(),
            specification_hash: spec_hash,
            state,
        })
    }

    pub fn doctor(&self, path: &Path) -> Result<ProjectDoctorReport, String> {
        let root = self.resolve_project_root(path)?;
        let mut checks = Vec::new();

        // 0. Thin Connector Contract Check
        let connector_res = self.audit_connector(&root);
        let (connector_passed, connector_msg, connector_contract) = match connector_res {
            Ok(c) => {
                let passed = matches!(c.compliance_verdict, ConnectorComplianceVerdict::Compliant | ConnectorComplianceVerdict::TargetBudgetExceeded);
                let msg = format!("{}: {} (total: {} bytes across {} files)", c.compliance_verdict, if passed { "OK" } else { "Failed" }, c.total_bytes, c.file_count);
                (passed, msg, Some(c))
            }
            Err(e) => (false, format!("Failed to audit connector: {e}"), None),
        };
        checks.push(DoctorCheck {
            name: "Thin Connector Contract".into(),
            passed: connector_passed,
            message: connector_msg,
        });

        // 1. Manifest check
        let manifest_res = self.load_manifest(&root);
        let manifest_valid = manifest_res.is_ok();
        checks.push(DoctorCheck {
            name: "Manifest Syntax".into(),
            passed: manifest_valid,
            message: match &manifest_res {
                Ok(m) => format!("Valid .ulvo/manifest.toml for project '{}'", m.project_name().unwrap_or("unnamed")),
                Err(e) => e.clone(),
            },
        });

        // 2. uv availability
        let uv_ver = self.uv.uv_version();
        let uv_available = uv_ver.is_some();
        checks.push(DoctorCheck {
            name: "uv Package Manager".into(),
            passed: uv_available,
            message: match &uv_ver {
                Some(v) => format!("Found: {v}"),
                None => "uv executable not found on PATH".into(),
            },
        });

        // 3. Runtime constraint resolution
        let mut runtime_req = None;
        let mut runtime_resolved = None;
        let mut runtime_available = false;
        if let Ok(ref m) = manifest_res {
            let req = m.runtimes.get("python").cloned().unwrap_or_else(|| ">=3.8".into());
            runtime_req = Some(req.clone());
            match self.uv.resolve_python_runtime(&req) {
                Ok(py) => {
                    runtime_available = true;
                    runtime_resolved = Some(py.clone());
                    checks.push(DoctorCheck {
                        name: "Python Runtime Resolution".into(),
                        passed: true,
                        message: format!("Resolved '{req}' to: {py}"),
                    });
                }
                Err(e) => {
                    checks.push(DoctorCheck {
                        name: "Python Runtime Resolution".into(),
                        passed: false,
                        message: e,
                    });
                }
            }
        }

        // 4. Dependencies
        let mut dependencies_resolvable = false;
        if let Ok(ref m) = manifest_res {
            let mut req_paths = Vec::new();
            if let Some(ref pm) = m.package_manager {
                for r in &pm.requirements {
                    let p = root.join(r);
                    if p.is_file() {
                        req_paths.push(p);
                    }
                }
            }
            if req_paths.is_empty() && root.join("requirements.txt").is_file() {
                req_paths.push(root.join("requirements.txt"));
            }

            if !req_paths.is_empty() {
                dependencies_resolvable = true;
                checks.push(DoctorCheck {
                    name: "Dependency Manifests".into(),
                    passed: true,
                    message: format!("Found {} requirement file(s)", req_paths.len()),
                });
            } else {
                checks.push(DoctorCheck {
                    name: "Dependency Manifests".into(),
                    passed: false,
                    message: "No requirements.txt or manifest dependencies found".into(),
                });
            }
        }

        let env_path = self.environment_path(&root);
        let state = self.get_current_state(&env_path);
        let active_pids = self.clean_dead_pids_and_get_active(&env_path);

        checks.push(DoctorCheck {
            name: "Environment Lifecycle State".into(),
            passed: true,
            message: format!("Current state: {state} ({} active process leases)", active_pids.len()),
        });

        // 5. GPU hardware and capacity check
        if let Ok(ref m) = manifest_res {
            if let Some(ref gpu_cfg) = m.gpu {
                if gpu_cfg.required.unwrap_or(false) {
                    let host_gpu = Self::detect_host_gpu();
                    match host_gpu {
                        Some(ref gpu) => {
                            checks.push(DoctorCheck {
                                name: "GPU Hardware & Driver".into(),
                                passed: true,
                                message: format!("Found {} (Driver: {}, VRAM: {} MiB, Compute: {})",
                                    gpu.name, gpu.driver_version, gpu.vram_mib, gpu.compute_capability),
                            });
                        }
                        None => {
                            checks.push(DoctorCheck {
                                name: "GPU Hardware & Driver".into(),
                                passed: false,
                                message: "No compatible NVIDIA GPU or driver detected on host".into(),
                            });
                        }
                    }

                    let free_bytes = ulvo_adapters::get_disk_free_bytes(&self.vault_root).unwrap_or(0);
                    let safety_reserve = 524_288_000;
                    checks.push(DoctorCheck {
                        name: "Vault Storage Capacity".into(),
                        passed: free_bytes >= safety_reserve + 104_857_600,
                        message: format!("Free: {:.2} GB, Safety Reserve: {:.2} MB",
                            free_bytes as f64 / 1_073_741_824.0,
                            safety_reserve as f64 / 1_048_576.0),
                    });
                }
            }
        }

        Ok(ProjectDoctorReport {
            schema_version: 1,
            project_path: root.to_string_lossy().into_owned(),
            manifest_valid,
            uv_available,
            uv_version: uv_ver,
            runtime_requested: runtime_req,
            runtime_resolved,
            runtime_available,
            dependencies_resolvable,
            environment_state: state,
            active_processes: active_pids.len(),
            checks,
            connector: connector_contract,
        })
    }

    pub fn status(&self, path: &Path) -> Result<EnvironmentStatusReport, String> {
        let root = self.resolve_project_root(path)?;
        let env_path = self.environment_path(&root);
        let env_id = env_path.file_name().and_then(|n| n.to_str()).unwrap_or("unknown").to_string();

        let is_materialized = env_path.is_dir() && env_path.join(".ulvo_ownership.json").is_file();
        let (active_pids, leased_processes, spec_hash) = self.inspect_lease_and_active_read_only(&env_path);
        let state = self.get_current_state(&env_path);
        let is_quiescent = leased_processes.is_empty();
        let can_reclaim = is_materialized && is_quiescent && state.is_reclaimable();

        let py_exe = if is_materialized {
            let p = ulvo_adapters::get_env_python(&env_path);
            if p.is_file() { Some(p.to_string_lossy().into_owned()) } else { None }
        } else {
            None
        };

        let py_ver = if let Some(ref exe) = py_exe {
            std::process::Command::new(exe)
                .arg("--version")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_string())
        } else {
            None
        };

        let connector = self.audit_connector(&root).ok();

        Ok(EnvironmentStatusReport {
            schema_version: 1,
            project_path: root.to_string_lossy().into_owned(),
            environment_id: env_id,
            environment_path: env_path.to_string_lossy().into_owned(),
            state,
            is_materialized,
            active_pids,
            leased_processes,
            is_quiescent,
            can_reclaim,
            python_executable: py_exe,
            python_version: py_ver,
            specification_hash: spec_hash,
            connector,
        })
    }

    pub fn ensure_environment_ready(&self, project_root: &Path, manifest: &ProjectManifest) -> Result<PathBuf, String> {
        let py_req = manifest.runtimes.get("python")
            .cloned()
            .unwrap_or_else(|| ">=3.8".to_string());
        let resolved_py = {
            let vault_managed_py = self.uv.vault_paths().runtimes_dir.join("cpython-3.11-windows-x86_64-none").join("python.exe");
            let vault_managed_py_full = self.uv.vault_paths().runtimes_dir.join("cpython-3.11.16-windows-x86_64-none").join("python.exe");
            if (py_req == ">=3.8" || py_req == ">=3.11" || py_req == "3.11" || py_req == "3.11.16") && vault_managed_py.is_file() {
                vault_managed_py.to_string_lossy().into_owned()
            } else if (py_req == ">=3.8" || py_req == ">=3.11" || py_req == "3.11" || py_req == "3.11.16") && vault_managed_py_full.is_file() {
                vault_managed_py_full.to_string_lossy().into_owned()
            } else {
                self.uv.resolve_python_runtime(&py_req)?
            }
        };
        let (spec, spec_hash) = self.compute_specification(project_root, manifest, &resolved_py)?;
        let env_id = self.compute_environment_id_with_spec(project_root, &spec_hash);
        let env_path = self.uv.vault_paths().environments_dir.join(&env_id);

        let ownership_file = env_path.join(".ulvo_ownership.json");
        let spec_file = env_path.join(".ulvo_spec.json");
        let lock_file = env_path.join(".ulvo_lease.lock");

        let can_reuse_environment = |env_dir: &Path| -> bool {
            let o_file = env_dir.join(".ulvo_ownership.json");
            let s_file = env_dir.join(".ulvo_spec.json");
            if !env_dir.is_dir() || !o_file.is_file() || !s_file.is_file() {
                return false;
            }
            let o_content = match std::fs::read_to_string(&o_file) {
                Ok(c) => c,
                Err(_) => return false,
            };
            let record: EnvironmentOwnershipRecord = match serde_json::from_str(&o_content) {
                Ok(r) => r,
                Err(_) => return false,
            };
            if record.validate(
                &project_root.to_string_lossy(),
                &self.vault_root.to_string_lossy(),
                &env_id,
            ).is_err() || record.specification_hash != spec_hash {
                return false;
            }
            let s_content = match std::fs::read_to_string(&s_file) {
                Ok(c) => c,
                Err(_) => return false,
            };
            let existing_spec: EnvironmentSpecification = match serde_json::from_str(&s_content) {
                Ok(s) => s,
                Err(_) => return false,
            };
            if existing_spec.runtime_resolved_path != resolved_py {
                let existing_p = Path::new(&existing_spec.runtime_resolved_path);
                let resolved_p = Path::new(&resolved_py);
                if existing_p.file_name() != resolved_p.file_name() {
                    return false;
                }
            }
            let env_py = ulvo_adapters::get_env_python(env_dir);
            if !env_py.is_file() {
                return false;
            }
            true
        };

        // Fast path: if materialized and valid ownership + spec + python executable, return immediately
        if can_reuse_environment(&env_path) {
            return Ok(env_path);
        }

        // Needs materialization. Acquire lock first.
        let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 30000)?;

        // Re-check under lock in case another process materialized while waiting
        if can_reuse_environment(&env_path) {
            return Ok(env_path);
        }

        // Prior aborted / incomplete materialization cleanup before retrying
        if env_path.exists() && !can_reuse_environment(&env_path) {
            let envs_dir = &self.uv.vault_paths().environments_dir;
            let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&env_path, envs_dir);
        }

        let mut req_files = Vec::new();
        if let Some(ref pm) = manifest.package_manager {
            for r in &pm.requirements {
                let p = project_root.join(r);
                if p.is_file() {
                    req_files.push(p);
                }
            }
        }
        if req_files.is_empty() && project_root.join("requirements.txt").is_file() {
            req_files.push(project_root.join("requirements.txt"));
        }

        // Materialize with transactional rollback on failure
        let materialize_res = (|| -> Result<(), String> {
            self.uv.materialize_environment(&env_path, Some(&resolved_py))?;

            if let Some(ref gpu_cfg) = manifest.gpu {
                if gpu_cfg.required.unwrap_or(false) {
                    // Enforce capacity check
                    let free_bytes = ulvo_adapters::get_disk_free_bytes(&self.vault_root).unwrap_or(0);
                    let safety_reserve = 524_288_000; // 500 MB
                    if free_bytes < safety_reserve + 104_857_600 {
                        return Err(format!(
                            "BLOCKED_CAPACITY: Insufficient free space on vault volume ({free_bytes} bytes free, 500 MB safety reserve required)"
                        ));
                    }

                    self.link_shared_packages(&env_path, project_root)?;
                }
            }

            // GPU packages are linked from the shared store as a supplement,
            // never a replacement: the full lockfile must still be installed
            // (uv skips already-satisfied distributions such as the linked torch).
            if !req_files.is_empty() {
                self.uv.install_requirements(&env_path, &req_files)?;
            }

            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();

            // Write ownership record
            let record = EnvironmentOwnershipRecord::new(
                env_id.clone(),
                project_root.canonicalize().unwrap_or_else(|_| project_root.to_path_buf()).to_string_lossy().into_owned(),
                self.vault_root.canonicalize().unwrap_or_else(|_| self.vault_root.to_path_buf()).to_string_lossy().into_owned(),
                spec_hash.clone(),
                std::process::id(),
                now,
            );

            let rec_json = serde_json::to_string_pretty(&record)
                .map_err(|e| format!("failed to serialize ownership record: {e}"))?;
            ulvo_adapters::write_atomic(&ownership_file, rec_json.as_bytes())?;

            // Write spec file
            let spec_json = serde_json::to_string_pretty(&spec)
                .map_err(|e| format!("failed to serialize spec: {e}"))?;
            ulvo_adapters::write_atomic(&spec_file, spec_json.as_bytes())?;

            // Write initial lease
            let lease = EnvironmentLease {
                lease_id: format!("lease_{}", std::process::id()),
                environment_id: env_id,
                project_path: project_root.to_string_lossy().into_owned(),
                environment_path: env_path.to_string_lossy().into_owned(),
                state: EnvironmentLifecycleState::Ready,
                active_pids: Vec::new(),
                leased_processes: Vec::new(),
                created_at_unix: now,
                updated_at_unix: now,
                lease_timeout_seconds: 300,
                owner_token: format!("pid_{}", std::process::id()),
                python_version: Some(resolved_py),
                specification_hash: Some(spec_hash),
            };
            let lease_json = serde_json::to_string_pretty(&lease)
                .map_err(|e| format!("failed to serialize lease: {e}"))?;
            ulvo_adapters::write_atomic(&env_path.join(".ulvo_lease.json"), lease_json.as_bytes())?;

            Ok(())
        })();

        if let Err(e) = materialize_res {
            let envs_dir = &self.uv.vault_paths().environments_dir;
            let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&env_path, envs_dir);
            return Err(e);
        }

        Ok(env_path)
    }

    pub fn run_structured(
        &self,
        path: &Path,
        command_args: &[String],
        keep_env: bool,
    ) -> Result<RunExecutionResult, String> {
        self.run_structured_with_options(path, command_args, keep_env, None, None, None)
    }

    fn run_legacy_persistent(
        &self,
        path: &Path,
        command_args: &[String],
        keep_env: bool,
    ) -> Result<RunExecutionResult, String> {
        let start_time = std::time::Instant::now();
        let root = self.resolve_project_root(path)?;
        self.enforce_connector_contract(&root)?;
        let manifest = self.load_manifest(&root)?;

        let disk_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();

        let env_path = self.ensure_environment_ready(&root, &manifest)?;
        let lock_file = env_path.join(".ulvo_lease.lock");
        let my_pid = std::process::id();
        let my_creation = ulvo_adapters::get_process_creation_time(my_pid);

        // Acquire lease under lock
        {
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 15000)?;
            let mut lease = self.read_or_create_lease(&env_path, &root);
            self.clean_dead_processes(&mut lease);

            if !lease.active_pids.contains(&my_pid) {
                lease.active_pids.push(my_pid);
            }
            if !lease.leased_processes.iter().any(|p| p.pid == my_pid) {
                lease.leased_processes.push(LeasedProcess {
                    pid: my_pid,
                    process_creation_time: my_creation,
                    owner_token: format!("pid_{my_pid}"),
                    registered_at_unix: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
                });
            }
            lease.state = EnvironmentLifecycleState::Executing;
            lease.updated_at_unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            self.write_lease(&env_path, &lease)?;
        }

        // Execute command in isolated environment with job supervision
        let env_path_clone = env_path.clone();
        let lock_file_clone = lock_file.clone();
        let exec_result = self.uv.execute_in_environment_with_callback(&env_path, &root, command_args, |child_pid| {
            // Register child PID in lease under lock
            let child_creation = ulvo_adapters::get_process_creation_time(child_pid);
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file_clone, 5000)
                .map_err(|e| format!("failed to acquire lease lock for child process registration: {e}"))?;
            let mut lease = self.read_or_create_lease(&env_path_clone, &root);
            if !lease.active_pids.contains(&child_pid) {
                lease.active_pids.push(child_pid);
            }
            if !lease.leased_processes.iter().any(|p| p.pid == child_pid) {
                lease.leased_processes.push(LeasedProcess {
                    pid: child_pid,
                    process_creation_time: child_creation,
                    owner_token: format!("child_pid_{child_pid}"),
                    registered_at_unix: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
                });
            }
            self.write_lease(&env_path_clone, &lease)
                .map_err(|e| format!("failed to write lease metadata for child process registration: {e}"))?;
            Ok(())
        });

        // Release lease under lock - GUARANTEED TO RUN regardless of exec_result!
        let is_persistent = manifest.lifecycle.as_ref()
            .and_then(|l| l.policy.as_deref())
            .map(|p| p.eq_ignore_ascii_case("persistent"))
            .unwrap_or(false);
        let explicit_no_reclaim = manifest.lifecycle.as_ref()
            .and_then(|l| l.allow_reclaim_on_quiescence)
            .map(|allow| !allow)
            .unwrap_or(false);
        let default_ephemeral = !is_persistent && !explicit_no_reclaim;
        let should_reclaim = default_ephemeral && !keep_env;

        let is_quiescent = {
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 15000)?;
            let mut lease = self.read_or_create_lease(&env_path, &root);
            lease.active_pids.retain(|&p| p != my_pid);
            lease.leased_processes.retain(|p| p.pid != my_pid);
            self.clean_dead_processes(&mut lease);

            if lease.leased_processes.is_empty() && lease.active_pids.is_empty() {
                if should_reclaim {
                    lease.state = EnvironmentLifecycleState::Reclaimable;
                } else {
                    lease.state = EnvironmentLifecycleState::Ready;
                }
            } else {
                lease.state = EnvironmentLifecycleState::Executing;
            }
            lease.updated_at_unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            self.write_lease(&env_path, &lease)?;
            lease.leased_processes.is_empty() && lease.active_pids.is_empty()
        };

        let cleanup_verdict = if keep_env {
            CleanupVerdict::RetainedByFlag
        } else if !default_ephemeral {
            CleanupVerdict::RetainedByPolicy
        } else if !is_quiescent {
            CleanupVerdict::SkippedActiveLeases
        } else if should_reclaim {
            match self.reclaim_internal_with_project(&env_path, Some(&root)) {
                Ok(()) => CleanupVerdict::ReclaimedSuccess,
                Err(e) => {
                    eprintln!(
                        "Warning: Post-execution environment reclamation failed for '{}': {}",
                        env_path.display(),
                        e
                    );
                    if let Ok(_lock) = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 5000) {
                        let mut lease = self.read_or_create_lease(&env_path, &root);
                        lease.state = EnvironmentLifecycleState::FailedReclamation;
                        let _ = self.write_lease(&env_path, &lease);
                    }
                    CleanupVerdict::FailedReclamation { reason: e }
                }
            }
        } else {
            CleanupVerdict::RetainedByPolicy
        };

        // Verify project-local environment was not recreated during execution
        let local_venv = root.join(".venv");
        if local_venv.is_dir() {
            eprintln!(
                "Warning: Execution generated a project-local .venv directory at '{}'. ULVO projects should run without project-local environments.",
                local_venv.display()
            );
        }

        let disk_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let volume_free_delta = match (disk_before, disk_after) {
            (Some(b), Some(a)) => Some(a as i64 - b as i64),
            _ => None,
        };

        let residual_env = if env_path.exists() {
            Some(env_path.to_string_lossy().into_owned())
        } else {
            None
        };

        let active_state = self.get_current_state(&env_path);
        let duration_ms = start_time.elapsed().as_millis() as u64;

        let exit_code = exec_result?;

        Ok(RunExecutionResult {
            schema_version: 1,
            exit_code,
            duration_ms,
            cleanup_verdict,
            residual_environment_path: residual_env,
            active_lease_state: active_state,
            physical_storage_delta_bytes: volume_free_delta,
            session_id: None,
            instance_id: None,
            portable_spec_hash: None,
        })
    }

    fn validate_session_id(session_id: &str) -> Result<(), String> {
        if session_id.is_empty()
            || session_id.len() > 128
            || session_id.contains("..")
            || session_id.contains('/')
            || session_id.contains('\\')
            || session_id.contains(':')
            || !session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(format!("invalid session_id: '{session_id}'"));
        }
        Ok(())
    }

    fn generate_session_id(portable_spec_hash: &str) -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let ts = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let short_hash = &portable_spec_hash[..8.min(portable_spec_hash.len())];
        format!("sess_{ts}_{pid}_{seq}_{short_hash}")
    }

    fn parse_py_version_tuple(s: &str) -> Option<(u32, u32, u32)> {
        let clean = s.trim().trim_start_matches("cpython-");
        let ver_part = clean.split('-').next().unwrap_or(clean);
        let mut nums = ver_part.split('.').filter_map(|p| p.parse::<u32>().ok());
        let maj = nums.next()?;
        let min = nums.next().unwrap_or(0);
        let pat = nums.next().unwrap_or(0);
        Some((maj, min, pat))
    }

    fn resolve_runtime_for_manifest(&self, manifest: &ProjectManifest) -> Result<String, String> {
        let py_req = manifest.runtimes.get("python")
            .cloned()
            .unwrap_or_else(|| ">=3.8".to_string());
        let runtimes_dir = &self.uv.vault_paths().runtimes_dir;
        if runtimes_dir.is_dir() {
            let req_trim = py_req.trim();
            let mut candidates: Vec<((u32, u32, u32), PathBuf)> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(runtimes_dir) {
                for entry in entries.flatten() {
                    let ep = entry.path();
                    if !ep.is_dir() {
                        continue;
                    }
                    let dir_name = entry.file_name().to_string_lossy().into_owned();
                    let Some(ver) = Self::parse_py_version_tuple(&dir_name) else {
                        continue;
                    };
                    let exe = if cfg!(windows) {
                        let p = ep.join("python.exe");
                        if p.is_file() { p } else { ep.join("Scripts").join("python.exe") }
                    } else {
                        ep.join("bin").join("python3")
                    };
                    if !exe.is_file() {
                        continue;
                    }
                    let matches = if let Some(min_s) = req_trim.strip_prefix(">=") {
                        Self::parse_py_version_tuple(min_s).map(|m| ver >= m).unwrap_or(false)
                    } else if let Some(exact_s) = req_trim.strip_prefix("==") {
                        Self::parse_py_version_tuple(exact_s).map(|m| ver.0 == m.0 && ver.1 == m.1 && (m.2 == 0 || ver.2 == m.2)).unwrap_or(false)
                    } else if let Some(m) = Self::parse_py_version_tuple(req_trim) {
                        ver.0 == m.0 && ver.1 == m.1 && (m.2 == 0 || ver.2 == m.2)
                    } else {
                        false
                    };
                    if matches {
                        candidates.push((ver, exe));
                    }
                }
            }
            candidates.sort_by(|a, b| b.0.cmp(&a.0));
            if let Some((_, best_exe)) = candidates.into_iter().next() {
                return Ok(best_exe.to_string_lossy().into_owned());
            }
        }
        self.uv.resolve_python_runtime(&py_req)
    }

    pub fn write_portable_resource_map(
        &self,
        project_root: &Path,
        spec: &EnvironmentSpecification,
    ) -> Result<PathBuf, String> {
        let ulvo_dir = project_root.join(".ulvo");
        if !ulvo_dir.is_dir() {
            return Err(format!("project .ulvo directory does not exist at {}", ulvo_dir.display()));
        }
        let map = PortableResourceMap {
            schema_version: PORTABLE_RESOURCE_MAP_SCHEMA.to_string(),
            portable_spec_hash: spec.portable_spec_hash.clone(),
            ecosystem: spec.runtime_ecosystem.clone(),
            runtime_constraint: spec.runtime_constraint.clone(),
            package_manager: spec.package_manager.clone(),
            platform: spec.platform.clone(),
            architecture: spec.architecture.clone(),
            abi: spec.abi.clone(),
            build_variant: spec.build_variant.clone(),
            extras: spec.extras.clone(),
            dependency_groups: spec.dependency_groups.clone(),
            install_project: spec.install_project,
            manifest_hash: spec.manifest_hash.clone(),
            dependency_manifests: spec.dependency_manifests.clone(),
        };
        let out_path = ulvo_dir.join("resource-map.json");
        let json_bytes = serde_json::to_string_pretty(&map)
            .map_err(|e| format!("failed to serialize portable resource map: {e}"))?;
        ulvo_adapters::write_atomic(&out_path, json_bytes.as_bytes())?;
        Ok(out_path)
    }

    pub fn session_start(
        &self,
        path: &Path,
        explicit_session_id: Option<&str>,
    ) -> Result<SessionRecord, String> {
        let mat_start = std::time::Instant::now();
        let root = self.resolve_project_root(path)?;
        self.enforce_connector_contract(&root)?;
        let manifest = self.load_manifest(&root)?;
        let resolved_py = self.resolve_runtime_for_manifest(&manifest)?;
        let (spec, spec_hash) = self.compute_specification(&root, &manifest, &resolved_py)?;

        // Update project-native portable resource map (best-effort if read-only)
        let _ = self.write_portable_resource_map(&root, &spec);

        let session_id = match explicit_session_id {
            Some(sid) => {
                Self::validate_session_id(sid)?;
                sid.to_string()
            }
            None => Self::generate_session_id(&spec.portable_spec_hash),
        };
        let scratch_root = self.uv.vault_paths().scratch_sessions_dir.clone();
        std::fs::create_dir_all(&scratch_root)
            .map_err(|e| format!("failed to create scratch sessions root: {e}"))?;

        let session_dir = scratch_root.join(&session_id);
        if session_dir.exists() {
            return Err(format!("session '{session_id}' already exists"));
        }
        let env_path = session_dir.join("env");
        let instance_id = format!("inst_{session_id}");

        let mut req_files = Vec::new();
        if let Some(ref py_cfg) = manifest.python {
            for r in &py_cfg.requirements {
                let p = root.join(r);
                if p.is_file() && !req_files.contains(&p) {
                    req_files.push(p);
                }
            }
        }
        if let Some(ref pm) = manifest.package_manager {
            for r in &pm.requirements {
                let p = root.join(r);
                if p.is_file() && !req_files.contains(&p) {
                    req_files.push(p);
                }
            }
        }
        if req_files.is_empty() && root.join("requirements.txt").is_file() {
            req_files.push(root.join("requirements.txt"));
        }
        let (_cap_est, _cap_guard) = self.acquire_capacity_reservation(
            if req_files.is_empty() { 32 * 1024 * 1024 } else { 128 * 1024 * 1024 },
            false,
            "python_session_materialization",
        )?;

        let pre_now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let pre_pid = std::process::id();
        let pre_creation = ulvo_adapters::get_process_creation_time(pre_pid);
        let pre_canon_proj = root.canonicalize().unwrap_or_else(|_| root.clone()).to_string_lossy().into_owned();
        let pre_canon_scratch = scratch_root.canonicalize().unwrap_or_else(|_| scratch_root.clone()).to_string_lossy().into_owned();

        let materialize_res = (|| -> Result<SessionRecord, String> {
            std::fs::create_dir_all(&session_dir)
                .map_err(|e| format!("failed to create session dir: {e}"))?;

            // Crash-recovery invariant: establish session ownership & Materializing metadata BEFORE
            // starting environment materialization so interrupted startups are discoverable and recoverable.
            let pre_ownership = EnvironmentOwnershipRecord::new(
                instance_id.clone(),
                pre_canon_proj.clone(),
                pre_canon_scratch.clone(),
                spec_hash.clone(),
                pre_pid,
                pre_now,
            );
            ulvo_adapters::write_atomic(
                &session_dir.join(".ulvo_session_ownership.json"),
                serde_json::to_string_pretty(&pre_ownership).map_err(|e| e.to_string())?.as_bytes(),
            )?;
            let pre_record = SessionRecord {
                schema_version: 1,
                session_id: session_id.clone(),
                instance_id: instance_id.clone(),
                project_root: pre_canon_proj.clone(),
                project_name: manifest.project_name().map(str::to_string).unwrap_or_else(|| {
                    root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".to_string())
                }),
                spec_hash: spec_hash.clone(),
                portable_spec_hash: spec.portable_spec_hash.clone(),
                runtime_executable: strip_unc_prefix(Path::new(&resolved_py)).to_string_lossy().into_owned(),
                materialized_path: strip_unc_prefix(&env_path).to_string_lossy().into_owned(),
                scratch_root: strip_unc_prefix(&scratch_root).to_string_lossy().into_owned(),
                owner_pid: pre_pid,
                owner_pid_creation_time: pre_creation,
                created_at_unix: pre_now,
                updated_at_unix: pre_now,
                status: SessionStatus::Materializing,
                command_count: 0,
                materialization_ms: 0,
                resolved_resources: Vec::new(),
            };
            ulvo_adapters::write_atomic(
                &session_dir.join(".ulvo_session.json"),
                serde_json::to_string_pretty(&pre_record).map_err(|e| e.to_string())?.as_bytes(),
            )?;

            self.uv.materialize_environment(&env_path, Some(&resolved_py))?;

            if let Some(ref gpu_cfg) = manifest.gpu {
                if gpu_cfg.required.unwrap_or(false) {
                    let free_bytes = ulvo_adapters::get_disk_free_bytes(&self.vault_root).unwrap_or(0);
                    let safety_reserve = 524_288_000;
                    if free_bytes < safety_reserve + 104_857_600 {
                        return Err(format!(
                            "BLOCKED_CAPACITY: Insufficient free space on vault volume ({free_bytes} bytes free)"
                        ));
                    }
                    self.link_shared_packages(&env_path, &root)?;
                }
            }

            if !req_files.is_empty() {
                self.uv.install_requirements(&env_path, &req_files)?;
            }

            if spec.install_project && root.join("pyproject.toml").is_file() {
                self.uv.install_local_project(&env_path, &root, false)?;
            }

            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let my_pid = std::process::id();
            let my_creation = ulvo_adapters::get_process_creation_time(my_pid);
            let canonical_project = root
                .canonicalize()
                .unwrap_or_else(|_| root.to_path_buf())
                .to_string_lossy()
                .into_owned();
            let canonical_scratch = scratch_root
                .canonicalize()
                .unwrap_or_else(|_| scratch_root.clone())
                .to_string_lossy()
                .into_owned();

            let ownership = EnvironmentOwnershipRecord::new(
                instance_id.clone(),
                canonical_project.clone(),
                canonical_scratch.clone(),
                spec_hash.clone(),
                my_pid,
                now,
            );
            ulvo_adapters::write_atomic(
                &env_path.join(".ulvo_ownership.json"),
                serde_json::to_string_pretty(&ownership).map_err(|e| e.to_string())?.as_bytes(),
            )?;
            ulvo_adapters::write_atomic(
                &env_path.join(".ulvo_spec.json"),
                serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?.as_bytes(),
            )?;
            let lease = EnvironmentLease {
                lease_id: format!("lease_{session_id}"),
                environment_id: instance_id.clone(),
                project_path: canonical_project.clone(),
                environment_path: env_path.to_string_lossy().into_owned(),
                state: EnvironmentLifecycleState::Ready,
                active_pids: Vec::new(),
                leased_processes: Vec::new(),
                created_at_unix: now,
                updated_at_unix: now,
                lease_timeout_seconds: 300,
                owner_token: format!("session_{session_id}"),
                python_version: Some(resolved_py.clone()),
                specification_hash: Some(spec_hash.clone()),
            };
            ulvo_adapters::write_atomic(
                &env_path.join(".ulvo_lease.json"),
                serde_json::to_string_pretty(&lease).map_err(|e| e.to_string())?.as_bytes(),
            )?;

            let mut resolved_resources = vec![
                format!("runtime:python:{}", strip_unc_prefix(Path::new(&resolved_py)).display()),
                format!("cache:uv:{}", strip_unc_prefix(&self.uv.vault_paths().uv_cache_dir).display()),
            ];
            if let Some(ref variant) = spec.build_variant {
                resolved_resources.push(format!("variant:{variant}"));
            }

            let record = SessionRecord {
                schema_version: 1,
                session_id: session_id.clone(),
                instance_id: instance_id.clone(),
                project_root: canonical_project,
                project_name: manifest.project_name().map(str::to_string).unwrap_or_else(|| {
                    root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".to_string())
                }),
                spec_hash,
                portable_spec_hash: spec.portable_spec_hash.clone(),
                runtime_executable: strip_unc_prefix(Path::new(&resolved_py)).to_string_lossy().into_owned(),
                materialized_path: strip_unc_prefix(&env_path).to_string_lossy().into_owned(),
                scratch_root: strip_unc_prefix(&scratch_root).to_string_lossy().into_owned(),
                owner_pid: my_pid,
                owner_pid_creation_time: my_creation,
                created_at_unix: now,
                updated_at_unix: now,
                status: SessionStatus::Active,
                command_count: 0,
                materialization_ms: mat_start.elapsed().as_millis() as u64,
                resolved_resources,
            };
            ulvo_adapters::write_atomic(
                &session_dir.join(".ulvo_session.json"),
                serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?.as_bytes(),
            )?;
            Ok(record)
        })();

        if let Err(e) = materialize_res {
            let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root);
            return Err(e);
        }
        materialize_res
    }

    fn validate_receipt_path(rf: &Path) -> Result<(), String> {
        let s = rf.to_string_lossy();
        if s.contains("..") {
            return Err(format!("BLOCKED: receipt path traversal rejected: '{s}'"));
        }
        if rf.exists() && ulvo_adapters::is_reparse_point(rf) {
            return Err(format!("BLOCKED: receipt path is a symlink/reparse point: '{s}'"));
        }
        Ok(())
    }

    pub fn validate_portable_resource_map(
        &self,
        project_root: &Path,
        expected_spec: &EnvironmentSpecification,
    ) -> Result<Option<PortableResourceMap>, String> {
        let map_path = project_root.join(".ulvo").join("resource-map.json");
        if !map_path.is_file() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&map_path)
            .map_err(|e| format!("failed to read .ulvo/resource-map.json: {e}"))?;
        let map: PortableResourceMap = serde_json::from_str(&raw)
            .map_err(|e| format!("malformed .ulvo/resource-map.json: {e}"))?;
        if map.schema_version != PORTABLE_RESOURCE_MAP_SCHEMA {
            return Err(format!(
                "unsupported .ulvo/resource-map.json schema_version '{}', expected '{}'",
                map.schema_version, PORTABLE_RESOURCE_MAP_SCHEMA
            ));
        }
        if map.portable_spec_hash != expected_spec.portable_spec_hash {
            return Err(format!(
                "stale_resource_map: .ulvo/resource-map.json hash '{}' != resolved spec hash '{}'",
                map.portable_spec_hash, expected_spec.portable_spec_hash
            ));
        }
        Ok(Some(map))
    }

    pub fn session_exec(
        &self,
        session_id: &str,
        command_args: &[String],
        receipt_file: Option<&Path>,
    ) -> Result<NativeExecutionReceipt, String> {
        self.session_exec_with_id(session_id, command_args, receipt_file, None)
    }

    pub fn session_exec_with_id(
        &self,
        session_id: &str,
        command_args: &[String],
        receipt_file: Option<&Path>,
        execution_id: Option<&str>,
    ) -> Result<NativeExecutionReceipt, String> {
        self.session_exec_with_cancel(session_id, command_args, receipt_file, execution_id, None)
    }

    pub fn session_exec_with_cancel(
        &self,
        session_id: &str,
        command_args: &[String],
        receipt_file: Option<&Path>,
        execution_id: Option<&str>,
        cancel_flag: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<NativeExecutionReceipt, String> {
        if cancel_flag.is_some_and(|f| f.load(std::sync::atomic::Ordering::SeqCst)) {
            return Err("execution cancelled before scoped session start".to_string());
        }
        if let Some(rf) = receipt_file {
            Self::validate_receipt_path(rf)?;
        }
        let total_start = std::time::Instant::now();
        Self::validate_session_id(session_id)?;
        let scratch_root = self.uv.vault_paths().scratch_sessions_dir.clone();
        let session_dir = scratch_root.join(session_id);
        if ulvo_adapters::is_reparse_point(&session_dir) {
            return Err(format!("BLOCKED: session directory '{}' is a reparse point/junction", session_dir.display()));
        }
        let session_meta_path = session_dir.join(".ulvo_session.json");
        if !session_meta_path.is_file() {
            return Err(format!("session '{session_id}' not found"));
        }
        let mut record: SessionRecord = serde_json::from_str(
            &std::fs::read_to_string(&session_meta_path).map_err(|e| format!("failed to read session metadata: {e}"))?
        ).map_err(|e| format!("corrupted session metadata for '{session_id}': {e}"))?;
        if record.status != SessionStatus::Active {
            return Err(format!("session '{session_id}' is not active (status={:?})", record.status));
        }

        let env_path = session_dir.join("env");
        let root = PathBuf::from(&record.project_root);
        let lock_file = env_path.join(".ulvo_lease.lock");
        let my_pid = std::process::id();
        let my_creation = ulvo_adapters::get_process_creation_time(my_pid);

        // Acquire command lease
        {
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 15000)?;
            let mut lease = self.read_or_create_lease(&env_path, &root);
            self.clean_dead_processes(&mut lease);
            if !lease.active_pids.contains(&my_pid) {
                lease.active_pids.push(my_pid);
            }
            if !lease.leased_processes.iter().any(|p| p.pid == my_pid) {
                lease.leased_processes.push(LeasedProcess {
                    pid: my_pid,
                    process_creation_time: my_creation,
                    owner_token: format!("session_exec_pid_{my_pid}"),
                    registered_at_unix: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
                });
            }
            lease.state = EnvironmentLifecycleState::Executing;
            lease.updated_at_unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            self.write_lease(&env_path, &lease)?;
        }

        let exec_start = std::time::Instant::now();
        let env_path_clone = env_path.clone();
        let lock_file_clone = lock_file.clone();
        let root_clone = root.clone();
        let exec_res = self.uv.execute_in_environment_with_callback_and_cancel(&env_path, &root, command_args, cancel_flag, |child_pid| {
            let child_creation = ulvo_adapters::get_process_creation_time(child_pid);
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file_clone, 5000)
                .map_err(|e| format!("failed to acquire session lease lock: {e}"))?;
            let mut lease = self.read_or_create_lease(&env_path_clone, &root_clone);
            if !lease.active_pids.contains(&child_pid) {
                lease.active_pids.push(child_pid);
            }
            if !lease.leased_processes.iter().any(|p| p.pid == child_pid) {
                lease.leased_processes.push(LeasedProcess {
                    pid: child_pid,
                    process_creation_time: child_creation,
                    owner_token: format!("session_child_{child_pid}"),
                    registered_at_unix: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
                });
            }
            self.write_lease(&env_path_clone, &lease)?;
            Ok(())
        });
        let execution_ms = exec_start.elapsed().as_millis() as u64;

        // Release command lease while keeping session Active
        let lease_state = {
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 15000)?;
            let mut lease = self.read_or_create_lease(&env_path, &root);
            lease.active_pids.retain(|&p| p != my_pid);
            lease.leased_processes.retain(|p| p.pid != my_pid);
            self.clean_dead_processes(&mut lease);
            lease.state = if lease.leased_processes.is_empty() && lease.active_pids.is_empty() {
                EnvironmentLifecycleState::Ready
            } else {
                EnvironmentLifecycleState::Executing
            };
            lease.updated_at_unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            self.write_lease(&env_path, &lease)?;
            lease.state
        };

        record.command_count += 1;
        record.updated_at_unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
        let _ = ulvo_adapters::write_atomic(
            &session_meta_path,
            serde_json::to_string_pretty(&record).unwrap_or_default().as_bytes(),
        );

        let native_exit_code = exec_res?;
        let receipt = NativeExecutionReceipt {
            schema_version: NATIVE_EXECUTION_RECEIPT_SCHEMA.to_string(),
            execution_id: execution_id.map(str::to_string),
            session_id: record.session_id.clone(),
            instance_id: record.instance_id.clone(),
            project_id: record.project_name.clone(),
            spec_hash: record.spec_hash.clone(),
            portable_spec_hash: record.portable_spec_hash.clone(),
            resolved_resources: record.resolved_resources.clone(),
            materialized_path: record.materialized_path.clone(),
            runtime_executable: record.runtime_executable.clone(),
            native_exit_code,
            duration_ms: total_start.elapsed().as_millis() as u64,
            materialization_ms: 0,
            execution_ms,
            cleanup_ms: 0,
            timed_out: false,
            lease_state,
            cleanup_verdict: CleanupVerdict::RetainedByPolicy,
            retained_resources: record.resolved_resources.clone(),
            retained_instances: vec![record.materialized_path.clone()],
            retention_reason: Some("active_session_open".to_string()),
        };

        if let Some(rf) = receipt_file {
            if let Some(parent) = rf.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let payload = serde_json::to_string_pretty(&receipt).map_err(|e| e.to_string())?;
            ulvo_adapters::write_atomic(rf, payload.as_bytes())?;
        }

        Ok(receipt)
    }

    pub fn session_close(&self, session_id: &str) -> Result<SessionCloseReport, String> {
        self.session_close_inner(session_id, true)
    }

    fn session_close_inner(&self, session_id: &str, trigger_maintenance: bool) -> Result<SessionCloseReport, String> {
        let close_start = std::time::Instant::now();
        Self::validate_session_id(session_id)?;
        let scratch_root = self.uv.vault_paths().scratch_sessions_dir.clone();
        let session_dir = scratch_root.join(session_id);
        if !session_dir.exists() {
            return Err(format!("session '{session_id}' not found"));
        }
        if ulvo_adapters::is_reparse_point(&session_dir) {
            return Err(format!("BLOCKED: session directory '{}' is a reparse point/junction", session_dir.display()));
        }
        let session_meta_path = session_dir.join(".ulvo_session.json");
        let mut record: SessionRecord = serde_json::from_str(
            &std::fs::read_to_string(&session_meta_path).map_err(|e| format!("failed to read session metadata: {e}"))?
        ).map_err(|e| format!("corrupted session metadata: {e}"))?;

        let env_path = session_dir.join("env");
        let session_ownership_file = session_dir.join(".ulvo_session_ownership.json");
        let env_ownership_file = env_path.join(".ulvo_ownership.json");
        let ownership_file = if session_ownership_file.is_file() {
            session_ownership_file
        } else {
            env_ownership_file
        };

        // Fail closed on missing or invalid ownership sentinel
        let ownership_raw = std::fs::read_to_string(&ownership_file)
            .map_err(|e| format!("BLOCKED: unreadable session ownership metadata: {e}"))?;
        let ownership: EnvironmentOwnershipRecord = serde_json::from_str(&ownership_raw)
            .map_err(|e| format!("BLOCKED: corrupted session ownership metadata: {e}"))?;
        if ownership.sentinel != EPHEMERAL_OWNERSHIP_SENTINEL || ownership.environment_id != record.instance_id {
            return Err("BLOCKED: session ownership sentinel or instance_id mismatch".to_string());
        }

        // Crash-recovery path: if session was interrupted during Materializing, verify owner PID is dead
        // (protecting active in-flight materializations) and allow safe cleanup even without env/.ulvo_lease.json.
        let has_live_leases = if record.status == SessionStatus::Materializing {
            let owner_live = ulvo_adapters::check_process_liveness(record.owner_pid, record.owner_pid_creation_time);
            owner_live.blocks_reclamation()
        } else {
            let lock_file = env_path.join(".ulvo_lease.lock");
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 15000)?;
            let mut lease = self.read_or_create_lease(&env_path, Path::new(&record.project_root));
            self.clean_dead_processes(&mut lease);
            let live = !lease.leased_processes.is_empty() || !lease.active_pids.is_empty();
            let _ = self.write_lease(&env_path, &lease);
            live
        };

        if has_live_leases {
            return Ok(SessionCloseReport {
                schema_version: 1,
                session_id: record.session_id,
                instance_id: record.instance_id,
                materialized_path: record.materialized_path.clone(),
                cleanup_verdict: CleanupVerdict::SkippedActiveLeases,
                cleanup_ms: close_start.elapsed().as_millis() as u64,
                retained_instances: vec![record.materialized_path],
                retention_reason: Some("active_leases_present".to_string()),
            });
        }

        match ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root) {
            Ok((_bytes, _files)) => {
                if trigger_maintenance {
                    let _ = self.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::SessionComplete, false);
                }
                Ok(SessionCloseReport {
                schema_version: 1,
                session_id: record.session_id,
                instance_id: record.instance_id,
                materialized_path: record.materialized_path,
                cleanup_verdict: CleanupVerdict::ReclaimedSuccess,
                cleanup_ms: close_start.elapsed().as_millis() as u64,
                retained_instances: Vec::new(),
                retention_reason: None,
            })},
            Err(e) => {
                record.status = SessionStatus::FailedReclamation;
                let _ = ulvo_adapters::write_atomic(
                    &session_meta_path,
                    serde_json::to_string_pretty(&record).unwrap_or_default().as_bytes(),
                );
                Ok(SessionCloseReport {
                    schema_version: 1,
                    session_id: record.session_id,
                    instance_id: record.instance_id,
                    materialized_path: record.materialized_path.clone(),
                    cleanup_verdict: CleanupVerdict::FailedReclamation { reason: e.clone() },
                    cleanup_ms: close_start.elapsed().as_millis() as u64,
                    retained_instances: vec![record.materialized_path],
                    retention_reason: Some(format!("failed_reclamation: {e}")),
                })
            }
        }
    }

    pub fn session_list(&self) -> Result<Vec<SessionRecord>, String> {
        let scratch_root = &self.uv.vault_paths().scratch_sessions_dir;
        if !scratch_root.is_dir() {
            return Ok(Vec::new());
        }
        let mut sessions = Vec::new();
        for entry in std::fs::read_dir(scratch_root).map_err(|e| e.to_string())?.flatten() {
            let meta = entry.path().join(".ulvo_session.json");
            if meta.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&meta) {
                    if let Ok(rec) = serde_json::from_str::<SessionRecord>(&raw) {
                        sessions.push(rec);
                    }
                }
            }
        }
        sessions.sort_by(|a, b| a.created_at_unix.cmp(&b.created_at_unix));
        Ok(sessions)
    }

    /// Strict fail-closed session inventory inspection for destructive maintenance.
    /// Rejects enumeration errors, unreadable/malformed metadata, and unknown session directories.
    pub fn session_list_strict(&self) -> Result<Vec<SessionRecord>, String> {
        let scratch_root = &self.uv.vault_paths().scratch_sessions_dir;
        match std::fs::symlink_metadata(scratch_root) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("FAIL_CLOSED_SESSIONS: cannot stat {}: {e}", scratch_root.display())),
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!("FAIL_CLOSED_SESSIONS: {} is a symlink", scratch_root.display()));
            }
            Ok(m) if !m.is_dir() => {
                return Err(format!("FAIL_CLOSED_SESSIONS: {} is not a directory", scratch_root.display()));
            }
            Ok(_) => {}
        }
        let mut sessions = Vec::new();
        let rd = std::fs::read_dir(scratch_root)
            .map_err(|e| format!("FAIL_CLOSED_SESSIONS: cannot enumerate {}: {e}", scratch_root.display()))?;
        for entry in rd {
            let entry = entry.map_err(|e| format!("FAIL_CLOSED_SESSIONS: dir entry error: {e}"))?;
            let ep = entry.path();
            let em = std::fs::symlink_metadata(&ep)
                .map_err(|e| format!("FAIL_CLOSED_SESSIONS: cannot stat {}: {e}", ep.display()))?;
            if em.file_type().is_symlink() || !em.is_dir() {
                return Err(format!("FAIL_CLOSED_SESSIONS: unexpected non-dir/symlink entry {}", ep.display()));
            }
            let meta = ep.join(".ulvo_session.json");
            let mm = std::fs::symlink_metadata(&meta).map_err(|e| {
                format!("FAIL_CLOSED_SESSIONS: missing or inaccessible session metadata {}: {e}", meta.display())
            })?;
            if mm.file_type().is_symlink() || !mm.is_file() {
                return Err(format!("FAIL_CLOSED_SESSIONS: invalid metadata file {}", meta.display()));
            }
            let raw = std::fs::read_to_string(&meta)
                .map_err(|e| format!("FAIL_CLOSED_SESSIONS: unreadable {}: {e}", meta.display()))?;
            let rec: SessionRecord = serde_json::from_str(&raw)
                .map_err(|e| format!("FAIL_CLOSED_SESSIONS: malformed {}: {e}", meta.display()))?;
            sessions.push(rec);
        }
        sessions.sort_by(|a, b| a.created_at_unix.cmp(&b.created_at_unix));
        Ok(sessions)
    }

    pub fn session_reclaim_stale(&self) -> Result<usize, String> {
        let mut reclaimed = 0usize;
        for sess in self.session_list()? {
            let owner_liveness = ulvo_adapters::check_process_liveness(sess.owner_pid, sess.owner_pid_creation_time);
            if !owner_liveness.blocks_reclamation() {
                if let Ok(rep) = self.session_close_inner(&sess.session_id, false) {
                    if matches!(rep.cleanup_verdict, CleanupVerdict::ReclaimedSuccess) {
                        reclaimed += 1;
                    }
                }
            }
        }
        if reclaimed > 0 {
            let _ = self.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::SessionComplete, false);
        }
        // Safety invariant: NEVER delete metadata-less, corrupted, reparse-point, or unrecognized
        // sess_* directories based on age or naming alone. Atomic ownership (.ulvo_session_ownership.json)
        // and Materializing .ulvo_session.json are written before materialization begins; any directory
        // lacking valid ownership/liveness proof is preserved for explicit operator-reviewed reclamation.
        Ok(reclaimed)
    }

    pub fn run_structured_with_options(
        &self,
        path: &Path,
        command_args: &[String],
        keep_env: bool,
        session_id: Option<&str>,
        receipt_file: Option<&Path>,
        execution_id: Option<&str>,
    ) -> Result<RunExecutionResult, String> {
        self.run_structured_with_mode(
            path,
            command_args,
            keep_env,
            session_id,
            receipt_file,
            execution_id,
            ulvo_core::ExecutionMode::Auto,
        )
    }

    pub fn run_structured_with_mode(
        &self,
        path: &Path,
        command_args: &[String],
        keep_env: bool,
        session_id: Option<&str>,
        receipt_file: Option<&Path>,
        execution_id: Option<&str>,
        mode: ulvo_core::ExecutionMode,
    ) -> Result<RunExecutionResult, String> {
        self.run_structured_with_cancel(path, command_args, keep_env, session_id, receipt_file, execution_id, mode, None)
    }

    pub fn run_structured_with_cancel(
        &self,
        path: &Path,
        command_args: &[String],
        keep_env: bool,
        session_id: Option<&str>,
        receipt_file: Option<&Path>,
        execution_id: Option<&str>,
        mode: ulvo_core::ExecutionMode,
        cancel_flag: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<RunExecutionResult, String> {
        if let Some(rf) = receipt_file {
            Self::validate_receipt_path(rf)?;
        }
        // Mode 1: Execute inside an existing active scoped session
        if let Some(sid) = session_id {
            let receipt = self.session_exec_with_cancel(sid, command_args, receipt_file, execution_id, cancel_flag)?;
            return Ok(RunExecutionResult {
                schema_version: 1,
                exit_code: receipt.native_exit_code,
                duration_ms: receipt.duration_ms,
                cleanup_verdict: receipt.cleanup_verdict,
                residual_environment_path: Some(receipt.materialized_path),
                active_lease_state: receipt.lease_state,
                physical_storage_delta_bytes: None,
                session_id: Some(receipt.session_id),
                instance_id: Some(receipt.instance_id),
                portable_spec_hash: Some(receipt.portable_spec_hash),
            });
        }

        let root = self.resolve_project_root(path)?;
        let manifest = self.load_manifest(&root)?;
        let _legacy_persistent_hint = manifest.lifecycle.as_ref()
            .and_then(|l| l.policy.as_deref())
            .map(|p| p.eq_ignore_ascii_case("persistent"))
            .unwrap_or(false);
        let _legacy_no_reclaim_hint = manifest.lifecycle.as_ref()
            .and_then(|l| l.allow_reclaim_on_quiescence)
            .map(|allow| !allow)
            .unwrap_or(false);

        // Mode 2 (Default Dynamic Architecture): Session-scoped materialization in distinct scratch root.
        // Permanent environment creation is retired for ordinary `ulvo run`; legacy manifest hints no longer
        // silently warehouse permanent environments unless the caller explicitly opts in with `--keep-env`.
        let is_univ_rtonly = matches!(mode, ulvo_core::ExecutionMode::RuntimeOnly)
            || (matches!(mode, ulvo_core::ExecutionMode::Auto)
                && command_args.len() <= 2
                && matches!(
                    (command_args.first().map(|s| s.as_str()).unwrap_or(""), command_args.get(1).map(|s| s.as_str()).unwrap_or("")),
                    ("python" | "python3", "--version" | "-V" | "--help" | "-h")
                        | ("rustc" | "cargo" | "gcc" | "g++" | "java" | "javac", "--version" | "-V" | "--help")
                        | ("go", "version")
                ));
        if is_univ_rtonly && !keep_env {
            let first = command_args.first().map(|s| s.as_str()).unwrap_or("");
            let is_node_or_dotnet = manifest.python.is_none()
                && (manifest.node.is_some()
                    || manifest.runtimes.contains_key("node")
                    || manifest.runtimes.contains_key("dotnet"));
            if !is_node_or_dotnet {
                let t0 = std::time::Instant::now();
                let exe_path = if matches!(first, "python" | "python3") {
                    self.resolve_runtime_for_manifest(&manifest)?
                } else {
                    let scanner = crate::UniversalToolchainScanner::new(self.vault_root.clone());
                    scanner
                        .scan_all()
                        .into_iter()
                        .find(|t| t.name.eq_ignore_ascii_case(first))
                        .map(|t| t.executable_path.to_string_lossy().into_owned())
                        .ok_or_else(|| format!("canonical toolchain '{first}' not resolved; silent host PATH fallback disabled"))?
                };
                let mut cmd = std::process::Command::new(&exe_path);
                cmd.args(&command_args[1..]).current_dir(&root);
                let out = ulvo_adapters::run_supervised_command(
                    cmd,
                    std::time::Duration::from_secs(60),
                    262_144,
                    cancel_flag,
                )?;
                use std::io::Write;
                if !out.stdout.is_empty() { let _ = std::io::stdout().write_all(&out.stdout); }
                if !out.stderr.is_empty() { let _ = std::io::stderr().write_all(&out.stderr); }
                let rc = if out.timed_out { 124 } else { out.exit_code.unwrap_or(1) };
                let dur = t0.elapsed().as_millis() as u64;
                let sid = format!("rtonly_{}", std::process::id());
                let receipt = NativeExecutionReceipt {
                    schema_version: NATIVE_EXECUTION_RECEIPT_SCHEMA.to_string(),
                    execution_id: execution_id.map(str::to_string),
                    session_id: sid.clone(),
                    instance_id: format!("inst_{sid}"),
                    project_id: root.to_string_lossy().into_owned(),
                    spec_hash: String::new(),
                    portable_spec_hash: String::new(),
                    resolved_resources: vec![format!("runtime:{exe_path}")],
                    materialized_path: root.to_string_lossy().into_owned(),
                    runtime_executable: exe_path,
                    native_exit_code: rc,
                    duration_ms: dur,
                    materialization_ms: 0,
                    execution_ms: dur,
                    cleanup_ms: 0,
                    timed_out: false,
                    lease_state: EnvironmentLifecycleState::Reclaimed,
                    cleanup_verdict: CleanupVerdict::ReclaimedSuccess,
                    retained_resources: Vec::new(),
                    retained_instances: Vec::new(),
                    retention_reason: Some("runtime_only_no_materialization".to_string()),
                };
                if let Some(rf) = receipt_file {
                    if let Some(parent) = rf.parent() { let _ = std::fs::create_dir_all(parent); }
                    let payload = serde_json::to_string_pretty(&receipt).map_err(|e| e.to_string())?;
                    ulvo_adapters::write_atomic(rf, payload.as_bytes())?;
                }
                return Ok(RunExecutionResult {
                    schema_version: 1,
                    exit_code: rc,
                    duration_ms: dur,
                    cleanup_verdict: CleanupVerdict::ReclaimedSuccess,
                    residual_environment_path: None,
                    active_lease_state: EnvironmentLifecycleState::Reclaimed,
                    physical_storage_delta_bytes: None,
                    session_id: Some(sid),
                    instance_id: Some(receipt.instance_id),
                    portable_spec_hash: None,
                });
            }
        }
        if !keep_env {
            let native_hint = manifest.python.is_none()
                && (manifest.node.is_some()
                    || manifest.runtimes.contains_key("node")
                    || manifest.runtimes.contains_key("dotnet"));
            if native_hint {
                if let Some(kind) = crate::native_ecosystem_session::detect_native_ecosystem(&root) {
                    let (receipt, out, err) =
                        crate::native_ecosystem_session::run_native_ephemeral_session_with_cancel(
                            &self.vault_root,
                            &root,
                            kind,
                            command_args,
                            execution_id,
                            std::time::Duration::from_secs(300),
                            mode,
                            cancel_flag,
                        )?;
                    if !out.is_empty() {
                        use std::io::Write;
                        let _ = std::io::stdout().write_all(out.as_bytes());
                        let _ = std::io::stdout().flush();
                    }
                    if !err.is_empty() {
                        use std::io::Write;
                        let _ = std::io::stderr().write_all(err.as_bytes());
                        let _ = std::io::stderr().flush();
                    }
                    if let Some(rf) = receipt_file {
                        if let Some(parent) = rf.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let payload = serde_json::to_string_pretty(&receipt).map_err(|e| e.to_string())?;
                        ulvo_adapters::write_atomic(rf, payload.as_bytes())?;
                    }
                    let residual = receipt.retained_instances.first().cloned();
                    return Ok(RunExecutionResult {
                        schema_version: 1,
                        exit_code: receipt.native_exit_code,
                        duration_ms: receipt.duration_ms,
                        cleanup_verdict: receipt.cleanup_verdict,
                        residual_environment_path: residual,
                        active_lease_state: receipt.lease_state,
                        physical_storage_delta_bytes: None,
                        session_id: Some(receipt.session_id),
                        instance_id: Some(receipt.instance_id),
                        portable_spec_hash: Some(receipt.portable_spec_hash),
                    });
                }
            }
            if cancel_flag.is_some_and(|f| f.load(std::sync::atomic::Ordering::SeqCst)) {
                return Err("execution cancelled before Python session materialization".to_string());
            }
            let total_start = std::time::Instant::now();
            let disk_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
            let session = self.session_start(&root, None)?;
            let exec_result = if cancel_flag.is_some_and(|f| f.load(std::sync::atomic::Ordering::SeqCst)) {
                Err("execution cancelled before Python session command execution".to_string())
            } else {
                self.session_exec_with_cancel(&session.session_id, command_args, None, execution_id, cancel_flag)
            };
            let close_report = self.session_close(&session.session_id);
            let disk_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
            let volume_free_delta = match (disk_before, disk_after) {
                (Some(b), Some(a)) => Some(a as i64 - b as i64),
                _ => None,
            };

            let mut receipt = exec_result?;
            receipt.materialization_ms = session.materialization_ms;
            receipt.duration_ms = total_start.elapsed().as_millis() as u64;
            match close_report {
                Ok(cr) => {
                    receipt.cleanup_verdict = cr.cleanup_verdict;
                    receipt.cleanup_ms = cr.cleanup_ms;
                    receipt.retained_instances = cr.retained_instances;
                    receipt.retention_reason = cr.retention_reason;
                }
                Err(e) => {
                    receipt.cleanup_verdict = CleanupVerdict::FailedReclamation { reason: e.clone() };
                    receipt.retention_reason = Some(e);
                }
            }

            if let Some(rf) = receipt_file {
                if let Some(parent) = rf.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let payload = serde_json::to_string_pretty(&receipt).map_err(|e| e.to_string())?;
                ulvo_adapters::write_atomic(rf, payload.as_bytes())?;
            }

            let residual = if receipt.retained_instances.is_empty() {
                None
            } else {
                receipt.retained_instances.first().cloned()
            };
            let active_state = if residual.is_none() {
                EnvironmentLifecycleState::Reclaimed
            } else {
                receipt.lease_state
            };

            return Ok(RunExecutionResult {
                schema_version: 1,
                exit_code: receipt.native_exit_code,
                duration_ms: receipt.duration_ms,
                cleanup_verdict: receipt.cleanup_verdict,
                residual_environment_path: residual,
                active_lease_state: active_state,
                physical_storage_delta_bytes: volume_free_delta,
                session_id: Some(receipt.session_id),
                instance_id: Some(receipt.instance_id),
                portable_spec_hash: Some(receipt.portable_spec_hash),
            });
        }

        // Mode 3 (Retired permanent environment path): deprecated --keep-env routes to a
        // reusable leased session under vault/scratch/sessions/ — NEVER creating permanent
        // project-specific trees under vault/environments/python/.
        let total_start = std::time::Instant::now();
        let session = self.session_start(&root, None)?;
        eprintln!(
            "[ULVO deprecation] --keep-env is deprecated; routed to reusable scoped session {} under vault/scratch/sessions (close with `ulvo session close {}`).",
            session.session_id, session.session_id
        );
        let mut receipt = self.session_exec_with_cancel(
            &session.session_id,
            command_args,
            None,
            execution_id,
            cancel_flag,
        )?;
        receipt.materialization_ms = session.materialization_ms;
        receipt.duration_ms = total_start.elapsed().as_millis() as u64;
        receipt.cleanup_verdict = CleanupVerdict::RetainedByPolicy;
        receipt.retained_instances = vec![receipt.materialized_path.clone()];
        receipt.retention_reason = Some("deprecated_keep_env_routed_to_reusable_session".to_string());
        if let Some(rf) = receipt_file {
            if let Some(parent) = rf.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let payload = serde_json::to_string_pretty(&receipt).map_err(|e| e.to_string())?;
            ulvo_adapters::write_atomic(rf, payload.as_bytes())?;
        }
        Ok(RunExecutionResult {
            schema_version: 1,
            exit_code: receipt.native_exit_code,
            duration_ms: receipt.duration_ms,
            cleanup_verdict: CleanupVerdict::RetainedByPolicy,
            residual_environment_path: Some(receipt.materialized_path),
            active_lease_state: receipt.lease_state,
            physical_storage_delta_bytes: None,
            session_id: Some(receipt.session_id),
            instance_id: Some(receipt.instance_id),
            portable_spec_hash: Some(receipt.portable_spec_hash),
        })
    }

    pub fn run(
        &self,
        path: &Path,
        command_args: &[String],
        keep_env: bool,
    ) -> Result<i32, String> {
        let result = self.run_structured(path, command_args, keep_env)?;
        Ok(result.exit_code)
    }

    pub fn scan_and_reclaim_abandoned_environments(&self) -> Result<usize, String> {
        let envs_dir = &self.uv.vault_paths().environments_dir;
        if !envs_dir.is_dir() {
            return Ok(0);
        }
        let mut reclaimed = 0;
        if let Ok(entries) = std::fs::read_dir(envs_dir) {
            for entry in entries.flatten() {
                let ep = entry.path();
                if !ep.is_dir() {
                    continue;
                }
                let lease_file = ep.join(".ulvo_lease.json");
                let ownership_file = ep.join(".ulvo_ownership.json");
                if ownership_file.is_file() {
                    let mut can_clean = false;
                    if lease_file.is_file() {
                        if let Ok(content) = std::fs::read_to_string(&lease_file) {
                            if let Ok(mut lease) = serde_json::from_str::<EnvironmentLease>(&content) {
                                self.clean_dead_processes(&mut lease);
                                if lease.leased_processes.is_empty() && (
                                    lease.state == EnvironmentLifecycleState::FailedReclamation
                                    || lease.state == EnvironmentLifecycleState::Executing
                                ) {
                                    can_clean = true;
                                }
                            }
                        }
                    } else {
                        // Orphaned environment with missing lease file
                        can_clean = true;
                    }

                    if can_clean {
                        if self.reclaim_internal(&ep).is_ok() {
                            reclaimed += 1;
                        }
                    }
                }
            }
        }
        Ok(reclaimed)
    }

    pub fn reclaim(&self, path: &Path) -> Result<EnvironmentReclaimReport, String> {
        let root = self.resolve_project_root(path)?;
        let env_path = self.environment_path(&root);
        let env_id = env_path.file_name().and_then(|n| n.to_str()).unwrap_or("unknown").to_string();

        if !env_path.exists() {
            return Ok(EnvironmentReclaimReport {
                schema_version: 1,
                project_path: root.to_string_lossy().into_owned(),
                environment_id: env_id,
                environment_path: env_path.to_string_lossy().into_owned(),
                reclaimed: false,
                bytes_reclaimed: 0,
                physical_bytes_reclaimed: 0,
                volume_free_bytes_delta: None,
                file_count_reclaimed: 0,
                message: "Environment is not materialized or already reclaimed.".to_string(),
            });
        }

        let disk_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let (phys_bytes, file_count) = ulvo_adapters::calculate_physical_dir_size(&env_path);

        self.reclaim_internal_with_project(&env_path, Some(&root))?;

        let disk_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let volume_free_delta = match (disk_before, disk_after) {
            (Some(b), Some(a)) => Some(a as i64 - b as i64),
            _ => None,
        };

        Ok(EnvironmentReclaimReport {
            schema_version: 1,
            project_path: root.to_string_lossy().into_owned(),
            environment_id: env_id,
            environment_path: env_path.to_string_lossy().into_owned(),
            reclaimed: true,
            bytes_reclaimed: phys_bytes,
            physical_bytes_reclaimed: phys_bytes,
            volume_free_bytes_delta: volume_free_delta,
            file_count_reclaimed: file_count,
            message: format!("Environment successfully reclaimed ({} physical bytes freed across {} files).", phys_bytes, file_count),
        })
    }

    pub fn reclaim_internal(&self, env_path: &Path) -> Result<(), String> {
        self.reclaim_internal_with_project(env_path, None)
    }

    pub fn reclaim_internal_with_project(&self, env_path: &Path, expected_project: Option<&Path>) -> Result<(), String> {
        if !env_path.exists() {
            return Ok(()); // Already reclaimed
        }

        // Safety gate 1: Must be inside vault environments dir
        let envs_dir = &self.uv.vault_paths().environments_dir;
        let canon_envs_dir = envs_dir.canonicalize()
            .map_err(|e| format!("failed canonicalizing vault environments directory: {e}"))?;
        let canon_env = env_path.canonicalize()
            .map_err(|e| format!("failed canonicalizing environment path: {e}"))?;

        if !canon_env.starts_with(&canon_envs_dir) {
            return Err(format!("refusing to delete environment outside vault: {}", env_path.display()));
        }

        if canon_env == canon_envs_dir {
            return Err("refusing to delete vault environments directory itself".to_string());
        }

        let env_id = env_path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        // Safety gate 2: Verify full ownership record
        let ownership_file = env_path.join(".ulvo_ownership.json");
        if !ownership_file.is_file() {
            return Err("refusing to delete directory lacking ULVO ownership record".into());
        }

        let content = std::fs::read_to_string(&ownership_file).map_err(|e| e.to_string())?;
        let record = serde_json::from_str::<EnvironmentOwnershipRecord>(&content)
            .map_err(|e| format!("ownership sentinel mismatch: refusing deletion ({e})"))?;

        if let Some(proj) = expected_project {
            let canon_proj = proj.canonicalize().unwrap_or_else(|_| proj.to_path_buf());
            record.validate(
                &canon_proj.to_string_lossy(),
                &self.vault_root.to_string_lossy(),
                env_id,
            ).map_err(|e| format!("ownership record validation failed: refusing deletion ({e})"))?;
        } else {
            // Validate all structural fields without a specific expected project
            if record.sentinel != ulvo_core::EPHEMERAL_OWNERSHIP_SENTINEL {
                return Err("ownership sentinel mismatch: refusing deletion".into());
            }
            if record.schema_version != 1 {
                return Err(format!("unsupported ownership schema version {}: refusing deletion", record.schema_version));
            }
            if !ulvo_core::canonical_paths_equal(&record.vault_root, &self.vault_root.to_string_lossy()) {
                return Err(format!(
                    "ownership vault root mismatch (recorded '{}' != expected '{}'): refusing deletion",
                    record.vault_root, self.vault_root.display()
                ));
            }
            if record.environment_id != env_id {
                return Err(format!(
                    "ownership environment_id mismatch (recorded '{}' != expected '{}'): refusing deletion",
                    record.environment_id, env_id
                ));
            }
            if record.project_canonical_path.trim().is_empty() {
                return Err("ownership project_canonical_path is empty: refusing deletion".into());
            }
            if record.specification_hash.trim().is_empty() {
                return Err("ownership specification_hash is empty: refusing deletion".into());
            }
        }

        // Safety gate 3: Check active processes and lock. Malformed lease MUST fail closed!
        let lock_file = env_path.join(".ulvo_lease.lock");
        {
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 5000)?;
            let lease_file = env_path.join(".ulvo_lease.json");
            if !lease_file.is_file() {
                return Err(format!("missing lease metadata in {}: refusing reclamation", lease_file.display()));
            }
            let lcontent = std::fs::read_to_string(&lease_file)
                .map_err(|e| format!("cannot read lease metadata in {}: refusing reclamation ({e})", lease_file.display()))?;
            let mut lease = serde_json::from_str::<EnvironmentLease>(&lcontent)
                .map_err(|e| format!("corrupted or malformed lease metadata in {}: refusing reclamation ({e})", lease_file.display()))?;
            self.clean_dead_processes(&mut lease);
            if !lease.leased_processes.is_empty() || !lease.active_pids.is_empty() {
                let mut pids: Vec<u32> = lease.leased_processes.iter().map(|p| p.pid).collect();
                for &pid in &lease.active_pids {
                    if !pids.contains(&pid) {
                        pids.push(pid);
                    }
                }
                return Err(format!(
                    "cannot reclaim environment: {} active process(es) (or uncertain liveness) block reclamation (PIDs: {:?})",
                    pids.len(),
                    pids
                ));
            }
        } // Lock is dropped here before deletion so .ulvo_lease.lock is not held open!

        // Safety gate 4: Reparse point rejection
        if is_reparse_point(env_path) {
            return Err(format!("refusing to delete reparse point: {}", env_path.display()));
        }

        // Safety gate 5: Leaf-first bottom-up safe deletion
        ulvo_adapters::safe_reclaim_environment_hierarchy(env_path, envs_dir)?;

        Ok(())
    }

    fn get_current_state(&self, env_path: &Path) -> EnvironmentLifecycleState {
        if !env_path.exists() {
            return EnvironmentLifecycleState::Defined;
        }
        let lease_file = env_path.join(".ulvo_lease.json");
        if let Ok(content) = std::fs::read_to_string(&lease_file) {
            if let Ok(mut lease) = serde_json::from_str::<EnvironmentLease>(&content) {
                self.clean_dead_processes(&mut lease);
                if !lease.leased_processes.is_empty() {
                    return EnvironmentLifecycleState::Executing;
                }
                if lease.state == EnvironmentLifecycleState::Executing {
                    return EnvironmentLifecycleState::Reclaimable;
                }
                return lease.state;
            }
        }
        if env_path.is_dir() && env_path.join(".ulvo_ownership.json").is_file() {
            EnvironmentLifecycleState::Ready
        } else {
            EnvironmentLifecycleState::Defined
        }
    }

    fn inspect_lease_and_active_read_only(&self, env_path: &Path) -> (Vec<u32>, Vec<LeasedProcess>, Option<String>) {
        let lease_file = env_path.join(".ulvo_lease.json");
        if let Ok(content) = std::fs::read_to_string(&lease_file) {
            if let Ok(mut lease) = serde_json::from_str::<EnvironmentLease>(&content) {
                self.clean_dead_processes(&mut lease);
                return (lease.active_pids, lease.leased_processes, lease.specification_hash);
            }
        }
        (Vec::new(), Vec::new(), None)
    }

    fn clean_dead_pids_and_get_active(&self, env_path: &Path) -> Vec<u32> {
        let (pids, _, _) = self.inspect_lease_and_active_read_only(env_path);
        pids
    }

    fn clean_dead_processes(&self, lease: &mut EnvironmentLease) {
        lease.leased_processes.retain(|lp| {
            let liveness = ulvo_adapters::check_process_liveness(lp.pid, lp.process_creation_time);
            // CRITICAL FAIL-CLOSED RULE:
            // Alive -> keep
            // Unknown -> keep (blocks reclamation!)
            // Terminated -> remove
            match liveness {
                ProcessLiveness::Alive | ProcessLiveness::Unknown => true,
                ProcessLiveness::Terminated => false,
            }
        });

        lease.active_pids.retain(|&pid| {
            let liveness = ulvo_adapters::check_process_liveness(pid, None);
            match liveness {
                ProcessLiveness::Alive | ProcessLiveness::Unknown => true,
                ProcessLiveness::Terminated => false,
            }
        });
    }

    fn read_or_create_lease(&self, env_path: &Path, project_root: &Path) -> EnvironmentLease {
        let lease_file = env_path.join(".ulvo_lease.json");
        if let Ok(content) = std::fs::read_to_string(&lease_file) {
            if let Ok(lease) = serde_json::from_str::<EnvironmentLease>(&content) {
                return lease;
            }
        }
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let env_id = env_path.file_name().and_then(|n| n.to_str()).unwrap_or("unknown").to_string();

        EnvironmentLease {
            lease_id: format!("lease_{}", std::process::id()),
            environment_id: env_id,
            project_path: project_root.to_string_lossy().into_owned(),
            environment_path: env_path.to_string_lossy().into_owned(),
            state: EnvironmentLifecycleState::Ready,
            active_pids: Vec::new(),
            leased_processes: Vec::new(),
            created_at_unix: now,
            updated_at_unix: now,
            lease_timeout_seconds: 300,
            owner_token: format!("pid_{}", std::process::id()),
            python_version: None,
            specification_hash: None,
        }
    }

    fn write_lease(&self, env_path: &Path, lease: &EnvironmentLease) -> Result<(), String> {
        let lease_file = env_path.join(".ulvo_lease.json");
        let json = serde_json::to_string_pretty(lease)
            .map_err(|e| format!("failed to serialize lease: {e}"))?;
        ulvo_adapters::write_atomic(&lease_file, json.as_bytes())
    }

    /// Returns exact physical allocation across all managed package-manager caches.
    pub fn cache_status(&self) -> Result<PackageCacheStatusReport, String> {
        let vp = &self.vault_root;
        let packages_dir = vp.join("packages");
        let uv_cache = packages_dir.join("python").join("uv-cache");
        let shared_pkgs = packages_dir.join("python").join("shared");
        let cas_dir = packages_dir.join("cas");
        let cargo_registry = vp.join("runtimes").join("rust").join("cargo").join("registry");

        let mut package_managers = Vec::new();
        let mut total_physical_bytes = 0u64;
        let mut total_files = 0usize;

        // 1. Python UV Cache (Reclaimable)
        if uv_cache.is_dir() {
            let (bytes, files) = ulvo_adapters::calculate_physical_dir_size(&uv_cache);
            total_physical_bytes += bytes;
            total_files += files;
            package_managers.push(PackageManagerCacheStats {
                name: "Python (uv-cache)".to_string(),
                cache_path: uv_cache.to_string_lossy().into_owned(),
                physical_bytes: bytes,
                file_count: files,
                classification: CacheClassification::Reclaimable,
                detail: "Extracted wheel archives and download caches".to_string(),
            });
        }

        // 2. Python Shared Package Store (Essential)
        if shared_pkgs.is_dir() {
            let (bytes, files) = ulvo_adapters::calculate_physical_dir_size(&shared_pkgs);
            total_physical_bytes += bytes;
            total_files += files;
            package_managers.push(PackageManagerCacheStats {
                name: "Python (shared)".to_string(),
                cache_path: shared_pkgs.to_string_lossy().into_owned(),
                physical_bytes: bytes,
                file_count: files,
                classification: CacheClassification::Essential,
                detail: "Verified shared immutable packages (e.g. PyTorch/CUDA)".to_string(),
            });
        }

        // 3. Content-Addressable Store (Essential)
        if cas_dir.is_dir() {
            let (bytes, files) = ulvo_adapters::calculate_physical_dir_size(&cas_dir);
            total_physical_bytes += bytes;
            total_files += files;
            package_managers.push(PackageManagerCacheStats {
                name: "Universal CAS".to_string(),
                cache_path: cas_dir.to_string_lossy().into_owned(),
                physical_bytes: bytes,
                file_count: files,
                classification: CacheClassification::Essential,
                detail: "Content-addressed immutable artifact store".to_string(),
            });
        }

        // 4. Cargo / Rust Registry (Reclaimable)
        if cargo_registry.is_dir() {
            let (bytes, files) = ulvo_adapters::calculate_physical_dir_size(&cargo_registry);
            total_physical_bytes += bytes;
            total_files += files;
            package_managers.push(PackageManagerCacheStats {
                name: "Rust (Cargo)".to_string(),
                cache_path: cargo_registry.to_string_lossy().into_owned(),
                physical_bytes: bytes,
                file_count: files,
                classification: CacheClassification::Reclaimable,
                detail: "Cargo crates.io index and downloaded .crate archives".to_string(),
            });
        }

        Ok(PackageCacheStatusReport {
            schema_version: 1,
            vault_packages_dir: packages_dir.to_string_lossy().into_owned(),
            total_physical_bytes,
            total_files,
            package_managers,
        })
    }

    fn normalize_pep503(name: &str) -> String {
        let mut out = String::with_capacity(name.len());
        let mut prev_dash = false;
        for ch in name.trim().chars() {
            let c = ch.to_ascii_lowercase();
            if c == '-' || c == '_' || c == '.' {
                if !prev_dash && !out.is_empty() {
                    out.push('-');
                    prev_dash = true;
                }
            } else {
                out.push(c);
                prev_dash = false;
            }
        }
        while out.ends_with('-') {
            out.pop();
        }
        out
    }

    fn extract_req_package_name(spec: &str) -> Option<String> {
        let line = spec.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('-') {
            return None;
        }
        let base = line
            .split(&['=', '<', '>', '!', '~', ';', '[', ' ', '@'][..])
            .next()
            .unwrap_or("")
            .trim();
        if base.is_empty() {
            None
        } else {
            Some(Self::normalize_pep503(base))
        }
    }

    fn extract_archive_package_identity(ep: &Path) -> Option<(String, String)> {
        let entries = std::fs::read_dir(ep).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() && name.ends_with(".dist-info") {
                let meta_path = path.join("METADATA");
                if let Ok(raw) = std::fs::read_to_string(&meta_path) {
                    let mut pkg_name = None;
                    let mut pkg_ver = String::new();
                    for line in raw.lines() {
                        if let Some(rest) = line.strip_prefix("Name:") {
                            pkg_name = Some(Self::normalize_pep503(rest));
                        } else if let Some(rest) = line.strip_prefix("Version:") {
                            pkg_ver = rest.trim().to_string();
                        }
                        if pkg_name.is_some() && !pkg_ver.is_empty() {
                            break;
                        }
                    }
                    if let Some(n) = pkg_name {
                        return Some((n, pkg_ver));
                    }
                }
            }
        }
        None
    }

    fn is_base_venv_template_archive(ep: &Path) -> bool {
        ep.join("pyvenv.cfg").is_file() || (ep.join("Lib").is_dir() && ep.join("Scripts").is_dir())
    }

    fn archive_has_active_hardlink(ep: &Path) -> bool {
        if ulvo_adapters::reject_links(ep).is_err() {
            return true;
        }
        let mut stack = vec![ep.to_path_buf()];
        while let Some(cur) = stack.pop() {
            if ulvo_adapters::reject_links(&cur).is_err() {
                return true;
            }
            let Ok(sub) = std::fs::read_dir(&cur) else {
                return true;
            };
            for se in sub.flatten() {
                let sp = se.path();
                if ulvo_adapters::reject_links(&sp).is_err() {
                    return true;
                }
                if sp.is_dir() {
                    stack.push(sp);
                } else if sp.is_file() {
                    match ulvo_adapters::query_file_identity_and_size(&sp) {
                        Ok((_, info)) if info.link_count == 1 => {}
                        _ => return true,
                    }
                }
            }
        }
        false
    }

    fn has_active_vault_acquisition_or_lease(&self) -> Result<bool, String> {
        let sessions = self.session_list_strict()?;
        for sess in sessions {
            if matches!(sess.status, SessionStatus::Materializing | SessionStatus::Active) {
                let live_owner = ulvo_adapters::check_process_liveness(
                    sess.owner_pid,
                    sess.owner_pid_creation_time,
                )
                .blocks_reclamation();
                if live_owner || sess.status == SessionStatus::Materializing {
                    return Ok(true);
                }
            }
            let lease_path = Path::new(&sess.materialized_path).join(".ulvo_lease.json");
            match std::fs::symlink_metadata(&lease_path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("FAIL_CLOSED_LEASE: cannot stat {}: {e}", lease_path.display())),
                Ok(_) => {
                let raw = std::fs::read_to_string(&lease_path)
                    .map_err(|e| format!("FAIL_CLOSED_LEASE: unreadable {}: {e}", lease_path.display()))?;
                let lease: ulvo_core::EnvironmentLease = serde_json::from_str(&raw)
                    .map_err(|e| format!("FAIL_CLOSED_LEASE: malformed {}: {e}", lease_path.display()))?;
                if lease.leased_processes.iter().any(|lp| {
                    ulvo_adapters::check_process_liveness(lp.pid, lp.process_creation_time).blocks_reclamation()
                }) || lease.active_pids.iter().any(|&apid| {
                    ulvo_adapters::check_process_liveness(apid, None).blocks_reclamation()
                }) {
                    return Ok(true);
                }
                }
            }
        }
        let envs_dir = self.vault_root.join("environments").join("python");
        if envs_dir.exists() {
            let entries = std::fs::read_dir(&envs_dir)
                .map_err(|e| format!("FAIL_CLOSED_ENVS: unable to enumerate {}: {e}", envs_dir.display()))?;
            for entry in entries {
                let entry = entry.map_err(|e| format!("FAIL_CLOSED_ENVS: entry error: {e}"))?;
                let lp = entry.path().join(".ulvo_lease.json");
                if lp.exists() {
                    let raw = std::fs::read_to_string(&lp)
                        .map_err(|e| format!("FAIL_CLOSED_LEASE: unreadable {}: {e}", lp.display()))?;
                    let lease: ulvo_core::EnvironmentLease = serde_json::from_str(&raw)
                        .map_err(|e| format!("FAIL_CLOSED_LEASE: malformed {}: {e}", lp.display()))?;
                    if lease.leased_processes.iter().any(|lp| {
                        ulvo_adapters::check_process_liveness(lp.pid, lp.process_creation_time).blocks_reclamation()
                    }) || lease.active_pids.iter().any(|&apid| {
                        ulvo_adapters::check_process_liveness(apid, None).blocks_reclamation()
                    }) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    fn collect_registered_project_required_packages(&self) -> Result<std::collections::HashSet<String>, String> {
        let mut reqs = std::collections::HashSet::new();
        let reg = crate::ProjectRegistry::load_or_create(&self.vault_root, None)
            .map_err(|e| format!("FAIL_CLOSED_REGISTRY: unable to load ProjectRegistry: {e}"))?;
        for proj in reg.projects() {
            let root = Path::new(&proj.canonical_path);
            let manifest = self.load_manifest(root).map_err(|e| {
                format!("FAIL_CLOSED_MANIFEST: registered project {} unreadable/malformed: {e}", root.display())
            })?;
            let mut declared_python_deps = false;
            let mut has_complete_closure = false;

            if let Some(ref pm) = manifest.package_manager {
                for r in &pm.requirements {
                    let rp = root.join(r);
                    let raw = std::fs::read_to_string(&rp)
                        .map_err(|e| format!("FAIL_CLOSED_REQUIREMENTS: unreadable {}: {e}", rp.display()))?;
                    for line in raw.lines() {
                        if let Some(n) = Self::extract_req_package_name(line) {
                            reqs.insert(n);
                            declared_python_deps = true;
                        }
                    }
                }
            }
            let req_txt = root.join("requirements.txt");
            if req_txt.exists() {
                let raw = std::fs::read_to_string(&req_txt)
                    .map_err(|e| format!("FAIL_CLOSED_REQUIREMENTS: unreadable {}: {e}", req_txt.display()))?;
                for line in raw.lines() {
                    if let Some(n) = Self::extract_req_package_name(line) {
                        reqs.insert(n);
                        declared_python_deps = true;
                    }
                }
            }
            let pyproject = root.join("pyproject.toml");
            if pyproject.exists() {
                let raw = std::fs::read_to_string(&pyproject)
                    .map_err(|e| format!("FAIL_CLOSED_PYPROJECT: unreadable {}: {e}", pyproject.display()))?;
                let mut in_deps = false;
                for line in raw.lines() {
                    let t = line.trim();
                    if t.starts_with("dependencies") && t.contains('[') { in_deps = true; continue; }
                    if in_deps {
                        if t.starts_with(']') { in_deps = false; continue; }
                        let clean = t.trim_end_matches(',').trim().trim_matches('"').trim_matches('\'');
                        if let Some(n) = Self::extract_req_package_name(clean) {
                            reqs.insert(n);
                            declared_python_deps = true;
                        }
                    }
                }
            }
            let uv_lock = root.join("uv.lock");
            match std::fs::symlink_metadata(&uv_lock) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("FAIL_CLOSED_LOCKFILE: cannot stat {}: {e}", uv_lock.display())),
                Ok(_) => {
                    let raw = std::fs::read_to_string(&uv_lock)
                        .map_err(|e| format!("FAIL_CLOSED_LOCKFILE: unreadable {}: {e}", uv_lock.display()))?;
                    let parsed: toml::Value = toml::from_str(&raw)
                        .map_err(|e| format!("FAIL_CLOSED_LOCKFILE: malformed TOML {}: {e}", uv_lock.display()))?;
                    let has_ver = parsed.get("version").is_some();
                    let pkgs = parsed.get("package").and_then(|x| x.as_array());
                    let mut valid_pkg_count = 0usize;
                    if let Some(arr) = pkgs {
                        for item in arr {
                            if let Some(name) = item.get("name").and_then(|x| x.as_str()) {
                                let norm = Self::normalize_pep503(name);
                                if !norm.is_empty() {
                                    reqs.insert(norm);
                                    valid_pkg_count += 1;
                                }
                            }
                        }
                    }
                    if !has_ver || valid_pkg_count == 0 {
                        return Err(format!("FAIL_CLOSED_LOCKFILE: incomplete/empty lockfile {}", uv_lock.display()));
                    }
                    has_complete_closure = true;
                }
            }
            let res_map = root.join(".ulvo").join("resource-map.json");
            match std::fs::symlink_metadata(&res_map) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("FAIL_CLOSED_RESOURCE_MAP: cannot stat {}: {e}", res_map.display())),
                Ok(_) => {
                    let raw = std::fs::read_to_string(&res_map)
                        .map_err(|e| format!("FAIL_CLOSED_RESOURCE_MAP: unreadable {}: {e}", res_map.display()))?;
                    let v: serde_json::Value = serde_json::from_str(&raw)
                        .map_err(|e| format!("FAIL_CLOSED_RESOURCE_MAP: malformed {}: {e}", res_map.display()))?;
                    let arr = v.get("resolved_packages").and_then(|x| x.as_array()).ok_or_else(|| {
                        format!("FAIL_CLOSED_RESOURCE_MAP: missing resolved_packages in {}", res_map.display())
                    })?;
                    let mut valid_rm = 0usize;
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            if let Some(n) = Self::extract_req_package_name(s) {
                                reqs.insert(n);
                                valid_rm += 1;
                            }
                        }
                    }
                    if valid_rm == 0 {
                        return Err(format!("FAIL_CLOSED_RESOURCE_MAP: empty resolved_packages in {}", res_map.display()));
                    }
                    has_complete_closure = true;
                }
            }
            if declared_python_deps && !has_complete_closure {
                return Err(format!(
                    "FAIL_CLOSED_CLOSURE: registered project {} declares Python dependencies without uv.lock or resource_map",
                    root.display()
                ));
            }
        }
        Ok(reqs)
    }

    fn is_archive_pinned(
        ep: &Path,
        archive_id: &str,
        identity: Option<&(String, String)>,
        policy: &ulvo_core::StorageBudgetPolicy,
    ) -> bool {
        if ep.join(".ulvo_pinned").exists() {
            return true;
        }
        policy.pinned_resources.iter().any(|pin| {
            let p = pin.trim();
            if p.is_empty() { return false; }
            if p == archive_id || Path::new(p) == ep { return true; }
            if let Some((canon_name, ver)) = identity {
                if Self::normalize_pep503(p) == *canon_name { return true; }
                if !ver.is_empty() {
                    if let Some((pin_name, pin_ver)) = p.split_once("==") {
                        if Self::normalize_pep503(pin_name) == *canon_name && pin_ver.trim() == ver {
                            return true;
                        }
                    }
                }
            }
            false
        })
    }

    pub fn cache_prune(&self, dry_run: bool) -> Result<PackageCachePruneReport, String> {
        let vp = &self.vault_root;
        let uv_cache = vp.join("packages").join("python").join("uv-cache");
        let disk_before = ulvo_adapters::get_disk_free_bytes(vp).ok();
        let mut details = Vec::new();
        let abort_prune = |details: Vec<String>| -> PackageCachePruneReport {
            let disk_after = ulvo_adapters::get_disk_free_bytes(vp).ok();
            PackageCachePruneReport {
                schema_version: 1,
                vault_packages_dir: uv_cache.to_string_lossy().into_owned(),
                unreferenced_archives_found: 0,
                unreferenced_archives_reclaimed: 0,
                physical_bytes_reclaimed: 0,
                volume_free_bytes_delta: match (disk_before, disk_after) {
                    (Some(b), Some(a)) => Some(a as i64 - b as i64),
                    _ => None,
                },
                is_dry_run: dry_run,
                details,
            }
        };

        match self.has_active_vault_acquisition_or_lease() {
            Ok(true) => { details.push("skipped cache_prune: active acquisition or live lease".into()); return Ok(abort_prune(details)); }
            Err(e) => { details.push(format!("fail-closed cache_prune aborted: {e}")); return Ok(abort_prune(details)); }
            Ok(false) => {}
        }
        let policy = match self.load_budget_policy_strict() {
            Ok(p) => p,
            Err(e) => { details.push(format!("fail-closed cache_prune aborted: {e}")); return Ok(abort_prune(details)); }
        };
        let required_pkgs = match self.collect_registered_project_required_packages() {
            Ok(s) => s,
            Err(e) => { details.push(format!("fail-closed cache_prune aborted: {e}")); return Ok(abort_prune(details)); }
        };

        if !dry_run && self.uv.uv_executable().is_file() {
            let mut cmd = std::process::Command::new(self.uv.uv_executable());
            cmd.arg("cache").arg("prune").arg("--cache-dir").arg(&uv_cache);
            if let Ok(out) = ulvo_adapters::run_supervised_command(cmd, std::time::Duration::from_secs(60), 64 * 1024, None) {
                let uv_msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !uv_msg.is_empty() { details.push(format!("uv cache prune: {uv_msg}")); }
            }
        }

        let mut unreferenced_found = 0usize;
        let mut unreferenced_reclaimed = 0usize;
        let mut physical_reclaimed = 0u64;
        let archive_dir = uv_cache.join("archive-v0");
        if archive_dir.is_dir() && ulvo_adapters::reject_links(&archive_dir).is_ok() {
            if let Ok(entries) = std::fs::read_dir(&archive_dir) {
                for entry in entries.flatten() {
                    let ep = entry.path();
                    if !ep.is_dir() || ulvo_adapters::reject_links(&ep).is_err() { continue; }
                    if Self::is_base_venv_template_archive(&ep) || Self::archive_has_active_hardlink(&ep) { continue; }
                    let archive_id = entry.file_name().to_string_lossy().into_owned();
                    let identity = Self::extract_archive_package_identity(&ep);
                    if Self::is_archive_pinned(&ep, &archive_id, identity.as_ref(), &policy) { continue; }
                    let Some((ref pkg_name, _)) = identity else { continue; };
                    if required_pkgs.contains(pkg_name) { continue; }
                    let (bytes, count) = ulvo_adapters::calculate_physical_dir_size(&ep);
                    unreferenced_found += 1;
                    if !dry_run {
                        if std::fs::remove_dir_all(&ep).is_ok() {
                            unreferenced_reclaimed += 1;
                            physical_reclaimed += bytes;
                            details.push(format!("reclaimed unreferenced archive {archive_id} ({bytes} bytes, {count} files)"));
                        }
                    } else {
                        details.push(format!("would reclaim unreferenced archive {archive_id} ({bytes} bytes, {count} files)"));
                    }
                }
            }
        }
        let disk_after = ulvo_adapters::get_disk_free_bytes(vp).ok();
        Ok(PackageCachePruneReport {
            schema_version: 1,
            vault_packages_dir: uv_cache.to_string_lossy().into_owned(),
            unreferenced_archives_found: unreferenced_found,
            unreferenced_archives_reclaimed: unreferenced_reclaimed,
            physical_bytes_reclaimed: physical_reclaimed,
            volume_free_bytes_delta: match (disk_before, disk_after) {
                (Some(b), Some(a)) => Some(a as i64 - b as i64),
                _ => None,
            },
            is_dry_run: dry_run,
            details,
        })
    }

    pub fn cache_gc(&self, max_gb: Option<f64>, dry_run: bool) -> Result<PackageCacheGcReport, String> {
        let vp = &self.vault_root;
        let uv_cache = vp.join("packages").join("python").join("uv-cache");
        let (bytes_before, _) = ulvo_adapters::calculate_physical_dir_size(&uv_cache);
        let disk_before = ulvo_adapters::get_disk_free_bytes(vp).ok();
        let budget_bytes = max_gb.map(|gb| (gb * 1_073_741_824.0) as u64);
        let fail_closed = || -> PackageCacheGcReport {
            let disk_after = ulvo_adapters::get_disk_free_bytes(vp).ok();
            PackageCacheGcReport {
                schema_version: 1,
                vault_packages_dir: uv_cache.to_string_lossy().into_owned(),
                target_budget_bytes: budget_bytes,
                bytes_before,
                bytes_after: bytes_before,
                physical_bytes_reclaimed: 0,
                volume_free_bytes_delta: match (disk_before, disk_after) {
                    (Some(b), Some(a)) => Some(a as i64 - b as i64),
                    _ => None,
                },
                is_dry_run: dry_run,
                reclaimed_packages: Vec::new(),
            }
        };

        match self.has_active_vault_acquisition_or_lease() {
            Ok(false) => {}
            Ok(true) | Err(_) => return Ok(fail_closed()),
        }
        let Ok(policy) = self.load_budget_policy_strict() else { return Ok(fail_closed()); };
        let Ok(required_pkgs) = self.collect_registered_project_required_packages() else { return Ok(fail_closed()); };

        let mut reclaimed_packages = Vec::new();
        let mut physical_reclaimed = 0u64;
        if let Some(budget) = budget_bytes {
            if bytes_before > budget {
                let excess = bytes_before - budget;
                let archive_dir = uv_cache.join("archive-v0");
                if archive_dir.is_dir() && ulvo_adapters::reject_links(&archive_dir).is_ok() {
                    if let Ok(entries) = std::fs::read_dir(&archive_dir) {
                        let mut candidates = Vec::new();
                        for entry in entries.flatten() {
                            let ep = entry.path();
                            if !ep.is_dir() || ulvo_adapters::reject_links(&ep).is_err() { continue; }
                            if Self::is_base_venv_template_archive(&ep) || Self::archive_has_active_hardlink(&ep) { continue; }
                            let archive_id = entry.file_name().to_string_lossy().into_owned();
                            let identity = Self::extract_archive_package_identity(&ep);
                            if Self::is_archive_pinned(&ep, &archive_id, identity.as_ref(), &policy) { continue; }
                            let Some((ref pkg_name, _)) = identity else { continue; };
                            if required_pkgs.contains(pkg_name) { continue; }
                            let mtime = entry.metadata().ok().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
                            let (bytes, _) = ulvo_adapters::calculate_physical_dir_size(&ep);
                            candidates.push((ep, archive_id, bytes, mtime));
                        }
                        candidates.sort_by_key(|c| c.3);
                        for (path, name, bytes, _) in candidates {
                            if physical_reclaimed >= excess { break; }
                            if !dry_run {
                                if std::fs::remove_dir_all(&path).is_ok() {
                                    physical_reclaimed += bytes;
                                    reclaimed_packages.push(name);
                                }
                            } else {
                                physical_reclaimed += bytes;
                                reclaimed_packages.push(name);
                            }
                        }
                    }
                }
            }
        } else {
            let prune_rep = self.cache_prune(dry_run)?;
            physical_reclaimed = prune_rep.physical_bytes_reclaimed;
            reclaimed_packages = prune_rep.details;
        }
        let bytes_after = if !dry_run { ulvo_adapters::calculate_physical_dir_size(&uv_cache).0 } else { bytes_before.saturating_sub(physical_reclaimed) };
        let disk_after = ulvo_adapters::get_disk_free_bytes(vp).ok();
        Ok(PackageCacheGcReport {
            schema_version: 1,
            vault_packages_dir: uv_cache.to_string_lossy().into_owned(),
            target_budget_bytes: budget_bytes,
            bytes_before,
            bytes_after,
            physical_bytes_reclaimed: physical_reclaimed,
            volume_free_bytes_delta: match (disk_before, disk_after) {
                (Some(b), Some(a)) => Some(a as i64 - b as i64),
                _ => None,
            },
            is_dry_run: dry_run,
            reclaimed_packages,
        })
    }

    /// Authoritative shared execution entrypoint for both CLI and in-process AgentIPC.
    /// Returns (RunExecutionResult, optional NativeExecutionReceipt, bounded_stdout, bounded_stderr)
    /// without launching an external `ulvo.exe` subprocess or scraping stdout for JSON.
    pub fn validate_agent_execution_id(exec_id: &str) -> Result<(), String> {
        if exec_id.is_empty()
            || exec_id.len() > 128
            || !exec_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(format!("INVALID_EXECUTION_ID: '{exec_id}'"));
        }
        Ok(())
    }

    pub fn run_structured_for_agent(
        &self,
        path: &Path,
        command_args: &[String],
        session_id: Option<&str>,
        execution_id: Option<&str>,
        mode: ulvo_core::ExecutionMode,
        cancel_flag: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(RunExecutionResult, Option<NativeExecutionReceipt>), String> {
        static RECEIPT_NONCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        if let Some(eid) = execution_id {
            Self::validate_agent_execution_id(eid)?;
        }
        let receipt_dir = self.vault_root.join("scratch").join("agent_receipts");
        ulvo_adapters::reject_links(&self.vault_root)?;
        let _ = std::fs::create_dir_all(&receipt_dir);
        ulvo_adapters::reject_links(&receipt_dir)?;
        let seq = RECEIPT_NONCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let rf = receipt_dir.join(format!("agent_{}_{}.receipt.json", std::process::id(), seq));
        if rf.exists() { let _ = std::fs::remove_file(&rf); }
        let res = self.run_structured_with_cancel(
            path, command_args, false, session_id, Some(&rf), execution_id, mode, cancel_flag,
        );
        let receipt_res: Result<NativeExecutionReceipt, String> = if rf.is_file() {
            ulvo_adapters::reject_links(&rf)?;
            let raw = std::fs::read_to_string(&rf)
                .map_err(|e| format!("MALFORMED_RECEIPT: failed reading authoritative receipt: {e}"));
            let _ = std::fs::remove_file(&rf);
            let rec: NativeExecutionReceipt = serde_json::from_str(&raw?)
                .map_err(|e| format!("MALFORMED_RECEIPT: invalid authoritative receipt JSON: {e}"))?;
            if let Some(expected_eid) = execution_id {
                if rec.execution_id.as_deref() != Some(expected_eid) {
                    return Err(format!("MISMATCHED_RECEIPT_EXECUTION_ID: expected {expected_eid}, got {:?}", rec.execution_id));
                }
            }
            Ok(rec)
        } else {
            Err("MISSING_AUTHORITATIVE_RECEIPT: execution completed without authoritative receipt".to_string())
        };
        let run_res = res?;
        let receipt = receipt_res?;
        if receipt.schema_version != NATIVE_EXECUTION_RECEIPT_SCHEMA && receipt.schema_version != "1.0" {
            return Err(format!("UNSUPPORTED_RECEIPT_SCHEMA: {}", receipt.schema_version));
        }
        if let Some(expected_sid) = session_id {
            if receipt.session_id != expected_sid {
                return Err(format!("MISMATCHED_RECEIPT_SESSION_ID: expected {expected_sid}, got {}", receipt.session_id));
            }
        }
        if receipt.native_exit_code != run_res.exit_code {
            return Err(format!("RECEIPT_EXIT_CODE_MISMATCH: run={}, receipt={}", run_res.exit_code, receipt.native_exit_code));
        }
        if receipt.cleanup_verdict != run_res.cleanup_verdict {
            return Err(format!("RECEIPT_CLEANUP_MISMATCH: run={:?}, receipt={:?}", run_res.cleanup_verdict, receipt.cleanup_verdict));
        }
        Ok((run_res, Some(receipt)))
    }

    pub fn load_budget_policy_strict(&self) -> Result<ulvo_core::StorageBudgetPolicy, String> {
        let cfg_path = self.vault_root.join("config").join("storage_budget.json");
        if !cfg_path.exists() {
            return Ok(ulvo_core::StorageBudgetPolicy::default());
        }
        ulvo_adapters::reject_links(&cfg_path)?;
        let raw = std::fs::read_to_string(&cfg_path)
            .map_err(|e| format!("INVALID_BUDGET_POLICY: unreadable {}: {e}", cfg_path.display()))?;
        let pol: ulvo_core::StorageBudgetPolicy = serde_json::from_str(&raw)
            .map_err(|e| format!("INVALID_BUDGET_POLICY: malformed {}: {e}", cfg_path.display()))?;
        if pol.schema_version != 1
            || !pol.logical_warn_gb.is_finite() || pol.logical_warn_gb < 0.0
            || !pol.logical_pressure_gb.is_finite() || pol.logical_pressure_gb < 0.0
            || pol.logical_warn_gb > pol.logical_pressure_gb
            || !pol.min_free_c_gb.is_finite() || pol.min_free_c_gb < 0.0
            || !pol.min_free_e_gb.is_finite() || pol.min_free_e_gb < 0.0
            || !pol.max_temp_allocation_gb.is_finite() || pol.max_temp_allocation_gb < 0.0
        {
            return Err("INVALID_BUDGET_POLICY: invalid schema_version, non-finite, negative, or inverted thresholds".to_string());
        }
        Ok(pol)
    }

    pub fn load_budget_policy(&self) -> ulvo_core::StorageBudgetPolicy {
        self.load_budget_policy_strict().unwrap_or_default()
    }

    pub fn acquire_capacity_reservation(
        &self,
        estimated_bytes: u64,
        exact_bytes_known: bool,
        breakdown: &str,
    ) -> Result<(ulvo_core::PreMaterializationEstimate, CapacityReservationGuard), String> {
        static RES_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let policy = self.load_budget_policy_strict()?;
        let lock_path = self.vault_root.join(".ulvo_capacity_admission.lock");
        let ledger_path = self.vault_root.join(".ulvo_capacity_reservations.json");
        let _adm_lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_path, 5000)?;

        // Load and prune dead-PID abandoned reservations
        let mut entries: Vec<CapacityReservationEntry> = match std::fs::read_to_string(&ledger_path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        entries.retain(|e| ulvo_adapters::check_process_liveness(e.pid, e.pid_creation_time).blocks_reclamation());
        let active_reserved: u64 = entries.iter().fold(0u64, |acc, e| acc.saturating_add(e.estimated_bytes));
        let combined_temp = active_reserved.saturating_add(estimated_bytes);

        let max_temp_bytes = (policy.max_temp_allocation_gb * 1_073_741_824.0) as u64;
        if max_temp_bytes > 0 && combined_temp > max_temp_bytes {
            return Err(format!(
                "BLOCKED_CAPACITY: Combined concurrent temporary allocation ({combined_temp} bytes = {active_reserved} reserved + {estimated_bytes} requested) exceeds max_temp_allocation_gb ({max_temp_bytes} bytes) for {breakdown}"
            ));
        }
        let soft_target_bytes = (policy.min_free_e_gb.max(0.0) * 1_073_741_824.0) as u64;
        let hard_reserve: u64 = policy.hard_min_free_bytes.unwrap_or(524_288_000);
        let required_free = hard_reserve.saturating_add(combined_temp);
        let mut free_now = ulvo_adapters::get_disk_free_bytes(&self.vault_root)
            .map_err(|e| format!("UNKNOWN_CAPACITY: unable to measure free space on vault volume: {e}"))?;
        if free_now < required_free || free_now < soft_target_bytes.saturating_add(combined_temp) {
            let _ = self.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::StoragePressure, false);
            free_now = ulvo_adapters::get_disk_free_bytes(&self.vault_root)
                .map_err(|e| format!("UNKNOWN_CAPACITY: unable to re-measure free space on vault volume: {e}"))?;
        }
        if free_now < required_free {
            return Err(format!(
                "BLOCKED_CAPACITY: Insufficient free space on vault volume ({free_now} bytes free, need >= {required_free} bytes including {active_reserved} bytes reserved for {breakdown})"
            ));
        }

        let pid = std::process::id();
        let res_id = format!("res_{}_{}", pid, RES_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        entries.push(CapacityReservationEntry {
            reservation_id: res_id.clone(),
            pid,
            pid_creation_time: ulvo_adapters::get_process_creation_time(pid),
            estimated_bytes,
        });
        if let Ok(bytes) = serde_json::to_vec(&entries) {
            let _ = ulvo_adapters::write_atomic(&ledger_path, &bytes);
        }
        let guard = CapacityReservationGuard {
            lock_path,
            ledger_path,
            reservation_id: res_id,
        };
        Ok((
            ulvo_core::PreMaterializationEstimate {
                estimated_bytes, exact_bytes_known, safety_reserve_bytes: hard_reserve,
                required_free_bytes: required_free, available_free_bytes: free_now,
                breakdown: breakdown.to_string(),
            },
            guard,
        ))
    }

    pub fn pre_materialization_storage_guard(
        &self,
        estimated_bytes: u64,
        exact_bytes_known: bool,
        breakdown: &str,
    ) -> Result<ulvo_core::PreMaterializationEstimate, String> {
        let (est, _guard) = self.acquire_capacity_reservation(estimated_bytes, exact_bytes_known, breakdown)?;
        Ok(est)
    }

    pub fn run_automatic_maintenance(
        &self,
        trigger: ulvo_core::MaintenanceTrigger,
        dry_run: bool,
    ) -> Result<ulvo_core::MaintenanceReport, String> {
        let started = std::time::Instant::now();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let policy = self.load_budget_policy_strict()?;
        let free_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();

        let lock_path = self.vault_root.join(".ulvo_maintenance.lock");
        let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_path, 5000)?;

        let stamp_path = self.vault_root.join(".ulvo_maintenance_last.json");
        let routine = matches!(
            trigger,
            ulvo_core::MaintenanceTrigger::Periodic
                | ulvo_core::MaintenanceTrigger::SessionCreate
                | ulvo_core::MaintenanceTrigger::SessionComplete
        );
        if routine && !dry_run {
            if let Ok(raw) = std::fs::read_to_string(&stamp_path) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let last_ts = v.get("last_unix").and_then(|x| x.as_u64()).unwrap_or(0);
                    if now.saturating_sub(last_ts) < 30 {
                        return Ok(ulvo_core::MaintenanceReport {
                            schema_version: 1,
                            trigger,
                            dry_run,
                            throttled: true,
                            started_at_unix: now,
                            duration_ms: started.elapsed().as_millis() as u64,
                            reclaimed_sessions: 0,
                            reclaimed_incomplete: 0,
                            reclaimed_cold_entries: 0,
                            reclaimed_build_contexts: 0,
                            pruned_receipts: 0,
                            physical_bytes_reclaimed: 0,
                            logical_bytes_reclaimed: 0,
                            vault_free_bytes_before: free_before,
                            vault_free_bytes_after: free_before,
                            budget_conflict: None,
                            decisions: Vec::new(),
                        });
                    }
                }
            }
        }

        let mut decisions = Vec::new();
        let mut reclaimed_sessions = 0usize;
        let mut reclaimed_incomplete = 0usize;
        let reclaimed_cold_entries = 0usize;
        let mut reclaimed_build_contexts = 0usize;
        let mut pruned_receipts = 0usize;
        let mut phys_reclaimed = 0u64;
        let mut log_reclaimed = 0u64;

        if let Ok(sessions) = self.session_list() {
            for sess in sessions {
                if sess.status == SessionStatus::Active {
                    let idle_secs = now.saturating_sub(sess.updated_at_unix);
                    let allow_abandoned_active = (matches!(trigger, ulvo_core::MaintenanceTrigger::StoragePressure) && idle_secs > 300) || idle_secs > 3600;
                    if !allow_abandoned_active {
                        decisions.push(ulvo_core::MaintenanceDecisionRecord {
                            path: sess.materialized_path,
                            retention_class: ulvo_core::RetentionClass::ActiveLeased,
                            action: "retained".to_string(),
                            reason: "explicit_active_session".to_string(),
                            physical_bytes: 0,
                            logical_bytes: 0,
                        });
                        continue;
                    }
                    // For abandoned Active sessions, session_close still checks env/.ulvo_lease.json and refuses if live leases exist.
                }
                let owner_live = ulvo_adapters::check_process_liveness(
                    sess.owner_pid,
                    sess.owner_pid_creation_time,
                );
                if owner_live.blocks_reclamation() {
                    decisions.push(ulvo_core::MaintenanceDecisionRecord {
                        path: sess.materialized_path,
                        retention_class: ulvo_core::RetentionClass::ActiveLeased,
                        action: "retained".to_string(),
                        reason: "active_owner_pid".to_string(),
                        physical_bytes: 0,
                        logical_bytes: 0,
                    });
                    continue;
                }
                let is_incomplete = sess.status == SessionStatus::Materializing;
                if dry_run {
                    if is_incomplete {
                        reclaimed_incomplete += 1;
                    } else {
                        reclaimed_sessions += 1;
                    }
                } else if let Ok(rep) = self.session_close(&sess.session_id) {
                    if matches!(rep.cleanup_verdict, CleanupVerdict::ReclaimedSuccess) {
                        if is_incomplete {
                            reclaimed_incomplete += 1;
                        } else {
                            reclaimed_sessions += 1;
                        }
                    }
                }
            }
        }

        let builds_dir = self.vault_root.join("scratch").join("builds");
        if builds_dir.is_dir() && ulvo_adapters::reject_links(&builds_dir).is_ok() {
            if let Ok(entries) = std::fs::read_dir(&builds_dir) {
                for entry in entries.flatten() {
                    let bp = entry.path();
                    if !bp.is_dir() || ulvo_adapters::reject_links(&bp).is_err() {
                        continue;
                    }
                    let own_file = bp.join(".ulvo_build_ownership.json");
                    let Ok(raw) = std::fs::read_to_string(&own_file) else { continue; };
                    let Ok(own) = serde_json::from_str::<ulvo_core::BuildOwnershipRecord>(&raw) else { continue; };
                    if own.sentinel != "ULVO_BUILD_OWNED" || own.pinned || !own.required_outputs_preserved {
                        continue;
                    }
                    if ulvo_adapters::check_process_liveness(own.owner_pid, None).blocks_reclamation() {
                        continue;
                    }
                    let (b_phys, b_log, _) = ulvo_adapters::calculate_directory_sizes(&bp);
                    if dry_run || ulvo_adapters::safe_reclaim_environment_hierarchy(&bp, &builds_dir).is_ok() {
                        reclaimed_build_contexts += 1;
                        phys_reclaimed += b_phys;
                        log_reclaimed += b_log;
                    }
                }
            }
        }

        let under_pressure = free_before
            .map(|f| (f as f64) < policy.min_free_e_gb * 1_073_741_824.0)
            .unwrap_or(false)
            || matches!(trigger, ulvo_core::MaintenanceTrigger::StoragePressure);
        if under_pressure {
            // Safe automatic maintenance boundary: disposable sessions, incomplete materializations,
            // build contexts, and expired receipts are reclaimed automatically, while destructive
            // automatic canonical package eviction is disabled by default to preserve offline
            // reconstruction and transitive dependencies.
            decisions.push(ulvo_core::MaintenanceDecisionRecord {
                path: self.vault_root.join("packages").to_string_lossy().into_owned(),
                retention_class: ulvo_core::RetentionClass::RequiredCanonical,
                action: "retained".to_string(),
                reason: "automatic_canonical_eviction_disabled_by_default".to_string(),
                physical_bytes: 0,
                logical_bytes: 0,
            });
        }

        let receipts_dir = self.vault_root.join("receipts");
        if receipts_dir.is_dir() && policy.max_receipt_files > 0 {
            if let Ok(entries) = std::fs::read_dir(&receipts_dir) {
                let mut files: Vec<(PathBuf, SystemTime)> = entries
                    .flatten()
                    .filter(|e| e.path().is_file())
                    .map(|e| {
                        let mt = e.metadata().ok().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
                        (e.path(), mt)
                    })
                    .collect();
                if files.len() > policy.max_receipt_files {
                    files.sort_by_key(|x| x.1);
                    let excess = files.len() - policy.max_receipt_files;
                    for (fp, _) in files.into_iter().take(excess) {
                        if dry_run || std::fs::remove_file(&fp).is_ok() {
                            pruned_receipts += 1;
                        }
                    }
                }
            }
        }

        if !dry_run {
            let _ = ulvo_adapters::write_atomic(
                &stamp_path,
                serde_json::json!({ "last_unix": now, "trigger": trigger }).to_string().as_bytes(),
            );
        }

        let free_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let budget_conflict = free_after.and_then(|f| {
            let min_bytes = (policy.min_free_e_gb * 1_073_741_824.0) as u64;
            if f < min_bytes {
                Some(format!(
                    "Volume free space ({f} bytes) remains below policy reserve ({min_bytes} bytes) after safe reclamation; required canonical resources preserved."
                ))
            } else {
                None
            }
        });

        Ok(ulvo_core::MaintenanceReport {
            schema_version: 1,
            trigger,
            dry_run,
            throttled: false,
            started_at_unix: now,
            duration_ms: started.elapsed().as_millis() as u64,
            reclaimed_sessions,
            reclaimed_incomplete,
            reclaimed_cold_entries,
            reclaimed_build_contexts,
            pruned_receipts,
            physical_bytes_reclaimed: phys_reclaimed,
            logical_bytes_reclaimed: log_reclaimed,
            vault_free_bytes_before: free_before,
            vault_free_bytes_after: free_after,
            budget_conflict,
            decisions,
        })
    }

    pub fn detect_host_gpu() -> Option<HostGpuInfo> {
        let executable = ulvo_adapters::trusted_nvidia_smi()?;
        // First extract runtime CUDA version from full nvidia-smi banner if available
        let mut runtime_cuda = None;
        if let Ok(full_out) = std::process::Command::new(&executable).output() {
            if full_out.status.success() {
                let text = String::from_utf8_lossy(&full_out.stdout);
                for line in text.lines() {
                    if line.contains("CUDA Version:") {
                        if let Some(pos) = line.find("CUDA Version:") {
                            let part = &line[pos + "CUDA Version:".len()..];
                            let cuda_val = part.split_whitespace().next().unwrap_or("").trim_matches('|').trim();
                            if !cuda_val.is_empty() {
                                runtime_cuda = Some(cuda_val.to_string());
                                break;
                            }
                        }
                    }
                }
            }
        }

        let out = std::process::Command::new(&executable)
            .arg("--query-gpu=name,driver_version,memory.total,compute_cap")
            .arg("--format=csv,noheader,nounits")
            .output()
            .ok()?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            let line = s.lines().next()?;
            let parts: Vec<&str> = line.split(',').map(|p| p.trim()).collect();
            if parts.len() >= 4 {
                let name = parts[0].to_string();
                let driver = parts[1].to_string();
                let vram = parts[2].parse().unwrap_or(0);
                let cc = format!("sm_{}", parts[3].replace('.', ""));

                let parsed_driver = ulvo_core::NvidiaDriverVersion::parse_with_runtime_cuda(&driver, runtime_cuda.as_deref());
                let (max_cuda, source_str) = match parsed_driver {
                    Some(d) => (d.max_cuda_support, format!("{:?}", d.compatibility_source)),
                    None => (runtime_cuda, "Unknown".to_string()),
                };

                return Some(HostGpuInfo {
                    name,
                    driver_version: driver,
                    vram_mib: vram,
                    compute_capability: cc,
                    max_cuda_version: max_cuda,
                    cuda_source: source_str,
                });
            }
        }
        None
    }

    pub fn link_shared_packages(&self, env_path: &Path, project_root: &Path) -> Result<(), String> {
        let env_site_packages = env_path.join("Lib").join("site-packages");
        std::fs::create_dir_all(&env_site_packages).map_err(|e| e.to_string())?;

        let shared_store = self.uv.vault_paths().shared_packages_dir.clone();
        std::fs::create_dir_all(&shared_store).map_err(|e| e.to_string())?;

        // 1. Inspect target Python ABI tag
        let python_exe = env_path.join("Scripts").join("python.exe");
        let target_py_tag = if python_exe.is_file() {
            if let Ok(out) = std::process::Command::new(&python_exe).arg("-V").output() {
                let s = String::from_utf8_lossy(&out.stdout);
                let ver_str = s.trim().strip_prefix("Python ").unwrap_or(s.trim());
                let parts: Vec<&str> = ver_str.split('.').collect();
                if parts.len() >= 2 {
                    format!("cp{}{}", parts[0], parts[1])
                } else {
                    "cp311".to_string()
                }
            } else {
                "cp311".to_string()
            }
        } else {
            "cp311".to_string()
        };

        let host_gpu = Self::detect_host_gpu();

        // 2. Verified transactional seeding from candidate project if available
        let local_candidate_site = project_root.join(".venv").join("Lib").join("site-packages");
        if local_candidate_site.is_dir() {
            Self::seed_verified_gpu_packages(&local_candidate_site, &shared_store, &target_py_tag, host_gpu.as_ref())?;
        }

        // 3. Verified transactional linking into target environment site-packages
        Self::link_verified_gpu_packages(&shared_store, &env_site_packages, &target_py_tag, host_gpu.as_ref())?;

        Ok(())
    }

    fn seed_verified_gpu_packages(
        source_site: &Path,
        shared_store: &Path,
        target_py_tag: &str,
        host_gpu: Option<&HostGpuInfo>,
    ) -> Result<(), String> {
        let packages_to_check = ["torch", "torchvision", "torchaudio"];
        for pkg in &packages_to_check {
            let pkg_dir = source_site.join(pkg);
            if !pkg_dir.is_dir() {
                continue;
            }

            // Find matching .dist-info
            let dist_info = Self::find_dist_info(source_site, pkg);
            if let Some(dist_dir) = dist_info {
                Self::verify_and_copy_distribution(
                    &pkg_dir,
                    &dist_dir,
                    shared_store,
                    target_py_tag,
                    host_gpu,
                )?;
            }
        }
        Ok(())
    }

    fn link_verified_gpu_packages(
        shared_store: &Path,
        target_site: &Path,
        target_py_tag: &str,
        _host_gpu: Option<&HostGpuInfo>,
    ) -> Result<(), String> {
        if !shared_store.is_dir() {
            return Ok(());
        }

        if let Ok(entries) = std::fs::read_dir(shared_store) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();

                // Skip hidden entries and cache
                if name.starts_with('.') || name == "__pycache__" {
                    continue;
                }

                // Handle single-file modules (e.g. typing_extensions.py, six.py)
                if path.is_file() {
                    let target_dest = target_site.join(&name);
                    let _ = std::fs::copy(&path, &target_dest);
                    continue;
                }

                if !path.is_dir() {
                    continue;
                }

                // If this is a dist-info directory, verify its wheel tags before copying
                if name.ends_with(".dist-info") {
                    let wheel_file = path.join("WHEEL");
                    if wheel_file.is_file() {
                        let content = std::fs::read_to_string(&wheel_file).unwrap_or_default();
                        let is_compat = content.lines().any(|l| {
                            let lower = l.to_lowercase();
                            lower.starts_with("tag:") && (lower.contains("py3-none-any") || lower.contains(target_py_tag))
                        });
                        if !is_compat {
                            continue; // Skip incompatible Python ABI distributions
                        }
                    }
                }

                let target_dest = target_site.join(&name);
                Self::copy_tree_isolated(&path, &target_dest)
                    .map_err(|e| format!("failed to materialize isolated copy of shared package '{name}': {e}"))?;
            }
        }

        Ok(())
    }

    fn copy_tree_isolated(src: &Path, dst: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let from = entry.path();
            let to = dst.join(entry.file_name());
            let ft = entry.file_type().map_err(|e| e.to_string())?;
            if ft.is_dir() {
                Self::copy_tree_isolated(&from, &to)?;
            } else if ft.is_file() {
                std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn find_dist_info(site_packages: &Path, pkg_name: &str) -> Option<PathBuf> {
        let prefix = format!("{}-", pkg_name.replace('-', "_"));
        let alt_prefix = format!("{}-", pkg_name);
        if let Ok(entries) = std::fs::read_dir(site_packages) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".dist-info") && (name.starts_with(&prefix) || name.starts_with(&alt_prefix)) {
                    return Some(entry.path());
                }
            }
        }
        None
    }

    fn verify_and_copy_distribution(
        pkg_dir: &Path,
        dist_info_dir: &Path,
        shared_store: &Path,
        target_py_tag: &str,
        host_gpu: Option<&HostGpuInfo>,
    ) -> Result<(), String> {
        // Read WHEEL metadata
        let wheel_file = dist_info_dir.join("WHEEL");
        if !wheel_file.is_file() {
            return Err(format!("corrupted package distribution in '{}': missing WHEEL metadata", dist_info_dir.display()));
        }
        let wheel_content = std::fs::read_to_string(&wheel_file).map_err(|e| e.to_string())?;

        let tag_matches = wheel_content.lines().any(|line| {
            let lower = line.to_lowercase();
            lower.starts_with("tag:") && (lower.contains("py3-none-any") || lower.contains(target_py_tag))
        });

        if !tag_matches {
            return Err(format!(
                "ABI_MISMATCH: Package in '{}' does not match target Python tag '{}'",
                dist_info_dir.display(), target_py_tag
            ));
        }

        // Verify CUDA compatibility if GPU required
        let metadata_file = dist_info_dir.join("METADATA");
        if metadata_file.is_file() {
            let meta_content = std::fs::read_to_string(&metadata_file).unwrap_or_default();
            for line in meta_content.lines() {
                if line.starts_with("Version:") {
                    let ver = line["Version:".len()..].trim();
                    if let Some(pos) = ver.find("+cu") {
                        let cu_ver = &ver[pos + 1..];
                        if let Some(gpu) = host_gpu {
                            if let Some(ref max_cu) = gpu.max_cuda_version {
                                // e.g. cu124 requires max_cu >= 12.4
                                let cu_num = cu_ver.strip_prefix("cu").unwrap_or(cu_ver);
                                let max_num = max_cu.replace('.', "");
                                if cu_num.len() >= 3 && max_num.len() >= 3 {
                                    if cu_num > &max_num[..cu_num.len()] {
                                        return Err(format!(
                                            "CUDA_INCOMPATIBLE: Package requires CUDA {} but host driver only supports up to CUDA {}",
                                            cu_ver, max_cu
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Transactional publication: Copy into staging directory first, then publish
        let staging_parent = shared_store.join(".staging");
        std::fs::create_dir_all(&staging_parent).map_err(|e| e.to_string())?;

        let pkg_name = pkg_dir.file_name().unwrap_or_default();
        let dist_name = dist_info_dir.file_name().unwrap_or_default();

        let stage_pkg = staging_parent.join(format!("{}_{}", pkg_name.to_string_lossy(), std::process::id()));
        let stage_dist = staging_parent.join(format!("{}_{}", dist_name.to_string_lossy(), std::process::id()));

        ulvo_adapters::hardlink_or_copy_tree(pkg_dir, &stage_pkg)
            .map_err(|e| format!("failed to stage package '{:?}': {e}", pkg_name))?;
        ulvo_adapters::hardlink_or_copy_tree(dist_info_dir, &stage_dist)
            .map_err(|e| format!("failed to stage metadata '{:?}': {e}", dist_name))?;

        let final_pkg = shared_store.join(pkg_name);
        let final_dist = shared_store.join(dist_name);

        if !final_pkg.exists() {
            let _ = std::fs::rename(&stage_pkg, &final_pkg);
        } else {
            let _ = std::fs::remove_dir_all(&stage_pkg);
        }

        if !final_dist.exists() {
            let _ = std::fs::rename(&stage_dist, &final_dist);
        } else {
            let _ = std::fs::remove_dir_all(&stage_dist);
        }

        Ok(())
    }

    /// Counts live or conservatively unknown recorded leases without walking
    /// package payloads. Status telemetry must not perform a storage audit.
    pub fn active_leased_environment_count(&self) -> Result<usize, String> {
        let root = self.vault_root.join("environments/python");
        if !root.exists() { return Ok(0); }
        ulvo_adapters::reject_links(&root)?;
        let entries = std::fs::read_dir(&root).map_err(|e| e.to_string())?;
        let mut count = 0;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if ulvo_adapters::is_reparse_point(&path) || !path.is_dir() { continue; }
            let lease = path.join(".ulvo_lease.json");
            ulvo_adapters::reject_links(&lease)?;
            if lease.is_file() {
                let content = ulvo_adapters::bounded_read(&lease)?;
                let mut lease: EnvironmentLease = serde_json::from_str(&content)
                    .map_err(|e| format!("cannot inspect lease metadata: {e}"))?;
                self.clean_dead_processes(&mut lease);
                if !lease.active_pids.is_empty() || !lease.leased_processes.is_empty() { count += 1; }
            }
        }
        Ok(count)
    }

    pub fn audit_vault_environments(&self) -> Result<VaultEnvironmentsAuditReport, String> {
        let envs_dir = self.uv.vault_paths().environments_dir.clone();
        if !envs_dir.is_dir() {
            return Ok(VaultEnvironmentsAuditReport {
                schema_version: 1,
                vault_environments_dir: envs_dir.to_string_lossy().into_owned(),
                total_environments: 0,
                active_environments: 0,
                reclaimable_environments: 0,
                aborted_environments: 0,
                unknown_environments: 0,
                total_logical_bytes: 0,
                total_physical_bytes: 0,
                items: Vec::new(),
            });
        }

        let mut items = Vec::new();
        let mut active_count = 0;
        let mut reclaimable_count = 0;
        let mut aborted_count = 0;
        let mut unknown_count = 0;
        let mut total_logical = 0u64;
        let mut total_physical = 0u64;

        if let Ok(entries) = std::fs::read_dir(&envs_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                if !name.starts_with("env_") {
                    unknown_count += 1;
                    continue;
                }

                let ownership_file = path.join(".ulvo_ownership.json");
                let lease_file = path.join(".ulvo_lease.json");
                let (phys_bytes, logical_bytes, file_count) = ulvo_adapters::calculate_directory_sizes(&path);
                total_physical += phys_bytes;
                total_logical += logical_bytes;

                if ownership_file.is_file() {
                    let mut is_quiescent = true;
                    let mut active_pids = Vec::new();
                    let mut state = EnvironmentLifecycleState::Reclaimable;
                    let mut proj_path = None;
                    let mut spec_hash = None;

                    let mut own_ok = false;
                    if let Ok(c) = std::fs::read_to_string(&ownership_file) {
                        if let Ok(rec) = serde_json::from_str::<EnvironmentOwnershipRecord>(&c) {
                            if rec.sentinel == ulvo_core::EPHEMERAL_OWNERSHIP_SENTINEL {
                                proj_path = Some(rec.project_canonical_path);
                                spec_hash = Some(rec.specification_hash);
                                own_ok = true;
                            }
                        }
                    }
                    if !own_ok {
                        is_quiescent = false;
                        state = EnvironmentLifecycleState::Failed;
                    }
                    if is_quiescent && lease_file.is_file() {
                        match std::fs::read_to_string(&lease_file).ok().and_then(|c| serde_json::from_str::<EnvironmentLease>(&c).ok()) {
                            Some(mut lease) => {
                                self.clean_dead_processes(&mut lease);
                                is_quiescent = lease.leased_processes.is_empty() && lease.active_pids.is_empty();
                                active_pids = lease.active_pids.clone();
                                state = if !is_quiescent { EnvironmentLifecycleState::Executing } else { EnvironmentLifecycleState::Reclaimable };
                            }
                            None => {
                                is_quiescent = false;
                                state = EnvironmentLifecycleState::Failed;
                            }
                        }
                    }

                    // Check active system processes referencing environment path
                    if is_quiescent {
                        let sys_pids = ulvo_adapters::check_active_processes_for_env(&path)?;
                        if !sys_pids.is_empty() {
                            is_quiescent = false;
                            active_pids = sys_pids;
                            state = EnvironmentLifecycleState::Executing;
                        }
                    }

                    let can_reclaim = is_quiescent;
                    if can_reclaim {
                        reclaimable_count += 1;
                    } else {
                        active_count += 1;
                    }

                    items.push(VaultEnvironmentAuditItem {
                        environment_id: name,
                        environment_path: path.to_string_lossy().into_owned(),
                        project_path: proj_path,
                        specification_hash: spec_hash,
                        state,
                        is_materialized: true,
                        is_quiescent,
                        can_reclaim,
                        is_aborted_materialization: false,
                        active_pids,
                        logical_bytes,
                        physical_bytes: phys_bytes,
                        file_count,
                    });
                } else {
                    // Check for aborted materialization
                    let has_cfg = path.join("pyvenv.cfg").is_file();
                    let has_lock = path.join(".ulvo_lease.lock").is_file();
                    let has_scripts = path.join("Scripts").join("python.exe").is_file();

                    if has_cfg || has_lock || has_scripts {
                        let active_pids = ulvo_adapters::check_active_processes_for_env(&path)?;
                        let is_quiescent = active_pids.is_empty();
                        if is_quiescent {
                            aborted_count += 1;
                        } else {
                            active_count += 1;
                        }

                        items.push(VaultEnvironmentAuditItem {
                            environment_id: name,
                            environment_path: path.to_string_lossy().into_owned(),
                            project_path: None,
                            specification_hash: None,
                            state: EnvironmentLifecycleState::Failed,
                            is_materialized: false,
                            is_quiescent,
                            can_reclaim: is_quiescent,
                            is_aborted_materialization: true,
                            active_pids,
                            logical_bytes,
                            physical_bytes: phys_bytes,
                            file_count,
                        });
                    } else {
                        unknown_count += 1;
                    }
                }
            }
        }

        let total_environments = items.len();

        Ok(VaultEnvironmentsAuditReport {
            schema_version: 1,
            vault_environments_dir: envs_dir.to_string_lossy().into_owned(),
            total_environments,
            active_environments: active_count,
            reclaimable_environments: reclaimable_count,
            aborted_environments: aborted_count,
            unknown_environments: unknown_count,
            total_logical_bytes: total_logical,
            total_physical_bytes: total_physical,
            items,
        })
    }

    pub fn reclaim_aborted_materialization(&self, env_path: &Path) -> Result<u64, String> {
        let envs_dir = &self.uv.vault_paths().environments_dir;
        let canon_envs_dir = envs_dir.canonicalize()
            .map_err(|e| format!("failed canonicalizing vault environments directory: {e}"))?;
        let canon_env = env_path.canonicalize()
            .map_err(|e| format!("failed canonicalizing environment path: {e}"))?;

        if !canon_env.starts_with(&canon_envs_dir) || canon_env == canon_envs_dir {
            return Err("refusing to delete environment outside vault environments directory".into());
        }

        if is_reparse_point(env_path) {
            return Err(format!("refusing to delete reparse point: {}", env_path.display()));
        }

        let name = env_path.file_name().unwrap_or_default().to_string_lossy().to_string();
        if !name.starts_with("env_") {
            return Err(format!("refusing to delete unrecognized directory: {name}"));
        }

        // Verify no active processes referencing this path
        let active = ulvo_adapters::check_active_processes_for_env(env_path)
            .map_err(|e| format!("cannot inspect active processes for {}: {e}", env_path.display()))?;
        if !active.is_empty() {
            return Err(format!("refusing to delete aborted environment: {} active process(es) running (PIDs: {:?})", active.len(), active));
        }

        let lock_file = env_path.join(".ulvo_lease.lock");
        let (phys_bytes, _) = ulvo_adapters::calculate_physical_dir_size(env_path);

        if lock_file.is_file() {
            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 5000)
                .map_err(|e| format!("cannot acquire lock for aborted materialization {}: {e}", env_path.display()))?;
        }

        ulvo_adapters::safe_reclaim_environment_hierarchy(env_path, envs_dir)?;
        Ok(phys_bytes)
    }

    pub fn reclaim_all_inactive_environments(&self, dry_run: bool) -> Result<VaultEnvironmentsGcReport, String> {
        let audit = self.audit_vault_environments()?;
        let envs_dir = self.uv.vault_paths().environments_dir.clone();
        let disk_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();

        let mut reclaimed_items = Vec::new();
        let mut physical_bytes_reclaimed = 0u64;
        let mut reclaimed_count = 0;
        let mut blocked_active_count = audit.active_environments;
        let preserved_unknown_count = audit.unknown_environments;

        for item in &audit.items {
            if !item.can_reclaim {
                continue;
            }

            let env_path = PathBuf::from(&item.environment_path);
            if dry_run {
                reclaimed_count += 1;
                physical_bytes_reclaimed += item.physical_bytes;
                reclaimed_items.push(EnvironmentReclaimReport {
                    schema_version: 1,
                    project_path: item.project_path.clone().unwrap_or_else(|| "unknown".into()),
                    environment_id: item.environment_id.clone(),
                    environment_path: item.environment_path.clone(),
                    reclaimed: true,
                    bytes_reclaimed: item.physical_bytes,
                    physical_bytes_reclaimed: item.physical_bytes,
                    volume_free_bytes_delta: None,
                    file_count_reclaimed: item.file_count,
                    message: format!("[DRY RUN] Would reclaim {} physical bytes across {} files", item.physical_bytes, item.file_count),
                });
            } else {
                let rec_res = if item.is_aborted_materialization {
                    self.reclaim_aborted_materialization(&env_path)
                } else {
                    self.reclaim_internal(&env_path).map(|_| item.physical_bytes)
                };

                match rec_res {
                    Ok(freed) => {
                        reclaimed_count += 1;
                        physical_bytes_reclaimed += freed;
                        reclaimed_items.push(EnvironmentReclaimReport {
                            schema_version: 1,
                            project_path: item.project_path.clone().unwrap_or_else(|| "unknown".into()),
                            environment_id: item.environment_id.clone(),
                            environment_path: item.environment_path.clone(),
                            reclaimed: true,
                            bytes_reclaimed: freed,
                            physical_bytes_reclaimed: freed,
                            volume_free_bytes_delta: None,
                            file_count_reclaimed: item.file_count,
                            message: format!("Successfully reclaimed {} physical bytes across {} files", freed, item.file_count),
                        });
                    }
                    Err(e) => {
                        blocked_active_count += 1;
                        reclaimed_items.push(EnvironmentReclaimReport {
                            schema_version: 1,
                            project_path: item.project_path.clone().unwrap_or_else(|| "unknown".into()),
                            environment_id: item.environment_id.clone(),
                            environment_path: item.environment_path.clone(),
                            reclaimed: false,
                            bytes_reclaimed: 0,
                            physical_bytes_reclaimed: 0,
                            volume_free_bytes_delta: None,
                            file_count_reclaimed: 0,
                            message: format!("Reclamation blocked: {e}"),
                        });
                    }
                }
            }
        }

        let disk_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let volume_free_delta = match (disk_before, disk_after) {
            (Some(b), Some(a)) => Some(a as i64 - b as i64),
            _ => None,
        };

        Ok(VaultEnvironmentsGcReport {
            schema_version: 1,
            vault_environments_dir: envs_dir.to_string_lossy().into_owned(),
            total_scanned: audit.total_environments,
            reclaimed_count,
            blocked_active_count,
            preserved_unknown_count,
            physical_bytes_reclaimed,
            volume_free_bytes_delta: volume_free_delta,
            reclaimed_items,
        })
    }


    /// Deterministically computes the canonical SHA-256 `plan_id` for a `ReclamationPreviewPlan`.
    /// Covers schema_version, kind, normalized vault_root, max_gb, and every sorted candidate.
    pub fn compute_preview_plan_id(plan: &ulvo_core::lifecycle::ReclamationPreviewPlan) -> String {
        let mut canonical = String::new();
        let kind_str = match plan.kind {
            ulvo_core::lifecycle::ReclamationPlanKind::Environments => "environments",
            ulvo_core::lifecycle::ReclamationPlanKind::CachePrune => "cache_prune",
            ulvo_core::lifecycle::ReclamationPlanKind::CacheGc => "cache_gc",
        };
        let norm_vault = plan.vault_root.trim().replace('\\', "/").to_ascii_lowercase();
        let max_gb_bits = plan.max_gb.map(|v| v.to_bits()).unwrap_or(0);
        canonical.push_str(&format!(
            "schema={};kind={};vault={};max_gb_bits={};",
            plan.schema_version, kind_str, norm_vault, max_gb_bits
        ));
        for c in &plan.candidates {
            canonical.push_str(&format!(
                "id={}|path={}|kind={}|class={}|bytes={}|files={}|proj={}|spec={}|aborted={};",
                c.resource_id.trim(),
                c.resource_path.trim().replace('\\', "/").to_ascii_lowercase(),
                c.resource_kind.trim(),
                c.retention_class.trim(),
                c.physical_bytes,
                c.file_count,
                c.expected_project_path.as_deref().unwrap_or("").trim(),
                c.expected_specification_hash.as_deref().unwrap_or("").trim(),
                c.is_aborted_materialization,
            ));
        }
        ulvo_adapters::sha256_hex(canonical.as_bytes())
    }

    fn reclamation_plans_dir(&self) -> PathBuf {
        self.vault_root.join("receipts").join("reclamation-plans")
    }

    fn validate_plan_id_hex(plan_id: &str) -> Result<(), String> {
        let trimmed = plan_id.trim();
        if trimmed.len() != 64 || !trimmed.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(format!("invalid reclamation plan_id '{}': must be 64 lowercase hex characters", plan_id));
        }
        Ok(())
    }

    /// Generates an immutable, deterministic, read-only reclamation preview plan and persists it
    /// under `<vault_root>/receipts/reclamation-plans/<plan_id>.json`. Never mutates target resources.
    pub fn preview_reclamation_plan(
        &self,
        kind: ulvo_core::lifecycle::ReclamationPlanKind,
        max_gb: Option<f64>,
    ) -> Result<ulvo_core::lifecycle::ReclamationPreviewPlan, String> {
        use ulvo_core::lifecycle::{ReclamationPlanCandidate, ReclamationPlanKind, ReclamationPreviewPlan};
        let now_unix = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let ttl_secs: u64 = 900;

        let mut candidates: Vec<ReclamationPlanCandidate> = Vec::new();
        let mut blocked_or_protected_count: usize = 0;
        let mut notes: Vec<String> = Vec::new();

        match kind {
            ReclamationPlanKind::Environments => {
                let audit = self.audit_vault_environments()?;
                blocked_or_protected_count = audit.active_environments + audit.unknown_environments;
                for item in &audit.items {
                    if !item.can_reclaim {
                        continue;
                    }
                    let env_path = PathBuf::from(&item.environment_path);
                    if env_path.join(".ulvo_pinned").exists() {
                        blocked_or_protected_count += 1;
                        notes.push(format!("protected pinned environment skipped: {}", item.environment_id));
                        continue;
                    }
                    let mut exp_proj = item.project_path.clone();
                    let mut exp_spec = None;
                    let ownership_file = env_path.join(".ulvo_ownership.json");
                    if ownership_file.is_file() {
                        if let Ok(raw) = std::fs::read_to_string(&ownership_file) {
                            if let Ok(rec) = serde_json::from_str::<EnvironmentOwnershipRecord>(&raw) {
                                exp_proj = Some(rec.project_canonical_path);
                                exp_spec = Some(rec.specification_hash);
                            }
                        }
                    }
                    candidates.push(ReclamationPlanCandidate {
                        resource_id: item.environment_id.clone(),
                        resource_path: item.environment_path.clone(),
                        resource_kind: "environment".to_string(),
                        retention_class: if item.is_aborted_materialization {
                            "IncompleteAcquisition".to_string()
                        } else {
                            "DisposableExecution".to_string()
                        },
                        physical_bytes: item.physical_bytes,
                        file_count: item.file_count,
                        expected_project_path: exp_proj,
                        expected_specification_hash: exp_spec,
                        is_aborted_materialization: item.is_aborted_materialization,
                    });
                }
                candidates.sort_by(|a, b| a.resource_id.cmp(&b.resource_id).then_with(|| a.resource_path.cmp(&b.resource_path)));
            }
            ReclamationPlanKind::CachePrune | ReclamationPlanKind::CacheGc => {
                let uv_cache = self.vault_root.join("packages").join("python").join("uv-cache");
                let (bytes_before, _) = ulvo_adapters::calculate_physical_dir_size(&uv_cache);
                let budget_bytes = if matches!(kind, ReclamationPlanKind::CacheGc) {
                    max_gb.map(|gb| (gb * 1_073_741_824.0) as u64)
                } else {
                    None
                };

                match self.has_active_vault_acquisition_or_lease() {
                    Ok(true) => {
                        blocked_or_protected_count += 1;
                        notes.push("active acquisition or live lease detected: cache reclamation blocked".into());
                    }
                    Err(e) => {
                        blocked_or_protected_count += 1;
                        notes.push(format!("fail-closed cache preview aborted: {e}"));
                    }
                    Ok(false) => {
                        let policy_res = self.load_budget_policy_strict();
                        let req_res = self.collect_registered_project_required_packages();
                        match (policy_res, req_res) {
                            (Ok(policy), Ok(required_pkgs)) => {
                                let archive_dir = uv_cache.join("archive-v0");
                                if archive_dir.is_dir() && ulvo_adapters::reject_links(&archive_dir).is_ok() {
                                    let mut raw_cands = Vec::new();
                                    if let Ok(entries) = std::fs::read_dir(&archive_dir) {
                                        for entry in entries.flatten() {
                                            let ep = entry.path();
                                            if !ep.is_dir() || ulvo_adapters::reject_links(&ep).is_err() || is_reparse_point(&ep) {
                                                blocked_or_protected_count += 1;
                                                continue;
                                            }
                                            if Self::is_base_venv_template_archive(&ep) || Self::archive_has_active_hardlink(&ep) {
                                                blocked_or_protected_count += 1;
                                                continue;
                                            }
                                            let archive_id = entry.file_name().to_string_lossy().into_owned();
                                            let identity = Self::extract_archive_package_identity(&ep);
                                            if Self::is_archive_pinned(&ep, &archive_id, identity.as_ref(), &policy) {
                                                blocked_or_protected_count += 1;
                                                continue;
                                            }
                                            let Some((ref pkg_name, _)) = identity else {
                                                blocked_or_protected_count += 1;
                                                continue;
                                            };
                                            if required_pkgs.contains(pkg_name) {
                                                blocked_or_protected_count += 1;
                                                continue;
                                            }
                                            let mtime = entry.metadata().ok().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
                                            let (bytes, files) = ulvo_adapters::calculate_physical_dir_size(&ep);
                                            raw_cands.push((ep, archive_id, bytes, files, mtime));
                                        }
                                    }
                                    raw_cands.sort_by(|a, b| a.4.cmp(&b.4).then_with(|| a.1.cmp(&b.1)));
                                    let mut selected_bytes = 0u64;
                                    let excess = budget_bytes.map(|b| bytes_before.saturating_sub(b));
                                    for (ep, archive_id, bytes, files, _) in raw_cands {
                                        if let Some(ex) = excess {
                                            if ex == 0 || selected_bytes >= ex {
                                                break;
                                            }
                                        }
                                        selected_bytes += bytes;
                                        candidates.push(ReclamationPlanCandidate {
                                            resource_id: archive_id,
                                            resource_path: ep.to_string_lossy().into_owned(),
                                            resource_kind: "cache_archive".to_string(),
                                            retention_class: "ReusableCold".to_string(),
                                            physical_bytes: bytes,
                                            file_count: files,
                                            expected_project_path: None,
                                            expected_specification_hash: None,
                                            is_aborted_materialization: false,
                                        });
                                    }
                                }
                                candidates.sort_by(|a, b| a.resource_id.cmp(&b.resource_id).then_with(|| a.resource_path.cmp(&b.resource_path)));
                            }
                            (Err(e), _) | (_, Err(e)) => {
                                blocked_or_protected_count += 1;
                                notes.push(format!("fail-closed cache preview aborted: {e}"));
                            }
                        }
                    }
                }
            }
        }

        let total_reclaimable_bytes: u64 = candidates.iter().map(|c| c.physical_bytes).sum();
        let total_candidates = candidates.len();
        let mut plan = ReclamationPreviewPlan {
            schema_version: 1,
            plan_id: String::new(),
            kind,
            vault_root: self.vault_root.to_string_lossy().into_owned(),
            created_at_unix: now_unix,
            expires_at_unix: now_unix.saturating_add(ttl_secs),
            max_gb,
            total_candidates,
            total_reclaimable_bytes,
            candidates,
            blocked_or_protected_count,
            notes,
        };
        plan.plan_id = Self::compute_preview_plan_id(&plan);

        let plans_dir = self.reclamation_plans_dir();
        std::fs::create_dir_all(&plans_dir)
            .map_err(|e| format!("failed to create reclamation plans directory: {e}"))?;
        ulvo_adapters::reject_links(&plans_dir)?;
        let plan_file = plans_dir.join(format!("{}.json", plan.plan_id));
        ulvo_adapters::reject_links(&plan_file)?;
        // If an older consumed marker existed for the exact same deterministic plan_id (e.g. a brand-new preview after a previous identical dry state),
        // only allow persisting if not already consumed, OR keep consumed marker immutable until vault state changes.
        let consumed_file = plans_dir.join(format!("{}.consumed", plan.plan_id));
        if consumed_file.exists() {
            let _ = std::fs::remove_file(&consumed_file);
        }
        let serialized = serde_json::to_string_pretty(&plan)
            .map_err(|e| format!("failed to serialize reclamation preview plan: {e}"))?;
        ulvo_adapters::write_atomic(&plan_file, serialized.as_bytes())?;
        Ok(plan)
    }

    /// Fail-closed, plan-bound reclamation apply.
    /// Executes ONLY the exact candidates in the verified preview plan identified by `plan_id`.
    /// Never re-scans for newly created resources. Revalidates containment, reparse points,
    /// ownership, leases, and pins immediately before each mutation.
    pub fn apply_reclamation_plan(
        &self,
        plan_id: &str,
        expected_kind: Option<ulvo_core::lifecycle::ReclamationPlanKind>,
    ) -> Result<ulvo_core::lifecycle::ReclamationApplyReceipt, String> {
        use ulvo_core::lifecycle::{
            ReclamationApplyReceipt, ReclamationPlanKind, ReclamationPreviewPlan,
            ReclamationTargetOutcomeStatus, ReclamationTargetReceipt,
        };
        let plan_id = plan_id.trim();
        Self::validate_plan_id_hex(plan_id)?;

        let plans_dir = self.reclamation_plans_dir();
        let consumed_file = plans_dir.join(format!("{plan_id}.consumed"));
        if consumed_file.exists() {
            return Err(format!(
                "reclamation plan_id '{plan_id}' has already been applied (replay refused)"
            ));
        }
        let plan_file = plans_dir.join(format!("{plan_id}.json"));
        if !plan_file.is_file() {
            return Err(format!(
                "unknown or missing reclamation plan_id '{plan_id}': generate a preview first"
            ));
        }
        ulvo_adapters::reject_links(&plans_dir)?;
        ulvo_adapters::reject_links(&plan_file)?;

        let raw = std::fs::read_to_string(&plan_file)
            .map_err(|e| format!("failed to read reclamation plan '{plan_id}': {e}"))?;
        let plan: ReclamationPreviewPlan = serde_json::from_str(&raw)
            .map_err(|e| format!("corrupted reclamation plan '{plan_id}': {e}"))?;

        if plan.schema_version != 1 {
            return Err(format!("unsupported reclamation plan schema_version {}", plan.schema_version));
        }
        let computed = Self::compute_preview_plan_id(&plan);
        if plan.plan_id != plan_id || computed != plan_id {
            return Err(format!(
                "reclamation plan_id integrity check failed: requested '{plan_id}', declared '{}', computed '{computed}' (plan tampered or modified)",
                plan.plan_id
            ));
        }
        if let Some(exp_k) = expected_kind {
            if plan.kind != exp_k {
                return Err(format!(
                    "reclamation plan kind mismatch: expected {:?}, plan is {:?}",
                    exp_k, plan.kind
                ));
            }
        }
        if !ulvo_core::canonical_paths_equal(&plan.vault_root, &self.vault_root.to_string_lossy()) {
            return Err(format!(
                "reclamation plan vault_root mismatch: plan targets '{}' but active vault is '{}'",
                plan.vault_root,
                self.vault_root.display()
            ));
        }

        let now_unix = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if plan.expires_at_unix > plan.created_at_unix.saturating_add(900) {
            return Err("reclamation plan expiration exceeds maximum TTL (tampered plan refused)".into());
        }
        if now_unix > plan.expires_at_unix {
            return Err(format!(
                "reclamation plan '{plan_id}' is stale/expired (expired_at={}, now={}): generate a fresh preview",
                plan.expires_at_unix, now_unix
            ));
        }

        // Single-use consumption marker written BEFORE mutations so replays fail closed
        ulvo_adapters::write_atomic(&consumed_file, format!("consumed_at={now_unix}\n").as_bytes())?;

        let disk_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let mut results: Vec<ReclamationTargetReceipt> = Vec::with_capacity(plan.candidates.len());
        let mut reclaimed_count = 0usize;
        let mut skipped_or_blocked_count = 0usize;
        let mut physical_bytes_reclaimed = 0u64;

        match plan.kind {
            ReclamationPlanKind::Environments => {
                let envs_dir = &self.uv.vault_paths().environments_dir;
                let canon_envs_dir = envs_dir
                    .canonicalize()
                    .map_err(|e| format!("failed canonicalizing vault environments directory: {e}"))?;

                for cand in &plan.candidates {
                    let env_path = PathBuf::from(&cand.resource_path);
                    // Check symlink/reparse point BEFORE exists() so broken junctions/symlinks are caught too
                    if is_reparse_point(&env_path) || ulvo_adapters::reject_links(&env_path).is_err() {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "refusing symlink/junction/reparse point".into(),
                        });
                        continue;
                    }
                    if !env_path.exists() {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::SkippedMissing,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "target no longer exists".into(),
                        });
                        continue;
                    }
                    let Ok(canon_env) = env_path.canonicalize() else {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "failed to canonicalize target path".into(),
                        });
                        continue;
                    };
                    let dir_name = env_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !canon_env.starts_with(&canon_envs_dir) || canon_env == canon_envs_dir || dir_name != cand.resource_id {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "target outside vault environments boundary or id mismatch".into(),
                        });
                        continue;
                    }
                    if env_path.join(".ulvo_pinned").exists() {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedProtected,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "environment became pinned/protected after preview".into(),
                        });
                        continue;
                    }

                    if !cand.is_aborted_materialization {
                        // Revalidate ownership record
                        let ownership_file = env_path.join(".ulvo_ownership.json");
                        let ownership_ok = std::fs::read_to_string(&ownership_file)
                            .ok()
                            .and_then(|s| serde_json::from_str::<EnvironmentOwnershipRecord>(&s).ok())
                            .map(|rec| {
                                rec.sentinel == ulvo_core::EPHEMERAL_OWNERSHIP_SENTINEL
                                    && rec.schema_version == 1
                                    && ulvo_core::canonical_paths_equal(&rec.vault_root, &self.vault_root.to_string_lossy())
                                    && rec.environment_id == cand.resource_id
                                    && cand.expected_specification_hash.as_ref().map(|h| h == &rec.specification_hash).unwrap_or(true)
                            })
                            .unwrap_or(false);
                        if !ownership_ok {
                            skipped_or_blocked_count += 1;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::BlockedOwnershipMismatch,
                                bytes_reclaimed: 0,
                                file_count_reclaimed: 0,
                                reason: "ownership record missing or modified after preview".into(),
                            });
                            continue;
                        }

                        // Revalidate lease lock & live process check immediately before mutation
                        let lock_file = env_path.join(".ulvo_lease.lock");
                        let lease_check = (|| -> Result<(), String> {
                            let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 2000)?;
                            let lease_file = env_path.join(".ulvo_lease.json");
                            if !lease_file.is_file() {
                                return Err("missing .ulvo_lease.json".into());
                            }
                            let lcontent = std::fs::read_to_string(&lease_file)
                                .map_err(|e| format!("cannot read lease file: {e}"))?;
                            let mut lease = serde_json::from_str::<EnvironmentLease>(&lcontent)
                                .map_err(|e| format!("corrupted lease file: {e}"))?;
                            self.clean_dead_processes(&mut lease);
                            if !lease.leased_processes.is_empty() || !lease.active_pids.is_empty() {
                                return Err("environment became actively leased after preview".into());
                            }
                            Ok(())
                        })();
                        if let Err(reason) = lease_check {
                            skipped_or_blocked_count += 1;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::BlockedActive,
                                bytes_reclaimed: 0,
                                file_count_reclaimed: 0,
                                reason,
                            });
                            continue;
                        }
                    }

                    let (live_bytes, live_files) = ulvo_adapters::calculate_physical_dir_size(&env_path);
                    let rec_res = if cand.is_aborted_materialization {
                        self.reclaim_aborted_materialization(&env_path)
                    } else {
                        self.reclaim_internal(&env_path).map(|_| live_bytes)
                    };
                    match rec_res {
                        Ok(freed) => {
                            reclaimed_count += 1;
                            physical_bytes_reclaimed += freed;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::Reclaimed,
                                bytes_reclaimed: freed,
                                file_count_reclaimed: live_files,
                                reason: "reclaimed under verified plan_id".into(),
                            });
                        }
                        Err(e) => {
                            skipped_or_blocked_count += 1;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::Failed,
                                bytes_reclaimed: 0,
                                file_count_reclaimed: 0,
                                reason: format!("reclamation failed: {e}"),
                            });
                        }
                    }
                }
            }
            ReclamationPlanKind::CachePrune | ReclamationPlanKind::CacheGc => {
                let uv_cache = self.vault_root.join("packages").join("python").join("uv-cache");
                let archive_dir = uv_cache.join("archive-v0");
                let canon_archive_dir = archive_dir.canonicalize().ok();

                let global_active = self.has_active_vault_acquisition_or_lease();
                let policy_res = self.load_budget_policy_strict();
                let req_res = self.collect_registered_project_required_packages();

                for cand in &plan.candidates {
                    if !matches!(global_active, Ok(false)) {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedActive,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "active vault acquisition or live lease detected before cache deletion".into(),
                        });
                        continue;
                    }
                    let (Ok(ref policy), Ok(ref required_pkgs)) = (&policy_res, &req_res) else {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedProtected,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "fail-closed policy or project registry check failed".into(),
                        });
                        continue;
                    };

                    let ep = PathBuf::from(&cand.resource_path);
                    if is_reparse_point(&ep) || ulvo_adapters::reject_links(&ep).is_err() {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "refusing symlink/junction/reparse point".into(),
                        });
                        continue;
                    }
                    if !ep.exists() {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::SkippedMissing,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "cache archive no longer exists".into(),
                        });
                        continue;
                    }
                    let Some(ref canon_root) = canon_archive_dir else {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "archive root missing or non-canonical".into(),
                        });
                        continue;
                    };
                    let Ok(canon_ep) = ep.canonicalize() else {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "failed to canonicalize archive path".into(),
                        });
                        continue;
                    };
                    let dir_name = ep.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !canon_ep.starts_with(canon_root) || canon_ep == *canon_root || dir_name != cand.resource_id {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "cache archive outside vault archive-v0 boundary or id mismatch".into(),
                        });
                        continue;
                    }
                    if Self::is_base_venv_template_archive(&ep) || Self::archive_has_active_hardlink(&ep) {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedActive,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "cache archive acquired active hardlink or template protection after preview".into(),
                        });
                        continue;
                    }
                    let identity = Self::extract_archive_package_identity(&ep);
                    if Self::is_archive_pinned(&ep, &cand.resource_id, identity.as_ref(), policy) {
                        skipped_or_blocked_count += 1;
                        results.push(ReclamationTargetReceipt {
                            resource_id: cand.resource_id.clone(),
                            resource_path: cand.resource_path.clone(),
                            status: ReclamationTargetOutcomeStatus::BlockedProtected,
                            bytes_reclaimed: 0,
                            file_count_reclaimed: 0,
                            reason: "cache archive became pinned/protected after preview".into(),
                        });
                        continue;
                    }
                    if let Some((ref pkg_name, _)) = identity {
                        if required_pkgs.contains(pkg_name) {
                            skipped_or_blocked_count += 1;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::BlockedProtected,
                                bytes_reclaimed: 0,
                                file_count_reclaimed: 0,
                                reason: format!("package '{pkg_name}' became required by a registered project after preview"),
                            });
                            continue;
                        }
                    }

                    let (live_bytes, live_files) = ulvo_adapters::calculate_physical_dir_size(&ep);
                    match std::fs::remove_dir_all(&ep) {
                        Ok(()) => {
                            reclaimed_count += 1;
                            physical_bytes_reclaimed += live_bytes;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::Reclaimed,
                                bytes_reclaimed: live_bytes,
                                file_count_reclaimed: live_files,
                                reason: "reclaimed cache archive under verified plan_id".into(),
                            });
                        }
                        Err(e) => {
                            skipped_or_blocked_count += 1;
                            results.push(ReclamationTargetReceipt {
                                resource_id: cand.resource_id.clone(),
                                resource_path: cand.resource_path.clone(),
                                status: ReclamationTargetOutcomeStatus::Failed,
                                bytes_reclaimed: 0,
                                file_count_reclaimed: 0,
                                reason: format!("failed to remove archive: {e}"),
                            });
                        }
                    }
                }
            }
        }

        let disk_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let volume_free_bytes_delta = match (disk_before, disk_after) {
            (Some(b), Some(a)) => Some(a as i64 - b as i64),
            _ => None,
        };

        let receipts_dir = self.vault_root.join("receipts");
        let dir_ok = std::fs::create_dir_all(&receipts_dir).is_ok();
        let receipt_file = receipts_dir.join(format!("reclamation-receipt-{plan_id}.json"));

        let mut receipt = ReclamationApplyReceipt {
            schema_version: 1,
            plan_id: plan_id.to_string(),
            kind: plan.kind,
            vault_root: self.vault_root.to_string_lossy().into_owned(),
            applied_at_unix: now_unix,
            approved_candidate_count: plan.candidates.len(),
            reclaimed_count,
            skipped_or_blocked_count,
            physical_bytes_reclaimed,
            volume_free_bytes_delta,
            results,
            receipt_path: None,
        };

        if dir_ok && ulvo_adapters::reject_links(&receipt_file).is_ok() {
            let mut to_persist = receipt.clone();
            to_persist.receipt_path = Some(receipt_file.to_string_lossy().into_owned());
            if let Ok(json) = serde_json::to_string_pretty(&to_persist) {
                if ulvo_adapters::write_atomic(&receipt_file, json.as_bytes()).is_ok() && receipt_file.is_file() {
                    receipt.receipt_path = Some(receipt_file.to_string_lossy().into_owned());
                }
            }
        }
        Ok(receipt)
    }

    /// Deterministically computes the canonical SHA-256 plan binding ID for an
    /// approved reclamation plan. Any modification to vault_root, created_at_unix,
    /// schema_version, or approved_targets invalidates the plan_id.
    pub fn compute_reclamation_plan_id(plan: &ApprovedReclamationPlan) -> String {
        let mut canonical = String::new();
        canonical.push_str(&format!(
            "schema={};vault={};created={};approver={};scope={};",
            plan.schema_version,
            plan.vault_root.trim(),
            plan.created_at_unix,
            plan.approved_by.as_deref().unwrap_or("").trim(),
            plan.approval_scope.as_deref().unwrap_or("").trim(),
        ));
        for t in &plan.approved_targets {
            canonical.push_str(&format!(
                "id={}|path={}|proj={}|spec={};",
                t.environment_id.trim(),
                t.environment_path.trim(),
                t.expected_project_path.as_deref().unwrap_or("").trim(),
                t.expected_specification_hash.as_deref().unwrap_or("").trim(),
            ));
        }
        ulvo_adapters::sha256_hex(canonical.as_bytes())
    }

    /// Fail-closed, plan-bound reclamation pipeline for approved legacy environments.
    ///
    /// Guarantees:
    /// 1. Strict SHA-256 plan_id verification and vault_root binding before touching disk.
    /// 2. Rejects duplicate targets.
    /// 3. For every target, enforces vault boundary, reparse-point rejection, ownership record
    ///    validation (sentinel, schema, vault_root, environment_id, optional project & spec hash),
    ///    `.ulvo_lease.lock` coordination, mandatory `.ulvo_lease.json` presence & schema,
    ///    and fail-closed `ProcessLiveness` (`Alive | Unknown` blocks reclamation).
    /// 4. Uses native allocated-byte measurement (`calculate_directory_sizes`) and
    ///    `safe_reclaim_environment_hierarchy`.
    /// 5. Persists a complete per-resource `PlanReclamationJournal` under `<vault_root>/receipts/`.
    pub fn reclaim_approved_plan(
        &self,
        plan_path: &Path,
        dry_run: bool,
    ) -> Result<PlanReclamationJournal, String> {
        let raw = std::fs::read_to_string(plan_path)
            .map_err(|e| format!("failed to read reclamation plan {}: {e}", plan_path.display()))?;
        let plan: ApprovedReclamationPlan = serde_json::from_str(&raw)
            .map_err(|e| format!("failed to parse reclamation plan {}: {e}", plan_path.display()))?;

        if plan.schema_version != 1 {
            return Err(format!(
                "unsupported reclamation plan schema_version {}: refusing execution",
                plan.schema_version
            ));
        }

        let computed_plan_id = Self::compute_reclamation_plan_id(&plan);
        if plan.plan_id.trim().is_empty() || plan.plan_id.trim() != computed_plan_id {
            return Err(format!(
                "plan_id verification failed: plan declares '{}' but computed '{}' — refusing execution",
                plan.plan_id, computed_plan_id
            ));
        }

        if !dry_run {
            let approver_ok = plan.approved_by.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
            let scope_ok = plan.approval_scope.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
            if !approver_ok || !scope_ok {
                return Err(
                    "reclamation apply requires explicit non-empty approved_by and approval_scope (a content hash alone is not authorization)".to_string()
                );
            }
        }

        if !ulvo_core::canonical_paths_equal(&plan.vault_root, &self.vault_root.to_string_lossy()) {
            return Err(format!(
                "plan vault_root mismatch: plan targets '{}' but active vault is '{}' — refusing execution",
                plan.vault_root,
                self.vault_root.display()
            ));
        }

        let mut seen_ids = std::collections::HashSet::new();
        for t in &plan.approved_targets {
            if !seen_ids.insert(t.environment_id.clone()) {
                return Err(format!(
                    "duplicate environment_id '{}' in approved plan — refusing execution",
                    t.environment_id
                ));
            }
        }

        let envs_dir = &self.uv.vault_paths().environments_dir;
        let canon_envs_dir = envs_dir
            .canonicalize()
            .map_err(|e| format!("failed canonicalizing vault environments directory: {e}"))?;
        let disk_before = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();

        let mut entries = Vec::with_capacity(plan.approved_targets.len());
        let mut reclaimed_count = 0usize;
        let mut would_reclaim_count = 0usize;
        let mut blocked_count = 0usize;
        let mut skipped_missing_count = 0usize;
        let mut total_allocated = 0u64;
        let mut total_logical = 0u64;
        let mut total_files = 0usize;

        let now_unix = || {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        };

        for target in &plan.approved_targets {
            let started = now_unix();
            let env_path = PathBuf::from(&target.environment_path);

            if !env_path.exists() {
                skipped_missing_count += 1;
                entries.push(PlanReclamationJournalEntry {
                    environment_id: target.environment_id.clone(),
                    environment_path: target.environment_path.clone(),
                    status: PlanReclamationStatus::SkippedMissing,
                    reason: "target environment path does not exist".to_string(),
                    allocated_bytes_reclaimed: 0,
                    logical_bytes_reclaimed: 0,
                    file_count_reclaimed: 0,
                    started_at_unix: started,
                    finished_at_unix: now_unix(),
                });
                continue;
            }

            // Pre-flight fail-closed validation (re-checked under lock)
            let preflight = (|| -> Result<(u64, u64, usize), String> {
                if is_reparse_point(&env_path) {
                    return Err(format!("refusing reparse point: {}", env_path.display()));
                }
                let canon_env = env_path
                    .canonicalize()
                    .map_err(|e| format!("failed canonicalizing target path: {e}"))?;
                if !canon_env.starts_with(&canon_envs_dir) || canon_env == canon_envs_dir {
                    return Err(format!(
                        "target path outside vault environments directory: {}",
                        env_path.display()
                    ));
                }
                let dir_name = env_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                if dir_name != target.environment_id {
                    return Err(format!(
                        "target directory name '{}' does not match approved environment_id '{}'",
                        dir_name, target.environment_id
                    ));
                }

                // Ownership record validation
                let ownership_file = env_path.join(".ulvo_ownership.json");
                if !ownership_file.is_file() {
                    return Err("missing .ulvo_ownership.json: refusing reclamation".to_string());
                }
                let ocontent = std::fs::read_to_string(&ownership_file)
                    .map_err(|e| format!("cannot read .ulvo_ownership.json: {e}"))?;
                let record = serde_json::from_str::<EnvironmentOwnershipRecord>(&ocontent)
                    .map_err(|e| format!("corrupted .ulvo_ownership.json: {e}"))?;

                if let Some(ref exp_proj) = target.expected_project_path {
                    let exp_p = PathBuf::from(exp_proj);
                    let canon_proj = exp_p.canonicalize().unwrap_or(exp_p);
                    record
                        .validate(
                            &canon_proj.to_string_lossy(),
                            &self.vault_root.to_string_lossy(),
                            &target.environment_id,
                        )
                        .map_err(|e| format!("ownership validation failed: {e}"))?;
                } else {
                    if record.sentinel != ulvo_core::EPHEMERAL_OWNERSHIP_SENTINEL {
                        return Err("ownership sentinel mismatch".to_string());
                    }
                    if record.schema_version != 1 {
                        return Err(format!("unsupported ownership schema {}", record.schema_version));
                    }
                    if !ulvo_core::canonical_paths_equal(
                        &record.vault_root,
                        &self.vault_root.to_string_lossy(),
                    ) {
                        return Err("ownership vault_root mismatch".to_string());
                    }
                    if record.environment_id != target.environment_id {
                        return Err("ownership environment_id mismatch".to_string());
                    }
                    if record.project_canonical_path.trim().is_empty()
                        || record.specification_hash.trim().is_empty()
                    {
                        return Err("ownership metadata incomplete".to_string());
                    }
                }

                if let Some(ref exp_spec) = target.expected_specification_hash {
                    if record.specification_hash != *exp_spec {
                        return Err(format!(
                            "specification_hash mismatch (recorded '{}' != approved '{}')",
                            record.specification_hash, exp_spec
                        ));
                    }
                }

                // Lease lock + mandatory .ulvo_lease.json + fail-closed liveness
                let lock_file = env_path.join(".ulvo_lease.lock");
                {
                    let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&lock_file, 5000)?;
                    let lease_file = env_path.join(".ulvo_lease.json");
                    if !lease_file.is_file() {
                        return Err(format!(
                            "missing mandatory lease file {}: refusing reclamation",
                            lease_file.display()
                        ));
                    }
                    let lcontent = std::fs::read_to_string(&lease_file)
                        .map_err(|e| format!("cannot read lease file: {e}"))?;
                    let mut lease = serde_json::from_str::<EnvironmentLease>(&lcontent)
                        .map_err(|e| format!("corrupted lease metadata: {e}"))?;
                    self.clean_dead_processes(&mut lease);
                    if !lease.leased_processes.is_empty() || !lease.active_pids.is_empty() {
                        let mut pids: Vec<u32> =
                            lease.leased_processes.iter().map(|p| p.pid).collect();
                        for &pid in &lease.active_pids {
                            if !pids.contains(&pid) {
                                pids.push(pid);
                            }
                        }
                        return Err(format!(
                            "active/uncertain leased process(es) block reclamation (PIDs: {:?})",
                            pids
                        ));
                    }
                }

                Ok(ulvo_adapters::calculate_directory_sizes(&env_path))
            })();

            match preflight {
                Err(reason) => {
                    blocked_count += 1;
                    entries.push(PlanReclamationJournalEntry {
                        environment_id: target.environment_id.clone(),
                        environment_path: target.environment_path.clone(),
                        status: PlanReclamationStatus::Blocked,
                        reason,
                        allocated_bytes_reclaimed: 0,
                        logical_bytes_reclaimed: 0,
                        file_count_reclaimed: 0,
                        started_at_unix: started,
                        finished_at_unix: now_unix(),
                    });
                }
                Ok((alloc_b, logic_b, files)) => {
                    if dry_run {
                        would_reclaim_count += 1;
                        total_allocated += alloc_b;
                        total_logical += logic_b;
                        total_files += files;
                        entries.push(PlanReclamationJournalEntry {
                            environment_id: target.environment_id.clone(),
                            environment_path: target.environment_path.clone(),
                            status: PlanReclamationStatus::WouldReclaim,
                            reason: format!(
                                "[DRY RUN] Passed all safety gates; would reclaim {} allocated bytes ({} logical, {} files)",
                                alloc_b, logic_b, files
                            ),
                            allocated_bytes_reclaimed: alloc_b,
                            logical_bytes_reclaimed: logic_b,
                            file_count_reclaimed: files,
                            started_at_unix: started,
                            finished_at_unix: now_unix(),
                        });
                    } else {
                        let exp_proj = target.expected_project_path.as_ref().map(PathBuf::from);
                        match self.reclaim_internal_with_project(&env_path, exp_proj.as_deref()) {
                            Ok(()) => {
                                reclaimed_count += 1;
                                total_allocated += alloc_b;
                                total_logical += logic_b;
                                total_files += files;
                                entries.push(PlanReclamationJournalEntry {
                                    environment_id: target.environment_id.clone(),
                                    environment_path: target.environment_path.clone(),
                                    status: PlanReclamationStatus::Reclaimed,
                                    reason: format!(
                                        "Reclaimed {} allocated bytes ({} logical, {} files)",
                                        alloc_b, logic_b, files
                                    ),
                                    allocated_bytes_reclaimed: alloc_b,
                                    logical_bytes_reclaimed: logic_b,
                                    file_count_reclaimed: files,
                                    started_at_unix: started,
                                    finished_at_unix: now_unix(),
                                });
                            }
                            Err(e) => {
                                blocked_count += 1;
                                entries.push(PlanReclamationJournalEntry {
                                    environment_id: target.environment_id.clone(),
                                    environment_path: target.environment_path.clone(),
                                    status: PlanReclamationStatus::Blocked,
                                    reason: format!("Reclamation blocked during apply: {e}"),
                                    allocated_bytes_reclaimed: 0,
                                    logical_bytes_reclaimed: 0,
                                    file_count_reclaimed: 0,
                                    started_at_unix: started,
                                    finished_at_unix: now_unix(),
                                });
                            }
                        }
                    }
                }
            }
        }

        let disk_after = ulvo_adapters::get_disk_free_bytes(&self.vault_root).ok();
        let volume_free_bytes_delta = match (disk_before, disk_after) {
            (Some(b), Some(a)) => Some(a as i64 - b as i64),
            _ => None,
        };

        let mut journal = PlanReclamationJournal {
            schema_version: 1,
            plan_id: plan.plan_id.clone(),
            computed_plan_id,
            dry_run,
            vault_root: self.vault_root.to_string_lossy().into_owned(),
            total_approved: plan.approved_targets.len(),
            reclaimed_count,
            would_reclaim_count,
            blocked_count,
            skipped_missing_count,
            total_allocated_bytes_reclaimed: total_allocated,
            total_logical_bytes_reclaimed: total_logical,
            total_files_reclaimed: total_files,
            volume_free_bytes_delta,
            entries,
            journal_path: None,
        };

        let receipts_dir = self.vault_root.join("receipts");
        if std::fs::create_dir_all(&receipts_dir).is_ok() {
            let prefix: String = journal.plan_id.chars().take(12).collect();
            let mode_tag = if dry_run { "dryrun" } else { "apply" };
            let jpath = receipts_dir.join(format!(
                "reclaim_plan_{}_{}_{}.json",
                prefix,
                mode_tag,
                now_unix()
            ));
            journal.journal_path = Some(jpath.to_string_lossy().into_owned());
            if let Ok(serialized) = serde_json::to_string_pretty(&journal) {
                let _ = ulvo_adapters::write_atomic(&jpath, serialized.as_bytes());
            }
        }

        Ok(journal)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostGpuInfo {
    pub name: String,
    pub driver_version: String,
    pub vram_mib: u64,
    pub compute_capability: String,
    #[serde(default)]
    pub max_cuda_version: Option<String>,
    #[serde(default)]
    pub cuda_source: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SafeFixture {
        path: PathBuf,
    }

    impl SafeFixture {
        fn new(name: &str) -> Self {
            let pid = std::process::id();
            let ts = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("ulvo_test_{name}_{pid}_{ts}"));
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join(".ulvo_test_sentinel"), format!("pid={pid}\nts={ts}\n")).unwrap();
            Self { path }
        }
    }

    impl Drop for SafeFixture {
        fn drop(&mut self) {
            let sentinel = self.path.join(".ulvo_test_sentinel");
            if let Ok(content) = std::fs::read_to_string(&sentinel) {
                if content.contains(&format!("pid={}", std::process::id())) {
                    let _ = std::fs::remove_dir_all(&self.path);
                }
            }
        }
    }

    #[test]
    fn test_compute_environment_id_deterministic() {
        let vault_root = PathBuf::from(r"E:\Workspace\Active\ULVO\vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let path1 = PathBuf::from(r"C:\projects\my_app");
        let path2 = PathBuf::from(r"C:\projects\my_app");
        assert_eq!(orch.compute_environment_id(&path1), orch.compute_environment_id(&path2));
        assert!(orch.compute_environment_id(&path1).starts_with("env_"));
    }

    #[test]
    fn test_resolve_project_root_rejects_parent_traversal() {
        let vault_root = PathBuf::from(r"E:\Workspace\Active\ULVO\vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let traversal = Path::new("foo/../bar");
        assert!(orch.resolve_project_root(traversal).is_err());
    }

    #[test]
    fn test_reclaim_internal_outside_vault_rejected() {
        let vault_root = PathBuf::from(r"E:\Workspace\Active\ULVO\vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let outside = Path::new(r"C:\Windows\System32");
        assert!(orch.reclaim_internal(outside).is_err());
    }

    #[test]
    fn test_reclaim_internal_missing_ownership_rejected() {
        let fixture = SafeFixture::new("ownership_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let target_env = envs_dir.join("env_test");
        std::fs::create_dir_all(&target_env).unwrap();

        let res = orch.reclaim_internal(&target_env);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("lacking ULVO ownership record"));
    }

    #[test]
    fn test_reclaim_internal_sentinel_mismatch_rejected() {
        let fixture = SafeFixture::new("sentinel_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let target_env = envs_dir.join("env_test");
        std::fs::create_dir_all(&target_env).unwrap();

        let ownership_file = target_env.join(".ulvo_ownership.json");
        std::fs::write(&ownership_file, r#"{"sentinel": "counterfeit"}"#).unwrap();

        let res = orch.reclaim_internal(&target_env);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("sentinel mismatch"));
    }

    #[test]
    fn test_specification_invalidation_on_dependency_change() {
        let fixture = SafeFixture::new("spec_change_test");
        let project_dir = fixture.path.join("my_proj");
        std::fs::create_dir_all(project_dir.join(".ulvo")).unwrap();

        std::fs::write(
            project_dir.join(".ulvo").join("manifest.toml"),
            r#"
schema_version = 1
name = "my_proj"
[runtimes]
python = ">=3.8"
[package_manager]
name = "uv"
requirements = ["requirements.txt"]
"#,
        ).unwrap();

        let req_path = project_dir.join("requirements.txt");
        std::fs::write(&req_path, "fastapi==0.100.0\n").unwrap();

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let manifest = orch.load_manifest(&project_dir).unwrap();

        let (_spec1, hash1) = orch.compute_specification(&project_dir, &manifest, "python.exe").unwrap();

        // Mutate requirements
        std::fs::write(&req_path, "fastapi==0.100.0\npydantic==2.0\n").unwrap();
        let (_spec2, hash2) = orch.compute_specification(&project_dir, &manifest, "python.exe").unwrap();

        assert_ne!(hash1, hash2, "specification hash must change when requirements change!");
    }

    #[test]
    fn test_reclaim_internal_corrupted_lease_rejected() {
        let fixture = SafeFixture::new("corrupt_lease_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root.clone()).unwrap();
        let target_env = envs_dir.join("env_test");
        std::fs::create_dir_all(&target_env).unwrap();

        let ownership_file = target_env.join(".ulvo_ownership.json");
        let record = EnvironmentOwnershipRecord::new(
            "env_test".to_string(),
            fixture.path.to_string_lossy().to_string(),
            vault_root.to_string_lossy().to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(&ownership_file, serde_json::to_string(&record).unwrap()).unwrap();

        // Corrupted lease
        let lease_file = target_env.join(".ulvo_lease.json");
        std::fs::write(&lease_file, "{ malformed json").unwrap();

        let res = orch.reclaim_internal(&target_env);
        assert!(res.is_err(), "must fail closed on corrupted lease metadata");
        assert!(res.unwrap_err().contains("corrupted or malformed lease metadata"));
    }

    #[test]
    fn test_reclaim_internal_mismatched_vault_root_rejected() {
        let fixture = SafeFixture::new("mismatch_vault_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let target_env = envs_dir.join("env_test");
        std::fs::create_dir_all(&target_env).unwrap();

        let ownership_file = target_env.join(".ulvo_ownership.json");
        let record = EnvironmentOwnershipRecord::new(
            "env_test".to_string(),
            fixture.path.to_string_lossy().to_string(),
            r"C:\foreign\vault".to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(&ownership_file, serde_json::to_string(&record).unwrap()).unwrap();

        let res = orch.reclaim_internal(&target_env);
        assert!(res.is_err(), "must reject when ownership vault root does not match");
        assert!(res.unwrap_err().contains("vault root mismatch"));
    }

    #[test]
    fn test_reclaim_internal_mismatched_env_id_rejected() {
        let fixture = SafeFixture::new("mismatch_envid_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root.clone()).unwrap();
        let target_env = envs_dir.join("env_actual_dir");
        std::fs::create_dir_all(&target_env).unwrap();

        let ownership_file = target_env.join(".ulvo_ownership.json");
        let record = EnvironmentOwnershipRecord::new(
            "env_recorded_different".to_string(),
            fixture.path.to_string_lossy().to_string(),
            vault_root.to_string_lossy().to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(&ownership_file, serde_json::to_string(&record).unwrap()).unwrap();

        let res = orch.reclaim_internal(&target_env);
        assert!(res.is_err(), "must reject when recorded environment_id does not match directory");
        assert!(res.unwrap_err().contains("environment_id mismatch"));
    }

    #[test]
    fn test_status_is_strictly_readonly() {
        let fixture = SafeFixture::new("readonly_status_test");
        let project_dir = fixture.path.join("my_proj");
        std::fs::create_dir_all(project_dir.join(".ulvo")).unwrap();
        std::fs::write(
            project_dir.join(".ulvo").join("manifest.toml"),
            r#"
schema_version = 1
name = "my_proj"
[runtimes]
python = ">=3.8"
"#,
        ).unwrap();

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let env_path = orch.environment_path(&project_dir);
        std::fs::create_dir_all(&env_path).unwrap();

        let lease_file = env_path.join(".ulvo_lease.json");
        let dead_pid = 99999999u32;
        let initial_lease = EnvironmentLease {
            lease_id: "test_lease".to_string(),
            environment_id: env_path.file_name().unwrap().to_string_lossy().to_string(),
            project_path: project_dir.to_string_lossy().to_string(),
            environment_path: env_path.to_string_lossy().to_string(),
            state: EnvironmentLifecycleState::Executing,
            active_pids: vec![dead_pid],
            leased_processes: vec![LeasedProcess {
                pid: dead_pid,
                process_creation_time: None,
                owner_token: "test".to_string(),
                registered_at_unix: 1000,
            }],
            created_at_unix: 1000,
            updated_at_unix: 1000,
            lease_timeout_seconds: 300,
            owner_token: "test".to_string(),
            python_version: None,
            specification_hash: None,
        };

        std::fs::write(&lease_file, serde_json::to_string_pretty(&initial_lease).unwrap()).unwrap();
        let bytes_before = std::fs::read(&lease_file).unwrap();

        // Run status check
        let report = orch.status(&project_dir).unwrap();
        assert!(report.leased_processes.is_empty(), "dead process filtered in memory");

        // Verify lease file on disk was NOT mutated
        let bytes_after = std::fs::read(&lease_file).unwrap();
        assert_eq!(bytes_before, bytes_after, "status() must not mutate .ulvo_lease.json on disk");
    }

    #[test]
    fn test_enforce_connector_contract_rejects_missing_manifest() {
        let fixture = SafeFixture::new("connector_missing_test");
        let project_dir = fixture.path.join("empty_proj");
        std::fs::create_dir_all(&project_dir).unwrap();

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();

        let err = orch.enforce_connector_contract(&project_dir).unwrap_err();
        assert!(err.contains("CONNECTOR_CONTRACT_VIOLATION: Missing .ulvo/manifest.toml"));
    }

    #[test]
    fn test_enforce_connector_contract_rejects_prohibited_artifact() {
        let fixture = SafeFixture::new("connector_prohibited_test");
        let project_dir = fixture.path.join("bloated_proj");
        let ulvo_dir = project_dir.join(".ulvo");
        let venv_dir = ulvo_dir.join(".venv");
        std::fs::create_dir_all(&venv_dir).unwrap();

        std::fs::write(
            ulvo_dir.join("manifest.toml"),
            "schema_version = 1\nname = \"bloated_proj\"\n[runtimes]\npython = \">=3.8\"\n",
        ).unwrap();

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();

        let err = orch.enforce_connector_contract(&project_dir).unwrap_err();
        assert!(err.contains("CONNECTOR_CONTRACT_VIOLATION: Prohibited environment artifacts detected"));
    }

    #[test]
    fn test_enforce_connector_contract_rejects_budget_exceeded() {
        let fixture = SafeFixture::new("connector_budget_test");
        let project_dir = fixture.path.join("oversized_proj");
        let ulvo_dir = project_dir.join(".ulvo");
        std::fs::create_dir_all(&ulvo_dir).unwrap();

        std::fs::write(
            ulvo_dir.join("manifest.toml"),
            "schema_version = 1\nname = \"oversized_proj\"\n[runtimes]\npython = \">=3.8\"\n",
        ).unwrap();

        // Write a file that exceeds the 10 MiB maximum budget (11 MiB)
        let big_file = ulvo_dir.join("oversized_dump.dat");
        let chunk = vec![0u8; 1024 * 1024]; // 1 MiB
        let mut f = std::fs::File::create(&big_file).unwrap();
        use std::io::Write;
        for _ in 0..11 {
            f.write_all(&chunk).unwrap();
        }
        f.flush().unwrap();
        drop(f);

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();

        let err = orch.enforce_connector_contract(&project_dir).unwrap_err();
        assert!(err.contains("CONNECTOR_CONTRACT_VIOLATION"));
    }

    #[test]
    fn test_doctor_includes_thin_connector_contract_check() {
        let fixture = SafeFixture::new("doctor_connector_test");
        let project_dir = fixture.path.join("clean_proj");
        let ulvo_dir = project_dir.join(".ulvo");
        std::fs::create_dir_all(&ulvo_dir).unwrap();

        std::fs::write(
            ulvo_dir.join("manifest.toml"),
            "schema_version = 1\nname = \"clean_proj\"\n[runtimes]\npython = \">=3.8\"\n",
        ).unwrap();

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();

        let report = orch.doctor(&project_dir).unwrap();
        assert!(report.checks.iter().any(|c| c.name == "Thin Connector Contract" && c.passed));
        assert!(report.connector.is_some());
        assert!(report.connector.unwrap().is_within_target_budget);
    }

    #[test]
    fn test_multi_ecosystem_native_manifest_fingerprinting() {
        let fixture = SafeFixture::new("multi_eco_fingerprint_test");
        let project_dir = fixture.path.join("poly_proj");
        let ulvo_dir = project_dir.join(".ulvo");
        std::fs::create_dir_all(&ulvo_dir).unwrap();

        std::fs::write(
            ulvo_dir.join("manifest.toml"),
            r#"schema_version = 1
name = "poly_proj"
[runtimes]
python = ">=3.10"
node = ">=20.0"

[python]
manager = "uv"
requirements = ["requirements.txt"]

[node]
manager = "pnpm"
package_json = "package.json"
lockfile = "pnpm-lock.yaml"
"#,
        ).unwrap();

        let pkg_json = project_dir.join("package.json");
        std::fs::write(&pkg_json, r#"{"name": "poly_proj", "dependencies": {"express": "4.18.2"}}"#).unwrap();
        let req_txt = project_dir.join("requirements.txt");
        std::fs::write(&req_txt, "fastapi==0.100.0\n").unwrap();

        let vault_root = fixture.path.join("vault");
        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let manifest = orch.load_manifest(&project_dir).unwrap();

        let (spec1, hash1) = orch.compute_specification(&project_dir, &manifest, "python.exe").unwrap();
        assert!(spec1.dependency_manifests.iter().any(|d| d.relative_path == "package.json"));
        assert!(spec1.dependency_manifests.iter().any(|d| d.relative_path == "requirements.txt"));

        // Mutate package.json (native manifest change)
        std::fs::write(&pkg_json, r#"{"name": "poly_proj", "dependencies": {"express": "4.19.0"}}"#).unwrap();
        let (_spec2, hash2) = orch.compute_specification(&project_dir, &manifest, "python.exe").unwrap();

        assert_ne!(hash1, hash2, "specification hash MUST invalidate when native package.json changes!");
    }

    #[test]
    fn test_vault_environments_audit_empty() {
        let fixture = SafeFixture::new("audit_empty_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let report = orch.audit_vault_environments().unwrap();
        assert_eq!(report.total_environments, 0);
        assert_eq!(report.active_environments, 0);
        assert_eq!(report.reclaimable_environments, 0);
        assert_eq!(report.aborted_environments, 0);
        assert_eq!(report.unknown_environments, 0);
        assert_eq!(report.total_logical_bytes, 0);
        assert_eq!(report.total_physical_bytes, 0);
    }

    #[test]
    fn test_vault_environments_audit_and_prune_classification() {
        let fixture = SafeFixture::new("audit_prune_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root.clone()).unwrap();

        // 1. Inactive owned environment
        let env_inactive = envs_dir.join("env_proj_inactive");
        std::fs::create_dir_all(&env_inactive).unwrap();
        let own_inactive = EnvironmentOwnershipRecord::new(
            "env_proj_inactive".to_string(),
            fixture.path.join("proj1").to_string_lossy().to_string(),
            vault_root.to_string_lossy().to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(env_inactive.join(".ulvo_ownership.json"), serde_json::to_string(&own_inactive).unwrap()).unwrap();
        let lease_inactive = EnvironmentLease {
            lease_id: "lease_1".to_string(),
            environment_id: "env_proj_inactive".to_string(),
            project_path: fixture.path.join("proj1").to_string_lossy().to_string(),
            environment_path: env_inactive.to_string_lossy().to_string(),
            state: EnvironmentLifecycleState::Reclaimable,
            active_pids: vec![],
            leased_processes: vec![],
            created_at_unix: 1000,
            updated_at_unix: 1000,
            lease_timeout_seconds: 300,
            owner_token: "test".to_string(),
            python_version: None,
            specification_hash: None,
        };
        std::fs::write(env_inactive.join(".ulvo_lease.json"), serde_json::to_string(&lease_inactive).unwrap()).unwrap();
        std::fs::write(env_inactive.join("dummy_payload.bin"), vec![0u8; 1024]).unwrap();

        // 2. Active owned environment (leased by current process)
        let env_active = envs_dir.join("env_proj_active");
        std::fs::create_dir_all(&env_active).unwrap();
        let own_active = EnvironmentOwnershipRecord::new(
            "env_proj_active".to_string(),
            fixture.path.join("proj2").to_string_lossy().to_string(),
            vault_root.to_string_lossy().to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(env_active.join(".ulvo_ownership.json"), serde_json::to_string(&own_active).unwrap()).unwrap();
        let my_pid = std::process::id();
        let lease_active = EnvironmentLease {
            lease_id: "lease_2".to_string(),
            environment_id: "env_proj_active".to_string(),
            project_path: fixture.path.join("proj2").to_string_lossy().to_string(),
            environment_path: env_active.to_string_lossy().to_string(),
            state: EnvironmentLifecycleState::Executing,
            active_pids: vec![my_pid],
            leased_processes: vec![LeasedProcess {
                pid: my_pid,
                process_creation_time: ulvo_adapters::get_process_creation_time(my_pid),
                owner_token: format!("pid_{my_pid}"),
                registered_at_unix: 1000,
            }],
            created_at_unix: 1000,
            updated_at_unix: 1000,
            lease_timeout_seconds: 300,
            owner_token: format!("pid_{my_pid}"),
            python_version: None,
            specification_hash: None,
        };
        std::fs::write(env_active.join(".ulvo_lease.json"), serde_json::to_string(&lease_active).unwrap()).unwrap();

        // 3. Aborted materialization
        let env_aborted = envs_dir.join("env_aborted_mat");
        std::fs::create_dir_all(&env_aborted).unwrap();
        std::fs::write(env_aborted.join("pyvenv.cfg"), "home = C:\\fake\n").unwrap();

        // 4. Unknown foreign directory
        let foreign_dir = envs_dir.join("custom_manual_dir");
        std::fs::create_dir_all(&foreign_dir).unwrap();
        std::fs::write(foreign_dir.join("readme.txt"), "user data").unwrap();

        // Audit check
        let report = orch.audit_vault_environments().unwrap();
        assert_eq!(report.total_environments, 3);
        assert_eq!(report.active_environments, 1);
        assert_eq!(report.reclaimable_environments, 1);
        assert_eq!(report.aborted_environments, 1);
        assert_eq!(report.unknown_environments, 1);

        // Dry-run prune: must not modify any directories
        let dry_gc = orch.reclaim_all_inactive_environments(true).unwrap();
        assert_eq!(dry_gc.total_scanned, 3);
        assert_eq!(dry_gc.reclaimed_count, 2);
        assert_eq!(dry_gc.blocked_active_count, 1);
        assert_eq!(dry_gc.preserved_unknown_count, 1);
        assert!(env_inactive.exists(), "dry run must not delete inactive env");
        assert!(env_active.exists(), "dry run must not delete active env");
        assert!(env_aborted.exists(), "dry run must not delete aborted env");
        assert!(foreign_dir.exists(), "dry run must not delete unknown dir");

        // Real prune: deletes inactive and aborted, preserves active and foreign!
        let gc = orch.reclaim_all_inactive_environments(false).unwrap();
        assert_eq!(gc.total_scanned, 3);
        assert_eq!(gc.reclaimed_count, 2);
        assert_eq!(gc.blocked_active_count, 1);
        assert_eq!(gc.preserved_unknown_count, 1);
        assert!(!env_inactive.exists(), "inactive env must be reclaimed");
        assert!(!env_aborted.exists(), "aborted env must be reclaimed");
        assert!(env_active.exists(), "active env must be protected from reclamation");
        assert!(foreign_dir.exists(), "unknown dir must be preserved safely");
    }

    #[test]
    fn test_dead_process_lease_cleanup_allows_reclaim() {
        let fixture = SafeFixture::new("dead_process_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root.clone()).unwrap();

        let env_dir = envs_dir.join("env_dead_proc");
        std::fs::create_dir_all(&env_dir).unwrap();
        let own = EnvironmentOwnershipRecord::new(
            "env_dead_proc".to_string(),
            fixture.path.join("proj_dead").to_string_lossy().to_string(),
            vault_root.to_string_lossy().to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(env_dir.join(".ulvo_ownership.json"), serde_json::to_string(&own).unwrap()).unwrap();

        let dead_pid = 99999999u32;
        let lease = EnvironmentLease {
            lease_id: "lease_dead".to_string(),
            environment_id: "env_dead_proc".to_string(),
            project_path: fixture.path.join("proj_dead").to_string_lossy().to_string(),
            environment_path: env_dir.to_string_lossy().to_string(),
            state: EnvironmentLifecycleState::Executing,
            active_pids: vec![dead_pid],
            leased_processes: vec![LeasedProcess {
                pid: dead_pid,
                process_creation_time: None,
                owner_token: "dead_token".to_string(),
                registered_at_unix: 1000,
            }],
            created_at_unix: 1000,
            updated_at_unix: 1000,
            lease_timeout_seconds: 300,
            owner_token: "dead_token".to_string(),
            python_version: None,
            specification_hash: None,
        };
        std::fs::write(env_dir.join(".ulvo_lease.json"), serde_json::to_string(&lease).unwrap()).unwrap();

        // Audit should recognize dead PID and treat state as Reclaimable
        let report = orch.audit_vault_environments().unwrap();
        assert_eq!(report.total_environments, 1);
        assert_eq!(report.active_environments, 0);
        assert_eq!(report.reclaimable_environments, 1);

        // Pruning should successfully reclaim it
        let gc = orch.reclaim_all_inactive_environments(false).unwrap();
        assert_eq!(gc.reclaimed_count, 1);
        assert!(!env_dir.exists());
    }

    #[test]
    fn test_active_lease_blocks_direct_reclaim() {
        let fixture = SafeFixture::new("active_lease_block_test");
        let vault_root = fixture.path.join("vault");
        let envs_dir = vault_root.join("environments").join("python");
        std::fs::create_dir_all(&envs_dir).unwrap();

        let orch = ProjectOrchestrator::new(vault_root.clone()).unwrap();

        let env_dir = envs_dir.join("env_active_block");
        std::fs::create_dir_all(&env_dir).unwrap();
        let own = EnvironmentOwnershipRecord::new(
            "env_active_block".to_string(),
            fixture.path.join("proj_block").to_string_lossy().to_string(),
            vault_root.to_string_lossy().to_string(),
            "sha256_mock_hash".to_string(),
            std::process::id(),
            1000,
        );
        std::fs::write(env_dir.join(".ulvo_ownership.json"), serde_json::to_string(&own).unwrap()).unwrap();

        let my_pid = std::process::id();
        let lease = EnvironmentLease {
            lease_id: "lease_active".to_string(),
            environment_id: "env_active_block".to_string(),
            project_path: fixture.path.join("proj_block").to_string_lossy().to_string(),
            environment_path: env_dir.to_string_lossy().to_string(),
            state: EnvironmentLifecycleState::Executing,
            active_pids: vec![my_pid],
            leased_processes: vec![LeasedProcess {
                pid: my_pid,
                process_creation_time: ulvo_adapters::get_process_creation_time(my_pid),
                owner_token: "active_token".to_string(),
                registered_at_unix: 1000,
            }],
            created_at_unix: 1000,
            updated_at_unix: 1000,
            lease_timeout_seconds: 300,
            owner_token: "active_token".to_string(),
            python_version: None,
            specification_hash: None,
        };
        std::fs::write(env_dir.join(".ulvo_lease.json"), serde_json::to_string(&lease).unwrap()).unwrap();

        // Calling reclaim_internal should fail closed because PID is active
        let res = orch.reclaim_internal(&env_dir);
        assert!(res.is_err(), "active lease must block reclamation");
        assert!(res.unwrap_err().contains("active process"));
        assert!(env_dir.exists(), "environment directory must not be removed");
    }

    #[test]
    fn test_hardlink_safe_cache_gc_preserves_linked_archive() {
        let tmp = std::env::temp_dir().join(format!("ulvo_gc_hl_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let linked_pkg = arch.join("pkg_linked");
        let unlinked_pkg = arch.join("pkg_unlinked");
        let env_dir = vault.join("environments").join("env_test");
        std::fs::create_dir_all(&linked_pkg).unwrap();
        std::fs::create_dir_all(&unlinked_pkg).unwrap();
        std::fs::create_dir_all(&env_dir).unwrap();
        let f_linked = linked_pkg.join("a.py");
        std::fs::write(&f_linked, b"print(1)").unwrap();
        std::fs::hard_link(&f_linked, env_dir.join("a.py")).unwrap();
        std::fs::create_dir_all(unlinked_pkg.join("unlinked_pkg-1.0.dist-info")).unwrap();
        std::fs::write(unlinked_pkg.join("unlinked_pkg-1.0.dist-info").join("METADATA"), "Metadata-Version: 2.1\nName: unlinked_pkg\nVersion: 1.0\n").unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(f_linked.exists(), "hardlinked archive MUST be preserved");
        assert!(!unlinked_pkg.exists(), "unlinked archive MUST be reclaimed");
        assert!(rep.reclaimed_packages.contains(&"pkg_unlinked".to_string()));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_pre_materialization_storage_guard_rejects_insufficient_space() {
        let tmp = std::env::temp_dir().join(format!("ulvo_guard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let orch = ProjectOrchestrator::new(tmp.clone()).unwrap();
        let err = orch.pre_materialization_storage_guard(u64::MAX / 2, false, "test_excessive").unwrap_err();
        assert!(err.contains("BLOCKED_CAPACITY"), "expected BLOCKED_CAPACITY, got: {err}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_automatic_maintenance_reclaims_owned_preserves_unknown() {
        let tmp = std::env::temp_dir().join(format!("ulvo_maint_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let builds = tmp.join("scratch").join("builds");
        let owned_b = builds.join("b_owned");
        let unknown_b = builds.join("b_unknown");
        std::fs::create_dir_all(&owned_b).unwrap();
        std::fs::create_dir_all(&unknown_b).unwrap();
        std::fs::write(unknown_b.join("keep.txt"), b"keep").unwrap();
        let own = ulvo_core::BuildOwnershipRecord {
            schema_version: 1,
            sentinel: "ULVO_BUILD_OWNED".into(),
            build_id: "b_owned".into(),
            project_root: tmp.to_string_lossy().into_owned(),
            owner_pid: 999_999_999,
            created_at_unix: 1,
            pinned: false,
            required_outputs_preserved: true,
        };
        std::fs::write(owned_b.join(".ulvo_build_ownership.json"), serde_json::to_string(&own).unwrap()).unwrap();

        let orch = ProjectOrchestrator::new(tmp.clone()).unwrap();
        let rep = orch.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::Manual, false).unwrap();
        assert_eq!(rep.reclaimed_build_contexts, 1);
        assert!(!owned_b.exists());
        assert!(unknown_b.join("keep.txt").exists(), "unknown build dir MUST fail closed");
        // Idempotent second run
        let rep2 = orch.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::Manual, false).unwrap();
        assert_eq!(rep2.reclaimed_build_contexts, 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_runtime_only_fails_closed_when_canonical_runtime_missing() {
        let tmp = std::env::temp_dir().join(format!("ulvo_fail_closed_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault_root = tmp.join("vault");
        let project_root = tmp.join("proj");
        std::fs::create_dir_all(&vault_root).unwrap();
        std::fs::create_dir_all(project_root.join(".ulvo")).unwrap();

        let manifest_json = r#"{"schema_version":"1","project":"fail_closed_test","name":"fail_closed_test","runtimes":{"python":"99.99.99"}}"#;
        std::fs::write(project_root.join(".ulvo").join("manifest.json"), manifest_json).unwrap();

        let orch = ProjectOrchestrator::new(vault_root).unwrap();
        let cmd = vec!["python".to_string(), "--version".to_string()];
        let err = orch.run_structured(&project_root, &cmd, false).unwrap_err();
        assert!(
            !err.is_empty(),
            "missing canonical runtime must fail closed rather than falling back to host PATH"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_cache_gc_exact_canonical_pinning_does_not_substring_match() {
        let tmp = std::env::temp_dir().join(format!("ulvo_gc_pin_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let pkg_foo = arch.join("arch_foo");
        let pkg_foobar = arch.join("arch_foobar");
        std::fs::create_dir_all(pkg_foo.join("foo-1.0.0.dist-info")).unwrap();
        std::fs::create_dir_all(pkg_foobar.join("foobar-1.0.0.dist-info")).unwrap();
        std::fs::write(
            pkg_foo.join("foo-1.0.0.dist-info").join("METADATA"),
            "Metadata-Version: 2.1
Name: foo
Version: 1.0.0
",
        )
        .unwrap();
        std::fs::write(
            pkg_foobar.join("foobar-1.0.0.dist-info").join("METADATA"),
            "Metadata-Version: 2.1
Name: foobar
Version: 1.0.0
",
        )
        .unwrap();
        std::fs::create_dir_all(vault.join("config")).unwrap();
        let policy = ulvo_core::StorageBudgetPolicy {
            pinned_resources: vec!["foo".to_string()],
            ..Default::default()
        };
        std::fs::write(
            vault.join("config").join("storage_budget.json"),
            serde_json::to_string_pretty(&policy).unwrap(),
        )
        .unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg_foo.exists(), "exact pinned package 'foo' MUST be preserved");
        assert!(!pkg_foobar.exists(), "unpinned 'foobar' MUST NOT be protected by substring match on 'foo'");
        assert!(rep.reclaimed_packages.contains(&"arch_foobar".to_string()));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_cache_gc_preserves_registered_project_dependencies_for_offline_reconstruction() {
        let tmp = std::env::temp_dir().join(format!("ulvo_gc_reg_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let proj = tmp.join("my_proj");
        std::fs::create_dir_all(proj.join(".ulvo")).unwrap();
        std::fs::write(
            proj.join(".ulvo").join("manifest.toml"),
            "schema_version = 1\nname = \"my_proj\"\n[runtimes]\npython = \"3.11\"\n[package_manager]\nrequirements = [\"requirements.txt\"]\n",
        )
        .unwrap();
        std::fs::write(proj.join("requirements.txt"), "packaging>=24.0
").unwrap();
        std::fs::write(proj.join("uv.lock"), "version = 1\n\n[[package]]\nname = \"packaging\"\nversion = \"24.1\"\n").unwrap();
        let mut reg = crate::ProjectRegistry::load_or_create(&vault, None).unwrap();
        reg.register_project(&proj).unwrap();
        reg.save().unwrap();

        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let pkg_req = arch.join("arch_packaging");
        let pkg_unused = arch.join("arch_unused");
        std::fs::create_dir_all(pkg_req.join("packaging-24.1.dist-info")).unwrap();
        std::fs::create_dir_all(pkg_unused.join("unused_pkg-0.1.0.dist-info")).unwrap();
        std::fs::write(
            pkg_req.join("packaging-24.1.dist-info").join("METADATA"),
            "Metadata-Version: 2.1
Name: packaging
Version: 24.1
",
        )
        .unwrap();
        std::fs::write(
            pkg_unused.join("unused_pkg-0.1.0.dist-info").join("METADATA"),
            "Metadata-Version: 2.1
Name: unused_pkg
Version: 0.1.0
",
        )
        .unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg_req.exists(), "registered project dependency with link_count==1 MUST be preserved for offline reconstruction");
        assert!(!pkg_unused.exists(), "unused unlinked archive MUST be reclaimed");
        assert!(rep.reclaimed_packages.contains(&"arch_unused".to_string()));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_cache_gc_and_prune_blocked_during_active_acquisition_or_lease() {
        let tmp = std::env::temp_dir().join(format!("ulvo_gc_lease_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let pkg = arch.join("arch_cand");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("x.py"), b"x=1").unwrap();

        let env_dir = vault.join("environments").join("python").join("env_live");
        std::fs::create_dir_all(&env_dir).unwrap();
        let pid = std::process::id();
        let ctime = ulvo_adapters::get_process_creation_time(pid);
        let lease = ulvo_core::EnvironmentLease {
            lease_id: "lease_live".to_string(),
            environment_id: "env_live".to_string(),
            project_path: tmp.to_string_lossy().into_owned(),
            environment_path: env_dir.to_string_lossy().into_owned(),
            state: ulvo_core::EnvironmentLifecycleState::Executing,
            active_pids: vec![pid],
            leased_processes: vec![ulvo_core::LeasedProcess {
                pid,
                process_creation_time: ctime,
                owner_token: "tok".to_string(),
                registered_at_unix: 1,
            }],
            created_at_unix: 1,
            updated_at_unix: 1,
            lease_timeout_seconds: 3600,
            owner_token: "tok".to_string(),
            python_version: None,
            specification_hash: None,
        };
        std::fs::write(env_dir.join(".ulvo_lease.json"), serde_json::to_string(&lease).unwrap()).unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let gc_rep = orch.cache_gc(Some(0.0), false).unwrap();
        let prune_rep = orch.cache_prune(false).unwrap();
        assert!(pkg.exists(), "active lease MUST block cache_gc and cache_prune eviction");
        assert!(gc_rep.reclaimed_packages.is_empty());
        assert_eq!(prune_rep.unreferenced_archives_reclaimed, 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_cache_prune_dry_run_is_readonly_and_preserves_metadata() {
        let tmp = std::env::temp_dir().join(format!("ulvo_prune_dry_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let uv_cache = vault.join("packages").join("python").join("uv-cache");
        let arch = uv_cache.join("archive-v0");
        let pkg = arch.join("arch_unlinked");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::create_dir_all(pkg.join("unlinked_dry-1.0.dist-info")).unwrap();
        std::fs::write(pkg.join("unlinked_dry-1.0.dist-info").join("METADATA"), "Metadata-Version: 2.1\nName: unlinked_dry\nVersion: 1.0\n").unwrap();
        let tag = uv_cache.join("CACHEDIR.TAG");
        std::fs::write(&tag, b"Signature: 8a477f597d28d172789f06886806bc55
").unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_prune(true).unwrap();
        assert!(rep.is_dry_run);
        assert_eq!(rep.unreferenced_archives_found, 1);
        assert_eq!(rep.unreferenced_archives_reclaimed, 0);
        assert!(pkg.exists(), "dry_run MUST NOT delete archive");
        assert!(tag.exists(), "CACHEDIR.TAG metadata MUST be preserved");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_cache_gc_fails_closed_on_corrupted_registry_and_malformed_lease() {
        let tmp = std::env::temp_dir().join(format!("ulvo_fc_reg_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let pkg = arch.join("arch_cand");
        std::fs::create_dir_all(pkg.join("cand-1.0.dist-info")).unwrap();
        std::fs::write(pkg.join("cand-1.0.dist-info").join("METADATA"), "Metadata-Version: 2.1\nName: cand\nVersion: 1.0\n").unwrap();
        std::fs::create_dir_all(vault.join("registry")).unwrap();
        std::fs::write(vault.join("registry").join("projects.json"), "{corrupt_json").unwrap();
        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg.exists(), "corrupted registry MUST fail closed");
        assert!(rep.reclaimed_packages.is_empty());

        std::fs::remove_file(vault.join("registry").join("projects.json")).unwrap();
        let env_dir = vault.join("environments").join("python").join("env_bad_lease");
        std::fs::create_dir_all(&env_dir).unwrap();
        std::fs::write(env_dir.join(".ulvo_lease.json"), "{bad_lease").unwrap();
        let rep2 = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg.exists(), "malformed lease MUST fail closed");
        assert!(rep2.reclaimed_packages.is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_cache_gc_fails_closed_on_incomplete_dependency_closure_and_unknown_identity() {
        let tmp = std::env::temp_dir().join(format!("ulvo_fc_clos_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let proj = tmp.join("unlocked_proj");
        std::fs::create_dir_all(proj.join(".ulvo")).unwrap();
        std::fs::write(proj.join(".ulvo").join("manifest.toml"), "schema_version = 1\nname = \"unlocked\"\n[runtimes]\npython = \">=3.11\"\n").unwrap();
        std::fs::write(proj.join("requirements.txt"), "requests>=2.0\n").unwrap();
        let mut reg = crate::ProjectRegistry::load_or_create(&vault, None).unwrap();
        reg.register_project(&proj).unwrap();
        reg.save().unwrap();

        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let pkg = arch.join("arch_urllib3");
        std::fs::create_dir_all(pkg.join("urllib3-2.0.dist-info")).unwrap();
        std::fs::write(pkg.join("urllib3-2.0.dist-info").join("METADATA"), "Metadata-Version: 2.1\nName: urllib3\nVersion: 2.0\n").unwrap();
        let pkg_unknown = arch.join("arch_unknown_blob");
        std::fs::create_dir_all(&pkg_unknown).unwrap();
        std::fs::write(pkg_unknown.join("blob.bin"), b"opaque").unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg.exists(), "missing lockfile/closure MUST fail closed");
        assert!(pkg_unknown.exists(), "unknown archive identity MUST be retained");
        assert!(rep.reclaimed_packages.is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_storage_guard_rejects_malformed_budget_and_enforces_hard_reserve() {
        let tmp = std::env::temp_dir().join(format!("ulvo_fc_bud_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("config")).unwrap();
        std::fs::write(tmp.join("config").join("storage_budget.json"), "{bad_budget").unwrap();
        let orch = ProjectOrchestrator::new(tmp.clone()).unwrap();
        let err = orch.pre_materialization_storage_guard(1024, true, "test").unwrap_err();
        assert!(err.contains("INVALID_BUDGET_POLICY"), "got: {err}");

        let pol = ulvo_core::StorageBudgetPolicy {
            hard_min_free_bytes: Some(u64::MAX / 2),
            ..Default::default()
        };
        std::fs::write(tmp.join("config").join("storage_budget.json"), serde_json::to_string(&pol).unwrap()).unwrap();
        let err2 = orch.pre_materialization_storage_guard(1024, true, "test_hard").unwrap_err();
        assert!(err2.contains("BLOCKED_CAPACITY"), "got: {err2}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_agent_execution_id_validation_rejects_traversal() {
        assert!(ProjectOrchestrator::validate_agent_execution_id("exec_123-abc").is_ok());
        assert!(ProjectOrchestrator::validate_agent_execution_id("../escape").is_err());
        assert!(ProjectOrchestrator::validate_agent_execution_id("").is_err());
    }

    #[test]
    fn test_strict_lockfile_and_resource_map_reject_empty_or_malformed_closure() {
        let tmp = std::env::temp_dir().join(format!("ulvo_b_clos_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let proj = tmp.join("proj_empty_lock");
        std::fs::create_dir_all(proj.join(".ulvo")).unwrap();
        std::fs::write(proj.join(".ulvo").join("manifest.toml"), "schema_version = 1\nname = \"p\"\n[runtimes]\npython = \">=3.11\"\n").unwrap();
        std::fs::write(proj.join("requirements.txt"), "packaging\n").unwrap();
        std::fs::write(proj.join("uv.lock"), "").unwrap(); // empty lockfile!
        let mut reg = crate::ProjectRegistry::load_or_create(&vault, None).unwrap();
        reg.register_project(&proj).unwrap();
        reg.save().unwrap();

        let arch = vault.join("packages").join("python").join("uv-cache").join("archive-v0");
        let pkg = arch.join("arch_pkg");
        std::fs::create_dir_all(pkg.join("other-1.0.dist-info")).unwrap();
        std::fs::write(pkg.join("other-1.0.dist-info").join("METADATA"), "Metadata-Version: 2.1\nName: other\nVersion: 1.0\n").unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let rep = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg.exists(), "empty uv.lock MUST fail closed and retain canonical archives");
        assert!(rep.reclaimed_packages.is_empty());

        // Replace empty uv.lock with empty resource-map.json -> still must fail closed
        std::fs::remove_file(proj.join("uv.lock")).unwrap();
        std::fs::write(proj.join(".ulvo").join("resource-map.json"), r#"{"resolved_packages":[]}"#).unwrap();
        let rep2 = orch.cache_gc(Some(0.0), false).unwrap();
        assert!(pkg.exists(), "empty resolved_packages in resource-map.json MUST fail closed");
        assert!(rep2.reclaimed_packages.is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_strict_session_inventory_fails_closed_on_corrupted_or_missing_metadata() {
        let tmp = std::env::temp_dir().join(format!("ulvo_b_sess_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let bad_sess = vault.join("scratch").join("sessions").join("sess_corrupt");
        std::fs::create_dir_all(&bad_sess).unwrap();
        std::fs::write(bad_sess.join(".ulvo_session.json"), "{corrupt").unwrap();
        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        assert!(orch.session_list_strict().is_err(), "corrupted session metadata MUST fail closed");

        std::fs::remove_file(bad_sess.join(".ulvo_session.json")).unwrap();
        assert!(orch.session_list_strict().is_err(), "missing .ulvo_session.json MUST fail closed");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_automatic_maintenance_rejects_malformed_policy() {
        let tmp = std::env::temp_dir().join(format!("ulvo_b_pol_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("config")).unwrap();
        std::fs::write(tmp.join("config").join("storage_budget.json"), "{malformed_policy").unwrap();
        let orch = ProjectOrchestrator::new(tmp.clone()).unwrap();
        let err = orch.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::Manual, false).unwrap_err();
        assert!(err.contains("INVALID_BUDGET_POLICY"), "got: {err}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_concurrent_capacity_reservations_prevent_overcommit_and_release_on_drop() {
        let tmp = std::env::temp_dir().join(format!("ulvo_b_cap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("config")).unwrap();
        let pol = ulvo_core::StorageBudgetPolicy {
            max_temp_allocation_gb: 0.1, // ~107 MiB cap
            ..Default::default()
        };
        std::fs::write(tmp.join("config").join("storage_budget.json"), serde_json::to_string(&pol).unwrap()).unwrap();
        let orch = ProjectOrchestrator::new(tmp.clone()).unwrap();
        let (_est1, g1) = orch.acquire_capacity_reservation(70 * 1024 * 1024, true, "job1").unwrap();
        // Second concurrent 70 MiB job exceeds 107 MiB combined cap -> MUST fail with BLOCKED_CAPACITY
        let err = orch.acquire_capacity_reservation(70 * 1024 * 1024, true, "job2").err().unwrap();
        assert!(err.contains("BLOCKED_CAPACITY"), "got: {err}");
        // Dropping first guard releases reservation -> second job now succeeds
        drop(g1);
        let (_est2, _g2) = orch.acquire_capacity_reservation(70 * 1024 * 1024, true, "job2_retry").unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_runtime_only_mode_skips_npm_ci() {
        let tmp = std::env::temp_dir().join(format!("ulvo_rtonly_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("package.json"), r#"{"name":"t","dependencies":{"left-pad":"1.0.0"}}"#).unwrap();
        std::fs::write(proj.join("package-lock.json"), "{}").unwrap();
        let cmd = vec!["node".to_string(), "--version".to_string()];
        if let Ok((rec, out, _)) = crate::native_ecosystem_session::run_native_ephemeral_session_with_mode(
            &vault,
            &proj,
            crate::native_ecosystem_session::NativeEcosystemKind::NodeTypeScript,
            &cmd,
            None,
            std::time::Duration::from_secs(10),
            ulvo_core::ExecutionMode::Auto,
        ) {
            assert_eq!(rec.native_exit_code, 0);
            assert_eq!(rec.materialization_ms, 0);
            assert_eq!(rec.retention_reason.as_deref(), Some("runtime_only_no_materialization"));
            assert!(out.trim().starts_with('v'));
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }


    #[test]
    fn phase1_reclaim_stale_preserves_slow_materialization_and_metadata_less_and_corrupt_and_unrecognized() {
        let tmp = std::env::temp_dir().join(format!("ulvo_p1_safe_reclaim_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let sessions_root = vault.join("scratch").join("sessions");
        std::fs::create_dir_all(&sessions_root).unwrap();

        let my_pid = std::process::id();
        let my_creation = ulvo_adapters::get_process_creation_time(my_pid);
        let now_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();

        // 1. Slow materialization (>60s old timestamp) with LIVE owner -> MUST BE PRESERVED
        let slow_id = "sess_slow_mat_live";
        let slow_dir = sessions_root.join(slow_id);
        std::fs::create_dir_all(&slow_dir).unwrap();
        let slow_own = EnvironmentOwnershipRecord::new(
            "inst_slow".to_string(),
            tmp.to_string_lossy().into_owned(),
            sessions_root.to_string_lossy().into_owned(),
            "hash_slow".to_string(),
            my_pid,
            now_unix.saturating_sub(600),
        );
        ulvo_adapters::write_atomic(
            &slow_dir.join(".ulvo_session_ownership.json"),
            serde_json::to_string_pretty(&slow_own).unwrap().as_bytes(),
        ).unwrap();
        let slow_rec = SessionRecord {
            schema_version: 1,
            session_id: slow_id.to_string(),
            instance_id: "inst_slow".to_string(),
            project_root: tmp.to_string_lossy().into_owned(),
            project_name: "slow_proj".to_string(),
            spec_hash: "hash_slow".to_string(),
            portable_spec_hash: "phash_slow".to_string(),
            runtime_executable: "python".to_string(),
            materialized_path: slow_dir.join("env").to_string_lossy().into_owned(),
            scratch_root: sessions_root.to_string_lossy().into_owned(),
            owner_pid: my_pid,
            owner_pid_creation_time: my_creation,
            created_at_unix: now_unix.saturating_sub(600),
            updated_at_unix: now_unix.saturating_sub(600),
            status: SessionStatus::Materializing,
            command_count: 0,
            materialization_ms: 0,
            resolved_resources: Vec::new(),
        };
        ulvo_adapters::write_atomic(
            &slow_dir.join(".ulvo_session.json"),
            serde_json::to_string_pretty(&slow_rec).unwrap().as_bytes(),
        ).unwrap();

        // 2. Metadata-less sess_* directory -> MUST BE PRESERVED (never deleted by age/name)
        let meta_less = sessions_root.join("sess_metadata_less_unrecognized");
        std::fs::create_dir_all(&meta_less).unwrap();
        std::fs::write(meta_less.join("important.txt"), "keep").unwrap();

        // 3. Interrupted/truncated .ulvo_session.json -> MUST BE PRESERVED
        let truncated = sessions_root.join("sess_truncated_meta");
        std::fs::create_dir_all(&truncated).unwrap();
        std::fs::write(truncated.join(".ulvo_session.json"), "{\"session_id\": \"sess_trun").unwrap();

        // 4. Corrupted .ulvo_session_ownership.json with dead owner -> MUST BE PRESERVED (fail closed)
        let corrupt_own = sessions_root.join("sess_corrupt_ownership");
        std::fs::create_dir_all(&corrupt_own).unwrap();
        std::fs::write(corrupt_own.join(".ulvo_session_ownership.json"), "{corrupt").unwrap();
        let corrupt_rec = SessionRecord {
            session_id: "sess_corrupt_ownership".to_string(),
            instance_id: "inst_corrupt".to_string(),
            owner_pid: 999_999_991,
            owner_pid_creation_time: Some(12345),
            ..slow_rec.clone()
        };
        ulvo_adapters::write_atomic(
            &corrupt_own.join(".ulvo_session.json"),
            serde_json::to_string_pretty(&corrupt_rec).unwrap().as_bytes(),
        ).unwrap();

        // 5. PID reuse (live PID with DIFFERENT creation time) + valid ownership -> provably dead original owner -> RECLAIMED
        let pid_reuse_id = "sess_pid_reused_dead_owner";
        let pid_reuse_dir = sessions_root.join(pid_reuse_id);
        std::fs::create_dir_all(&pid_reuse_dir).unwrap();
        let reuse_own = EnvironmentOwnershipRecord::new(
            "inst_reuse".to_string(),
            tmp.to_string_lossy().into_owned(),
            sessions_root.to_string_lossy().into_owned(),
            "hash_reuse".to_string(),
            my_pid,
            now_unix.saturating_sub(300),
        );
        ulvo_adapters::write_atomic(
            &pid_reuse_dir.join(".ulvo_session_ownership.json"),
            serde_json::to_string_pretty(&reuse_own).unwrap().as_bytes(),
        ).unwrap();
        let wrong_creation = my_creation.map(|c| c.wrapping_sub(999_999)).or(Some(1));
        let reuse_rec = SessionRecord {
            session_id: pid_reuse_id.to_string(),
            instance_id: "inst_reuse".to_string(),
            materialized_path: pid_reuse_dir.join("env").to_string_lossy().into_owned(),
            owner_pid: my_pid,
            owner_pid_creation_time: wrong_creation,
            status: SessionStatus::Materializing,
            ..slow_rec.clone()
        };
        ulvo_adapters::write_atomic(
            &pid_reuse_dir.join(".ulvo_session.json"),
            serde_json::to_string_pretty(&reuse_rec).unwrap().as_bytes(),
        ).unwrap();

        // 6. Provably dead owner PID + valid ownership -> RECLAIMED
        let dead_id = "sess_dead_owner_valid";
        let dead_dir = sessions_root.join(dead_id);
        std::fs::create_dir_all(&dead_dir).unwrap();
        let dead_own = EnvironmentOwnershipRecord::new(
            "inst_dead".to_string(),
            tmp.to_string_lossy().into_owned(),
            sessions_root.to_string_lossy().into_owned(),
            "hash_dead".to_string(),
            999_999_993,
            now_unix.saturating_sub(300),
        );
        ulvo_adapters::write_atomic(
            &dead_dir.join(".ulvo_session_ownership.json"),
            serde_json::to_string_pretty(&dead_own).unwrap().as_bytes(),
        ).unwrap();
        let dead_rec = SessionRecord {
            session_id: dead_id.to_string(),
            instance_id: "inst_dead".to_string(),
            materialized_path: dead_dir.join("env").to_string_lossy().into_owned(),
            owner_pid: 999_999_993,
            owner_pid_creation_time: Some(54321),
            status: SessionStatus::Materializing,
            ..slow_rec.clone()
        };
        ulvo_adapters::write_atomic(
            &dead_dir.join(".ulvo_session.json"),
            serde_json::to_string_pretty(&dead_rec).unwrap().as_bytes(),
        ).unwrap();

        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
        let reclaimed = orch.session_reclaim_stale().unwrap();

        // Only dead_owner and pid_reused_dead_owner (if creation time supported) should be reclaimed
        assert!(slow_dir.exists(), "slow live materialization MUST be preserved");
        assert!(meta_less.exists() && meta_less.join("important.txt").is_file(), "metadata-less sess_* MUST be preserved");
        assert!(truncated.exists(), "interrupted/truncated metadata session MUST be preserved");
        assert!(corrupt_own.exists(), "corrupted ownership session MUST be preserved");
        assert!(!dead_dir.exists(), "provably dead owner with valid ownership MUST be reclaimed");
        if my_creation.is_some() {
            assert!(!pid_reuse_dir.exists(), "PID-reused dead owner with mismatched creation_time MUST be reclaimed");
            assert_eq!(reclaimed, 2);
        } else {
            assert!(reclaimed >= 1);
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }


    #[test]
    fn test_r9_l07_reclamation_receipt_path_is_none_when_receipt_persist_fails() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let tmp = std::env::temp_dir().join(format!("ulvo_r9_l07_{}__{}", std::process::id(), nanos));
        let vault = tmp.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let orch = ProjectOrchestrator::new(vault.clone()).unwrap();

        let preview = orch
            .preview_reclamation_plan(ulvo_core::lifecycle::ReclamationPlanKind::CacheGc, None)
            .unwrap();

        // Block receipt file creation by placing a directory at the exact receipt file path
        let receipt_blocker = vault
            .join("receipts")
            .join(format!("reclamation-receipt-{}.json", preview.plan_id));
        std::fs::create_dir_all(&receipt_blocker).unwrap();

        let receipt = orch
            .apply_reclamation_plan(&preview.plan_id, Some(ulvo_core::lifecycle::ReclamationPlanKind::CacheGc))
            .unwrap();
        assert!(
            receipt.receipt_path.is_none(),
            "receipt_path must be None when receipt file could not be persisted, got: {:?}",
            receipt.receipt_path
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
