use std::fs;
use std::path::{Path, PathBuf};
use clap::Subcommand;
use ulvo_core::ResourceRemovePlan;
use ulvo_services::{AcquireOptions, ResourceLifecycleService};

#[derive(Subcommand, Debug)]
pub enum ResourceCommands {
    /// List managed (and optionally external) resources
    List {
        #[arg(long)]
        ecosystem: Option<String>,
        #[arg(long)]
        ownership: Option<String>,
        #[arg(long)]
        include_external: bool,
    },
    /// Discover external resources (Scoop, WinGet, System, Toolchain managers)
    Discover {
        #[arg(long)]
        ecosystem: Option<String>,
        #[arg(long)]
        verify: bool,
    },
    /// Inspect a resource by canonical ID or unambiguous selector
    Inspect {
        target: String,
    },
    /// List multi-vendor distributions and acquisition support policies
    Distributions {
        name: Option<String>,
    },
    /// Check project compatibility files (.python-version, .java-version, .nvmrc)
    Compatibility {
        #[arg(default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        ecosystem: Option<String>,
    },
    /// Acquire a verified runtime, JDK, or package variant into its canonical vault path
    Acquire {
        name: String,
        #[arg(long)]
        vendor: Option<String>,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        abi: Option<String>,
        #[arg(long)]
        variant: Option<String>,
        #[arg(long)]
        set_default: bool,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        offline: bool,
    },
    /// Select a resource as ULVO global default or bind it to a project
    Select {
        canonical_id: String,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Resolve active resource using precedence (override > project binding > compatibility > default > fallback)
    Resolve {
        ecosystem: String,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long = "override")]
        override_id: Option<String>,
    },
    /// Execute a command using the resolved resource under active lease protection
    Exec {
        ecosystem: String,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long = "override")]
        override_id: Option<String>,
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Non-destructive update: installs newer version alongside existing version
    Update {
        target: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        vendor: Option<String>,
        #[arg(long)]
        set_default: bool,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Plan or apply repair for a managed resource
    Repair {
        canonical_id: String,
        #[arg(long)]
        apply: bool,
    },
    /// Plan-bound fail-closed removal of a ULVO-managed resource
    Remove {
        canonical_id: Option<String>,
        #[arg(long)]
        plan_out: Option<PathBuf>,
        #[arg(long)]
        apply_plan: Option<PathBuf>,
    },
    /// Canonical storage & deduplication governance report
    Storage,
    /// Manage explicit resource leases
    Lease {
        #[command(subcommand)]
        subcommand: LeaseCommands,
    },
}

#[derive(Subcommand, Debug)]
pub enum LeaseCommands {
    List,
    Acquire {
        canonical_id: String,
        #[arg(long, default_value = "manual_cli_lease")]
        purpose: String,
        #[arg(long)]
        project: Option<String>,
    },
    Release {
        lease_id: String,
    },
}

