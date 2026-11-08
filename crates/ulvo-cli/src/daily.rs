use crate::ui;
use std::path::{Path, PathBuf};
use crate::{CacheCommands, Commands, EnvCommands, LogCommands, ProjectCommands};

pub fn is_inspection(command: Option<&Commands>) -> bool {
    matches!(command, None | Some(Commands::Status | Commands::Ls | Commands::Info { .. }
        | Commands::Ps | Commands::Inventory { .. } | Commands::Inspect { .. }
        | Commands::Doctor { .. } | Commands::Logs { command: None | Some(LogCommands::List | LogCommands::Show { .. }) }
        | Commands::Cache { subcommand: None | Some(CacheCommands::Ls { .. } | CacheCommands::Status | CacheCommands::History) }
        | Commands::Env { subcommand: None | Some(EnvCommands::Status { .. } | EnvCommands::Audit) }
        | Commands::Project { subcommand: ProjectCommands::Inspect { .. } | ProjectCommands::Status { .. }
            | ProjectCommands::Resolve { .. } | ProjectCommands::Connector { .. } | ProjectCommands::Doctor { .. } }))
}

/// Use the existing read-only registry loader, never the service's scan-on-empty
/// list operation. No state or schema is introduced for the convenience commands.
fn registry(vault: &Path) -> Result<ulvo_discovery::ProjectRegistry, String> {
    ulvo_discovery::ProjectRegistry::load_or_create(vault, None)
}

pub fn project_path(vault: &Path, explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        // Preserve the gateway's existing explicit-path validation/semantics.
        return Ok(path.to_path_buf());
    }
    resolve_current(&std::env::current_dir().map_err(|e| e.to_string())?, &registry(vault)?)
}

fn resolve_current(cwd: &Path, registry: &ulvo_discovery::ProjectRegistry) -> Result<PathBuf, String> {
    ulvo_adapters::reject_links(cwd)?;
    let cwd = cwd.canonicalize().map_err(|e| format!("current directory: {e}"))?;
    if !cwd.is_dir() { return Err("current project directory is not a directory".into()); }
    for root in cwd.ancestors() {
        // Registry paths are canonical by contract. Compare whole normalized
        // paths without probing every recorded project (possibly offline disks).
        let matches: Vec<_> = registry.projects().iter().filter(|p| {
            let recorded = ulvo_core::strip_unc_prefix(Path::new(&p.canonical_path));
            let current = ulvo_core::strip_unc_prefix(root);
            if cfg!(windows) { recorded.to_string_lossy().eq_ignore_ascii_case(&current.to_string_lossy()) }
            else { recorded == current }
        }).collect();
        if matches.len() > 1 {
            return Err(format!("ambiguous project registry entries at {}; use an explicit project path and repair the registry", root.display()));
        }
        if matches.iter().any(|p| matches!(p.registration_state,
            ulvo_core::ProjectRegistrationState::Blocked | ulvo_core::ProjectRegistrationState::Unavailable
            | ulvo_core::ProjectRegistrationState::Missing)) {
            return Err(format!("nearest project is blocked or unavailable at {}; inspect it explicitly", root.display()));
        }
        let manifest = root.join(".ulvo/manifest.toml");
        if manifest.exists() {
            let inspected = ulvo_discovery::inspect(root)?;
            if inspected.ulvo_manifest.is_none() {
                return Err(format!("invalid nearest ULVO connector at {}; inspect or repair it explicitly", root.display()));
            }
            return Ok(root.to_path_buf());
        }
        if !matches.is_empty() { return Ok(root.to_path_buf()); }
        // An unregistered nested native project is a boundary. Do not silently
        // run its parent's environment in a monorepo; explicit paths remain usable.
        if ["pyproject.toml", "requirements.txt", "setup.py", "Cargo.toml", "package.json", "go.mod", "pom.xml", "build.gradle", "build.gradle.kts", "Gemfile", "CMakeLists.txt", ".git", ".ulvo"]
            .iter().any(|name| root.join(name).exists()) {
            return Err(format!("unregistered project boundary at {}; select an explicit project path or review onboarding", root.display()));
        }
    }
    Err("no registered project or valid ULVO connector above the current directory; use an explicit project path or review 'ulvo project onboard'".into())
}

