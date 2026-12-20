import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface CanonicalIdentity {
  ecosystem: string;
  resource_kind: string;
  name: string;
  vendor: string;
  version: string;
  platform: string;
  arch: string;
  abi: string;
  variant: string;
}

interface ManagedResourceRecord {
  canonical_id: string;
  identity: CanonicalIdentity;
  ownership: string;
  install_path: string;
  executable_path: string | null;
  verified: boolean;
  verification_output: string | null;
  archive_sha256?: string | null;
  size_bytes: number;
  metadata?: Record<string, string>;
}

interface DistributionDescriptor {
  ecosystem: string;
  name: string;
  vendor: string;
  display_name: string;
  acquisition_support: string;
  license_name: string;
  license_gate_required: boolean;
  official_homepage: string;
  notes: string;
  supported_versions: string[];
}

interface ResourceRemovePlan {
  plan_id: string;
  canonical_id: string;
  target_path: string;
  ownership: string;
  is_global_default: boolean;
  active_leases: string[];
  referencing_projects: string[];
  allowed: boolean;
  refusal_reasons: string[];
  reclaimable_bytes: number;
  plan_hash: string;
  [key: string]: unknown;
}

interface ResourceRepairPlan {
  canonical_id: string;
  healthy: boolean;
  ownership?: string;
  issues: Array<{ code: string; severity?: string; message: string }>;
  recommended_actions: string[];
  [key: string]: unknown;
}

interface StorageGovernance {
  managed_count: number;
  external_count: number;
  unique_merged_identities_count?: number;
  total_managed_bytes: number;
  cas_download_cache_bytes: number;
  exact_identity_duplicates: string[];
  duplicate_disk_directories?: string[];
}

function isRunnableResource(r: ManagedResourceRecord): boolean {
  if (r.identity.resource_kind === "package") return false;
  if (r.metadata?.resource_state === "metadata_only") return false;
  return Boolean(r.executable_path && r.executable_path.trim().length > 0);
}

function ownershipLabel(ownership: string): string {
  switch (ownership) {
    case "ULVO_MANAGED": return "ULVO Managed";
    case "EXTERNAL_SCOOP": return "Managed by Scoop";
    case "EXTERNAL_WINGET": return "Managed by WinGet";
    case "EXTERNAL_SYSTEM": return "System Installed";
    case "EXTERNAL_TOOLCHAIN_MANAGER": return "External Toolchain";
    default: return ownership;
  }
}

