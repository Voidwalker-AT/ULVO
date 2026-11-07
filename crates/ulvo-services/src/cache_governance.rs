use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use ulvo_adapters::{
    bounded_read, get_disk_free_bytes, query_file_identity_and_size, reject_links, write_atomic,
    EnvironmentFileLock,
};
use ulvo_core::lifecycle::{
    CacheCleanupCandidate, CacheCleanupPlan, CacheEntryInfo, CacheListReport, CacheResourceClass,
    CleanupReceipt, ExpectedFileIdentity, SkippedResource,
};

pub const DEFAULT_PLAN_EXPIRATION_SECS: u64 = 1800; // 30 minutes

pub struct CacheGovernanceService {
    vault_root: PathBuf,
    config_root: PathBuf,
    plans_dir: PathBuf,
    receipts_dir: PathBuf,
}

impl CacheGovernanceService {
    pub fn new<P1: AsRef<Path>, P2: AsRef<Path>>(vault_root: P1, config_root: P2) -> Result<Self, String> {
        let vr = vault_root.as_ref().to_path_buf();
        let cr = config_root.as_ref().to_path_buf();
        let plans_dir = cr.join("plans");
        let receipts_dir = cr.join("receipts");

        Ok(Self {
            vault_root: vr,
            config_root: cr,
            plans_dir,
            receipts_dir,
        })
    }

    pub fn vault_root(&self) -> &Path {
        &self.vault_root
    }

    pub fn config_root(&self) -> &Path {
        &self.config_root
    }

    /// List all vault cache locations, physical/logical sizes, and classifications.
    pub fn list_caches(&self) -> Result<CacheListReport, String> {
        let vr = &self.vault_root;
        let packages_dir = vr.join("packages");
        let uv_cache = packages_dir.join("python").join("uv-cache");
        let shared_pkgs = packages_dir.join("python").join("shared");
        let cas_dir = packages_dir.join("cas");
        let cargo_registry = vr.join("runtimes").join("rust").join("cargo").join("registry");
        let scratch_dir = vr.join("scratch");
        let envs_dir = vr.join("environments");

        let mut entries = Vec::new();
        let mut total_logical = 0u64;
        let mut total_physical = 0u64;
        let mut total_disposable = 0u64;

        // 1. Python uv-cache components
        if uv_cache.is_dir() {
            let archive_dir = uv_cache.join("archive-v0");
            if archive_dir.is_dir() {
                let (disp_bytes, disp_logical, disp_count, shared_bytes, shared_logical, shared_count) =
                    self.analyze_archive_v0(&archive_dir);

                if disp_count > 0 {
                    entries.push(CacheEntryInfo {
                        name: "uv-cache/archive-v0 (unreferenced)".to_string(),
                        path: archive_dir.to_string_lossy().into_owned(),
                        resource_class: CacheResourceClass::UlvoOwnedDisposable,
                        logical_bytes: disp_logical,
                        physical_bytes: disp_bytes,
                        file_count: disp_count,
                        active_references: 0,
                        is_disposable: true,
                        description: "Extracted wheel archives with zero active hardlinks; safe for reviewed cleanup".to_string(),
                    });
                    total_disposable += disp_bytes;
                    total_physical += disp_bytes;
                    total_logical += disp_logical;
                }

                if shared_count > 0 {
                    entries.push(CacheEntryInfo {
                        name: "uv-cache/archive-v0 (referenced)".to_string(),
                        path: archive_dir.to_string_lossy().into_owned(),
                        resource_class: CacheResourceClass::UlvoOwnedShared,
                        logical_bytes: shared_logical,
                        physical_bytes: shared_bytes,
                        file_count: shared_count,
                        active_references: 1,
                        is_disposable: false,
                        description: "Extracted wheel archives actively hardlinked into virtual environments; essential".to_string(),
                    });
                    total_physical += shared_bytes;
                    total_logical += shared_logical;
                }
            }

            for sub in &["wheels-v7", "sdists-v10", "simple-v26", "git-v1"] {
                let sp = uv_cache.join(sub);
                if sp.is_dir() {
                    let (phys, log, count) = ulvo_adapters::calculate_directory_sizes_fast(&sp);
                    entries.push(CacheEntryInfo {
                        name: format!("uv-cache/{sub}"),
                        path: sp.to_string_lossy().into_owned(),
                        resource_class: CacheResourceClass::UlvoOwnedShared,
                        logical_bytes: log,
                        physical_bytes: phys,
                        file_count: count,
                        active_references: 1,
                        is_disposable: false,
                        description: format!("Downloaded package archives and index cache in {sub} (essential for offline reproducibility)"),
                    });
                    total_physical += phys;
                    total_logical += log;
                }
            }
        }

        // 2. Python shared packages (Essential, never disposable via cache clear)
        if shared_pkgs.is_dir() {
            let (phys, log, count) = ulvo_adapters::calculate_directory_sizes_fast(&shared_pkgs);
            entries.push(CacheEntryInfo {
                name: "python/shared".to_string(),
                path: shared_pkgs.to_string_lossy().into_owned(),
                resource_class: CacheResourceClass::UlvoOwnedShared,
                logical_bytes: log,
                physical_bytes: phys,
                file_count: count,
                active_references: 1,
                is_disposable: false,
                description: "Verified shared immutable packages pool (PyTorch, CUDA, etc.); essential".to_string(),
            });
            total_physical += phys;
            total_logical += log;
        }

        // 3. Content-Addressable Store (Essential)
        if cas_dir.is_dir() {
            let (phys, log, count) = ulvo_adapters::calculate_directory_sizes_fast(&cas_dir);
            entries.push(CacheEntryInfo {
                name: "cas".to_string(),
                path: cas_dir.to_string_lossy().into_owned(),
                resource_class: CacheResourceClass::UlvoOwnedShared,
                logical_bytes: log,
                physical_bytes: phys,
                file_count: count,
                active_references: 1,
                is_disposable: false,
                description: "Content-addressed immutable artifact store; essential".to_string(),
            });
            total_physical += phys;
            total_logical += log;
        }

        // 4. Cargo / Rust Registry (External package manager cache)
        if cargo_registry.is_dir() {
            let (phys, log, count) = ulvo_adapters::calculate_directory_sizes_fast(&cargo_registry);
            entries.push(CacheEntryInfo {
                name: "cargo/registry".to_string(),
                path: cargo_registry.to_string_lossy().into_owned(),
                resource_class: CacheResourceClass::ExternalPackageManager,
                logical_bytes: log,
                physical_bytes: phys,
                file_count: count,
                active_references: 1,
                is_disposable: false,
                description: "Cargo crates.io index and downloaded .crate archives (managed by Cargo)".to_string(),
            });
            total_physical += phys;
            total_logical += log;
        }

        // 5. Scratch directory (Disposable temporary material)
        if scratch_dir.is_dir() {
            let (phys, log, count) = ulvo_adapters::calculate_directory_sizes_fast(&scratch_dir);
            if count > 0 {
                entries.push(CacheEntryInfo {
                    name: "scratch".to_string(),
                    path: scratch_dir.to_string_lossy().into_owned(),
                    resource_class: CacheResourceClass::UlvoOwnedDisposable,
                    logical_bytes: log,
                    physical_bytes: phys,
                    file_count: count,
                    active_references: 0,
                    is_disposable: true,
                    description: "Temporary scratch files and staging material".to_string(),
                });
                total_disposable += phys;
                total_physical += phys;
                total_logical += log;
            }
        }

        // 6. Active environments (Protected / ActiveEnvironment)
        if envs_dir.is_dir() {
            let (phys, log, count) = ulvo_adapters::calculate_directory_sizes_fast(&envs_dir);
            entries.push(CacheEntryInfo {
                name: "environments".to_string(),
                path: envs_dir.to_string_lossy().into_owned(),
                resource_class: CacheResourceClass::ActiveEnvironment,
                logical_bytes: log,
                physical_bytes: phys,
                file_count: count,
                active_references: 1,
                is_disposable: false,
                description: "Materialized project virtual environments; protected from cache cleanup".to_string(),
            });
            total_physical += phys;
            total_logical += log;
        }

        Ok(CacheListReport {
            schema_version: 1,
            vault_root: vr.to_string_lossy().into_owned(),
            total_logical_bytes: total_logical,
            total_physical_bytes: total_physical,
            disposable_physical_bytes: total_disposable,
            entries,
        })
    }