pub fn run_resource(sub: Option<ResourceCommands>, vault_root: &Path, json: bool) -> Result<i32, String> {
    let svc = ResourceLifecycleService::new(vault_root);
    let cmd = sub.unwrap_or(ResourceCommands::List {
        ecosystem: None,
        ownership: None,
        include_external: false,
    });

    match cmd {
        ResourceCommands::List { ecosystem, ownership, include_external } => {
            let items = svc.list_resources(ecosystem.as_deref(), ownership.as_deref(), include_external);
            if json {
                println!("{}", serde_json::to_string_pretty(&items).unwrap_or_default());
            } else if items.is_empty() {
                println!("No resources registered. Use `ulvo resource acquire <name>` or `ulvo resource discover`.");
            } else {
                for r in &items {
                    println!(
                        "{}  [{}]  {}  ({})",
                        r.canonical_id,
                        r.ownership.as_code(),
                        r.install_path,
                        if r.verified { "verified" } else { "unverified" }
                    );
                }
            }
            Ok(0)
        }
        ResourceCommands::Discover { ecosystem, verify } => {
            let items = svc.discover_external(ecosystem.as_deref(), verify);
            if json {
                println!("{}", serde_json::to_string_pretty(&items).unwrap_or_default());
            } else {
                println!("Discovered {} external resource(s):", items.len());
                for r in &items {
                    println!(
                        "  {}  [{}]  {}",
                        r.canonical_id,
                        r.ownership.as_code(),
                        r.executable_path.as_deref().unwrap_or(&r.install_path)
                    );
                }
            }
            Ok(0)
        }
        ResourceCommands::Inspect { target } => {
            let rec = svc.inspect_resource(&target)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rec).unwrap_or_default());
            } else {
                println!("Canonical ID: {}", rec.canonical_id);
                println!("Ownership:    {}", rec.ownership.as_code());
                println!("Install Path: {}", rec.install_path);
                if let Some(ref exe) = rec.executable_path {
                    println!("Executable:   {}", exe);
                }
                println!("Verified:     {}", rec.verified);
                if let Some(ref out) = rec.verification_output {
                    println!("Probe:        {}", out);
                }
            }
            Ok(0)
        }
        ResourceCommands::Distributions { name } => {
            let dists = svc.distributions(name.as_deref());
            if json {
                println!("{}", serde_json::to_string_pretty(&dists).unwrap_or_default());
            } else {
                for d in &dists {
                    println!(
                        "{:<8} {:<24} [{:?}]  {}  versions={}",
                        d.ecosystem,
                        d.vendor,
                        d.acquisition_support,
                        d.display_name,
                        d.supported_versions.join(",")
                    );
                }
            }
            Ok(0)
        }
        ResourceCommands::Compatibility { project, ecosystem } => {
            let rep = svc.check_compatibility(&project, ecosystem.as_deref());
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!("Project: {} (all_compatible={})", rep.project_path, rep.all_compatible);
                for it in &rep.items {
                    println!(
                        "  {} ({} = {}): {} -> {}",
                        it.ecosystem, it.source_file, it.constraint,
                        if it.compatible { "COMPATIBLE" } else { "MISSING" },
                        it.diagnostic
                    );
                }
            }
            Ok(0)
        }
        ResourceCommands::Acquire { name, vendor, version, abi, variant, set_default, project, offline } => {
            let res = svc.acquire(&AcquireOptions {
                name,
                vendor,
                version,
                abi,
                variant,
                set_default,
                project_path: project,
                offline,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
            } else {
                println!(
                    "Acquired {} -> {} (already_present={}, reused_cas={})",
                    res.record.canonical_id,
                    res.record.install_path,
                    res.already_present,
                    res.reused_cas_archive
                );
            }
            Ok(0)
        }
        ResourceCommands::Select { canonical_id, project } => {
            let rec = match project {
                Some(ref p) => svc.bind_project(p, &canonical_id)?,
                None => svc.select_global(&canonical_id)?,
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&rec).unwrap_or_default());
            } else if let Some(p) = project {
                println!("Bound project {} -> {}", p.display(), rec.canonical_id);
            } else {
                println!("Set ULVO global default for {} -> {}", rec.identity.ecosystem, rec.canonical_id);
            }
            Ok(0)
        }
        ResourceCommands::Resolve { ecosystem, project, override_id } => {
            let res = svc.resolve(&ecosystem, project.as_deref(), override_id.as_deref());
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
            } else {
                println!(
                    "Resolved {}: {} (scope={:?}) - {}",
                    res.ecosystem,
                    res.selected_canonical_id.as_deref().unwrap_or("<none>"),
                    res.scope,
                    res.reason
                );
            }
            Ok(0)
        }
        ResourceCommands::Exec { ecosystem, project, override_id, command } => {
            let res = svc.exec_with_resource(&ecosystem, project.as_deref(), override_id.as_deref(), &command)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
            } else {
                print!("{}", res.stdout);
                eprint!("{}", res.stderr);
            }
            Ok(res.exit_code)
        }
        ResourceCommands::Update { target, to, vendor, set_default, project } => {
            let res = svc.update(&target, &to, vendor.as_deref(), set_default, project.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
            } else {
                println!("{}", res.message);
                println!("  Previous preserved: {}", res.previous_preserved);
            }
            Ok(0)
        }
        ResourceCommands::Repair { canonical_id, apply } => {
            if apply {
                let res = svc.apply_repair(&canonical_id)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                } else {
                    println!("{} (healthy_after={})", res.message, res.healthy_after);
                }
            } else {
                let plan = svc.plan_repair(&canonical_id)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&plan).unwrap_or_default());
                } else {
                    println!("Repair plan for {} (healthy={}): {} issue(s)", plan.canonical_id, plan.healthy, plan.issues.len());
                    for i in &plan.issues {
                        println!("  [{}] {}: {}", i.severity, i.code, i.message);
                    }
                }
            }
            Ok(0)
        }
        ResourceCommands::Remove { canonical_id, plan_out, apply_plan } => {
            if let Some(plan_file) = apply_plan {
                let raw = fs::read_to_string(&plan_file)
                    .map_err(|e| format!("cannot read removal plan {}: {e}", plan_file.display()))?;
                let plan: ResourceRemovePlan = serde_json::from_str(&raw)
                    .map_err(|e| format!("invalid removal plan JSON: {e}"))?;
                let res = svc.apply_remove(&plan)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                } else {
                    println!("{}", res.message);
                }
                return Ok(0);
            }
            let cid = canonical_id.ok_or("provide <canonical_id> to plan removal or --apply-plan <file>")?;
            let plan = svc.plan_remove(&cid)?;
            if let Some(ref out_path) = plan_out {
                let body = serde_json::to_string_pretty(&plan).unwrap_or_default();
                fs::write(out_path, body)
                    .map_err(|e| format!("cannot write plan to {}: {e}", out_path.display()))?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&plan).unwrap_or_default());
            } else {
                println!(
                    "Removal plan {} for {} (allowed={}, reclaimable={} bytes, hash={})",
                    plan.plan_id, plan.canonical_id, plan.allowed, plan.reclaimable_bytes, plan.plan_hash
                );
                for r in &plan.refusal_reasons {
                    println!("  REFUSED: {r}");
                }
            }
            Ok(0)
        }
        ResourceCommands::Storage => {
            let rep = svc.storage_governance();
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    "Managed resources: {} ({} bytes), External: {}, CAS downloads: {} bytes, Exact duplicates: {}",
                    rep.managed_count,
                    rep.total_managed_bytes,
                    rep.external_count,
                    rep.cas_download_cache_bytes,
                    rep.exact_identity_duplicates.len()
                );
                for g in &rep.coexistence_groups {
                    println!(
                        "  {}:{} -> {} distinct identity(s), vendors=[{}], versions=[{}]",
                        g.ecosystem,
                        g.name,
                        g.distinct_identities.len(),
                        g.distinct_vendors.join(", "),
                        g.distinct_versions.join(", ")
                    );
                }
            }
            Ok(0)
        }
        ResourceCommands::Lease { subcommand } => match subcommand {
            LeaseCommands::List => {
                let leases = svc.list_leases();
                if json {
                    println!("{}", serde_json::to_string_pretty(&leases).unwrap_or_default());
                } else {
                    println!("Active resource leases: {}", leases.len());
                    for l in &leases {
                        println!("  {} -> {} (pid={}, purpose={})", l.lease_id, l.canonical_id, l.holder_pid, l.purpose);
                    }
                }
                Ok(0)
            }
            LeaseCommands::Acquire { canonical_id, purpose, project } => {
                let l = svc.acquire_lease(&canonical_id, &purpose, project)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&l).unwrap_or_default());
                } else {
                    println!("Acquired lease {} for {}", l.lease_id, l.canonical_id);
                }
                Ok(0)
            }
            LeaseCommands::Release { lease_id } => {
                let released = svc.release_lease(&lease_id)?;
                if json {
                    println!("{}", serde_json::json!({ "lease_id": lease_id, "released": released }));
                } else {
                    println!("Lease {} released={}", lease_id, released);
                }
                Ok(0)
            }
        },
    }
}