export function ResourcesView({ onLog }: { onLog?: (msg: string) => void }) {
  const [resources, setResources] = useState<ManagedResourceRecord[]>([]);
  const [distributions, setDistributions] = useState<DistributionDescriptor[]>([]);
  const [governance, setGovernance] = useState<StorageGovernance | null>(null);
  const [includeExternal, setIncludeExternal] = useState(true);
  const [searchQuery, setSearchQuery] = useState("");
  const [ecosystemFilter, setEcosystemFilter] = useState("all");
  const [ownershipFilter, setOwnershipFilter] = useState("all");
  const [statusMsg, setStatusMsg] = useState<string>("");
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [hasLoadedOnce, setHasLoadedOnce] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [pendingRemovePlan, setPendingRemovePlan] = useState<ResourceRemovePlan | null>(null);
  const [pendingRepairPlan, setPendingRepairPlan] = useState<ResourceRepairPlan | null>(null);
  const [acqName, setAcqName] = useState("python");
  const [acqVendor, setAcqVendor] = useState("");
  const [acqVersion, setAcqVersion] = useState("3.12");

  // Latest-request-wins sequence guard prevents stale responses from overwriting newer filters
  const refreshSeqRef = useRef(0);

  const refresh = async (ext = includeExternal) => {
    const seq = ++refreshSeqRef.current;
    setRefreshing(true);
    setLoadError(null);
    try {
      const distList = await invoke<DistributionDescriptor[]>("resource_distributions", { name: null });
      if (seq !== refreshSeqRef.current) return;
      setDistributions(distList);
    } catch (e) {
      if (seq === refreshSeqRef.current) setStatusMsg(`Distributions error: ${e}`);
    }
    try {
      const resList = await invoke<ManagedResourceRecord[]>("resource_list", { includeExternal: ext });
      if (seq !== refreshSeqRef.current) return;
      setResources(resList);
      setHasLoadedOnce(true);
    } catch (e) {
      if (seq === refreshSeqRef.current) {
        const msg = `Resources inventory failed: ${e}`;
        setLoadError(msg);
        setStatusMsg(msg);
      }
    }
    try {
      const gov = await invoke<StorageGovernance>("resource_storage_governance");
      if (seq !== refreshSeqRef.current) return;
      setGovernance(gov);
    } catch (e) {
      if (seq === refreshSeqRef.current) setStatusMsg(`Governance error: ${e}`);
    } finally {
      if (seq === refreshSeqRef.current) setRefreshing(false);
    }
  };

  useEffect(() => {
    refresh(includeExternal);
  }, [includeExternal]);

  const filteredResources = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return resources.filter((r) => {
      if (ecosystemFilter !== "all" && r.identity.ecosystem !== ecosystemFilter) return false;
      if (ownershipFilter === "managed" && r.ownership !== "ULVO_MANAGED") return false;
      if (ownershipFilter === "external" && r.ownership === "ULVO_MANAGED") return false;
      if (!q) return true;
      return (
        r.identity.name.toLowerCase().includes(q) ||
        r.identity.vendor.toLowerCase().includes(q) ||
        r.identity.version.toLowerCase().includes(q) ||
        r.identity.ecosystem.toLowerCase().includes(q) ||
        r.canonical_id.toLowerCase().includes(q)
      );
    });
  }, [resources, searchQuery, ecosystemFilter, ownershipFilter]);

  const handleAcquire = async () => {
    setBusy(true);
    setStatusMsg(`Acquiring ${acqName} ${acqVersion || "latest"}...`);
    try {
      const res = await invoke<{ record: ManagedResourceRecord; already_present: boolean }>("resource_acquire", {
        name: acqName,
        vendor: acqVendor.trim() || null,
        version: acqVersion.trim() || null,
        setDefault: false,
      });
      const msg = res.already_present
        ? `Already present: ${res.record.identity.name} ${res.record.identity.version} (${res.record.identity.vendor})`
        : `Acquired ${res.record.identity.name} ${res.record.identity.version} (${res.record.identity.vendor})`;
      setStatusMsg(msg);
      onLog?.(msg);
      await refresh();
    } catch (e) {
      setStatusMsg(`Acquisition refused/failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handleSelectGlobal = async (canonicalId: string) => {
    setBusy(true);
    try {
      const rec = await invoke<ManagedResourceRecord>("resource_select_global", { canonicalId });
      setStatusMsg(`ULVO global default for ${rec.identity.ecosystem} set to ${rec.identity.name} ${rec.identity.version} (${rec.identity.vendor})`);
      onLog?.(`Selected ULVO global default: ${canonicalId}`);
      await refresh();
    } catch (e) {
      setStatusMsg(`Select default failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handleVerifyResource = async (canonicalId: string) => {
    setBusy(true);
    try {
      const plan = await invoke<ResourceRepairPlan>("resource_verify", { canonicalId });
      setPendingRepairPlan(plan);
      setStatusMsg(plan.healthy ? "Read-only verification passed: metadata and executable healthy." : `Verification found ${plan.issues.length} issue(s). Choose Metadata Repair or Replace Installation.`);
    } catch (e) {
      setStatusMsg(`Verification failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handleRepairMetadata = async () => {
    if (!pendingRepairPlan) return;
    setBusy(true);
    try {
      const res = await invoke<{ message: string; healthy_after: boolean }>("resource_repair_metadata", { canonicalId: pendingRepairPlan.canonical_id });
      setStatusMsg(res.message);
      onLog?.(`Repair Metadata ${pendingRepairPlan.canonical_id}: ${res.message}`);
      setPendingRepairPlan(null);
      await refresh();
    } catch (e) {
      setStatusMsg(`Metadata repair failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handleReplaceInstallation = async () => {
    if (!pendingRepairPlan) return;
    setBusy(true);
    try {
      const res = await invoke<{ message: string; healthy_after: boolean }>("resource_replace_installation", { canonicalId: pendingRepairPlan.canonical_id, offline: false });
      setStatusMsg(res.message);
      onLog?.(`Replace Installation ${pendingRepairPlan.canonical_id}: ${res.message}`);
      setPendingRepairPlan(null);
      await refresh();
    } catch (e) {
      setStatusMsg(`Replace installation failed (previous installation preserved): ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handlePlanRemove = async (canonicalId: string) => {
    setBusy(true);
    try {
      const plan = await invoke<ResourceRemovePlan>("resource_remove_plan", { canonicalId });
      setPendingRemovePlan(plan);
      setStatusMsg(
        plan.allowed
          ? `Removal plan ready (${(plan.reclaimable_bytes / 1048576).toFixed(1)} MiB reclaimable). Review before applying.`
          : `${ownershipLabel(plan.ownership)}: ULVO cannot remove this resource.`
      );
    } catch (e) {
      setStatusMsg(`Plan remove failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handleApplyRemove = async () => {
    if (!pendingRemovePlan) return;
    setBusy(true);
    try {
      const res = await invoke<{ message: string }>("resource_remove_apply", { plan: pendingRemovePlan });
      setStatusMsg(res.message);
      onLog?.(res.message);
      setPendingRemovePlan(null);
      await refresh();
    } catch (e) {
      setStatusMsg(`Remove failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const ecosystems = useMemo(() => Array.from(new Set(resources.map((r) => r.identity.ecosystem))).sort(), [resources]);

  return (
    <section className="resources-view" data-testid="resources-view">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 12 }}>
        <div>
          <h2 style={{ margin: 0 }}>Universal Resource Lifecycle</h2>
          <p style={{ margin: "4px 0 0", opacity: 0.8, fontSize: 13 }}>
            Manage ULVO-owned runtimes and JDKs, review external tools read-only, and set ULVO global defaults.
          </p>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <label style={{ fontSize: 13 }}>
            <input type="checkbox" checked={includeExternal} onChange={(e) => setIncludeExternal(e.target.checked)} />{" "}
            Show External
          </label>
          <button className="btn" disabled={busy || refreshing} onClick={() => refresh()}>
            {refreshing ? "Refreshing..." : "Refresh"}
          </button>
        </div>
      </div>

      {statusMsg && (
        <div className="card" style={{ marginBottom: 12, padding: "8px 12px", fontSize: 13 }} data-testid="resources-status">
          {statusMsg}
        </div>
      )}

      {governance && (
        <div style={{ display: "grid", gridTemplateColumns: "repeat(5, 1fr)", gap: 10, marginBottom: 16 }}>
          <div className="card">
            <div className="metric-label">ULVO Managed</div>
            <div className="metric-value">{governance.managed_count}</div>
          </div>
          <div className="card">
            <div className="metric-label">External Locations</div>
            <div className="metric-value">{governance.external_count}</div>
          </div>
          <div className="card">
            <div className="metric-label">Shown Rows</div>
            <div className="metric-value">{filteredResources.length}</div>
          </div>
          <div className="card">
            <div className="metric-label">Managed Logical Size</div>
            <div className="metric-value">{(governance.total_managed_bytes / 1048576).toFixed(1)} MiB</div>
          </div>
          <div className="card">
            <div className="metric-label">Duplicate Disk Dirs</div>
            <div className="metric-value">{(governance.duplicate_disk_directories ?? []).length}</div>
          </div>
        </div>
      )}

      {(() => {
        const darkCtrl: React.CSSProperties = {
          padding: "6px 10px",
          background: "#0f172a",
          color: "#e2e8f0",
          border: "1px solid #334155",
          borderRadius: 6,
          fontSize: 13,
        };
        const ecoDists = distributions.filter((d) => d.ecosystem === acqName && d.vendor !== "pytorch-wheels");
        const selectedDist = ecoDists.find((d) => d.vendor === acqVendor) ?? ecoDists[0];
        const isDiscoveryOnly = selectedDist?.acquisition_support === "discovery_only";
        const availVersions = selectedDist?.supported_versions ?? [];
        return (
          <div className="card" style={{ marginBottom: 16 }}>
            <div className="card-title">Acquire Verified Runtime or JDK</div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
              <select
                aria-label="Ecosystem"
                value={acqName}
                onChange={(e) => {
                  const nextEco = e.target.value;
                  setAcqName(nextEco);
                  const first = distributions.find((d) => d.ecosystem === nextEco && d.vendor !== "pytorch-wheels");
                  setAcqVendor(first?.vendor ?? "");
                  setAcqVersion(first?.supported_versions?.[0] ?? "");
                }}
                style={darkCtrl}
              >
                <option value="python">Python</option>
                <option value="java">Java JDK</option>
                <option value="node">Node.js</option>
              </select>
              <select
                aria-label="Distribution Vendor"
                value={selectedDist?.vendor ?? acqVendor}
                onChange={(e) => {
                  const v = e.target.value;
                  setAcqVendor(v);
                  const d = ecoDists.find((x) => x.vendor === v);
                  if (d && d.supported_versions.length > 0) setAcqVersion(d.supported_versions[0]);
                }}
                style={{ ...darkCtrl, minWidth: 250 }}
              >
                {ecoDists.map((d) => (
                  <option key={d.vendor} value={d.vendor}>
                    {d.display_name} ({d.acquisition_support === "full_managed" ? "Managed" : "License Gate"})
                  </option>
                ))}
              </select>
              <select
                aria-label="Version"
                value={availVersions.includes(acqVersion) ? acqVersion : "__custom__"}
                onChange={(e) => {
                  if (e.target.value !== "__custom__") setAcqVersion(e.target.value);
                }}
                style={{ ...darkCtrl, minWidth: 110 }}
              >
                {availVersions.map((v) => (
                  <option key={v} value={v}>{v}</option>
                ))}
                <option value="__custom__">Custom...</option>
              </select>
              <input
                aria-label="Custom Version"
                placeholder="Version (e.g. 3.12, 21)"
                value={acqVersion}
                onChange={(e) => setAcqVersion(e.target.value)}
                style={{ ...darkCtrl, width: 140 }}
              />
              <button
                className="btn btn-primary"
                disabled={busy || isDiscoveryOnly}
                title={isDiscoveryOnly ? "License-gated distribution: discovery only" : "Acquire side-by-side without removing existing versions"}
                onClick={handleAcquire}
              >
                {isDiscoveryOnly ? "License Gate (Discovery Only)" : "Acquire Side-by-Side"}
              </button>
            </div>
            {selectedDist && (
              <div style={{ marginTop: 8, fontSize: 12, color: isDiscoveryOnly ? "#fbbf24" : "#94a3b8" }}>
                <strong>License:</strong> {selectedDist.license_name} ?{" "}
                {isDiscoveryOnly
                  ? "Discovery-only distribution (manual vendor download & license acceptance required)."
                  : "Side-by-side verified acquisition (existing versions and project bindings are preserved)."}
              </div>
            )}
          </div>
        );
      })()}

      {pendingRepairPlan && (
        <div className="card" style={{ marginBottom: 16, border: "1px solid #3b82f6" }}>
          <div className="card-title">Resource Verification &amp; Maintenance Review</div>
          <p style={{ fontSize: 13 }}>
            <strong>Resource:</strong> <code>{pendingRepairPlan.canonical_id}</code><br />
            <strong>Status:</strong> {pendingRepairPlan.healthy ? "Healthy (Verified Read-Only)" : `${pendingRepairPlan.issues.length} issue(s) found`}
          </p>
          {pendingRepairPlan.issues.length > 0 && (
            <ul style={{ fontSize: 12, marginBottom: 10 }}>
              {pendingRepairPlan.issues.map((iss, idx) => (
                <li key={idx}><code>{iss.code}</code> ({iss.severity}): {iss.message}</li>
              ))}
            </ul>
          )}
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button className="btn" disabled={busy} onClick={() => handleVerifyResource(pendingRepairPlan.canonical_id)}>
              Re-Verify (Read-Only)
            </button>
            <button className="btn btn-primary" disabled={busy || pendingRepairPlan.healthy} onClick={handleRepairMetadata}>
              Repair Metadata (Non-Destructive)
            </button>
            <button className="btn" disabled={busy || !pendingRepairPlan.ownership} onClick={handleReplaceInstallation}>
              Replace Installation (Quarantine + Rollback-Safe)
            </button>
            <button className="btn" onClick={() => setPendingRepairPlan(null)}>Close</button>
          </div>
        </div>
      )}

      {pendingRemovePlan && (
        <div className="card" style={{ marginBottom: 16, border: "1px solid #d97706" }}>
          <div className="card-title">Plan-Bound Removal Review</div>
          <div style={{ fontSize: 13, lineHeight: 1.5, marginBottom: 8 }}>
            <div><strong>Canonical ID:</strong> <code>{pendingRemovePlan.canonical_id}</code></div>
            <div><strong>Target Path:</strong> <code>{pendingRemovePlan.target_path}</code></div>
            <div><strong>Ownership:</strong> {ownershipLabel(pendingRemovePlan.ownership)} | <strong>Global Default:</strong> {pendingRemovePlan.is_global_default ? "Yes (will be cleared)" : "No"}</div>
            <div><strong>Active Leases:</strong> {pendingRemovePlan.active_leases.length} | <strong>Referencing Projects:</strong> {pendingRemovePlan.referencing_projects.length > 0 ? pendingRemovePlan.referencing_projects.join(", ") : "None"}</div>
            <div><strong>Logical Directory Size:</strong> {(pendingRemovePlan.reclaimable_bytes / 1048576).toFixed(2)} MiB <span style={{ opacity: 0.75 }}>(actual physical disk reclaim may be lower if files are hard-linked or deduplicated)</span></div>
            {!pendingRemovePlan.allowed && pendingRemovePlan.refusal_reasons.length > 0 && (
              <ul style={{ marginTop: 6, color: "#f59e0b" }}>
                {pendingRemovePlan.refusal_reasons.map((r, i) => <li key={i}>{r}</li>)}
              </ul>
            )}
          </div>
          <details style={{ fontSize: 12, marginBottom: 10 }}>
            <summary>Technical Details (Plan ID, Hash &amp; Refusal Codes)</summary>
            <div><strong>Plan ID:</strong> <code>{pendingRemovePlan.plan_id}</code></div>
            <div><strong>Target:</strong> <code>{pendingRemovePlan.canonical_id}</code> ({pendingRemovePlan.ownership})</div>
            <div><strong>Plan Hash:</strong> <code>{pendingRemovePlan.plan_hash}</code></div>
            {pendingRemovePlan.refusal_reasons.length > 0 && (
              <ul style={{ color: "#ef4444" }}>
                {pendingRemovePlan.refusal_reasons.map((r, idx) => <li key={idx}>{r}</li>)}
              </ul>
            )}
          </details>
          <div style={{ display: "flex", gap: 8 }}>
            {pendingRemovePlan.allowed && (
              <button className="btn btn-primary" disabled={busy} onClick={handleApplyRemove}>
                Apply Verified Removal Plan
              </button>
            )}
            <button className="btn" onClick={() => setPendingRemovePlan(null)}>Close</button>
          </div>
        </div>
      )}

      <div className="card" style={{ marginBottom: 16 }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, marginBottom: 10, flexWrap: "wrap" }}>
          <div className="card-title" style={{ margin: 0 }}>
            {!hasLoadedOnce && refreshing
              ? "Resources (loading inventory...)"
              : `Resources (${filteredResources.length} shown of ${resources.length} merged)${refreshing ? " ? refreshing..." : ""}`}
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <input
              placeholder="Search name, vendor, version..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              style={{ padding: "6px 10px", background: "#0f172a", color: "#e2e8f0", border: "1px solid #334155", borderRadius: 6, fontSize: 13 }}
            />
            <select value={ecosystemFilter} onChange={(e) => setEcosystemFilter(e.target.value)} style={{ padding: "6px 10px", background: "#0f172a", color: "#e2e8f0", border: "1px solid #334155", borderRadius: 6, fontSize: 13 }}>
              <option value="all">All Ecosystems</option>
              {ecosystems.map((e) => <option key={e} value={e}>{e}</option>)}
            </select>
            <select value={ownershipFilter} onChange={(e) => setOwnershipFilter(e.target.value)} style={{ padding: "6px 10px", background: "#0f172a", color: "#e2e8f0", border: "1px solid #334155", borderRadius: 6, fontSize: 13 }}>
              <option value="all">All Ownership</option>
              <option value="managed">ULVO Managed</option>
              <option value="external">External Only</option>
            </select>
          </div>
        </div>
        {loadError ? (
          <div style={{ padding: 10, borderRadius: 6, background: "rgba(239,68,68,0.12)", border: "1px solid rgba(239,68,68,0.35)", fontSize: 13 }}>
            <div style={{ marginBottom: 8 }}>{loadError}</div>
            <button className="btn" onClick={() => refresh()}>Retry Inventory Load</button>
          </div>
        ) : !hasLoadedOnce && refreshing ? (
          <p style={{ opacity: 0.85, fontSize: 13 }}>Loading canonical vault and external resource inventory...</p>
        ) : filteredResources.length === 0 ? (
          <p style={{ opacity: 0.75, fontSize: 13 }}>
            {resources.length === 0
              ? "No resources are currently registered in this vault."
              : "No resources match the current search or filter criteria."}
          </p>
        ) : (
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12 }}>
            <thead>
              <tr style={{ textAlign: "left", borderBottom: "1px solid rgba(255,255,255,0.12)" }}>
                <th>Resource</th>
                <th>Version</th>
                <th>Vendor</th>
                <th>Ownership</th>
                <th>Status</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {filteredResources.map((r) => {
                const runnable = isRunnableResource(r);
                const managed = r.ownership === "ULVO_MANAGED";
                return (
                  <tr key={r.canonical_id} style={{ borderBottom: "1px solid rgba(255,255,255,0.06)" }}>
                    <td>
                      <strong>{r.identity.name}</strong> <span style={{ opacity: 0.7 }}>({r.identity.ecosystem})</span>
                      <details style={{ marginTop: 2, opacity: 0.85 }}>
                        <summary style={{ cursor: "pointer", fontSize: 11 }}>Details</summary>
                        <div>ID: <code>{r.canonical_id}</code></div>
                        <div>Path: <code>{r.install_path}</code></div>
                        {r.executable_path && <div>Exe: <code>{r.executable_path}</code></div>}
                      </details>
                    </td>
                    <td>{r.identity.version}</td>
                    <td>{r.identity.vendor}</td>
                    <td><span className="badge">{ownershipLabel(r.ownership)}</span></td>
                    <td>{r.metadata?.resource_state === "metadata_only" ? "Metadata Only" : r.verified ? "Verified" : "Detected"}</td>
                    <td style={{ display: "flex", gap: 6, padding: "4px 0", flexWrap: "wrap" }}>
                      {runnable && (
                        <button className="btn" disabled={busy} onClick={() => handleSelectGlobal(r.canonical_id)}>
                          Set ULVO Global Default
                        </button>
                      )}
                      {managed ? (
                        <>
                          <button className="btn" disabled={busy} onClick={() => handleVerifyResource(r.canonical_id)}>
                            Verify / Repair
                          </button>
                          <button className="btn" disabled={busy} onClick={() => handlePlanRemove(r.canonical_id)}>
                            Plan Remove
                          </button>
                        </>
                      ) : (
                        <button className="btn" disabled={busy} onClick={() => handlePlanRemove(r.canonical_id)}>
                          Inspect Ownership
                        </button>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </div>

      <div className="card">
        <div className="card-title">Multi-Vendor Distributions &amp; License Governance ({distributions.length})</div>
        <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12 }}>
          <thead>
            <tr style={{ textAlign: "left", borderBottom: "1px solid rgba(255,255,255,0.12)" }}>
              <th>Ecosystem</th>
              <th>Distribution</th>
              <th>Support</th>
              <th>License</th>
              <th>Versions</th>
            </tr>
          </thead>
          <tbody>
            {distributions.map((d) => (
              <tr key={`${d.ecosystem}-${d.vendor}`} style={{ borderBottom: "1px solid rgba(255,255,255,0.06)" }}>
                <td>{d.ecosystem}</td>
                <td>{d.display_name}</td>
                <td>
                  <span className="badge">
                    {d.acquisition_support === "discovery_only" ? "DISCOVERY_ONLY (License Gate)" : "FULL_MANAGED"}
                  </span>
                </td>
                <td>{d.license_name}</td>
                <td>{d.supported_versions.join(", ")}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
