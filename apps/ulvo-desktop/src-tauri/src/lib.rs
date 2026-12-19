mod modern_ops;
mod resource_ops;
use std::sync::Mutex;
use tauri::State;
use ulvo_core::lifecycle::{
    PackageCacheGcReport, PackageCachePruneReport, ReclamationApplyReceipt, ReclamationPreviewPlan,
    VaultEnvironmentsAuditReport, VaultEnvironmentsGcReport,
};
use ulvo_services::*;

pub struct DesktopState {
    pub services: Mutex<UlvoServices>,
    pub watcher: Mutex<Option<WatcherSupervisor>>,
    pub configuration_error: Option<String>,
}

#[tauri::command]
fn record_gui_operation(command: String, classification: String, message: String) -> Result<String, String> {
    if command.len() > 64 || !command.bytes().all(|c| c.is_ascii_lowercase() || c == b'_') || !["SUCCESS", "FAILURE"].contains(&classification.as_str()) {
        return Err("invalid diagnostic classification".into());
    }
    DiagnosticStore::new(ulvo_adapters::resolve_paths(None, None)?.config_root)
        .record("gui", &classification, &format!("{command}: {message}"))
}

#[tauri::command]
fn get_setup_status(state: State<'_, DesktopState>) -> Result<SetupState, String> {
    if let Some(error) = &state.configuration_error { return Err(error.clone()); }
    SetupService::new(ulvo_adapters::resolve_paths(None, None)?).status()
}

#[tauri::command]
fn plan_setup(request: SetupRequest) -> Result<SetupState, String> {
    SetupService::new(ulvo_adapters::resolve_paths(None, None)?).stage_plan(request)
}

#[tauri::command]
fn apply_setup(state: State<'_, DesktopState>, approved_plan_id: String) -> Result<SetupState, String> {
    let result = SetupService::new(ulvo_adapters::resolve_paths(None, None)?).apply(&approved_plan_id)?;
    let selected = &result.plan.as_ref().ok_or("setup plan missing")?.request.vault_path;
    *state.services.lock().map_err(|e| e.to_string())? = UlvoServices::new(selected);
    Ok(result)
}

#[tauri::command]
fn cancel_setup() -> Result<SetupState, String> {
    SetupService::new(ulvo_adapters::resolve_paths(None, None)?).cancel()
}

#[tauri::command]
async fn review_migration_batch(projects: Vec<std::path::PathBuf>, workspace: Option<std::path::PathBuf>) -> Result<MigrationBatchPlan, String> {
    let paths = ulvo_adapters::resolve_paths(None, None)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut selected = projects;
        if let Some(root) = workspace {
            let (projects, inaccessible) = ulvo_discovery::WorkspaceScanner::new(root).scan();
            if !inaccessible.is_empty() { return Err("scan was partial; review explicit candidates instead".into()); }
            selected.extend(projects.into_iter().filter(|p| p.classification == ulvo_core::ProjectClassification::Standard && p.ecosystem.contains("Python")).map(|p| std::path::PathBuf::from(p.canonical_path)));
        }
        MigrationBatchService::new(paths.config_root, paths.vault_root).review(selected)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_migration_batch(approved_plan_id: String, selected: Vec<std::path::PathBuf>) -> Result<MigrationBatchPlan, String> {
    if selected.is_empty() { return Err("select at least one reviewed candidate".into()); }
    let paths = ulvo_adapters::resolve_paths(None, None)?;
    tauri::async_runtime::spawn_blocking(move || MigrationBatchService::new(paths.config_root, paths.vault_root).apply_selected(&approved_plan_id, &selected)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_operation_logs() -> Result<Vec<DiagnosticEvent>, String> {
    DiagnosticStore::new(ulvo_adapters::resolve_paths(None, None)?.config_root).list()
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AgentStatusSummary {
    pub is_running: bool,
    pub pid: Option<u64>,
    pub port: u16,
    pub message: String,
}

#[tauri::command]
fn get_onboarding_status(state: State<'_, DesktopState>) -> Result<OnboardingStatus, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.check_onboarding_status())
}

#[tauri::command]
fn get_catalog(state: State<'_, DesktopState>) -> Result<Vec<CatalogEntry>, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.catalog().list_catalog())
}

#[tauri::command]
fn search_catalog(state: State<'_, DesktopState>, query: String) -> Result<SearchResolution, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.catalog().resolve_query(&query))
}

#[tauri::command]
fn plan_provision(
    state: State<'_, DesktopState>,
    item_id: String,
    version: Option<String>,
) -> Result<ProvisioningPlan, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.provisioning().plan_provisioning(&item_id, version.as_deref())
}

#[tauri::command]
fn execute_provision(
    state: State<'_, DesktopState>,
    plan: ProvisioningPlan,
) -> Result<ProvisioningResult, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.provisioning().execute_transaction(&plan, |_stage, _prog| {})
}

#[tauri::command]
fn recover_staging_transactions(
    state: State<'_, DesktopState>,
) -> Result<Vec<InterruptedInstallRecovery>, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.provisioning().recover_interrupted_transactions())
}

