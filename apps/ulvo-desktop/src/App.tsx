import { PrivacyView } from "./views/PrivacyView";
import { ExecutionPanel } from "./views/ExecutionPanel";
import { SessionsPanel } from "./views/SessionsPanel";
import { ResourcesView } from "./views/ResourcesView";
import { useState, useEffect } from "react";
import { invoke } from "./commands";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import "./App.css";
import AdoptionView from "./AdoptionView";
import SetupWizard, { SetupStatus } from "./SetupWizard";
import MigrationReview from "./MigrationReview";
import {
  OnboardingStatus,
  CatalogEntry,
  SearchResolution,
  ProvisioningPlan,
  QuickStorageSummary,
  ComprehensiveStorageReport,
  ReclamationPreviewPlan,
  ReclamationApplyReceipt,
  GpuTelemetry,
  VaultEnvironmentsAuditReport,
  UserPreferences,
  AgentStatusSummary,
  RegisteredProject,
} from "./types";

type ViewTab =
  | "migration"
  | "dashboard"
  | "discover"
  | "resources"
  | "installed"
  | "projects"
  | "storage"
  | "gpu"
  | "adoption"
  | "activity"
  | "execution"
  | "sessions"
  | "settings";

function App() {
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  const [setupError, setSetupError] = useState("");
  const [ready, setReady] = useState(false);
  const [discoveryAllowed, setDiscoveryAllowed] = useState(false);
  const [operationLogs, setOperationLogs] = useState<{ operation_id: string; component: string; classification: string; message: string }[]>([]);
  const [activeTab, setActiveTab] = useState<ViewTab>("dashboard");
  const [appVersion, setAppVersion] = useState<string>("");
  useEffect(() => { getVersion().then(setAppVersion).catch(() => {}); }, []);
  const [loading, setLoading] = useState(false);
  const [statusMessage, setStatusMessage] = useState("Ready");

  // Telemetry & State
  const [onboarding, setOnboarding] = useState<OnboardingStatus | null>(null);
  const [catalog, setCatalog] = useState<CatalogEntry[]>([]);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResolution, setSearchResolution] = useState<SearchResolution | null>(null);
  const [quickStorage, setQuickStorage] = useState<QuickStorageSummary | null>(null);
  const [storageReport, setStorageReport] = useState<ComprehensiveStorageReport | null>(null);
  const [gpuTelemetry, setGpuTelemetry] = useState<GpuTelemetry | null>(null);
  const [envAudit, setEnvAudit] = useState<VaultEnvironmentsAuditReport | null>(null);
  const [preferences, setPreferences] = useState<UserPreferences | null>(null);
  const [agentStatus, setAgentStatus] = useState<AgentStatusSummary | null>(null);

  // Persistent Project Registry State
  const [projectRegistry, setProjectRegistry] = useState<RegisteredProject[]>([]);
  const [projectSearch, setProjectSearch] = useState("");
  const [projectFilterState, setProjectFilterState] = useState<string>("all");
  const [isScanningProjects, setIsScanningProjects] = useState(false);

  // Modals & Action States
  const [selectedPlan, setSelectedPlan] = useState<ProvisioningPlan | null>(null);
  const [isProvisioning, setIsProvisioning] = useState(false);
  const [provisionProgress, setProvisionProgress] = useState<string>("");
  const [doctorOutput, setDoctorOutput] = useState<string>("");
  const [gcPreviewOutput, setGcPreviewOutput] = useState<string>("");
  const [activityLog, setActivityLog] = useState<string[]>([
    "[SYSTEM] ULVO Control Center initialized.",
    "[GATEWAY] Vault configuration is resolved locally. Persistent operation details are available below.",
  ]);

  const addLog = (msg: string) => {
    const timestamp = new Date().toLocaleTimeString();
    setActivityLog((prev) => [`[${timestamp}] ${msg}`, ...prev.slice(0, 50)]);
  };

  // Initial load
  useEffect(() => {
    invoke<SetupStatus>("get_setup_status").then(s => {
      setSetup(s);
      const allowed = s.plan?.request.discovery_consent ?? s.configured;
      setDiscoveryAllowed(allowed);
      if (s.configured && s.stage === "complete") { setReady(true); }
    }).catch(e => setSetupError(String(e)));
  }, []);

  useEffect(() => { if (ready) refreshAllData(); }, [ready]);

  // Live registry updates from the background filesystem watcher
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    let refreshTimer: number | undefined;

    const debouncedRefresh = () => {
      if (refreshTimer !== undefined) window.clearTimeout(refreshTimer);
      refreshTimer = window.setTimeout(() => {
        invoke<RegisteredProject[]>("get_project_registry")
          .then(setProjectRegistry)
          .catch((err) => addLog(`Live registry refresh: ${err}`));
      }, 350);
    };

    listen<{ version: number }>("projects-changed", debouncedRefresh)
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        /* running outside Tauri (e.g. vite dev in plain browser) */
      });

    let unlistenStorage: (() => void) | undefined;
    listen<QuickStorageSummary>("storage-report-updated", (event) => {
      if (disposed) return;
      setQuickStorage(event.payload);
      if (event.payload.detailed_report) {
        setStorageReport(event.payload.detailed_report);
      }
      if (event.payload.last_error) {
        setStatusMessage(`Detailed storage scan failed: ${event.payload.last_error}`);
      } else if (!event.payload.scan_in_progress && event.payload.detailed_report) {
        setStatusMessage(`System synchronized with Universal Vault at ${new Date().toLocaleTimeString()}`);
      } else if (event.payload.scan_in_progress) {
        setStatusMessage("Capacity ready ? detailed storage scan running...");
      }
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenStorage = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      if (refreshTimer !== undefined) window.clearTimeout(refreshTimer);
      if (unlisten) unlisten();
      if (unlistenStorage) unlistenStorage();
    };
  }, []);

  const refreshAllData = async () => {
    setLoading(true);
    setStatusMessage("Synchronizing with Universal Vault...");
    try {
      // 1. Fetch fast operational telemetry in parallel
      if (discoveryAllowed) invoke<OnboardingStatus>("get_onboarding_status").then(setOnboarding).catch((err) => addLog(`Onboarding load: ${err}`));
      invoke<CatalogEntry[]>("get_catalog").then(setCatalog).catch((err) => addLog(`Catalog load: ${err}`));
      invoke<VaultEnvironmentsAuditReport>("audit_environments").then(setEnvAudit).catch((err) => addLog(`Audit load: ${err}`));
      invoke<UserPreferences>("get_user_preferences").then(setPreferences).catch((err) => addLog(`Preferences load: ${err}`));
      invoke<AgentStatusSummary>("get_agent_status").then(setAgentStatus).catch((err) => addLog(`Agent status load: ${err}`));
      invoke<RegisteredProject[]>("get_project_registry").then(setProjectRegistry).catch((err) => addLog(`Project registry load: ${err}`));

      // 2. Fast drive capacity & health summary (< 2s) before async detailed vault accounting
      const [quickRes] = await Promise.allSettled([
        invoke<QuickStorageSummary>("get_quick_storage_summary"),
      ]);

      let quickOk = false;
      if (quickRes.status === "fulfilled") {
        quickOk = true;
        setQuickStorage(quickRes.value);
        if (quickRes.value.detailed_report) {
          setStorageReport(quickRes.value.detailed_report);
        }
        setStatusMessage(`Capacity synced at ${new Date().toLocaleTimeString()} (detailed scan running)`);
      } else {
        const msg = `Capacity sync failed: ${quickRes.reason}`;
        setStatusMessage(msg);
        addLog(`ERROR: ${msg}`);
      }

      // 3. Deduplicated background detailed vault accounting (non-blocking)
      invoke<QuickStorageSummary>("start_storage_scan", { force: false })
        .then((summary) => {
          setQuickStorage(summary);
          if (summary.detailed_report) setStorageReport(summary.detailed_report);
          if (summary.last_error) {
            setStatusMessage(`Detailed storage scan failed: ${summary.last_error}`);
          } else if (quickOk && !summary.scan_in_progress && summary.detailed_report) {
            setStatusMessage(`System synchronized with Universal Vault at ${new Date().toLocaleTimeString()}`);
          } else if (quickOk) {
            setStatusMessage("Capacity ready ? detailed storage scan running...");
          }
        })
        .catch((err) => {
          const msg = `Detailed storage scan failed: ${err}`;
          setStatusMessage(msg);
          addLog(`ERROR: ${msg}`);
        });
    } catch (err: any) {
      console.error(err);
      setStatusMessage(`Sync error: ${err}`);
      addLog(`ERROR: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  // Universal Search Resolver
  const handleSearchChange = async (q: string) => {
    setSearchQuery(q);
    if (!q.trim()) {
      setSearchResolution(null);
      return;
    }
    try {
      const res = await invoke<SearchResolution>("search_catalog", { query: q });
      setSearchResolution(res);
    } catch (err) {
      console.error(err);
    }
  };

  // Legacy simulated provisioning is retired; redirect users to the authoritative Resources view.
  const handlePlanProvision = async (itemId: string, _version?: string) => {
    setActiveTab("resources");
    const msg = `Legacy simulated provisioning is retired. Use Resources to acquire verified ${itemId} runtimes or JDKs.`;
    setStatusMessage(msg);
    addLog(msg);
  };

  // Execute Provisioning
  const handleExecuteProvision = async () => {
    if (!selectedPlan) return;
    setIsProvisioning(true);
    setProvisionProgress("Executing 10-step transaction model: Download -> Verify -> Stage -> Commit...");
    try {
      const result = await invoke<any>("execute_provision", { plan: selectedPlan });
      addLog(`SUCCESS: Provisioned ${result.entry_id} v${result.version} into ${result.installed_path}`);
      setStatusMessage(`Provisioning committed: ${result.entry_id}`);
      setSelectedPlan(null);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Provisioning failed: ${err}`);
      addLog(`PROVISIONING FAILED: ${err} (Auto-rollback engaged)`);
    } finally {
      setIsProvisioning(false);
      setProvisionProgress("");
    }
  };

  const formatPlanSummary = (label: string, plan: ReclamationPreviewPlan) => {
    const sample = plan.candidates.slice(0, 5).map((c) => `- ${c.resource_id} (${(c.physical_bytes / 1048576).toFixed(2)} MB)`).join("\n");
    const more = plan.candidates.length > 5 ? `\n... and ${plan.candidates.length - 5} more` : "";
    return `${label}\nPlan ID: ${plan.plan_id.slice(0, 16)}...\nCandidates: ${plan.total_candidates} (${(plan.total_reclaimable_bytes / 1048576).toFixed(2)} MB)\nProtected/Skipped: ${plan.blocked_or_protected_count}${sample ? "\n\n" + sample + more : ""}\n\nApply this exact approved plan?`;
  };

  // Plan-Bound Prune Package Cache
  const handlePruneCache = async () => {
    try {
      setStatusMessage("Generating plan-bound package cache prune preview...");
      const preview = await invoke<ReclamationPreviewPlan>("preview_prune_cache");
      if (preview.total_candidates === 0) {
        setStatusMessage(`Prune preview (${preview.plan_id.slice(0, 12)}): 0 eligible archives.`);
        addLog(`Prune preview plan=${preview.plan_id}: 0 eligible, ${preview.blocked_or_protected_count} protected`);
        return;
      }
      if (!window.confirm(formatPlanSummary("Plan-Bound Package Cache Prune", preview))) {
        setStatusMessage("Cache prune cancelled after preview.");
        return;
      }
      setStatusMessage(`Applying approved cache prune plan ${preview.plan_id.slice(0, 12)}...`);
      const receipt = await invoke<ReclamationApplyReceipt>("apply_prune_cache", { planId: preview.plan_id });
      addLog(`Cache prune applied (plan=${receipt.plan_id}): reclaimed=${receipt.reclaimed_count}, blocked=${receipt.skipped_or_blocked_count}, bytes=${receipt.physical_bytes_reclaimed}`);
      setStatusMessage(`Prune complete (${receipt.plan_id.slice(0, 12)}): ${receipt.reclaimed_count} reclaimed, ${(receipt.physical_bytes_reclaimed / 1048576).toFixed(2)} MB`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Prune failed: ${err}`);
      addLog(`PRUNE ERROR: ${err}`);
    }
  };

  // Plan-Bound GC Package Cache
  const handleGcCache = async (maxGb?: number) => {
    try {
      setStatusMessage("Generating plan-bound package cache GC preview...");
      const preview = await invoke<ReclamationPreviewPlan>("preview_gc_cache", { maxGb: maxGb ?? null });
      if (preview.total_candidates === 0) {
        setStatusMessage(`Cache GC preview (${preview.plan_id.slice(0, 12)}): 0 eligible archives.`);
        addLog(`Cache GC preview plan=${preview.plan_id}: 0 eligible, ${preview.blocked_or_protected_count} protected`);
        return;
      }
      if (!window.confirm(formatPlanSummary(`Plan-Bound Package Cache GC${maxGb ? ` (${maxGb} GB budget)` : ""}`, preview))) {
        setStatusMessage("Cache GC cancelled after preview.");
        return;
      }
      setStatusMessage(`Applying approved cache GC plan ${preview.plan_id.slice(0, 12)}...`);
      const receipt = await invoke<ReclamationApplyReceipt>("apply_gc_cache", { planId: preview.plan_id });
      addLog(`Cache GC applied (plan=${receipt.plan_id}): reclaimed=${receipt.reclaimed_count}, blocked=${receipt.skipped_or_blocked_count}, bytes=${receipt.physical_bytes_reclaimed}`);
      setStatusMessage(`GC complete (${receipt.plan_id.slice(0, 12)}): ${receipt.reclaimed_count} reclaimed, ${(receipt.physical_bytes_reclaimed / 1048576).toFixed(2)} MB`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`GC failed: ${err}`);
      addLog(`GC ERROR: ${err}`);
    }
  };

  // Plan-Bound Reclaim Inactive Environments
  const handleReclaimEnvs = async () => {
    try {
      setStatusMessage("Generating plan-bound environment reclamation preview...");
      const preview = await invoke<ReclamationPreviewPlan>("preview_reclaim_environments");
      if (preview.total_candidates === 0) {
        setStatusMessage(`Reclaim preview (${preview.plan_id.slice(0, 12)}): 0 eligible environments.`);
        addLog(`Reclaim preview plan=${preview.plan_id}: 0 eligible, ${preview.blocked_or_protected_count} protected/active`);
        return;
      }
      if (!window.confirm(formatPlanSummary("Plan-Bound Environment Reclamation", preview))) {
        setStatusMessage("Reclamation cancelled after preview.");
        return;
      }
      setStatusMessage(`Applying approved environment reclamation plan ${preview.plan_id.slice(0, 12)}...`);
      const receipt = await invoke<ReclamationApplyReceipt>("apply_reclaim_environments", { planId: preview.plan_id });
      addLog(`Environments reclaimed (plan=${receipt.plan_id}): reclaimed=${receipt.reclaimed_count}, blocked=${receipt.skipped_or_blocked_count}, bytes=${receipt.physical_bytes_reclaimed}`);
      setStatusMessage(`Reclaimed ${receipt.reclaimed_count} environments (${receipt.plan_id.slice(0, 12)})`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Reclamation failed: ${err}`);
      addLog(`RECLAIM ERROR: ${err}`);
    }
  };

  // Adopt External Tool
  const handleAdoptTool = async (name: string, path: string, ecosystem: string) => {
    try {
      setStatusMessage(`Adopting external tool ${name}...`);
      const resId = await invoke<string>("adopt_tool", { name, path, ecosystem });
      addLog(`Adopted ${name} into Universal Registry as Resource ${resId}`);
      setStatusMessage(`Adopted ${name}`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Adoption failed: ${err}`);
      addLog(`ADOPTION ERROR: ${err}`);
    }
  };

  // Trigger Agent Reconciliation
  const handleTriggerReconcile = async () => {
    try {
      setStatusMessage("Triggering background reconciliation cycle...");
      const res = await invoke<any>("trigger_agent_reconciliation");
      addLog(`Agent reconciliation completed: ${JSON.stringify(res)}`);
      setStatusMessage("Reconciliation cycle complete");
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Reconciliation failed: ${err}`);
      addLog(`RECONCILE ERROR: ${err}`);
    }
  };

  // Recover Staging Transactions
  const handleRecoverStaging = async () => {
    try {
      setStatusMessage("Scanning for orphaned staging directories...");
      const recoveries = await invoke<any[]>("recover_staging_transactions");
      addLog(`Recovered ${recoveries.length} interrupted staging transactions`);
      setStatusMessage(`Staging recovery clean: ${recoveries.length} recovered`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Recovery failed: ${err}`);
      addLog(`RECOVERY ERROR: ${err}`);
    }
  };

  // Scan Workspace for Projects
  const handleScanProjects = async () => {
    setIsScanningProjects(true);
    setStatusMessage("Scanning workspace read-only for projects...");
    try {
      const results = await invoke<RegisteredProject[]>("scan_workspace_projects", {
        workspaceRoot: null,
        maxDepth: 5,
      });
      setProjectRegistry(results);
      setStatusMessage(`Scan complete: ${results.length} projects discovered/synced`);
      addLog(`Workspace scan found ${results.length} projects in the configured roots.`);
    } catch (err: any) {
      setStatusMessage(`Scan failed: ${err}`);
      addLog(`SCAN ERROR: ${err}`);
    } finally {
      setIsScanningProjects(false);
    }
  };

  // Register Project
  const handleRegisterProject = async (path: string) => {
    try {
      setStatusMessage(`Registering project ${path}...`);
      const proj = await invoke<RegisteredProject>("register_project", { path });
      addLog(`Project registered: ${proj.name} [${proj.registration_state}]`);
      setStatusMessage(`Project registered: ${proj.name}`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Registration failed: ${err}`);
      addLog(`REGISTER ERROR: ${err}`);
    }
  };

  // Onboard Project Connector
  const handleOnboardProject = async (path: string) => {
    try {
      setStatusMessage(`Initializing thin connector for ${path}...`);
      const proj = await invoke<RegisteredProject>("onboard_project", { path });
      addLog(`Connector initialized: ${proj.name} [${proj.registration_state}]`);
      setStatusMessage(`Project onboarded: ${proj.name}`);
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Onboarding failed: ${err}`);
      addLog(`ONBOARD ERROR: ${err}`);
    }
  };

  // Toggle Background Agent
  const handleToggleAgent = async () => {
    try {
      if (agentStatus?.is_running) {
        setStatusMessage("Stopping background agent daemon...");
        await invoke<string>("stop_agent");
        addLog("Background agent daemon stopped.");
      } else {
        setStatusMessage("Starting background agent daemon...");
        const pid = await invoke<number>("start_agent");
        addLog(`Background agent daemon started with PID ${pid}.`);
      }
      await refreshAllData();
    } catch (err: any) {
      setStatusMessage(`Agent toggle failed: ${err}`);
      addLog(`AGENT ERROR: ${err}`);
    }
  };

  const filteredProjects = projectRegistry.filter((p) => {
    const matchesSearch =
      projectSearch.trim() === "" ||
      p.name.toLowerCase().includes(projectSearch.toLowerCase()) ||
      p.canonical_path.toLowerCase().includes(projectSearch.toLowerCase()) ||
      p.ecosystem.toLowerCase().includes(projectSearch.toLowerCase());

    const matchesState =
      projectFilterState === "all" ||
      p.registration_state.toLowerCase() === projectFilterState.toLowerCase();

    return matchesSearch && matchesState;
  });

  const activeFreeBytes = quickStorage?.available_free_bytes ?? storageReport?.available_free_bytes ?? null;
  const activeCapacityBytes = quickStorage?.total_capacity_bytes ?? storageReport?.total_capacity_bytes ?? null;
  const activeSafetyOk = quickStorage?.safety_floor_satisfied ?? storageReport?.safety_floor_satisfied ?? null;
  const detailedReport = quickStorage?.detailed_report ?? storageReport;
  const isStorageScanning = quickStorage?.scan_in_progress ?? false;
  const freeGb = activeFreeBytes !== null ? (activeFreeBytes / 1073741824).toFixed(2) : "...";
  const vaultGb = detailedReport ? (detailedReport.vault_physical_bytes / 1073741824).toFixed(2) : (isStorageScanning ? "Scanning..." : "...");
  const ratio = detailedReport ? detailedReport.hardlink_sharing_ratio.toFixed(2) : (isStorageScanning ? "..." : "...");
  const storageAccountingSubtitle = quickStorage?.last_error
    ? `Scan error: ${quickStorage.last_error}`
    : isStorageScanning
      ? (detailedReport ? "Cached - Refreshing vault breakdown..." : "Scanning NTFS vault breakdown...")
      : detailedReport
        ? (quickStorage?.is_stale ? "Cached - Stale" : "Excludes filesystem metadata")
        : "Detailed accounting pending";
  const configuredVault = setup?.plan?.request.vault_path ?? preferences?.vault_path ?? setup?.paths.vault_root ?? "Loading configured vault…";

  if (setupError) return <main style={{ padding: 32 }}><h1>ULVO configuration needs attention</h1><p role="alert">{setupError}</p><p>No discovery or setup changes were applied. Use an explicit configuration directory for headless repair.</p></main>;
  if (!ready) return setup ? <SetupWizard initial={setup} onComplete={allowed => { setDiscoveryAllowed(allowed); invoke<SetupStatus>("get_setup_status").then(setSetup).catch(e => setSetupError(String(e))); setReady(true); }} /> : <main style={{ padding: 32 }}>Opening offline setup…</main>;

  return (
    <div className="app-container">
      {/* Top Header */}
      <header className="app-header">
        <div className="brand-section">
          {/* Hexagonal Vault Gateway Symbol */}
          <svg className="vault-symbol-svg" viewBox="0 0 100 100">
            <polygon points="50,5 90,27 90,73 50,95 10,73 10,27" />
            <polygon points="50,22 75,36 75,64 50,78 25,64 25,36" stroke="#00e676" />
            <circle cx="50" cy="50" r="7" fill="#00e5ff" stroke="none" />
          </svg>
          <div className="brand-title">
            ULVO CONTROL CENTER
            <span className="version-badge" data-testid="desktop-version-badge">{appVersion ? `v${appVersion}` : "Desktop"}</span>
          </div>
        </div>

        <div className="header-telemetry">
          <div className="telemetry-pill">
            <span className="telemetry-dot" />
            Vault volume: {freeGb} GiB Free (Floor: 500 MB)
          </div>

          <div className="telemetry-pill" style={{ display: "flex", alignItems: "center", gap: "8px" }}>
            <span className={`telemetry-dot ${agentStatus?.is_running ? "" : "stopped"}`} />
            <span>Agent: {agentStatus?.is_running ? `Online (PID ${agentStatus.pid})` : "Offline"}</span>
            <button
              className="btn"
              style={{ padding: "2px 8px", fontSize: "11px", marginLeft: "4px" }}
              onClick={handleToggleAgent}
              disabled={loading}
              title={agentStatus?.is_running ? "Stop Agent Daemon" : "Start Agent Daemon"}
            >
              {agentStatus?.is_running ? "Stop" : "Start"}
            </button>
          </div>

          <button className="btn btn-primary" onClick={refreshAllData} disabled={loading}>
            {loading ? "Syncing..." : "Sync"}
          </button>
        </div>
      </header>

      {/* Main Body */}
      <div className="app-body">
        {/* Sidebar */}
        <aside className="app-sidebar">
          <div className={`nav-item ${activeTab === "migration" ? "active" : ""}`} onClick={() => setActiveTab("migration")}>Migration Review</div>
          <div
            className={`nav-item ${activeTab === "dashboard" ? "active" : ""}`}
            onClick={() => setActiveTab("dashboard")}
          >
            <span className="nav-icon">◈</span>
            Dashboard
          </div>
          <div
              className={`nav-item ${activeTab === "resources" ? "active" : ""}`}
              onClick={() => setActiveTab("resources")}
            >
              Resources
            </div>
            <div
            className={`nav-item ${activeTab === "discover" ? "active" : ""}`}
            onClick={() => setActiveTab("discover")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><circle cx="11" cy="11" r="7"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg></span>
            Discover
          </div>
          <div
            className={`nav-item ${activeTab === "installed" ? "active" : ""}`}
            onClick={() => setActiveTab("installed")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/><polyline points="3.27 6.96 12 12.01 20.73 6.96"/><line x1="12" y1="22.08" x2="12" y2="12"/></svg></span>
            Installed
          </div>
          <div
            className={`nav-item ${activeTab === "projects" ? "active" : ""}`}
            onClick={() => setActiveTab("projects")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z"/></svg></span>
            Projects
          </div>
          <div
            className={`nav-item ${activeTab === "storage" ? "active" : ""}`}
            onClick={() => setActiveTab("storage")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M21 12c0 1.66-4 3-9 3s-9-1.34-9-3"/><path d="M3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5"/></svg></span>
            Storage
          </div>
          <div
            className={`nav-item ${activeTab === "gpu" ? "active" : ""}`}
            onClick={() => setActiveTab("gpu")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6"/><line x1="9" y1="1" x2="9" y2="4"/><line x1="15" y1="1" x2="15" y2="4"/><line x1="9" y1="20" x2="9" y2="23"/><line x1="15" y1="20" x2="15" y2="23"/><line x1="20" y1="9" x2="23" y2="9"/><line x1="20" y1="14" x2="23" y2="14"/><line x1="1" y1="9" x2="4" y2="9"/><line x1="1" y1="14" x2="4" y2="14"/></svg></span>
            GPU Copilot
          </div>
          <div
            className={`nav-item ${activeTab === "adoption" ? "active" : ""}`}
            onClick={() => setActiveTab("adoption")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><polyline points="23 4 23 10 17 10"/><polyline points="1 20 1 14 7 14"/><path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15"/></svg></span>
            Adoption
          </div>
          <div
            className={`nav-item ${activeTab === "activity" ? "active" : ""}`}
            onClick={() => setActiveTab("activity")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/></svg></span>
            Activity
          </div>
          <div
            className={`nav-item ${activeTab === "execution" ? "active" : ""}`}
            onClick={() => setActiveTab("execution")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/></svg></span>
            Execution
          </div>
          <div
            className={`nav-item ${activeTab === "sessions" ? "active" : ""}`}
            onClick={() => setActiveTab("sessions")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="3" y1="9" x2="21" y2="9"/><line x1="9" y1="21" x2="9" y2="9"/></svg></span>
            Sessions
          </div>
          <div
            className={`nav-item ${activeTab === "settings" ? "active" : ""}`}
            onClick={() => setActiveTab("settings")}
          >
            <span className="nav-icon" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg></span>
            Settings
          </div>
        </aside>

        {/* Viewport Content */}
        <main className="main-viewport">
          {activeTab === "migration" && <MigrationReview />}
          {activeTab === "execution" && <ExecutionPanel />}
          {activeTab === "sessions" && <SessionsPanel />}
          {activeTab === "resources" && <ResourcesView onLog={addLog} />}
          {activeTab === "activity" && <section><h2>Persistent local diagnostics</h2><button onClick={() => invoke<typeof operationLogs>("get_operation_logs").then(setOperationLogs).catch(e => addLog(String(e)))}>Load bounded operation logs</button>{operationLogs.map(event => <details key={event.operation_id}><summary>{event.operation_id} · {event.component} · {event.classification}</summary><pre style={{ whiteSpace: "pre-wrap" }}>{event.message}</pre></details>)}</section>}
          {/* Onboarding Banner if Fresh State */}
          {onboarding?.is_first_run && (
            <div className="onboarding-banner">
              <div className="onboarding-title">Welcome to ULVO — Unified Vault Onboarding</div>
              <div className="onboarding-desc">
                Your vault at <code style={{ color: "#00e5ff" }}>{onboarding.vault_path}</code> is initialized in an honest empty state.
                No unmanaged runtimes are assumed. Discovered <strong>{onboarding.system_tools_discovered}</strong> host tools.
                Provision verified Python, Rust, or adopt your host toolchains to get started.
              </div>
              <div className="onboarding-steps">
                <button className="btn btn-primary" onClick={() => setActiveTab("discover")}>
                  Browse Runtime Catalog
                </button>
                <button className="btn" onClick={() => setActiveTab("adoption")}>
                  Review Host Adoption ({onboarding.system_tools_discovered})
                </button>
              </div>
            </div>
          )}

          {/* TAB 1: DASHBOARD */}
          {activeTab === "dashboard" && (
            <div>
              <div className="metric-grid">
                <div className="metric-card">
                  <div className="metric-label">Vault volume available free</div>
                  <div className="metric-value">{freeGb} GiB</div>
                  <div className="metric-sub">{activeSafetyOk !== null ? (activeSafetyOk ? "Safety reserve satisfied" : "Below safety reserve") : "Storage measurement is loading"}</div>
                </div>

                <div className="metric-card">
                  <div className="metric-label">Vault Unique File Allocation</div>
                  <div className="metric-value">{detailedReport ? `${vaultGb} GiB` : vaultGb}</div>
                  <div className="metric-sub">{storageAccountingSubtitle}</div>
                </div>

                <div className="metric-card">
                  <div className="metric-label">Environment Allocation Ratio</div>
                  <div className="metric-value">{ratio}x</div>
                  <div className="metric-sub">Logical bytes / allocated bytes</div>
                </div>

                <div className="metric-card">
                  <div className="metric-label">Active Project Leases</div>
                  <div className="metric-value">{envAudit?.active_environments || 0}</div>
                  <div className="metric-sub">{envAudit?.reclaimable_environments || 0} legacy permanent retirement candidates</div>
                </div>
              </div>

              {/* Quick Actions */}
              <div className="card">
                <div className="card-header">
                  <div className="card-title">Cockpit Quick Actions</div>
                </div>
                <div style={{ display: "flex", gap: "10px", flexWrap: "wrap" }}>
                  <button className="btn" onClick={handleTriggerReconcile}>
                    Trigger Agent Lease Reconciliation
                  </button>
                  <button className="btn" onClick={handlePruneCache}>
                    Prune Unreferenced Wheel Archives
                  </button>
                  <button className="btn" onClick={handleReclaimEnvs}>
                    Reclaim All Inactive Ephemeral Environments
                  </button>
                  <button className="btn" onClick={handleRecoverStaging}>
                    Recover Interrupted Staging Transactions
                  </button>
                </div>
              </div>

              {/* Active Leased Environments */}
              <div className="card">
                <div className="card-header">
                  <div className="card-title">Environment Lifecycle Cockpit</div>
                  <button className="btn btn-danger" onClick={handleReclaimEnvs}>
                    Safe Reclamation
                  </button>
                </div>
                <div className="data-table-wrapper">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>Environment ID</th>
                        <th>Project / Fingerprint</th>
                        <th>Status</th>
                        <th>Active PIDs</th>
                        <th>Allocation</th>
                      </tr>
                    </thead>
                    <tbody>
                      {envAudit?.items && envAudit.items.length > 0 ? (
                        envAudit.items.map((env, idx: number) => (
                          <tr key={idx}>
                            <td style={{ fontFamily: "var(--font-mono)" }}>{env.environment_id}</td>
                            <td>{env.project_path || "Ephemeral Execution"}</td>
                            <td>
                              <span className={`badge ${!env.is_quiescent ? "badge-managed" : "badge-external"}`}>
                                {env.state}
                              </span>
                            </td>
                            <td>{env.active_pids?.join(", ") || "None"}</td>
                            <td>{((env.physical_bytes || 0) / 1048576).toFixed(1)} MiB</td>
                          </tr>
                        ))
                      ) : (
                        <tr>
                          <td colSpan={5} style={{ textAlign: "center", color: "var(--color-text-muted)" }}>
                            {envAudit ? "Zero legacy permanent environments (canonical session architecture active)." : "Legacy environment audit is loading."}
                          </td>
                        </tr>
                      )}
                    </tbody>
                  </table>
                </div>
              </div>
            </div>
          )}

          {/* TAB 2: DISCOVER */}
          {activeTab === "discover" && (
            <div>
              <div className="search-container">
                <input
                  type="text"
                  className="search-input"
                  placeholder="Universal search: e.g. 'python@3.12', 'rust@1.96', 'torch==2.6.0+cu124', 'gcc'..."
                  value={searchQuery}
                  onChange={(e) => handleSearchChange(e.target.value)}
                />
              </div>

              {searchResolution && (
                <div className="card" style={{ borderLeft: "4px solid var(--color-cyan-glow)" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                      <strong>Intent:</strong> <span className="badge badge-system">{typeof searchResolution.intent === "string" ? searchResolution.intent : JSON.stringify(searchResolution.intent)}</span> |{" "}
                      <strong>Query:</strong> {searchResolution.raw_query}
                    </div>
                    <div style={{ color: "var(--color-cyan-glow)", fontSize: "12px" }}>
                      {searchResolution.suggested_action}
                    </div>
                  </div>
                </div>
              )}

              <div className="data-table-wrapper">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Tool / Runtime</th>
                      <th>Category</th>
                      <th>Ecosystem</th>
                      <th>Recommended</th>
                      <th>Publisher</th>
                      <th>Status</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(searchResolution?.matched_entries && searchResolution.matched_entries.length > 0
                      ? searchResolution.matched_entries
                      : catalog
                    ).map((entry) => {
                      const isInst = typeof entry.installed_status === "object" && "installed" in entry.installed_status;
                      return (
                        <tr key={entry.id}>
                          <td>
                            <strong>{entry.display_name}</strong>
                            <div style={{ fontSize: "11px", color: "var(--color-text-muted)" }}>{entry.description}</div>
                          </td>
                          <td>
                            <span className="badge badge-system">{entry.category}</span>
                          </td>
                          <td>{typeof entry.ecosystem === "string" ? entry.ecosystem : JSON.stringify(entry.ecosystem)}</td>
                          <td style={{ fontFamily: "var(--font-mono)" }}>{entry.recommended_version}</td>
                          <td>{entry.publisher}</td>
                          <td>
                            {isInst ? (
                              <span className="badge badge-managed">INSTALLED</span>
                            ) : (
                              <span className="badge badge-external">AVAILABLE</span>
                            )}
                          </td>
                          <td>
                            <button
                              className="btn btn-primary"
                              onClick={() => handlePlanProvision(entry.id, entry.recommended_version)}
                            >
                              {isInst ? "Reinstall" : "Install"}
                            </button>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {/* TAB 3: INSTALLED */}
          {activeTab === "installed" && (
            <div>
              <div className="card-header">
                <div className="card-title">Managed Vault Runtimes & Toolchains</div>
                <div style={{ color: "var(--color-text-muted)", fontSize: "12px" }}>
                  Vault Root: {configuredVault}
                </div>
              </div>
              <div className="data-table-wrapper">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Resource ID</th>
                      <th>Name</th>
                      <th>Managed Path</th>
                      <th>Integrity SHA-256</th>
                      <th>Verification</th>
                    </tr>
                  </thead>
                  <tbody>
                    {catalog
                      .filter((c) => typeof c.installed_status === "object" && "installed" in c.installed_status)
                      .map((c) => {
                        const inst = (c.installed_status as any).installed;
                        return (
                          <tr key={c.id}>
                            <td style={{ fontFamily: "var(--font-mono)" }}>{c.id}</td>
                            <td>{c.display_name} v{inst.version}</td>
                            <td style={{ fontFamily: "var(--font-mono)", fontSize: "11px" }}>{inst.managed_path}</td>
                            <td>
                              <span className="badge badge-managed">SHA-256 VERIFIED</span>
                            </td>
                            <td>
                              <span className="badge badge-managed">DURABLE</span>
                            </td>
                          </tr>
                        );
                      })}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {/* TAB 4: PROJECTS */}
          {activeTab === "projects" && (
            <div>
              <div className="card">
                <div className="card-header" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                  <div className="card-title">Persistent Project Registry & Thin Connectors</div>
                  <div style={{ display: "flex", gap: "8px" }}>
                    <button className="btn btn-primary" onClick={handleScanProjects} disabled={isScanningProjects}>
                      {isScanningProjects ? "Scanning configured roots…" : "Rescan Workspace"}
                    </button>
                    <button className="btn" onClick={handleReclaimEnvs}>
                      Safe GC
                    </button>
                    <button className="btn" onClick={handleTriggerReconcile}>
                      Audit Process Leases
                    </button>
                  </div>
                </div>
                <p style={{ color: "var(--color-text-muted)", marginBottom: "14px", lineHeight: "1.6" }}>
                  Projects integrate through lightweight connectors (<code style={{ color: "#00e5ff" }}>.ulvo/manifest.toml</code> &lt; 100 KiB) without persistent project-local <code style={{ color: "#00e5ff" }}>.venv</code> directories.
                  Discovered and registered projects persist durably across restarts inside <code style={{ color: "#00e5ff" }}>vault/registry/projects.json</code>.
                </p>

                {/* Filter and Search Controls */}
                <div style={{ display: "flex", gap: "12px", alignItems: "center", marginTop: "10px" }}>
                  <input
                    type="text"
                    className="input-field"
                    placeholder="Search projects by name, path, or ecosystem..."
                    value={projectSearch}
                    onChange={(e) => setProjectSearch(e.target.value)}
                    style={{ flex: 1 }}
                  />
                  <select
                    className="input-field"
                    value={projectFilterState}
                    onChange={(e) => setProjectFilterState(e.target.value)}
                    style={{ width: "160px" }}
                  >
                    <option value="all">All States</option>
                    <option value="discovered">Discovered</option>
                    <option value="registered">Registered</option>
                    <option value="managed">Managed</option>
                    <option value="active">Active</option>
                    <option value="blocked">Blocked</option>
                    <option value="missing">Missing</option>
                  </select>
                  <span style={{ fontSize: "12px", color: "var(--color-text-muted)", whiteSpace: "nowrap" }}>
                    Showing {filteredProjects.length} of {projectRegistry.length} projects
                  </span>
                </div>
              </div>

              <div className="data-table-wrapper">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Project Name & Directory</th>
                      <th>Ecosystem</th>
                      <th>Manifest Fingerprint</th>
                      <th>Connector Status</th>
                      <th>Registration State</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filteredProjects.length === 0 ? (
                      <tr>
                        <td colSpan={6} style={{ textAlign: "center", padding: "24px", color: "var(--color-text-muted)" }}>
                          No projects registered yet or matched search criteria. Click "Rescan Workspace" to discover projects in configured roots.
                        </td>
                      </tr>
                    ) : (
                      filteredProjects.map((p) => (
                        <tr key={p.canonical_path}>
                          <td>
                            <div style={{ fontWeight: 600, color: "#fff" }}>
                              {p.name}
                              {p.is_monorepo && (
                                <span className="badge badge-system" style={{ marginLeft: "8px", fontSize: "10px" }}>
                                  MONOREPO ({p.subprojects.length})
                                </span>
                              )}
                              {p.classification && p.classification !== "standard" && (
                                <span className="badge badge-blocked" style={{ marginLeft: "8px", fontSize: "10px" }}>
                                  {p.classification.toUpperCase().replace(/_/g, " ")}
                                </span>
                              )}
                            </div>
                            <div style={{ fontSize: "11px", color: "var(--color-text-muted)", fontFamily: "monospace" }}>
                              {p.canonical_path}
                            </div>
                          </td>
                          <td>
                            <span style={{ textTransform: "capitalize" }}>{p.ecosystem}</span>
                            <div style={{ fontSize: "10px", color: "var(--color-text-muted)" }}>
                              {p.manifests.join(", ")}
                            </div>
                          </td>
                          <td style={{ fontFamily: "monospace", fontSize: "11px", color: "var(--color-text-muted)" }}>
                            {p.manifest_fingerprint.slice(0, 12)}...
                          </td>
                          <td>
                            {p.has_connector ? (
                              <span className="badge badge-managed">.ulvo CONNECTED</span>
                            ) : (
                              <span className="badge badge-external">NATIVE MANIFEST</span>
                            )}
                          </td>
                          <td>
                            <span className={`badge badge-${
                              p.registration_state === "active"
                                ? "managed"
                                : p.registration_state === "managed"
                                ? "managed"
                                : p.registration_state === "registered"
                                ? "system"
                                : p.registration_state === "blocked"
                                ? "blocked"
                                : "external"
                            }`}>
                              {p.registration_state.toUpperCase()}
                            </span>
                          </td>
                          <td>
                            <div style={{ display: "flex", gap: "6px" }}>
                              {!p.has_connector ? (
                                <button
                                  className="btn btn-sm btn-primary"
                                  onClick={() => handleOnboardProject(p.canonical_path)}
                                  title="Generate minimal .ulvo/manifest.toml connector"
                                >
                                  Onboard Connector
                                </button>
                              ) : null}
                              {p.registration_state === "discovered" ? (
                                <button
                                  className="btn btn-sm"
                                  onClick={() => handleRegisterProject(p.canonical_path)}
                                  title="Mark project explicitly registered in vault"
                                >
                                  Register
                                </button>
                              ) : null}
                            </div>
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {/* TAB 5: STORAGE */}
          {activeTab === "storage" && (quickStorage || detailedReport) && (
            <div>
              <div className="card" style={{ marginBottom: "14px", display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px", flexWrap: "wrap" }}>
                <div>
                  <strong>Detailed Vault Accounting:</strong>{" "}
                  <span>{storageAccountingSubtitle}</span>
                </div>
                <button
                  className="btn"
                  disabled={isStorageScanning}
                  onClick={() => {
                    invoke<QuickStorageSummary>("start_storage_scan", { force: true })
                      .then((summary) => {
                        setQuickStorage(summary);
                        if (summary.detailed_report) setStorageReport(summary.detailed_report);
                      })
                      .catch((err) => addLog(`Storage refresh: ${err}`));
                  }}
                >
                  {isStorageScanning ? "Scanning Vault..." : "Refresh Detailed Breakdown"}
                </button>
              </div>
              <div className="metric-grid">
                <div className="metric-card">
                  <div className="metric-label">Vault volume capacity</div>
                  <div className="metric-value">{activeCapacityBytes !== null ? `${(activeCapacityBytes / 1073741824).toFixed(1)} GiB` : "..."}</div>
                  <div className="metric-sub">NTFS Volume</div>
                </div>

                <div className="metric-card">
                  <div className="metric-label">Physical Free Space</div>
                  <div className="metric-value">{freeGb} GiB</div>
                  <div className="metric-sub">Safety Floor: 500 MB</div>
                </div>

                <div className="metric-card">
                  <div className="metric-label">Package Cache (uv)</div>
                  <div className="metric-value">{detailedReport ? `${(detailedReport.package_cache_physical_bytes / 1073741824).toFixed(2)} GiB` : (isStorageScanning ? "Scanning..." : "...")}</div>
                  <div className="metric-sub">{detailedReport ? `${detailedReport.package_cache_status.archive_count} wheel archives` : storageAccountingSubtitle}</div>
                </div>

                <div className="metric-card">
                  <div className="metric-label">Hardlink Sharing Ratio</div>
                  <div className="metric-value">{detailedReport ? `${ratio}x` : ratio}</div>
                  <div className="metric-sub">Zero-copy deduplication</div>
                </div>
              </div>

              {/* Cache Controls */}
              <div className="card">
                <div className="card-header">
                  <div className="card-title">Storage Governance & Cache Pruning</div>
                </div>
                <div style={{ display: "flex", gap: "10px", alignItems: "center", flexWrap: "wrap" }}>
                  <button className="btn btn-primary" onClick={handlePruneCache}>
                    Prune Unreferenced Wheel Archives
                  </button>
                  <button className="btn btn-danger" onClick={() => handleGcCache(20.0)}>
                    Enforce 20 GB Cache Budget (LRU)
                  </button>
                  <button className="btn" onClick={handleRecoverStaging}>
                    Purge Staging Crash Leftovers
                  </button>
                  <button
                    className="btn"
                    onClick={async () => {
                      try {
                        const res = await invoke<{ stdout: string; stderr: string; exit_code: number }>("run_ulvo_command", {
                          args: ["--json", "gc", "--dry-run"],
                          projectDir: null,
                        });
                        setGcPreviewOutput(res.stdout || res.stderr || `Exit ${res.exit_code}`);
                        addLog("Ran previewed reclamation dry-run (ulvo gc --dry-run).");
                      } catch (e) {
                        setGcPreviewOutput(`Preview error: ${e}`);
                      }
                    }}
                  >
                    Preview Reclamation (Dry Run)
                  </button>
                </div>
                {gcPreviewOutput && (
                  <pre className="eng-terminal" style={{ marginTop: "10px", maxHeight: "220px", overflowY: "auto" }}>
                    {gcPreviewOutput}
                  </pre>
                )}
              </div>
            </div>
          )}

          {/* TAB 6: GPU COPILOT */}
          {activeTab === "gpu" && (
            <div>
              <div className="card">
                <div className="card-header">
                  <div className="card-title">NVIDIA Hardware & CUDA Architecture Inspector</div>
                  <span className="badge badge-gpu">{gpuTelemetry ? "HARDWARE TELEMETRY" : "NOT QUERIED"}</span>
                </div>
                {gpuTelemetry ? (
                  <div className="metric-grid">
                    <div className="metric-card">
                      <div className="metric-label">GPU Model</div>
                      <div className="metric-value" style={{ fontSize: "16px" }}>{gpuTelemetry.name}</div>
                      <div className="metric-sub" style={{ color: "#76b900" }}>Native Hardware Detected</div>
                    </div>
                    <div className="metric-card">
                      <div className="metric-label">VRAM Telemetry</div>
                      <div className="metric-value" style={{ fontSize: "16px" }}>
                        {gpuTelemetry.vram_used} / {gpuTelemetry.vram_total}
                      </div>
                      <div className="metric-sub">Dedicated Graphics Memory</div>
                    </div>
                    <div className="metric-card">
                      <div className="metric-label">Display Driver</div>
                      <div className="metric-value" style={{ fontSize: "16px" }}>v{gpuTelemetry.driver_version}</div>
                      <div className="metric-sub">{gpuTelemetry.kernel_mode}</div>
                    </div>
                    <div className="metric-card">
                      <div className="metric-label">Compute Capability</div>
                      <div className="metric-value" style={{ fontSize: "16px" }}>{gpuTelemetry.compute_capability}</div>
                      <div className="metric-sub">Framework compatibility requires project verification</div>
                    </div>
                  </div>
                ) : (
                  <p style={{ color: "var(--color-text-muted)" }}>GPU telemetry has not been loaded or is unavailable. ULVO itself does not require a GPU.</p>
                )}
                <button className="btn btn-secondary" onClick={() => invoke<GpuTelemetry | null>("get_gpu_telemetry").then(setGpuTelemetry).catch(e => addLog(`GPU query: ${e}`))}>Read trusted system GPU telemetry</button>
                <p style={{ fontSize: "12px", color: "var(--color-text-muted)", marginTop: "12px" }}>
                  * The host display driver remains system-managed. Framework compatibility is evaluated separately for each project.
                </p>
              </div>
            </div>
          )}

          {/* TAB 7: ADOPTION */}
          {activeTab === "adoption" && <AdoptionView invoke={invoke} installed={() => setActiveTab("installed")} adopt={handleAdoptTool} />}

          {/* TAB 8: ACTIVITY */}
          {activeTab === "activity" && (
            <div>
              <div className="card-header">
                <div className="card-title">Diagnostics, Audit Trail & Transaction Journal</div>
                <div style={{ display: "flex", gap: "8px" }}>
                  <button
                    className="btn btn-primary"
                    onClick={async () => {
                      try {
                        const res = await invoke<{ stdout: string; stderr: string; exit_code: number }>("run_ulvo_command", {
                          args: ["--json", "doctor"],
                          projectDir: null,
                        });
                        setDoctorOutput(res.stdout || res.stderr || `Exit ${res.exit_code}`);
                        addLog("Executed live ULVO doctor diagnostics.");
                      } catch (e) {
                        setDoctorOutput(`Doctor error: ${e}`);
                      }
                    }}
                  >
                    Run Doctor Diagnostics
                  </button>
                  {doctorOutput && (
                    <button
                      className="btn"
                      onClick={() => {
                        navigator.clipboard?.writeText(doctorOutput).catch(() => {});
                        addLog("Copied diagnostics JSON to clipboard.");
                      }}
                    >
                      Copy Diagnostics
                    </button>
                  )}
                  <button className="btn" onClick={() => setActivityLog([])}>
                    Clear View
                  </button>
                </div>
              </div>
              {doctorOutput && (
                <pre className="eng-terminal" style={{ marginBottom: "12px", maxHeight: "240px", overflowY: "auto" }}>
                  {doctorOutput}
                </pre>
              )}
              <div
                style={{
                  backgroundColor: "var(--color-bg-surface)",
                  border: "1px solid var(--color-border)",
                  borderRadius: "6px",
                  padding: "14px",
                  fontFamily: "var(--font-mono)",
                  fontSize: "12px",
                  maxHeight: "450px",
                  overflowY: "auto",
                }}
              >
                {activityLog.map((log, idx) => (
                  <div key={idx} style={{ padding: "3px 0", color: log.includes("ERROR") ? "#ff1744" : "#eceff4" }}>
                    {log}
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* TAB 9: SETTINGS */}
          {activeTab === "settings" && preferences && (
            <div>
          <PrivacyView />
              <div className="card">
                <div className="card-header">
                  <div className="card-title">ULVO Vault & Gateway Configuration</div>
                </div>
                <div style={{ display: "flex", flexDirection: "column", gap: "14px", maxWidth: "550px" }}>
                  <div>
                    <label style={{ display: "block", color: "var(--color-text-muted)", fontSize: "12px", marginBottom: "4px" }}>
                      Vault Root Path
                    </label>
                    <input
                      type="text"
                      className="search-input"
                      value={preferences.vault_path}
                      disabled
                    />
                  </div>

                  <div>
                    <label style={{ display: "block", color: "var(--color-text-muted)", fontSize: "12px", marginBottom: "4px" }}>
                      Drive Safety Reserve Floor (MB)
                    </label>
                    <input
                      type="number"
                      className="search-input"
                      value={preferences.safety_reserve_mb}
                      disabled
                    />
                  </div>

                  <div>
                    <label style={{ display: "block", color: "var(--color-text-muted)", fontSize: "12px", marginBottom: "4px" }}>
                      Package Cache Budget (GB)
                    </label>
                    <input
                      type="number"
                      className="search-input"
                      value={preferences.cache_budget_gb || 20}
                      disabled
                    />
                  </div>

                  <div style={{ marginTop: "10px" }}>
                    <button className="btn btn-primary" onClick={handleTriggerReconcile}>
                      Test Local IPC Ping to Agent
                    </button>
                  </div>
                </div>
              </div>
            </div>
          )}
        </main>
      </div>

      {/* Provisioning Plan Modal */}
      {selectedPlan && (
        <div className="modal-overlay">
          <div className="modal-card">
            <h3 style={{ color: "var(--color-cyan-glow)", marginBottom: "12px" }}>
              Provisioning Plan: {selectedPlan.display_name} v{selectedPlan.version}
            </h3>
            <p style={{ fontSize: "13px", color: "var(--color-text-muted)", marginBottom: "16px" }}>
              The 10-step transaction model enforces preflight capacity, cryptographic SHA-256 validation, and atomic commit with rollback protection.
            </p>
            <div style={{ fontSize: "12px", fontFamily: "var(--font-mono)", marginBottom: "16px", lineHeight: "1.8" }}>
              <div>• <strong>Transaction ID:</strong> {selectedPlan.transaction_id}</div>
              <div>• <strong>Target Path:</strong> {selectedPlan.target_vault_path}</div>
              <div>• <strong>Required Disk:</strong> {(selectedPlan.required_bytes / 1048576).toFixed(1)} MB</div>
              <div>• <strong>Safety Floor:</strong> {(selectedPlan.safety_reserve_bytes / 1048576).toFixed(1)} MB reserve</div>
            </div>

            {isProvisioning ? (
              <div style={{ color: "var(--color-cyan-glow)", fontSize: "13px", margin: "14px 0" }}>
                {provisionProgress}
              </div>
            ) : (
              <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px" }}>
                <button className="btn" onClick={() => setSelectedPlan(null)}>
                  Cancel
                </button>
                <button className="btn btn-primary" onClick={handleExecuteProvision}>
                  Confirm & Commit
                </button>
              </div>
            )}
          </div>
        </div>
      )}

      {/* Footer Status Bar */}
      <footer className="app-footer">
        <div>STATUS: {statusMessage}</div>
        <div>GATEWAY: Process-Local | Vault: {configuredVault} | Agent: {agentStatus?.is_running ? "Active" : "Idle"}</div>
      </footer>
    </div>
  );
}

export default App;
