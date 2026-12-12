use std::path::Path;
use tauri::State;
use ulvo_core::{
    DistributionDescriptor, ManagedResourceRecord, ResourceRemovePlan, ResourceRemoveResult,
    ResourceRepairPlan, ResourceRepairResult, ResourceStorageGovernanceReport,
    ResourceUpdateResult, SelectionResolution,
};
use ulvo_services::{AcquireOptions, AcquireResult};
use crate::DesktopState;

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

#[tauri::command]
pub fn resource_acquire(
    state: State<'_, DesktopState>,
    name: String,
    vendor: Option<String>,
    version: Option<String>,
    set_default: Option<bool>,
) -> Result<AcquireResult, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().acquire(&AcquireOptions {
        name,
        vendor,
        version,
        abi: None,
        variant: None,
        set_default: set_default.unwrap_or(false),
        project_path: None,
        offline: false,
    })
}

#[tauri::command]
pub fn resource_update(
    state: State<'_, DesktopState>,
    target: String,
    to_version: String,
    set_default: Option<bool>,
) -> Result<ResourceUpdateResult, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().update(&target, &to_version, None, set_default.unwrap_or(false), None)
}

#[tauri::command]
pub fn resource_repair_plan(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ResourceRepairPlan, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().plan_repair(&canonical_id)
}

#[tauri::command]
pub fn resource_repair_apply(
    state: State<'_, DesktopState>,
    canonical_id: String,
) -> Result<ResourceRepairResult, String> {
    let svc = state.services.lock().map_err(|_| "services lock poisoned".to_string())?;
    svc.resources().apply_repair(&canonical_id)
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