#[tauri::command]
async fn get_quick_storage_summary(state: State<'_, DesktopState>) -> Result<QuickStorageSummary, String> {
    let storage = state.services.lock().map_err(|e| e.to_string())?.storage().clone();
    tauri::async_runtime::spawn_blocking(move || storage.get_quick_storage_summary())
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn start_storage_scan(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    force: Option<bool>,
) -> Result<QuickStorageSummary, String> {
    use tauri::Emitter;
    let storage = state.services.lock().map_err(|e| e.to_string())?.storage().clone();
    if storage.try_begin_detailed_scan(force.unwrap_or(false)) {
        let scan_storage = storage.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _ = scan_storage.execute_claimed_scan();
            if let Ok(summary) = scan_storage.get_quick_storage_summary() {
                let _ = app.emit("storage-report-updated", summary);
            }
        });
    }
    tauri::async_runtime::spawn_blocking(move || storage.get_quick_storage_summary())
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancel_storage_scan(state: State<'_, DesktopState>) -> Result<(), String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.storage().cancel_active_scan();
    Ok(())
}

#[tauri::command]
async fn get_storage_report(state: State<'_, DesktopState>) -> Result<ComprehensiveStorageReport, String> {
    let storage = state.services.lock().map_err(|e| e.to_string())?.storage().clone();
    tauri::async_runtime::spawn_blocking(move || storage.get_storage_report())
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn preview_prune_cache(
    state: State<'_, DesktopState>,
) -> Result<ReclamationPreviewPlan, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.storage().preview_prune_cache()
}

#[tauri::command]
fn apply_prune_cache(
    state: State<'_, DesktopState>,
    plan_id: String,
) -> Result<ReclamationApplyReceipt, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.storage().apply_prune_cache(&plan_id)
}

#[tauri::command]
fn preview_gc_cache(
    state: State<'_, DesktopState>,
    max_gb: Option<f64>,
) -> Result<ReclamationPreviewPlan, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.storage().preview_gc_cache(max_gb)
}

#[tauri::command]
fn apply_gc_cache(
    state: State<'_, DesktopState>,
    plan_id: String,
) -> Result<ReclamationApplyReceipt, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.storage().apply_gc_cache(&plan_id)
}

#[tauri::command]
fn prune_cache(
    _state: State<'_, DesktopState>,
) -> Result<PackageCachePruneReport, String> {
    Err("Unbound prune_cache is disabled for safety. Use preview_prune_cache followed by apply_prune_cache(plan_id).".into())
}

#[tauri::command]
fn gc_cache(
    _state: State<'_, DesktopState>,
    _max_gb: Option<f64>,
) -> Result<PackageCacheGcReport, String> {
    Err("Unbound gc_cache is disabled for safety. Use preview_gc_cache followed by apply_gc_cache(plan_id).".into())
}

// A separate consent override leaves the reviewed setup plan and other preferences intact.
#[tauri::command]
fn get_discovery_permission() -> Result<bool, String> {
    let paths = ulvo_adapters::resolve_paths(None, None)?;
    let file = paths.config_root.join("discovery-consent.json");
    if file.exists() {
        let value: bool = serde_json::from_str(&ulvo_adapters::bounded_read(&file)?).map_err(|e| e.to_string())?;
        return Ok(value);
    }
    Ok(SetupService::new(paths).status()?.plan.map(|p| p.request.discovery_consent).unwrap_or(false))
}

