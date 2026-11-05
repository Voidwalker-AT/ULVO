use std::path::{Component, Path, PathBuf};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedPaths {
    pub config_root: PathBuf,
    pub vault_root: PathBuf,
    pub source: String,
    pub workspace_roots: Vec<PathBuf>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct BootstrapPreferences {
    #[serde(default)]
    pub vault_path: Option<PathBuf>,
    #[serde(default)]
    pub workspace_roots: Vec<PathBuf>,
    #[serde(default)]
    pub ecosystems: Vec<String>,
    #[serde(default)]
    pub enable_background_agent: bool,
}

pub fn validate_absolute_directory(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || path.parent().is_none()
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || path.as_os_str().to_string_lossy().contains('\0') {
        return Err("configuration paths must be absolute, normalized non-root directories".into());
    }
    crate::reject_links(path)?;
    if path.exists() && !path.is_dir() { return Err("configuration path is not a directory".into()); }
    Ok(path.to_path_buf())
}

#[cfg(windows)]
pub fn windows_root() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    extern "system" { fn GetWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32; }
    let mut buffer = vec![0u16; 32768];
    let n = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if n == 0 || n >= buffer.len() { return Err("Windows directory query failed".into()); }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..n])))
}
#[cfg(not(windows))]
pub fn windows_root() -> Result<PathBuf, String> { Err("Windows platform required".into()) }

pub fn trusted_nvidia_smi() -> Option<PathBuf> {
    let path = windows_root().ok()?.join("System32/nvidia-smi.exe");
    if path.is_file() && crate::reject_links(&path).is_ok() { Some(path) } else { None }
}

#[cfg(windows)]
pub fn user_data_root() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
    #[link(name = "shell32")]
    extern "system" { fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut std::ffi::c_void, path: *mut *mut u16) -> i32; }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut std::ffi::c_void, mode: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(memory: *mut std::ffi::c_void);
    }
    let local = Guid { a: 0xf1b32785, b: 0x6fba, c: 0x4fcf, d: [0x9d,0x55,0x7b,0x8e,0x7f,0x15,0x70,0x91] };
    let initialized = unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
    let mut ptr = std::ptr::null_mut();
    let result = unsafe { SHGetKnownFolderPath(&local, 0x4000, std::ptr::null_mut(), &mut ptr) };
    let path = if result >= 0 && !ptr.is_null() {
        let mut length = 0;
        while length < 32768 && unsafe { *ptr.add(length) } != 0 { length += 1; }
        if length == 32768 { Err("known-folder path exceeds Windows path limit".into()) }
        else { Ok(PathBuf::from(std::ffi::OsString::from_wide(unsafe { std::slice::from_raw_parts(ptr, length) })).join("ULVO")) }
    } else { Err(format!("cannot resolve Windows LocalAppData known folder: HRESULT {result:#x}")) };
    if !ptr.is_null() { unsafe { CoTaskMemFree(ptr as *mut _) }; }
    if initialized >= 0 { unsafe { CoUninitialize() }; }
    path
}

#[cfg(not(windows))]
pub fn user_data_root() -> Result<PathBuf, String> {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .map(|p| p.join("ulvo")).ok_or("user data directory unavailable".into())
}

pub fn resolve_paths(explicit_vault: Option<&Path>, explicit_config: Option<&Path>) -> Result<ResolvedPaths, String> {
    let config = explicit_config.map(Path::to_path_buf)
        .or_else(|| std::env::var_os("ULVO_CONFIG_ROOT").map(PathBuf::from))
        .map(Ok).unwrap_or_else(user_data_root)?;
    let process_vault = std::env::var_os("ULVO_VAULT_ROOT").map(PathBuf::from);
    resolve_paths_in(explicit_vault, process_vault.as_deref(), &config, std::env::current_exe().ok().as_deref())
}