fn print_field(t: &ui::Theme, label: &str, value: &str, col_width: usize) {
    let clean_val = ui::clean(value);
    let label_chars = label.chars().count();
    let inline = t.width >= 45 && label_chars + 2 < col_width;
    if inline {
        let pad = col_width.saturating_sub(label_chars);
        let indent = 2 + col_width;
        let val_width = t.width.saturating_sub(indent).max(1);
        let lines = ui::wrap(&clean_val, val_width);
        println!("  {}{}{}", t.paint(label, ui::Tone::Heading, false), " ".repeat(pad), lines[0]);
        for line in lines.iter().skip(1) {
            println!("{}{line}", " ".repeat(indent));
        }
    } else {
        let label_width = t.width.saturating_sub(2).max(1);
        for l in ui::wrap(label, label_width) {
            println!("  {}", t.paint(&l, ui::Tone::Heading, false));
        }
        let val_width = t.width.saturating_sub(4).max(1);
        for v in ui::wrap(&clean_val, val_width) {
            println!("    {v}");
        }
    }
}

pub fn status(vault: &Path, json: bool) -> Result<i32, String> {
    let reg = registry(vault)?;
    let current = resolve_current(&std::env::current_dir().map_err(|e| e.to_string())?, &reg);
    if json {
        let current_path = current.as_ref().ok().map(|p| ulvo_core::strip_unc_prefix(p).to_path_buf());
        ui::json(serde_json::json!({"schema_version": 1, "version": env!("CARGO_PKG_VERSION"),
            "registered_projects": reg.projects().len(), "vault_exists": vault.is_dir(),
            "current_project": current_path, "project_diagnostic": current.err()}));
    } else {
        let t = ui::theme();
        let diamond = if t.unicode { "◆" } else { "*" };
        let bullet = if t.unicode { "●" } else { "*" };
        let arrow = if t.unicode { "›" } else { ">" };
        let div_char = if t.unicode { "─" } else { "-" };

        let current_display = current.as_ref()
            .map(|p| ulvo_core::strip_unc_prefix(p).display().to_string())
            .unwrap_or_else(|_| "None selected".into());

        let vault_display = ulvo_core::strip_unc_prefix(vault).display().to_string();

        let divider_len = 55.min(t.width.saturating_sub(2));
        let divider_str = div_char.repeat(divider_len);

        let title_left = format!("  {diamond} ULVO");
        let version_tag = format!("v{}", env!("CARGO_PKG_VERSION"));
        let title_chars = title_left.chars().count();
        let target_col = 57.min(t.width);
        if target_col > title_chars + version_tag.len() + 1 {
            let pad = target_col - title_chars - version_tag.len();
            let header_line = format!("{}{}{}", title_left, " ".repeat(pad), version_tag);
            println!("{}", t.paint(&header_line, ui::Tone::Heading, false));
        } else {
            let header_line = format!("{} {}", title_left, version_tag);
            for line in ui::wrap(&header_line, t.width.max(1)) {
                println!("{}", t.paint(&line, ui::Tone::Heading, false));
            }
        }

        let subtitle = "Universal Language & Virtual Environment Orchestrator";
        for sub_line in ui::wrap(subtitle, t.width.saturating_sub(2).max(1)) {
            println!("{}", t.paint(&format!("  {sub_line}"), ui::Tone::Muted, false));
        }

        println!("{}", t.paint(&format!("  {divider_str}"), ui::Tone::Muted, false));
        println!();

        println!("{}", t.paint("  WORKSPACE", ui::Tone::Heading, false));
        print_field(t, &format!("{bullet} Vault"), &vault_display, 14);
        print_field(t, &format!("{bullet} Project"), &current_display, 14);
        print_field(t, &format!("{bullet} Agent"), "Not queried", 14);
        print_field(t, &format!("{bullet} Status"), "No health check performed", 14);
        println!();

        println!("{}", t.paint("  QUICK START", ui::Tone::Heading, false));
        print_field(t, &format!("{arrow} ulvo ls"), "Browse projects", 26);
        print_field(t, &format!("{arrow} ulvo info"), "Inspect current project", 26);
        print_field(t, &format!("{arrow} ulvo env"), "Environment status", 26);
        print_field(t, &format!("{arrow} ulvo cache"), "Manage caches", 26);
        print_field(t, &format!("{arrow} ulvo doctor"), "Run diagnostics", 26);
        println!();

        println!("{}", t.paint(&format!("  {divider_str}"), ui::Tone::Muted, false));
        let footer = "Run ulvo --help for all commands.";
        for foot_line in ui::wrap(footer, t.width.saturating_sub(2).max(1)) {
            println!("{}", t.paint(&format!("  {foot_line}"), ui::Tone::Muted, false));
        }
    }
    Ok(0)
}