#[tauri::command]
fn set_discovery_permission(allowed: bool) -> Result<(), String> {
    let paths = ulvo_adapters::resolve_paths(None, None)?;
    let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&paths.config_root.join("setup.lock"), 1000)?;
    let file = paths.config_root.join("discovery-consent.json");
    ulvo_adapters::reject_links(&file)?;
    ulvo_adapters::write_atomic(&file, if allowed { b"true" } else { b"false" })
}

#[tauri::command]
async fn get_adoption_report(state: State<'_, DesktopState>) -> Result<AdoptionPlanReport, String> {
    if !get_discovery_permission()? { return Err("Metadata discovery is disabled. Enable it explicitly in Adoption.".into()); }
    let root = state.services.lock().map_err(|e| e.to_string())?.vault_root().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || AdoptionService::new(root).discover_system_installations())
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
fn adopt_tool(
    state: State<'_, DesktopState>,
    name: String,
    path: String,
    ecosystem: String,
) -> Result<String, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    let eco = match ecosystem.to_lowercase().as_str() {
        "python" => ulvo_core::Ecosystem::Python,
        "rust" => ulvo_core::Ecosystem::Rust,
        "nodejs" | "node" => ulvo_core::Ecosystem::NodeJs,
        "go" | "golang" => ulvo_core::Ecosystem::Go,
        "ruby" => ulvo_core::Ecosystem::Ruby,
        "java" => ulvo_core::Ecosystem::Java,
        "cpp" | "c++" | "c" => ulvo_core::Ecosystem::Cpp,
        "dotnet" | ".net" => ulvo_core::Ecosystem::DotNet,
        _ => ulvo_core::Ecosystem::Generic(ecosystem),
    };
    svc.adoption()
        .adopt_external_installation(&name, std::path::Path::new(&path), eco)
}

#[tauri::command]
fn get_gpu_telemetry(state: State<'_, DesktopState>) -> Result<Option<GpuTelemetry>, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.adoption().get_gpu_telemetry())
}

#[tauri::command]
async fn audit_environments(state: State<'_, DesktopState>) -> Result<VaultEnvironmentsAuditReport, String> {
    let root = state.services.lock().map_err(|e| e.to_string())?.vault_root().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || ProjectService::new(root).audit_vault_environments())
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn preview_reclaim_environments(
    state: State<'_, DesktopState>,
) -> Result<ReclamationPreviewPlan, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.projects().preview_reclaim_environments()
}

#[tauri::command]
fn apply_reclaim_environments(
    state: State<'_, DesktopState>,
    plan_id: String,
) -> Result<ReclamationApplyReceipt, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    let res = svc.projects().apply_reclaim_environments(&plan_id);
    if res.is_ok() { svc.storage().invalidate_cache(); }
    res
}

#[tauri::command]
fn reclaim_environments(
    state: State<'_, DesktopState>,
    dry_run: bool,
) -> Result<VaultEnvironmentsGcReport, String> {
    if !dry_run {
        return Err("Unbound reclaim_environments(dry_run=false) is disabled for safety. Use preview_reclaim_environments followed by apply_reclaim_environments(plan_id).".into());
    }
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.projects().prune_inactive_environments(true)
}

#[tauri::command]
fn get_user_preferences(state: State<'_, DesktopState>) -> Result<UserPreferences, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.load_preferences())
}

#[tauri::command]
fn save_user_preferences(
    state: State<'_, DesktopState>,
    prefs: UserPreferences,
) -> Result<(), String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.save_preferences(&prefs)
}

#[tauri::command]
async fn get_agent_status(state: State<'_, DesktopState>) -> Result<AgentStatusSummary, String> {
    let root = state.services.lock().map_err(|e| e.to_string())?.vault_root().to_path_buf();
    let response = tauri::async_runtime::spawn_blocking(move || AgentIpcServer::new(root).send_request(AgentAction::Status))
        .await.map_err(|e| e.to_string())?;
    match response {
        Ok(resp) => {
            let pid = resp
                .data
                .as_ref()
                .and_then(|d| d.get("pid"))
                .and_then(|p| p.as_u64());
            Ok(AgentStatusSummary {
                is_running: resp.success,
                pid,
                port: DEFAULT_AGENT_PORT,
                message: resp.message,
            })
        }
        Err(e) => Ok(AgentStatusSummary {
            is_running: false,
            pid: None,
            port: DEFAULT_AGENT_PORT,
            message: e,
        }),
    }
}