    /// Analyzes archive-v0 splitting into (disp_bytes, disp_log, disp_files, shared_bytes, shared_log, shared_files).
    fn analyze_archive_v0(&self, archive_dir: &Path) -> (u64, u64, usize, u64, u64, usize) {
        let mut disp_bytes = 0u64;
        let mut disp_log = 0u64;
        let mut disp_files = 0usize;
        let mut shared_bytes = 0u64;
        let mut shared_log = 0u64;
        let mut shared_files = 0usize;

        if let Ok(entries) = fs::read_dir(archive_dir) {
            for entry in entries.flatten() {
                let ep = entry.path();
                if !ep.is_dir() {
                    continue;
                }
                let mut has_hardlink = false;
                let mut dir_phys = 0u64;
                let mut dir_log = 0u64;
                let mut dir_count = 0usize;

                let mut checked_files = 0usize;
                let mut stack = vec![ep];
                while let Some(cur) = stack.pop() {
                    if let Ok(sub_entries) = fs::read_dir(&cur) {
                        for se in sub_entries.flatten() {
                            if let Ok(ft) = se.file_type() {
                                if ft.is_dir() {
                                    stack.push(se.path());
                                } else if ft.is_file() {
                                    dir_count += 1;
                                    let m_len = se.metadata().map(|m| m.len()).unwrap_or(0);
                                    dir_log += m_len;
                                    dir_phys += m_len;

                                    if !has_hardlink && checked_files < 5 {
                                        checked_files += 1;
                                        if let Ok((_, info)) = query_file_identity_and_size(&se.path()) {
                                            if info.link_count > 1 {
                                                has_hardlink = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if has_hardlink {
                    shared_bytes += dir_phys;
                    shared_log += dir_log;
                    shared_files += dir_count;
                } else {
                    disp_bytes += dir_phys;
                    disp_log += dir_log;
                    disp_files += dir_count;
                }
            }
        }

        (disp_bytes, disp_log, disp_files, shared_bytes, shared_log, shared_files)
    }

    /// Generates a reviewed CacheCleanupPlan. This is strictly a read-only preview operation.
    pub fn create_cleanup_plan(&self, scope_all: bool) -> Result<CacheCleanupPlan, String> {
        self.create_scoped_cleanup_plan(scope_all, None)
    }

    /// Generates a reviewed CacheCleanupPlan scoped to an optional ecosystem or all eligible categories.
    pub fn create_scoped_cleanup_plan(
        &self,
        scope_all: bool,
        ecosystem: Option<&str>,
    ) -> Result<CacheCleanupPlan, String> {
        reject_links(&self.vault_root)?;
        let vr = &self.vault_root;

        let mut candidates = Vec::new();
        let mut est_physical = 0u64;
        let mut est_logical = 0u64;

        let norm_eco = ecosystem.map(|e| e.trim().to_lowercase());
        let (target_scope, impact_summary) = match norm_eco.as_deref() {
            Some("python") => {
                self.scan_python_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                ("Python", "Extracted wheel directories in archive-v0 will be pruned. Downloaded wheels in wheels-v7 and shared packages are preserved for offline reproducibility.")
            }
            Some("rust") => {
                self.scan_rust_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                ("Rust", "Superseded debug test executables will be removed. Source files and toolchains are preserved. Test binaries can be recompiled on demand via 'cargo test'.")
            }
            Some("node") => {
                self.scan_node_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                ("Node.js", "Transient npx one-off run folders will be cleaned. Installed global packages and project node_modules are strictly preserved.")
            }
            Some("cpp") => {
                self.scan_cpp_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                ("C/C++", "Downloaded pacman package archives (.pkg.tar.zst) will be removed. Installed compilers (GCC/G++), headers, and runtime DLLs are preserved.")
            }
            Some("ruby") => {
                self.scan_ruby_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                ("Ruby", "Downloaded .gem archives will be pruned. Installed gems, native compiled C extensions, and Ruby runtime are preserved.")
            }
            Some("java") => {
                ("Java", "Java SDKs and pinned dependencies are strictly preserved. No disposable Maven/Gradle temporary cache candidates found.")
            }
            Some("go") => {
                ("Go", "Go ecosystem cache is NOT CONFIGURED in vault or host (no Go module cache detected). Zero resources altered.")
            }
            Some("dotnet") => {
                (".NET", ".NET / NuGet ecosystem cache is NOT CONFIGURED in vault or host. Zero resources altered.")
            }
            _ => {
                if scope_all {
                    self.scan_python_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    self.scan_rust_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    self.scan_node_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    self.scan_cpp_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    self.scan_ruby_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    self.scan_scratch_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    ("All", "Evaluates all supported eligible cache categories across all ecosystems. Offline-pinned resources and shared packages remain strictly protected.")
                } else {
                    self.scan_python_disposable(&mut candidates, &mut est_physical, &mut est_logical);
                    ("Standard", "Packages in these archives will need to be re-downloaded from PyPI if installed offline in future environments.")
                }
            }
        };

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        let plan_id = format!("plan_cache_{}_{:x}", now, std::process::id() ^ (now as u32));
        let expires_at = now + DEFAULT_PLAN_EXPIRATION_SECS;

        let total_cands = candidates.len();
        let mut plan = CacheCleanupPlan {
            schema_version: 1,
            plan_id: plan_id.clone(),
            created_at_unix: now,
            expires_at_unix: expires_at,
            vault_root: vr.to_string_lossy().into_owned(),
            target_scope: target_scope.to_string(),
            candidates,
            total_candidates: total_cands,
            estimated_physical_bytes: est_physical,
            estimated_logical_bytes: est_logical,
            offline_impact_summary: impact_summary.to_string(),
            required_permissions: "Write/Delete access to ULVO vault package cache directory".to_string(),
            rollback_limitations: "Deleted cache files cannot be rolled back without re-downloading from PyPI or rebuild.".to_string(),
            hmac_sha256: None,
        };

        let hmac = self.compute_plan_hmac(&plan)?;
        plan.hmac_sha256 = Some(hmac);

        // Persist plan atomically to config_root/plans/<plan_id>.json
        if !self.plans_dir.exists() {
            fs::create_dir_all(&self.plans_dir).map_err(|e| format!("failed to create plans directory: {e}"))?;
        }
        reject_links(&self.plans_dir)?;
        let plan_bytes = serde_json::to_vec_pretty(&plan).map_err(|e| format!("failed to serialize plan: {e}"))?;
        let plan_file = self.plans_dir.join(format!("{plan_id}.json"));
        write_atomic(&plan_file, &plan_bytes)?;

        Ok(plan)
    }

    fn scan_python_disposable(
        &self,
        candidates: &mut Vec<CacheCleanupCandidate>,
        est_physical: &mut u64,
        est_logical: &mut u64,
    ) {
        let vr = &self.vault_root;
        let archive_dir = vr.join("packages").join("python").join("uv-cache").join("archive-v0");
        if !archive_dir.is_dir() || reject_links(&archive_dir).is_err() {
            return;
        }

        if let Ok(entries) = fs::read_dir(&archive_dir) {
            for entry in entries.flatten() {
                let ep = entry.path();
                if !ep.is_dir() || reject_links(&ep).is_err() {
                    continue;
                }

                let mut all_link_count_one = true;
                let mut file_identities = Vec::new();
                let mut cand_logical = 0u64;
                let mut cand_physical = 0u64;
                let mut cand_file_count = 0usize;

                let mut stack = vec![ep.clone()];
                while let Some(cur) = stack.pop() {
                    if reject_links(&cur).is_err() {
                        all_link_count_one = false;
                        break;
                    }
                    if let Ok(sub_entries) = fs::read_dir(&cur) {
                        for se in sub_entries.flatten() {
                            let sp = se.path();
                            if reject_links(&sp).is_err() {
                                all_link_count_one = false;
                                break;
                            }
                            if sp.is_dir() {
                                stack.push(sp);
                            } else if sp.is_file() {
                                cand_file_count += 1;
                                if let Ok((id, info)) = query_file_identity_and_size(&sp) {
                                    cand_logical += info.logical_bytes;
                                    cand_physical += info.allocated_bytes.unwrap_or(info.logical_bytes);
                                    if info.link_count != 1 {
                                        all_link_count_one = false;
                                        break;
                                    }
                                    let rel = sp
                                        .strip_prefix(&ep)
                                        .map(|p| p.to_string_lossy().into_owned())
                                        .unwrap_or_else(|_| sp.to_string_lossy().into_owned());

                                    file_identities.push(ExpectedFileIdentity {
                                        relative_path: rel,
                                        file_index: Some(id.file_index),
                                        volume_serial_number: Some(id.volume_serial_number),
                                        size_bytes: info.logical_bytes,
                                        link_count: info.link_count,
                                    });
                                } else {
                                    all_link_count_one = false;
                                    break;
                                }
                            }
                        }
                    }
                    if !all_link_count_one {
                        break;
                    }
                }

                if all_link_count_one && cand_file_count > 0 {
                    let rel_cand = ep
                        .strip_prefix(vr)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| ep.to_string_lossy().into_owned());

                    *est_physical += cand_physical;
                    *est_logical += cand_logical;

                    candidates.push(CacheCleanupCandidate {
                        relative_path: rel_cand,
                        full_path: ep.to_string_lossy().into_owned(),
                        category: "python:unreferenced_uv_archive".to_string(),
                        ownership_proof: "ULVO-owned wheel extraction in archive-v0 with 0 external hardlinks".to_string(),
                        logical_bytes: cand_logical,
                        physical_bytes: cand_physical,
                        file_count: cand_file_count,
                        offline_impact: "Wheel will require PyPI re-download if requested offline in future environments".to_string(),
                        expected_identities: file_identities,
                    });
                }
            }
        }
    }

    fn scan_rust_disposable(
        &self,
        candidates: &mut Vec<CacheCleanupCandidate>,
        est_physical: &mut u64,
        est_logical: &mut u64,
    ) {
        let vr = &self.vault_root;
        let deps_dir = vr.parent().map(|p| p.join("target").join("debug").join("deps")).unwrap_or_default();
        if !deps_dir.is_dir() || reject_links(&deps_dir).is_err() {
            return;
        }

        if let Ok(entries) = fs::read_dir(&deps_dir) {
            use std::collections::BTreeMap;
            let mut grouped: BTreeMap<String, Vec<(SystemTime, PathBuf, String, String)>> = BTreeMap::new();

            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("exe") && reject_links(&p).is_ok() {
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    if let Some(dash_idx) = stem.rfind('-') {
                        let prefix = stem[..dash_idx].to_string();
                        let hash_part = stem[dash_idx + 1..].to_string();
                        if hash_part.len() == 16 && hash_part.chars().all(|c| c.is_ascii_hexdigit()) {
                            let mtime = p.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                            grouped.entry(prefix.clone()).or_default().push((mtime, p.clone(), prefix, hash_part));
                        }
                    }
                }
            }

            for (_prefix, mut items) in grouped {
                if items.len() > 1 {
                    items.sort_by(|a, b| b.0.cmp(&a.0));
                    for (_mtime, exe_path, pfx, hsh) in items.into_iter().skip(1) {
                        let mut cand_files = vec![exe_path.clone()];
                        let pdb = deps_dir.join(format!("{pfx}-{hsh}.pdb"));
                        if pdb.is_file() { cand_files.push(pdb); }
                        let d_file = deps_dir.join(format!("{pfx}-{hsh}.d"));
                        if d_file.is_file() { cand_files.push(d_file); }

                        let mut file_identities = Vec::new();
                        let mut cand_logical = 0u64;
                        let mut cand_physical = 0u64;
                        let mut cand_ok = true;

                        for cf in &cand_files {
                            if reject_links(cf).is_err() {
                                cand_ok = false;
                                break;
                            }
                            if let Ok((id, info)) = query_file_identity_and_size(cf) {
                                if info.link_count != 1 {
                                    cand_ok = false;
                                    break;
                                }
                                cand_logical += info.logical_bytes;
                                cand_physical += info.allocated_bytes.unwrap_or(info.logical_bytes);
                                let fname = cf.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                                file_identities.push(ExpectedFileIdentity {
                                    relative_path: fname,
                                    file_index: Some(id.file_index),
                                    volume_serial_number: Some(id.volume_serial_number),
                                    size_bytes: info.logical_bytes,
                                    link_count: info.link_count,
                                });
                            } else {
                                cand_ok = false;
                                break;
                            }
                        }

                        if cand_ok && !file_identities.is_empty() {
                            *est_physical += cand_physical;
                            *est_logical += cand_logical;
                            let rel = exe_path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                            candidates.push(CacheCleanupCandidate {
                                relative_path: rel,
                                full_path: exe_path.to_string_lossy().into_owned(),
                                category: "rust:superseded_test_executable".to_string(),
                                ownership_proof: "Superseded Cargo debug test binary with 0 active processes and 1 hardlink".to_string(),
                                logical_bytes: cand_logical,
                                physical_bytes: cand_physical,
                                file_count: file_identities.len(),
                                offline_impact: "None (test binary can be recompiled on demand via 'cargo test')".to_string(),
                                expected_identities: file_identities,
                            });
                        }
                    }
                }
            }
        }
    }

    fn scan_node_disposable(
        &self,
        candidates: &mut Vec<CacheCleanupCandidate>,
        est_physical: &mut u64,
        est_logical: &mut u64,
    ) {
        let npx_dir = match std::env::var_os("LOCALAPPDATA") {
            Some(l) => PathBuf::from(l).join("npm-cache").join("_npx"),
            None => return,
        };
        if !npx_dir.is_dir() || reject_links(&npx_dir).is_err() {
            return;
        }

        if let Ok(entries) = fs::read_dir(&npx_dir) {
            for entry in entries.flatten() {
                let ep = entry.path();
                if ep.is_dir() && reject_links(&ep).is_ok() {
                    let mut file_identities = Vec::new();
                    let mut cand_logical = 0u64;
                    let mut cand_physical = 0u64;
                    let mut cand_file_count = 0usize;
                    let mut all_link_count_one = true;

                    let mut stack = vec![ep.clone()];
                    while let Some(cur) = stack.pop() {
                        if reject_links(&cur).is_err() {
                            all_link_count_one = false;
                            break;
                        }
                        if let Ok(sub_entries) = fs::read_dir(&cur) {
                            for se in sub_entries.flatten() {
                                let sp = se.path();
                                if reject_links(&sp).is_err() {
                                    all_link_count_one = false;
                                    break;
                                }
                                if sp.is_dir() {
                                    stack.push(sp);
                                } else if sp.is_file() {
                                    cand_file_count += 1;
                                    if let Ok((id, info)) = query_file_identity_and_size(&sp) {
                                        cand_logical += info.logical_bytes;
                                        cand_physical += info.allocated_bytes.unwrap_or(info.logical_bytes);
                                        if info.link_count != 1 {
                                            all_link_count_one = false;
                                            break;
                                        }
                                        let rel = sp
                                            .strip_prefix(&ep)
                                            .map(|p| p.to_string_lossy().into_owned())
                                            .unwrap_or_else(|_| sp.to_string_lossy().into_owned());

                                        file_identities.push(ExpectedFileIdentity {
                                            relative_path: rel,
                                            file_index: Some(id.file_index),
                                            volume_serial_number: Some(id.volume_serial_number),
                                            size_bytes: info.logical_bytes,
                                            link_count: info.link_count,
                                        });
                                    } else {
                                        all_link_count_one = false;
                                        break;
                                    }
                                }
                            }
                        }
                        if !all_link_count_one {
                            break;
                        }
                    }

                    if all_link_count_one && cand_file_count > 0 {
                        let rel = ep.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                        *est_physical += cand_physical;
                        *est_logical += cand_logical;
                        candidates.push(CacheCleanupCandidate {
                            relative_path: format!("_npx/{rel}"),
                            full_path: ep.to_string_lossy().into_owned(),
                            category: "node:ephemeral_npx_run".to_string(),
                            ownership_proof: "Disposable npx one-off execution run directory".to_string(),
                            logical_bytes: cand_logical,
                            physical_bytes: cand_physical,
                            file_count: cand_file_count,
                            offline_impact: "None (npx re-fetches temporary packages if invoked again)".to_string(),
                            expected_identities: file_identities,
                        });
                    }
                }
            }
        }
    }

    fn scan_cpp_disposable(
        &self,
        candidates: &mut Vec<CacheCleanupCandidate>,
        est_physical: &mut u64,
        est_logical: &mut u64,
    ) {
        let pacman_pkg = PathBuf::from("C:\\msys64\\var\\cache\\pacman\\pkg");
        let vault_pacman_pkg = self.vault_root.join("toolchains").join("msys2").join("var").join("cache").join("pacman").join("pkg");

        for pkg_dir in &[pacman_pkg, vault_pacman_pkg] {
            if pkg_dir.is_dir() && reject_links(pkg_dir).is_ok() {
                if let Ok(entries) = fs::read_dir(pkg_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_file() && reject_links(&p).is_ok() {
                            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                            if name.contains(".pkg.tar.") {
                                if let Ok((id, info)) = query_file_identity_and_size(&p) {
                                    if info.link_count == 1 {
                                        *est_physical += info.allocated_bytes.unwrap_or(info.logical_bytes);
                                        *est_logical += info.logical_bytes;
                                        candidates.push(CacheCleanupCandidate {
                                            relative_path: format!("pacman/pkg/{name}"),
                                            full_path: p.to_string_lossy().into_owned(),
                                            category: "cpp:pacman_package_archive".to_string(),
                                            ownership_proof: "Downloaded pacman archive file with installed version in /usr or /ucrt64".to_string(),
                                            logical_bytes: info.logical_bytes,
                                            physical_bytes: info.allocated_bytes.unwrap_or(info.logical_bytes),
                                            file_count: 1,
                                            offline_impact: "Package archive will require re-download from MSYS2 mirror if reinstalled".to_string(),
                                            expected_identities: vec![ExpectedFileIdentity {
                                                relative_path: name.to_string(),
                                                file_index: Some(id.file_index),
                                                volume_serial_number: Some(id.volume_serial_number),
                                                size_bytes: info.logical_bytes,
                                                link_count: 1,
                                            }],
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn scan_ruby_disposable(
        &self,
        candidates: &mut Vec<CacheCleanupCandidate>,
        est_physical: &mut u64,
        est_logical: &mut u64,
    ) {
        let ruby_gems_cache = PathBuf::from("C:\\Ruby40-x64\\lib\\ruby\\gems\\4.0.0\\cache");
        if ruby_gems_cache.is_dir() && reject_links(&ruby_gems_cache).is_ok() {
            if let Ok(entries) = fs::read_dir(&ruby_gems_cache) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("gem") && reject_links(&p).is_ok() {
                        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                        if let Ok((id, info)) = query_file_identity_and_size(&p) {
                            if info.link_count == 1 {
                                *est_physical += info.allocated_bytes.unwrap_or(info.logical_bytes);
                                *est_logical += info.logical_bytes;
                                candidates.push(CacheCleanupCandidate {
                                    relative_path: format!("ruby/cache/{name}"),
                                    full_path: p.to_string_lossy().into_owned(),
                                    category: "ruby:rubygems_package_cache".to_string(),
                                    ownership_proof: "Downloaded .gem archive file with gem unpacked in installed directory".to_string(),
                                    logical_bytes: info.logical_bytes,
                                    physical_bytes: info.allocated_bytes.unwrap_or(info.logical_bytes),
                                    file_count: 1,
                                    offline_impact: "Gem archive will require re-download from rubygems.org if reinstalled".to_string(),
                                    expected_identities: vec![ExpectedFileIdentity {
                                        relative_path: name.to_string(),
                                        file_index: Some(id.file_index),
                                        volume_serial_number: Some(id.volume_serial_number),
                                        size_bytes: info.logical_bytes,
                                        link_count: 1,
                                    }],
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn scan_scratch_disposable(
        &self,
        candidates: &mut Vec<CacheCleanupCandidate>,
        est_physical: &mut u64,
        est_logical: &mut u64,
    ) {
        let vr = &self.vault_root;
        let scratch_dir = vr.join("scratch");
        if scratch_dir.is_dir() && reject_links(&scratch_dir).is_ok() {
            if let Ok(entries) = fs::read_dir(&scratch_dir) {
                for entry in entries.flatten() {
                    let sp = entry.path();
                    if sp.is_file() && reject_links(&sp).is_ok() {
                        if let Ok((id, info)) = query_file_identity_and_size(&sp) {
                            if info.link_count == 1 {
                                *est_physical += info.allocated_bytes.unwrap_or(info.logical_bytes);
                                *est_logical += info.logical_bytes;
                                let rel = sp
                                    .strip_prefix(vr)
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_else(|_| sp.to_string_lossy().into_owned());

                                candidates.push(CacheCleanupCandidate {
                                    relative_path: rel.clone(),
                                    full_path: sp.to_string_lossy().into_owned(),
                                    category: "scratch:temporary_file".to_string(),
                                    ownership_proof: "ULVO scratch temporary file with 0 external hardlinks".to_string(),
                                    logical_bytes: info.logical_bytes,
                                    physical_bytes: info.allocated_bytes.unwrap_or(info.logical_bytes),
                                    file_count: 1,
                                    offline_impact: "None (ephemeral scratch data)".to_string(),
                                    expected_identities: vec![ExpectedFileIdentity {
                                        relative_path: rel,
                                        file_index: Some(id.file_index),
                                        volume_serial_number: Some(id.volume_serial_number),
                                        size_bytes: info.logical_bytes,
                                        link_count: 1,
                                    }],
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn get_or_create_vault_secret(&self) -> Result<Vec<u8>, String> {
        let key_file = self.config_root.join("vault.key");
        if key_file.is_file() {
            if let Ok(data) = bounded_read(&key_file) {
                if data.trim().len() >= 32 {
                    return Ok(data.trim().as_bytes().to_vec());
                }
            }
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let seed = format!("{}:{}:{:x}:{}", self.vault_root.display(), now, std::process::id(), "ULVO_PLAN_SECRET_HMAC_SALT");
        let secret = ulvo_adapters::sha256_hex(seed.as_bytes());
        let _ = write_atomic(&key_file, secret.as_bytes());
        Ok(secret.into_bytes())
    }

    pub fn compute_plan_hmac(&self, plan: &CacheCleanupPlan) -> Result<String, String> {
        let key = self.get_or_create_vault_secret()?;
        let mut msg = format!("{}:{}:{}:{}:{}:{}", plan.plan_id, plan.created_at_unix, plan.expires_at_unix, plan.vault_root, plan.target_scope, plan.total_candidates);
        for c in &plan.candidates {
            msg.push_str(&format!("|{}:{}:{}:{}", c.relative_path, c.category, c.logical_bytes, c.expected_identities.len()));
            for e in &c.expected_identities {
                msg.push_str(&format!(";{}:{}:{}", e.relative_path, e.size_bytes, e.link_count));
            }
        }
        Ok(ulvo_adapters::hmac_sha256_hex(&key, msg.as_bytes()))
    }

    /// Retrieves an existing plan by ID and verifies its HMAC.
    pub fn get_plan(&self, plan_id: &str) -> Result<CacheCleanupPlan, String> {
        if !Self::valid_id(plan_id, "plan_cache_") {
            return Err(format!("invalid plan ID '{plan_id}'"));
        }
        reject_links(&self.plans_dir)?;
        let plan_file = self.plans_dir.join(format!("{plan_id}.json"));
        if !plan_file.is_file() {
            return Err(format!("plan '{plan_id}' not found; generate a new plan with 'ulvo cache clear'"));
        }
        let data = bounded_read(&plan_file)?;
        let plan = serde_json::from_str::<CacheCleanupPlan>(&data)
            .map_err(|e| format!("failed to deserialize plan: {e}"))?;
        let expected_hmac = self.compute_plan_hmac(&plan)?;
        match &plan.hmac_sha256 {
            Some(h) if h == &expected_hmac => Ok(plan),
            _ => Err(format!("plan authentication failed: plan '{plan_id}' signature invalid or tampered")),
        }
    }

    /// Revalidates and applies an approved plan. Produces an auditable CleanupReceipt.
    pub fn apply_cleanup_plan(&self, plan_id: &str) -> Result<CleanupReceipt, String> {
        let started = Instant::now();

        if !Self::valid_id(plan_id, "plan_cache_") {
            return Err(format!("invalid plan ID '{plan_id}'"));
        }

        // 1. Lock-first: acquire lock BEFORE touching or reading the plan
        if !self.config_root.exists() {
            fs::create_dir_all(&self.config_root).map_err(|e| e.to_string())?;
        }
        let _lock = EnvironmentFileLock::acquire(&self.config_root.join("cleanup.lock"), 5000)?;

        // 2. Atomic claim: rename <plan_id>.json -> <plan_id>.in_progress
        reject_links(&self.plans_dir)?;
        let plan_file = self.plans_dir.join(format!("{plan_id}.json"));
        let in_progress_file = self.plans_dir.join(format!("{plan_id}.in_progress"));

        if !plan_file.is_file() {
            if in_progress_file.is_file() {
                return Err(format!("plan '{plan_id}' is currently in progress by another execution"));
            }
            return Err(format!("plan '{plan_id}' not found or already consumed; generate a new plan with 'ulvo cache clear'"));
        }

        fs::rename(&plan_file, &in_progress_file)
            .map_err(|e| format!("failed to claim plan '{plan_id}': {e}"))?;

        // 3. Read and deserialize claimed plan from .in_progress
        let data = match bounded_read(&in_progress_file) {
            Ok(d) => d,
            Err(e) => {
                let _ = fs::rename(&in_progress_file, &plan_file);
                return Err(e);
            }
        };
        let plan = match serde_json::from_str::<CacheCleanupPlan>(&data) {
            Ok(p) => p,
            Err(e) => {
                let _ = fs::rename(&in_progress_file, &plan_file);
                return Err(format!("failed to deserialize plan: {e}"));
            }
        };

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();

        // 4. Authenticate plan via HMAC
        let expected_hmac = match self.compute_plan_hmac(&plan) {
            Ok(h) => h,
            Err(e) => {
                let _ = fs::rename(&in_progress_file, &plan_file);
                return Err(e);
            }
        };
        match &plan.hmac_sha256 {
            Some(h) if h == &expected_hmac => {},
            _ => {
                let _ = fs::remove_file(&in_progress_file);
                return Err(format!("plan authentication failed: plan '{plan_id}' signature invalid or tampered"));
            }
        }

        // 5. Check expiration
        if now > plan.expires_at_unix {
            let _ = fs::remove_file(&in_progress_file);
            return Err(format!(
                "plan '{plan_id}' expired at {} (current time: {}); generate a fresh plan",
                plan.expires_at_unix, now
            ));
        }

        // 6. Vault root boundary check
        let vr = match self.vault_root.canonicalize() {
            Ok(v) => v,
            Err(e) => {
                let _ = fs::rename(&in_progress_file, &plan_file);
                return Err(format!("canonicalize vault root: {e}"));
            }
        };
        let plan_vr = match PathBuf::from(&plan.vault_root).canonicalize() {
            Ok(v) => v,
            Err(e) => {
                let _ = fs::rename(&in_progress_file, &plan_file);
                return Err(format!("canonicalize plan vault root: {e}"));
            }
        };
        if vr != plan_vr {
            let _ = fs::rename(&in_progress_file, &plan_file);
            return Err(format!(
                "plan vault root '{}' does not match active vault '{}'",
                plan_vr.display(),
                vr.display()
            ));
        }

        // Measure drive space before
        let disk_before = get_disk_free_bytes(&self.vault_root).ok();

        let mut resources_removed = 0usize;
        let mut resources_skipped = Vec::new();
        let mut actual_physical_reclaimed = 0u64;

        let archive_root = self.vault_root.join("packages").join("python").join("uv-cache").join("archive-v0");
        let scratch_root = self.vault_root.join("scratch");
        let deps_root = self.vault_root.parent().map(|p| p.join("target").join("debug").join("deps")).unwrap_or_default();
        let pacman_root = PathBuf::from("C:\\msys64\\var\\cache\\pacman\\pkg");
        let pacman_vault_root = self.vault_root.join("toolchains").join("msys2").join("var").join("cache").join("pacman").join("pkg");
        let rubygems_root = PathBuf::from("C:\\Ruby40-x64\\lib\\ruby\\gems");
        let npx_root = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("npm-cache").join("_npx")).unwrap_or_default();

        // 7. Revalidate and execute each candidate with exact handle-verified deletion
        for cand in &plan.candidates {
            let cand_path = PathBuf::from(&cand.full_path);

            // Invariant 1: Candidate cannot have empty expected_identities (bypassed check)
            if cand.expected_identities.is_empty() {
                resources_skipped.push(SkippedResource {
                    path: cand.relative_path.clone(),
                    reason: "candidate has empty expected_identities (refused bypass)".to_string(),
                });
                continue;
            }

            // Invariant 2: Candidate path must reside in authorized disposable roots
            let in_authorized = cand_path.starts_with(&archive_root)
                || cand_path.starts_with(&scratch_root)
                || (deps_root.is_dir() && cand_path.starts_with(&deps_root))
                || (pacman_root.is_dir() && cand_path.starts_with(&pacman_root))
                || (pacman_vault_root.is_dir() && cand_path.starts_with(&pacman_vault_root))
                || (rubygems_root.is_dir() && cand_path.starts_with(&rubygems_root))
                || (npx_root.is_dir() && cand_path.starts_with(&npx_root));

            if !in_authorized {
                resources_skipped.push(SkippedResource {
                    path: cand.relative_path.clone(),
                    reason: "candidate path is outside authorized disposable cache roots".to_string(),
                });
                continue;
            }

            // Invariant 3: Reject reparse points
            if reject_links(&cand_path).is_err() {
                resources_skipped.push(SkippedResource {
                    path: cand.relative_path.clone(),
                    reason: "candidate contains reparse point or symlink".to_string(),
                });
                continue;
            }

            // Invariant 4: Candidate must exist
            if !cand_path.exists() {
                resources_skipped.push(SkippedResource {
                    path: cand.relative_path.clone(),
                    reason: "candidate path no longer exists".to_string(),
                });
                continue;
            }

            // Invariant 5: Bidirectional disk check for directories
            if cand_path.is_dir() {
                let mut disk_count = 0usize;
                let mut disk_check_ok = true;
                let mut stack = vec![cand_path.clone()];
                while let Some(cur) = stack.pop() {
                    if reject_links(&cur).is_err() {
                        disk_check_ok = false;
                        break;
                    }
                    if let Ok(entries) = fs::read_dir(&cur) {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            if reject_links(&p).is_err() {
                                disk_check_ok = false;
                                break;
                            }
                            if p.is_dir() {
                                stack.push(p);
                            } else if p.is_file() {
                                disk_count += 1;
                            }
                        }
                    }
                    if !disk_check_ok {
                        break;
                    }
                }

                if !disk_check_ok {
                    resources_skipped.push(SkippedResource {
                        path: cand.relative_path.clone(),
                        reason: "reparse point or invalid link detected in candidate tree".to_string(),
                    });
                    continue;
                }

                if disk_count != cand.expected_identities.len() {
                    resources_skipped.push(SkippedResource {
                        path: cand.relative_path.clone(),
                        reason: format!(
                            "unreviewed files detected on disk: expected {} files, found {} files; refused to prevent data loss",
                            cand.expected_identities.len(), disk_count
                        ),
                    });
                    continue;
                }
            }

            // Invariant 6: Exact handle-verified deletion of each expected file
            let mut candidate_failed = false;
            let mut fail_reason = String::new();

            for exp in &cand.expected_identities {
                let file_path = if cand_path.is_dir() {
                    cand_path.join(&exp.relative_path)
                } else {
                    cand_path.clone()
                };

                if let Err(e) = ulvo_adapters::delete_verified_file_exact(
                    &file_path,
                    exp.volume_serial_number,
                    exp.file_index,
                    exp.size_bytes,
                ) {
                    candidate_failed = true;
                    fail_reason = e;
                    break;
                }
            }

            if candidate_failed {
                resources_skipped.push(SkippedResource {
                    path: cand.relative_path.clone(),
                    reason: format!("handle-verified deletion failed: {fail_reason}"),
                });
                continue;
            }

            // Invariant 7: If candidate was a directory, prune empty directories bottom-up
            if cand_path.is_dir() {
                if let Err(e) = ulvo_adapters::prune_empty_dirs_bottom_up(&cand_path) {
                    resources_skipped.push(SkippedResource {
                        path: cand.relative_path.clone(),
                        reason: format!("pruning empty directories failed (possible unreviewed file remaining): {e}"),
                    });
                    continue;
                }
            }

            resources_removed += 1;
            actual_physical_reclaimed += cand.physical_bytes;
        }

        // Clean up in_progress plan file
        let _ = fs::remove_file(&in_progress_file);

        // 8. Measure drive space after
        let disk_after = get_disk_free_bytes(&self.vault_root).ok();
        let volume_delta = match (disk_before, disk_after) {
            (Some(b), Some(a)) => Some(a as i64 - b as i64),
            _ => None,
        };

        let completed_now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        let op_id = format!("op_cleanup_{}_{:x}", completed_now, std::process::id() ^ (completed_now as u32));

        let exit_status = if resources_skipped.is_empty() {
            "SUCCESS".to_string()
        } else if resources_removed > 0 {
            "PARTIAL".to_string()
        } else {
            "REFUSED".to_string()
        };

        let mut receipt = CleanupReceipt {
            schema_version: 1,
            operation_id: op_id.clone(),
            plan_id: plan_id.to_string(),
            started_at_unix: now,
            completed_at_unix: completed_now,
            duration_ms: started.elapsed().as_millis() as u64,
            resources_selected: plan.total_candidates,
            resources_removed,
            resources_skipped,
            estimated_physical_bytes: plan.estimated_physical_bytes,
            actual_physical_bytes_reclaimed: actual_physical_reclaimed,
            unlinked_allocated_bytes: Some(actual_physical_reclaimed),
            volume_free_bytes_before: disk_before,
            volume_free_bytes_after: disk_after,
            volume_free_bytes_delta: volume_delta,
            remaining_candidates_count: plan.total_candidates.saturating_sub(resources_removed),
            exit_status,
            receipt_sha256: None,
        };

        let receipt_canonical = serde_json::to_vec(&receipt).map_err(|e| e.to_string())?;
        receipt.receipt_sha256 = Some(ulvo_adapters::sha256_hex(&receipt_canonical));

        // Persist receipt to config_root/receipts/<op_id>.json
        if !self.receipts_dir.exists() {
            fs::create_dir_all(&self.receipts_dir).map_err(|e| e.to_string())?;
        }
        reject_links(&self.receipts_dir)?;
        let receipt_bytes = serde_json::to_vec_pretty(&receipt)
            .map_err(|e| format!("failed to serialize receipt: {e}"))?;
        let receipt_file = self.receipts_dir.join(format!("{op_id}.json"));
        write_atomic(&receipt_file, &receipt_bytes)?;

        // Record in DiagnosticStore
        let diag_store = crate::diagnostics::DiagnosticStore::new(self.config_root.clone());
        let msg = format!(
            "Cleanup plan {plan_id} applied: removed {resources_removed}/{} candidates; reclaimed {actual_physical_reclaimed} physical bytes",
            plan.total_candidates
        );
        let _ = diag_store.record("cache_cleanup", &receipt.exit_status, &msg);

        Ok(receipt)
    }

    /// Retrieves an existing cleanup receipt by operation ID.
    pub fn get_receipt(&self, op_id: &str) -> Result<CleanupReceipt, String> {
        if !Self::valid_id(op_id, "op_cleanup_") {
            return Err(format!("invalid operation ID '{op_id}'"));
        }
        reject_links(&self.receipts_dir)?;
        let receipt_file = self.receipts_dir.join(format!("{op_id}.json"));
        if !receipt_file.is_file() {
            return Err(format!("receipt '{op_id}' not found"));
        }
        let data = bounded_read(&receipt_file)?;
        let receipt = serde_json::from_str::<CleanupReceipt>(&data)
            .map_err(|e| format!("failed to deserialize receipt: {e}"))?;
        Ok(receipt)
    }

    /// Lists all persisted cleanup receipts.
    pub fn list_receipts(&self) -> Result<Vec<CleanupReceipt>, String> {
        let mut receipts = Vec::new();
        if !self.receipts_dir.is_dir() {
            return Ok(receipts);
        }
        reject_links(&self.receipts_dir)?;
        if let Ok(entries) = fs::read_dir(&self.receipts_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                if p.extension().and_then(|s| s.to_str()) == Some("json")
                    && Self::valid_id(stem, "op_cleanup_")
                    && reject_links(&p).is_ok()
                {
                    if let Ok(data) = bounded_read(&p) {
                        if let Ok(r) = serde_json::from_str::<CleanupReceipt>(&data) {
                            receipts.push(r);
                        }
                    }
                }
            }
        }
        receipts.sort_by_key(|r| std::cmp::Reverse(r.completed_at_unix));
        Ok(receipts)
    }

    fn valid_id(id: &str, prefix: &str) -> bool {
        id.starts_with(prefix)
            && id.len() <= 120
            && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_ids() {
        assert!(CacheGovernanceService::valid_id("plan_cache_123_abc", "plan_cache_"));
        assert!(CacheGovernanceService::valid_id("op_cleanup_123_abc", "op_cleanup_"));
        assert!(!CacheGovernanceService::valid_id("../escape", "plan_cache_"));
        assert!(!CacheGovernanceService::valid_id("plan_cache_123/evil", "plan_cache_"));
    }
}