pub fn list(vault: &Path, json: bool) -> Result<i32, String> {
    let reg = registry(vault)?;
    if json { ui::json(serde_json::to_string_pretty(reg.projects()).map_err(|e| e.to_string())?); }
    else {
        crate::ui::heading(format!("{} recorded projects (no scan)", reg.projects().len()));
        crate::ui::table(&["State","Project","Path"],reg.projects().iter().map(|p|vec![format!("{:?}",p.registration_state),p.name.clone(),p.canonical_path.clone()]).collect());
    }
    Ok(0)
}

pub fn processes(vault: &Path, json: bool) -> Result<i32, String> {
    let orchestrator = ulvo_discovery::ProjectOrchestrator::new(vault.to_path_buf())?;
    let report = orchestrator.audit_vault_environments()?;
    let active: Vec<_> = report.items.into_iter().filter(|p| !p.active_pids.is_empty()).collect();
    if json { ui::json(serde_json::to_string_pretty(&active).map_err(|e| e.to_string())?); }
    else {
        crate::ui::line(format!("{} environments with active ULVO process records", active.len()));
        for item in active { crate::ui::line(format!("{:?}  {:?}", item.project_path, item.active_pids)); }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};

    fn fixture() -> PathBuf {
        let p = std::env::temp_dir().join(format!("ulvo_daily_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&p).unwrap(); p
    }
    fn connector(p: &Path) {
        fs::create_dir_all(p.join(".ulvo")).unwrap();
        fs::write(p.join(".ulvo/manifest.toml"), "schema_version = 1\n[project]\nname = 'fixture'\n[runtimes]\npython = '3.11'\n").unwrap();
    }
    #[test]
    fn nearest_connector_nested_boundary_and_invalid_manifest() {
        let p = fixture(); let root = p.join("project space Ω"); connector(&root);
        let nested = root.join("nested"); let cwd = nested.join("src"); fs::create_dir_all(&cwd).unwrap();
        let reg = registry(&p.join("absent vault")).unwrap();
        assert_eq!(resolve_current(&cwd, &reg).unwrap(), root.canonicalize().unwrap());
        fs::write(nested.join("Cargo.toml"), "[package]\nname='nested'\n").unwrap();
        assert!(resolve_current(&cwd, &reg).unwrap_err().contains("boundary"));
        connector(&nested);
        assert_eq!(resolve_current(&cwd, &reg).unwrap(), nested.canonicalize().unwrap());
        fs::write(nested.join(".ulvo/manifest.toml"), "not valid toml = [").unwrap();
        assert!(resolve_current(&cwd, &reg).is_err());
        assert!(!p.join("absent vault").exists());
        assert!(resolve_current(&p.join("missing"), &reg).is_err());
    }
    #[test]
    fn duplicate_registry_roots_fail_and_readonly_loading_does_not_scan() {
        let p = fixture(); let root = p.join("project"); connector(&root);
        let vault = p.join("vault"); let mut reg = registry(&vault).unwrap();
        reg.register_project(&root).unwrap();
        let file = vault.join("registry/projects.json"); let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let duplicate = data["projects"][0].clone(); data["projects"].as_array_mut().unwrap().push(duplicate);
        fs::write(&file, serde_json::to_vec(&data).unwrap()).unwrap();
        let before = fs::read(&file).unwrap(); let reg = registry(&vault).unwrap();
        assert!(resolve_current(&root, &reg).unwrap_err().contains("ambiguous"));
        assert_eq!(fs::read(file).unwrap(), before);
    }
}