#[tauri::command]
fn trigger_agent_reconciliation(state: State<'_, DesktopState>) -> Result<serde_json::Value, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    match svc.agent().send_request(AgentAction::ReconcileLeases) {
        Ok(resp) => Ok(resp.data.unwrap_or(serde_json::Value::Null)),
        Err(_) => svc.agent().run_reconciliation_cycle(),
    }
}

#[tauri::command]
async fn get_project_registry(state: State<'_, DesktopState>) -> Result<Vec<ulvo_core::onboarding::RegisteredProject>, String> {
    let root = state.services.lock().map_err(|e| e.to_string())?.vault_root().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || ProjectService::new(root).list_registered_projects())
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_workspace_projects(
    state: State<'_, DesktopState>,
    workspace_root: Option<String>,
    max_depth: Option<usize>,
) -> Result<Vec<ulvo_core::onboarding::RegisteredProject>, String> {
    let root = state.services.lock().map_err(|e| e.to_string())?.vault_root().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || ProjectService::new(root).scan_and_sync_workspace(workspace_root.as_deref(), max_depth))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn register_project(
    state: State<'_, DesktopState>,
    path: String,
) -> Result<ulvo_core::onboarding::RegisteredProject, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.projects().register_project(&path)
}

#[tauri::command]
fn onboard_project(
    state: State<'_, DesktopState>,
    path: String,
) -> Result<ulvo_core::onboarding::RegisteredProject, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.projects().onboard_project(&path)
}

#[tauri::command]
fn start_agent(state: State<'_, DesktopState>) -> Result<u32, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.agent().ensure_running()
}

#[tauri::command]
fn stop_agent(state: State<'_, DesktopState>) -> Result<String, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    svc.agent().stop_daemon()
}

#[tauri::command]
fn get_agent_diagnostics(state: State<'_, DesktopState>) -> Result<AgentDiagnosticsReport, String> {
    let svc = state.services.lock().map_err(|e| e.to_string())?;
    Ok(svc.agent().get_diagnostics())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]

#[tauri::command]
fn get_telemetry_status() -> Result<ulvo_core::telemetry::TelemetryStatusReport, String> {
    let dir = ulvo_core::telemetry::default_telemetry_dir();
    Ok(ulvo_core::telemetry::telemetry_status(&dir))
}

#[tauri::command]
fn set_telemetry_level(level: String) -> Result<ulvo_core::telemetry::TelemetryPolicy, String> {
    let parsed = match level.to_ascii_lowercase().as_str() {
        "off" => ulvo_core::telemetry::TelemetryLevel::Off,
        "basic" => ulvo_core::telemetry::TelemetryLevel::Basic,
        "extended" => ulvo_core::telemetry::TelemetryLevel::Extended,
        _ => return Err("Invalid telemetry level; expected off, basic, or extended.".to_string()),
    };
    let dir = ulvo_core::telemetry::default_telemetry_dir();
    ulvo_core::telemetry::set_telemetry_level(&dir, parsed)
}

#[tauri::command]
fn preview_telemetry_queue() -> Result<Vec<ulvo_core::telemetry::UlvoTelemetryEvent>, String> {
    let dir = ulvo_core::telemetry::default_telemetry_dir();
    Ok(ulvo_core::telemetry::preview_queue(&dir))
}

#[tauri::command]
fn clear_telemetry_queue() -> Result<usize, String> {
    let dir = ulvo_core::telemetry::default_telemetry_dir();
    ulvo_core::telemetry::clear_queue(&dir)
}

#[tauri::command]
fn export_diagnostic_bundle() -> Result<ulvo_core::telemetry::ManualDiagnosticBundle, String> {
    let dir = ulvo_core::telemetry::default_telemetry_dir();
    Ok(ulvo_core::telemetry::export_manual_bundle(&dir, env!("CARGO_PKG_VERSION")))
}

#[tauri::command]
fn get_legal_document(doc: String) -> Result<String, String> {
    match doc.to_ascii_lowercase().as_str() {
        "license" => Ok(include_str!("../../../../LICENSE").to_string()),
        "terms" => Ok(include_str!("../../../../TERMS_OF_USE.md").to_string()),
        "privacy" => Ok(include_str!("../../../../PRIVACY_POLICY.md").to_string()),
        _ => Err("Unknown legal document; expected license, terms, or privacy.".to_string()),
    }
}

