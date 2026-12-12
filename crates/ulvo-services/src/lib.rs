use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

pub mod catalog;
pub mod setup;
pub mod diagnostics;
pub mod repair;
pub mod migration_batch;
pub use migration_batch::*;
pub use repair::*;
pub use diagnostics::*;
pub use setup::*;
pub mod provisioning;
pub mod adoption;
pub mod projects;
pub mod storage;
pub mod agent_ipc;
mod agent_process;
pub mod build_governance;
pub mod watch_supervisor;
pub mod cache_governance;
pub mod resource_lifecycle;

pub use catalog::*;
pub use provisioning::*;
pub use adoption::*;
pub use projects::*;
pub use storage::*;
pub use agent_ipc::*;
pub use build_governance::*;
pub use watch_supervisor::*;
pub use cache_governance::*;
pub use resource_lifecycle::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    pub vault_path: PathBuf,
    pub safety_reserve_mb: u64,
    pub cache_budget_gb: Option<f64>,
    pub auto_update: bool,
    pub enable_gateway_path: bool,
    pub enable_background_agent: bool,
}

impl Default for UserPreferences {
    fn default() -> Self {
        // Runtime initialization uses the fallible shared resolver. Default is
        // only a serialization template, never a reason to create a CWD vault.
        let default_vault = ulvo_adapters::user_data_root().map(|p| p.join("vault")).unwrap_or_default();

        Self {
            vault_path: default_vault,
            safety_reserve_mb: 500,
            cache_budget_gb: Some(20.0),
            auto_update: false,
            enable_gateway_path: false,
            enable_background_agent: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardingStatus {
    pub is_first_run: bool,
    pub vault_path: PathBuf,
    pub total_managed_resources: usize,
    pub system_tools_discovered: usize,
    pub guided_recommendations: Vec<String>,
}

pub struct UlvoServices {
    vault_root: PathBuf,
    catalog: CatalogService,
    provisioning: ProvisioningEngine,
    adoption: AdoptionService,
    projects: ProjectService,
    storage: StorageService,
    agent: AgentIpcServer,
    resources: ResourceLifecycleService,
}

impl UlvoServices {
    pub fn new<P: AsRef<Path>>(vault_root: P) -> Self {
        let vr = vault_root.as_ref().to_path_buf();
        Self {
            catalog: CatalogService::new(&vr),
            provisioning: ProvisioningEngine::new(&vr),
            adoption: AdoptionService::new(&vr),
            projects: ProjectService::new(&vr),
            storage: StorageService::new(&vr),
            agent: AgentIpcServer::new(&vr),
            resources: ResourceLifecycleService::new(&vr),
            vault_root: vr,
        }
    }

    pub fn vault_root(&self) -> &Path {
        &self.vault_root
    }

    pub fn catalog(&self) -> &CatalogService {
        &self.catalog
    }

    pub fn resources(&self) -> &ResourceLifecycleService {
        &self.resources
    }

    pub fn provisioning(&self) -> &ProvisioningEngine {
        &self.provisioning
    }

    pub fn adoption(&self) -> &AdoptionService {
        &self.adoption
    }

    pub fn projects(&self) -> &ProjectService {
        &self.projects
    }

    pub fn storage(&self) -> &StorageService {
        &self.storage
    }

    pub fn agent(&self) -> &AgentIpcServer {
        &self.agent
    }

    pub fn build_governance<P: AsRef<Path>>(&self, workspace_root: P) -> BuildGovernanceService {
        BuildGovernanceService::new(workspace_root)
    }

    /// Evaluates if the current vault represents a fresh first-run empty state.
    pub fn check_onboarding_status(&self) -> OnboardingStatus {
        let catalog = self.catalog.list_catalog();
        let installed_count = catalog
            .iter()
            .filter(|e| matches!(e.installed_status, InstalledStatus::Installed { .. }))
            .count();

        let adoption = self.adoption.discover_system_installations();
        let is_first_run = installed_count == 0;

        let mut recommendations = Vec::new();
        if is_first_run {
            recommendations.push("Welcome to ULVO! No managed runtimes installed yet.".into());
            recommendations.push("Recommended: Provision Python 3.12 or Rust 1.96 into the vault.".into());
            recommendations.push("Review discovered host tools in the Adoption tab.".into());
        }

        OnboardingStatus {
            is_first_run,
            vault_path: self.vault_root.clone(),
            total_managed_resources: installed_count,
            system_tools_discovered: adoption.total_discovered,
            guided_recommendations: recommendations,
        }
    }

    /// Loads user configuration preferences from vault/config/preferences.json or returns default.
    pub fn load_preferences(&self) -> UserPreferences {
        let pref_file = self.vault_root.join("config").join("preferences.json");
        if pref_file.is_file() {
            if let Ok(data) = std::fs::read_to_string(&pref_file) {
                if let Ok(prefs) = serde_json::from_str::<UserPreferences>(&data) {
                    return prefs;
                }
            }
        }
        let mut def = UserPreferences::default();
        def.vault_path = self.vault_root.clone();
        if let Ok(paths) = ulvo_adapters::resolve_paths(None, None) {
            let pref = paths.config_root.join("preferences.json");
            if let Ok(content) = ulvo_adapters::bounded_read(&pref) {
                if let Ok(bootstrap) = serde_json::from_str::<ulvo_adapters::BootstrapPreferences>(&content) {
                    def.enable_background_agent = bootstrap.enable_background_agent;
                }
            }
        }
        def
    }

    /// Saves user preferences to vault/config/preferences.json.
    pub fn save_preferences(&self, prefs: &UserPreferences) -> Result<(), String> {
        let pref_file = self.vault_root.join("config").join("preferences.json");
        if let Some(parent) = pref_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let data = serde_json::to_string_pretty(prefs)
            .map_err(|e| format!("cannot serialize preferences: {e}"))?;
        ulvo_adapters::write_atomic(&pref_file, data.as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_services_initialization_and_onboarding() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_services_facade");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);

        let svc = UlvoServices::new(&temp_dir);
        let status = svc.check_onboarding_status();
        assert!(status.is_first_run);
        assert_eq!(status.total_managed_resources, 0);

        let mut prefs = svc.load_preferences();
        prefs.safety_reserve_mb = 1000;
        svc.save_preferences(&prefs).unwrap();

        let loaded = svc.load_preferences();
        assert_eq!(loaded.safety_reserve_mb, 1000);
    }
}