/// Explicit inputs make precedence testable without changing process environment.
pub fn resolve_paths_in(explicit: Option<&Path>, environment: Option<&Path>, config: &Path, exe: Option<&Path>) -> Result<ResolvedPaths, String> {
    let config = validate_absolute_directory(config)?;
    let settings = config.join("preferences.json");
    let mut prefs: BootstrapPreferences = if settings.exists() {
        serde_json::from_str(&crate::bounded_read(&settings)?).map_err(|e| format!("invalid user preferences: {e}"))?
    } else { BootstrapPreferences::default() };
    let mut source = "user_default";
    // Preserve installed layouts, then the standard Cargo target/{debug,release}
    // layout. Only explicit installation metadata or a proven registry selects
    // an installation; never inspect arbitrary CWD ancestors or create a vault.
    if !settings.exists() {
        let installed_root = exe.and_then(Path::parent).and_then(Path::parent);
        let development_root = exe.and_then(Path::parent).filter(|profile|
            matches!(profile.file_name().and_then(|s| s.to_str()), Some("debug" | "release")))
            .and_then(Path::parent).filter(|target| target.file_name().is_some_and(|s| s == "target"))
            .and_then(Path::parent);
        for install in installed_root.into_iter().chain(development_root) {
            let installed = install.join("config/preferences.json");
            let legacy = install.join("vault");
            if installed.is_file() {
                prefs = serde_json::from_str(&crate::bounded_read(&installed)?).map_err(|e| format!("invalid installation preferences: {e}"))?;
                source = "installation_preferences";
                break;
            } else if legacy.join("registry/vault_registry.json").is_file() {
                prefs.vault_path = Some(legacy);
                source = "existing_installation_vault";
                break;
            }
        }
    } else { source = "user_preferences"; }
    let configured = prefs.vault_path.is_some();
    let root = if let Some(path) = explicit { source = "command_line"; path.to_path_buf() }
        else if let Some(path) = environment { source = "process_environment"; path.to_path_buf() }
        else { prefs.vault_path.unwrap_or_else(|| config.join("vault")) };
    let root = validate_absolute_directory(&root)?;
    if explicit.is_none() && environment.is_none() && configured && !root.is_dir() {
        return Err(format!("configured vault '{}' is missing or inaccessible ({source}); restore its volume or correct preferences.json, or select an existing vault with --vault-root / ULVO_VAULT_ROOT. No fallback vault was created", root.display()));
    }
    for workspace in &prefs.workspace_roots { validate_absolute_directory(workspace)?; }
    Ok(ResolvedPaths { config_root: config, vault_root: root, source: source.into(), workspace_roots: prefs.workspace_roots })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root(tag: &str) -> PathBuf { std::env::temp_dir().join(format!("ulvo_paths_{tag}_{}", std::process::id())) }
    #[test]
    fn precedence_and_unicode_without_creating_vault() {
        let base = root("precedence");
        std::fs::create_dir_all(&base).unwrap();
        let persisted = base.join("persisted vault Δ");
        std::fs::create_dir_all(&persisted).unwrap();
        std::fs::write(base.join("preferences.json"), serde_json::to_vec(&BootstrapPreferences { vault_path: Some(persisted.clone()), ..Default::default() }).unwrap()).unwrap();
        let environment = base.join("environment");
        let explicit = base.join("explicit");
        assert_eq!(resolve_paths_in(Some(&explicit), Some(&environment), &base, None).unwrap().vault_root, explicit);
        assert_eq!(resolve_paths_in(None, Some(&environment), &base, None).unwrap().vault_root, environment);
        assert_eq!(resolve_paths_in(None, None, &base, None).unwrap().vault_root, persisted);
        assert!(!explicit.exists() && !environment.exists());
        assert!(resolve_paths_in(None, Some(Path::new("relative")), &base, None).is_err());
    }
    #[test]
    fn safe_default_and_corrupt_preferences_fail_closed() {
        let base = root("default");
        assert_eq!(resolve_paths_in(None, None, &base, None).unwrap().vault_root, base.join("vault"));
        assert!(!base.exists());
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("preferences.json"), "{bad").unwrap();
        assert!(resolve_paths_in(None, None, &base, None).is_err());
    }
    #[test]
    fn legacy_installation_is_preserved_without_moving_data() {
        let base = root("legacy");
        let install = base.join("app");
        let vault = install.join("vault");
        std::fs::create_dir_all(vault.join("registry")).unwrap();
        std::fs::write(vault.join("registry/vault_registry.json"), "{}").unwrap();
        let result = resolve_paths_in(None, None, &base.join("user"), Some(&install.join("bin/ulvo.exe"))).unwrap();
        assert_eq!(result.vault_root, vault);
        assert_eq!(result.source, "existing_installation_vault");
    }

    #[test]
    fn development_and_installed_entrypoints_share_proven_installation() {
        let base = root("entrypoints");
        let vault = base.join("vault");
        std::fs::create_dir_all(vault.join("registry")).unwrap();
        std::fs::write(vault.join("registry/vault_registry.json"), "{}").unwrap();
        for exe in ["bin/ulvo.exe", "bin/ulvo-agent.exe", "bin/ulvo-desktop.exe", "target/release/ulvo.exe", "target/debug/ulvo.exe"] {
            let result = resolve_paths_in(None, None, &base.join("user"), Some(&base.join(exe))).unwrap();
            assert_eq!(result.vault_root, vault);
            assert_eq!(result.source, "existing_installation_vault");
        }
        let other = resolve_paths_in(None, None, &base.join("user"), Some(&base.join("unrelated/release/ulvo.exe"))).unwrap();
        assert_eq!(other.vault_root, base.join("user/vault"));
        assert!(!base.join("user").exists());
    }

    #[test]
    fn user_and_process_choices_win_over_development_installation() {
        let base = root("choices");
        let install = base.join("app");
        let installed = base.join("installed");
        let user = base.join("user");
        let selected = base.join("selected");
        for p in [&installed, &selected, &install.join("config"), &user] { std::fs::create_dir_all(p).unwrap(); }
        let write = |file: PathBuf, vault: PathBuf| std::fs::write(file, serde_json::to_vec(&BootstrapPreferences { vault_path: Some(vault), ..Default::default() }).unwrap()).unwrap();
        write(install.join("config/preferences.json"), installed.clone());
        let exe = install.join("target/release/ulvo.exe");
        assert_eq!(resolve_paths_in(None, None, &user, Some(&exe)).unwrap().vault_root, installed);
        write(user.join("preferences.json"), selected.clone());
        assert_eq!(resolve_paths_in(None, None, &user, Some(&exe)).unwrap().vault_root, selected);
        let override_root = base.join("explicit");
        assert_eq!(resolve_paths_in(None, Some(&override_root), &user, Some(&exe)).unwrap().vault_root, override_root);
        assert_eq!(resolve_paths_in(Some(&selected), Some(&override_root), &user, Some(&exe)).unwrap().vault_root, selected);
    }

    #[test]
    fn missing_configured_vault_fails_without_creating_default() {
        let base = root("missing");
        let install = base.join("app");
        std::fs::create_dir_all(install.join("config")).unwrap();
        let missing = base.join("disconnected vault");
        let prefs = serde_json::to_vec(&BootstrapPreferences { vault_path: Some(missing.clone()), ..Default::default() }).unwrap();
        let exe = install.join("target/release/ulvo.exe");
        std::fs::write(install.join("config/preferences.json"), &prefs).unwrap();
        let user = base.join("user");
        assert!(resolve_paths_in(None, None, &user, Some(&exe)).unwrap_err().contains("configured vault"));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("preferences.json"), prefs).unwrap();
        assert!(resolve_paths_in(None, None, &user, Some(&exe)).unwrap_err().contains("No fallback"));
        let chosen = base.join("explicit new vault");
        assert_eq!(resolve_paths_in(Some(&chosen), None, &user, Some(&exe)).unwrap().vault_root, chosen);
        assert_eq!(resolve_paths_in(None, Some(&chosen), &user, Some(&exe)).unwrap().vault_root, chosen);
        assert!(!chosen.exists() && !missing.exists() && !user.join("vault").exists());
    }

    #[test]
    fn original_installation_lookup_keeps_priority_over_cargo_fallback() {
        let base = root("original_lookup");
        let original = base.join("target/vault");
        let repository = base.join("vault");
        for vault in [&original, &repository] {
            std::fs::create_dir_all(vault.join("registry")).unwrap();
            std::fs::write(vault.join("registry/vault_registry.json"), "{}").unwrap();
        }
        let result = resolve_paths_in(None, None, &base.join("user"), Some(&base.join("target/release/ulvo.exe"))).unwrap();
        assert_eq!(result.vault_root, original);
    }
}