pub fn run() {
    // A failed configured root must never become an unrelated writable vault.
    // Resolve before constructing services, logging, watchers or agent clients.
    let paths = ulvo_adapters::resolve_paths(None, None).unwrap_or_else(|error| {
        eprintln!("ULVO configuration error: {error}");
        std::process::exit(2);
    });
    let configuration_error = None;
    std::env::set_var("ULVO_VAULT_ROOT", &paths.vault_root);
    std::env::set_var("ULVO_CONFIG_ROOT", &paths.config_root);
    std::env::remove_var("ULVO_VAULT");
    std::env::remove_var("ULVO_VAULT_PATH");
    let default_vault = paths.vault_root.clone();
    install_crash_handler(paths.config_root.clone(), "gui");
    let configured = configuration_error.is_none() && SetupService::new(paths).status().map(|s| s.configured).unwrap_or(false);

    let services = UlvoServices::new(&default_vault);

    let preferences = services.load_preferences();
    if configured && preferences.enable_background_agent {
        let _ = services.agent().ensure_running();
    }

    // Dynamic project discovery: watch workspace roots and emit
    // "projects-changed" so the Projects page updates without a manual rescan.
    let (watch_tx, watch_rx) = std::sync::mpsc::channel::<u64>();
    let watcher = if configured { match WatcherSupervisor::start(&default_vault, Some(watch_tx)) {
        Ok(sup) => Some(sup),
        Err(e) => {
            eprintln!("[ULVO Desktop] dynamic project watcher disabled: {e}");
            None
        }
    } } else { None };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            use tauri::Emitter;
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                while let Ok(version) = watch_rx.recv() {
                    let _ = app_handle.emit(
                        "projects-changed",
                        serde_json::json!({ "version": version }),
                    );
                }
            });
            Ok(())
        })
        .manage(modern_ops::ModernOpsState::default())
        .manage(DesktopState {
            services: Mutex::new(services),
            watcher: Mutex::new(watcher),
            configuration_error,
        })
        .invoke_handler(tauri::generate_handler![
            record_gui_operation,
            get_setup_status,
            plan_setup,
            apply_setup,
            cancel_setup,
            review_migration_batch,
            apply_migration_batch,
            get_operation_logs,
            get_onboarding_status,
            get_catalog,
            search_catalog,
            plan_provision,
            execute_provision,
            recover_staging_transactions,
            get_quick_storage_summary,
            start_storage_scan,
            cancel_storage_scan,
            get_storage_report,
            preview_prune_cache,
            apply_prune_cache,
            preview_gc_cache,
            apply_gc_cache,
            prune_cache,
            gc_cache,
            get_discovery_permission,
            set_discovery_permission,
            get_adoption_report,
            adopt_tool,
            get_gpu_telemetry,
            audit_environments,
            preview_reclaim_environments,
            get_telemetry_status,
            set_telemetry_level,
            preview_telemetry_queue,
            clear_telemetry_queue,
            export_diagnostic_bundle,
            get_legal_document,
            apply_reclaim_environments,
            reclaim_environments,
            get_user_preferences,
            save_user_preferences,
            get_agent_status,
            trigger_agent_reconciliation,
            get_project_registry,
            scan_workspace_projects,
            register_project,
            onboard_project,
            start_agent,
            stop_agent,
            get_agent_diagnostics,
            modern_ops::run_ulvo_command,
            modern_ops::cancel_ulvo_command,
            modern_ops::list_ulvo_sessions,
            modern_ops::close_ulvo_session,
            modern_ops::get_agent_protocol_capabilities,
            resource_ops::resource_list,
            resource_ops::resource_distributions,
            resource_ops::resource_resolve,
            resource_ops::resource_select_global,
            resource_ops::resource_acquire,
            resource_ops::resource_update,
            resource_ops::resource_verify,
            resource_ops::resource_repair_plan,
            resource_ops::resource_repair_metadata,
            resource_ops::resource_replace_installation,
            resource_ops::resource_repair_apply,
            resource_ops::resource_remove_plan,
            resource_ops::resource_remove_apply,
            resource_ops::resource_storage_governance
        ])
        .build(tauri::generate_context!())
        .expect("error while building ULVO desktop application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                use tauri::Manager;
                if let Some(state) = app_handle.try_state::<DesktopState>() {
                    if let Ok(svc) = state.services.lock() {
                        svc.storage().cancel_active_scan();
                    }
                }
            }
        });
}
