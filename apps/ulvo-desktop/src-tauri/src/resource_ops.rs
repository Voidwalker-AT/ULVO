use std::path::{Path, PathBuf};
use tauri::State;
use ulvo_core::{
    DistributionDescriptor, ManagedResourceRecord, ResourceRemovePlan, ResourceRemoveResult,
    ResourceRepairPlan, ResourceRepairResult, ResourceStorageGovernanceReport,
    ResourceUpdateResult, SelectionResolution,
};
use ulvo_services::{AcquireOptions, AcquireResult, ResourceLifecycleService};
use crate::DesktopState;

fn resolve_vault_root_unlocked() -> Result<PathBuf, String> {
    ulvo_adapters::resolve_paths(None, None).map(|p| p.vault_root)
}

#[tauri::command]
pub fn resource_list(
    state: State<'_, DesktopState>,
    include_external: Option<bool>,
) -> Result<Vec<ManagedResourceRecord>, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    Ok(svc.resources().list_resources(None, None, include_external.unwrap_or(true)))
}

#[tauri::command]
pub fn resource_distributions(
    state: State<'_, DesktopState>,
    name: Option<String>,
) -> Result<Vec<DistributionDescriptor>, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    Ok(svc.resources().distributions(name.as_deref()))
}

#[tauri::command]
pub fn resource_resolve(
    state: State<'_, DesktopState>,
    ecosystem: String,
    project_path: Option<String>,
    override_id: Option<String>,
) -> Result<SelectionResolution, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    Ok(svc.resources().resolve(
        &ecosystem,
        project_path.as_deref().map(Path::new),
        override_id.as_deref(),
    ))
}

#[tauri::command]
pub fn resource_select_global(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ManagedResourceRecord, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().select_global(&canonical_id)
}

/// L08: Runs acquisition off the main/UI thread without holding DesktopState.services mutex.
#[tauri::command]
pub async fn resource_acquire(
    name: String,
    vendor: Option<String>,
    version: Option<String>,
    set_default: Option<bool>,
) -> Result<AcquireResult, String> {
    let vault_root = resolve_vault_root_unlocked()?;
    tauri::async_runtime::spawn_blocking(move || {
        ResourceLifecycleService::new(&vault_root).acquire(&AcquireOptions {
            name,
            vendor,
            version,
            abi: None,
            variant: None,
            set_default: set_default.unwrap_or(false),
            project_path: None,
            offline: false,
        })
    })
    .await
    .map_err(|e| format!("Acquire task join error: {e}"))?
}

/// L08: Runs update off the main/UI thread without holding DesktopState.services mutex.
#[tauri::command]
pub async fn resource_update(
    target: String,
    to_version: String,
    set_default: Option<bool>,
) -> Result<ResourceUpdateResult, String> {
    let vault_root = resolve_vault_root_unlocked()?;
    tauri::async_runtime::spawn_blocking(move || {
        ResourceLifecycleService::new(&vault_root).update(
            &target,
            &to_version,
            None,
            set_default.unwrap_or(false),
            None,
        )
    })
    .await
    .map_err(|e| format!("Update task join error: {e}"))?
}

/// L01: Read-only verification command.
#[tauri::command]
pub fn resource_verify(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ResourceRepairPlan, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().verify_resource(&canonical_id)
}

#[tauri::command]
pub fn resource_repair_plan(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ResourceRepairPlan, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().plan_repair(&canonical_id)
}

/// L01: Strictly non-destructive metadata repair command.
#[tauri::command]
pub fn resource_repair_metadata(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ResourceRepairResult, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().repair_metadata(&canonical_id)
}

/// L01/L08: Explicit rollback-safe installation replacement, off the services mutex.
#[tauri::command]
pub async fn resource_replace_installation(
    canonical_id: String,
    offline: Option<bool>,
) -> Result<ResourceRepairResult, String> {
    let vault_root = resolve_vault_root_unlocked()?;
    tauri::async_runtime::spawn_blocking(move || {
        ResourceLifecycleService::new(&vault_root)
            .replace_installation(&canonical_id, offline.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("Replace installation task join error: {e}"))?
}

#[tauri::command]
pub async fn resource_repair_apply(canonical_id: String) -> Result<ResourceRepairResult, String> {
    let vault_root = resolve_vault_root_unlocked()?;
    tauri::async_runtime::spawn_blocking(move || {
        ResourceLifecycleService::new(&vault_root).apply_repair(&canonical_id)
    })
    .await
    .map_err(|e| format!("Repair task join error: {e}"))?
}

#[tauri::command]
pub fn resource_remove_plan(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ResourceRemovePlan, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().plan_remove(&canonical_id)
}

#[tauri::command]
pub fn resource_remove_apply(
    state: State<'_, DesktopState>,
    plan: ResourceRemovePlan,
) -> Result<ResourceRemoveResult, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().apply_remove(&plan)
}

#[tauri::command]
pub fn resource_storage_governance(
    state: State<'_, DesktopState>,
) -> Result<ResourceStorageGovernanceReport, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    Ok(svc.resources().storage_governance())
}
