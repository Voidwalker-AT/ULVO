import { useEffect, useState } from "react";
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
  size_bytes: number;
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
  ownership: string;
  allowed: boolean;
  refusal_reasons: string[];
  reclaimable_bytes: number;
  plan_hash: string;
  [key: string]: unknown;
}

interface CoexistenceGroup {
  ecosystem: string;
  name: string;
  distinct_identities: string[];
  distinct_vendors: string[];
  distinct_versions: string[];
  total_bytes: number;
}

interface StorageGovernance {
  managed_count: number;
  external_count: number;
  total_managed_bytes: number;
  cas_download_cache_bytes: number;
  exact_identity_duplicates: string[];
  coexistence_groups: CoexistenceGroup[];
}

export function ResourcesView({ onLog }: { onLog?: (msg: string) => void }) {
  const [resources, setResources] = useState<ManagedResourceRecord[]>([]);
  const [distributions, setDistributions] = useState<DistributionDescriptor[]>([]);
  const [governance, setGovernance] = useState<StorageGovernance | null>(null);
  const [includeExternal, setIncludeExternal] = useState(true);
  const [statusMsg, setStatusMsg] = useState<string>("");
  const [busy, setBusy] = useState(false);
  const [pendingRemovePlan, setPendingRemovePlan] = useState<ResourceRemovePlan | null>(null);

  const refresh = async (ext = includeExternal) => {
    try {
      const distList = await invoke<DistributionDescriptor[]>("resource_distributions", { name: null });
      setDistributions(distList);
    } catch (e) {
      setStatusMsg(`Distributions error: ${e}`);
    }
    try {
      const resList = await invoke<ManagedResourceRecord[]>("resource_list", { includeExternal: ext });
      setResources(resList);
    } catch (e) {
      setStatusMsg(`Resources error: ${e}`);
    }
    try {
      const gov = await invoke<StorageGovernance>("resource_storage_governance");
      setGovernance(gov);
    } catch (e) {
      setStatusMsg(`Governance error: ${e}`);
    }
  };

  useEffect(() => {
    refresh(includeExternal);
  }, [includeExternal]);

  const handleSelectGlobal = async (canonicalId: string) => {
    setBusy(true);
    try {
      await invoke("resource_select_global", { canonicalId });
      setStatusMsg(`Global default set to ${canonicalId}`);
      onLog?.(`Selected global default: ${canonicalId}`);
      await refresh();
    } catch (e) {
      setStatusMsg(`Select failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handleRepair = async (canonicalId: string) => {
    setBusy(true);
    try {
      const res = await invoke<{ message: string; healthy_after: boolean }>("resource_repair_apply", { canonicalId });
      setStatusMsg(res.message);
      onLog?.(`Repair ${canonicalId}: ${res.message}`);
      await refresh();
    } catch (e) {
      setStatusMsg(`Repair failed: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const handlePlanRemove = async (canonicalId: string) => {
    setBusy(true);
    try {
      const plan = await invoke<ResourceRemovePlan>("resource_remove_plan", { canonicalId });
      setPendingRemovePlan(plan);
      setStatusMsg(plan.allowed ? `Plan ${plan.plan_id} ready (hash ${plan.plan_hash.slice(0, 12)}...)` : `Removal blocked: ${plan.refusal_reasons.join("; ")}`);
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

  return (
    <section className="resources-view" data-testid="resources-view">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 12 }}>
        <div>
          <h2 style={{ margin: 0 }}>Universal Resource Lifecycle</h2>
          <p style={{ margin: "4px 0 0", opacity: 0.8, fontSize: 13 }}>
            Multi-version, multi-vendor canonical runtimes, JDKs, and external discovery backed by the authoritative ULVO backend.
          </p>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <label style={{ fontSize: 13 }}>
            <input
              type="checkbox"
              checked={includeExternal}
              onChange={(e) => setIncludeExternal(e.target.checked)}
            />{" "}
            Show External
          </label>
          <button className="btn" disabled={busy} onClick={() => refresh()}>
            Refresh
          </button>
        </div>
      </div>

      {statusMsg && (
        <div className="card" style={{ marginBottom: 12, padding: "8px 12px", fontSize: 13 }}>
          {statusMsg}
        </div>
      )}

      {governance && (
        <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gap: 10, marginBottom: 16 }}>
          <div className="card">
            <div className="metric-label">ULVO Managed</div>
            <div className="metric-value">{governance.managed_count}</div>
          </div>
          <div className="card">
            <div className="metric-label">External Discovered</div>
            <div className="metric-value">{governance.external_count}</div>
          </div>
          <div className="card">
            <div className="metric-label">Managed Storage</div>
            <div className="metric-value">{(governance.total_managed_bytes / 1048576).toFixed(1)} MB</div>
          </div>
          <div className="card">
            <div className="metric-label">Exact Duplicates</div>
            <div className="metric-value">{governance.exact_identity_duplicates.length}</div>
          </div>
        </div>
      )}

      {pendingRemovePlan && (
        <div className="card" style={{ marginBottom: 16, border: "1px solid #d97706" }}>
          <div className="card-title">Plan-Bound Removal Review ({pendingRemovePlan.plan_id})</div>
          <p style={{ fontSize: 13 }}>
            <strong>Target:</strong> {pendingRemovePlan.canonical_id} ({pendingRemovePlan.ownership})<br />
            <strong>Plan Hash:</strong> <code>{pendingRemovePlan.plan_hash}</code><br />
            <strong>Allowed:</strong> {pendingRemovePlan.allowed ? "YES" : "NO"}
          </p>
          {pendingRemovePlan.refusal_reasons.length > 0 && (
            <ul style={{ color: "#ef4444", fontSize: 13 }}>
              {pendingRemovePlan.refusal_reasons.map((r, idx) => <li key={idx}>{r}</li>)}
            </ul>
          )}
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn btn-primary" disabled={busy || !pendingRemovePlan.allowed} onClick={handleApplyRemove}>
              Apply Verified Plan
            </button>
            <button className="btn" onClick={() => setPendingRemovePlan(null)}>Cancel</button>
          </div>
        </div>
      )}

      <div className="card" style={{ marginBottom: 16 }}>
        <div className="card-title">Registered &amp; Discovered Resources ({resources.length})</div>
        {resources.length === 0 ? (
          <p style={{ opacity: 0.75, fontSize: 13 }}>No resources found yet.</p>
        ) : (
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12 }}>
            <thead>
              <tr style={{ textAlign: "left", borderBottom: "1px solid rgba(255,255,255,0.12)" }}>
                <th>Canonical Identity</th>
                <th>Vendor</th>
                <th>Version</th>
                <th>Ownership</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {resources.map((r) => (
                <tr key={r.canonical_id} style={{ borderBottom: "1px solid rgba(255,255,255,0.06)" }}>
                  <td><code>{r.canonical_id}</code></td>
                  <td>{r.identity.vendor}</td>
                  <td>{r.identity.version}</td>
                  <td><span className="badge">{r.ownership}</span></td>
                  <td style={{ display: "flex", gap: 6, padding: "4px 0" }}>
                    <button className="btn" disabled={busy} onClick={() => handleSelectGlobal(r.canonical_id)}>
                      Set Default
                    </button>
                    {r.ownership === "ULVO_MANAGED" && (
                      <button className="btn" disabled={busy} onClick={() => handleRepair(r.canonical_id)}>
                        Repair
                      </button>
                    )}
                    <button className="btn" disabled={busy} onClick={() => handlePlanRemove(r.canonical_id)}>
                      Plan Remove
                    </button>
                  </td>
                </tr>
              ))}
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
