import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface TelemetryStatusReport {
  product: string;
  level: "off" | "basic" | "extended";
  effective_enabled: boolean;
  policy_version: string;
  requires_renewed_consent: boolean;
  consent_timestamp_unix: number | null;
  allowed_categories: string[];
  endpoint_configured: boolean;
  endpoint_url: string | null;
  queued_event_count: number;
  queue_bytes: number;
  max_queue_bytes: number;
  max_event_age_days: number;
}

export function PrivacyView() {
  const [status, setStatus] = useState<TelemetryStatusReport | null>(null);
  const [queueJson, setQueueJson] = useState<string>("");
  const [bundleJson, setBundleJson] = useState<string>("");
  const [legalDoc, setLegalDoc] = useState<{ title: string; content: string } | null>(null);
  const [message, setMessage] = useState<string>("");

  const refresh = async () => {
    try {
      const s = await invoke<TelemetryStatusReport>("get_telemetry_status");
      setStatus(s);
    } catch (e) {
      setMessage(`Failed to load telemetry status: ${String(e)}`);
    }
  };

  useEffect(() => {
    void refresh();
  }, []);

  const updateLevel = async (level: "off" | "basic" | "extended") => {
    try {
      await invoke("set_telemetry_level", { level });
      setMessage(`Optional diagnostic reporting set to "${level}".`);
      await refresh();
    } catch (e) {
      setMessage(`Error: ${String(e)}`);
    }
  };

  const previewQueue = async () => {
    try {
      const evs = await invoke<unknown[]>("preview_telemetry_queue");
      setQueueJson(JSON.stringify(evs, null, 2));
    } catch (e) {
      setMessage(`Preview failed: ${String(e)}`);
    }
  };

  const clearQueue = async () => {
    try {
      const n = await invoke<number>("clear_telemetry_queue");
      setQueueJson("");
      setMessage(`Cleared ${n} unsent local diagnostic event(s).`);
      await refresh();
    } catch (e) {
      setMessage(`Clear failed: ${String(e)}`);
    }
  };

  const exportBundle = async () => {
    try {
      const b = await invoke<unknown>("export_diagnostic_bundle");
      setBundleJson(JSON.stringify(b, null, 2));
      setMessage("Generated sanitized local diagnostic bundle (not transmitted).");
    } catch (e) {
      setMessage(`Export failed: ${String(e)}`);
    }
  };

  const openLegal = async (doc: "license" | "terms" | "privacy", title: string) => {
    try {
      const content = await invoke<string>("get_legal_document", { doc });
      setLegalDoc({ title, content });
    } catch (e) {
      setMessage(`Unable to read ${title}: ${String(e)}`);
    }
  };

  return (
    <div style={{ marginTop: 20, padding: 16, border: "1px solid var(--border-subtle, #334155)", borderRadius: 10 }}>
      <h3 style={{ marginTop: 0 }}>Privacy &amp; Diagnostics (Optional — Disabled by Default)</h3>
      <p style={{ fontSize: 13, opacity: 0.85 }}>
        ULVO runs locally without requiring telemetry. Source code, project paths, commands, stdout/stderr,
        environment variables, and credentials are never collected. Accepting the MIT License or Terms of Use
        does not enable reporting.
      </p>

      {status && (
        <div style={{ fontSize: 13, marginBottom: 12 }}>
          <div><strong>Current Level:</strong> {status.level} (Effective enabled: {String(status.effective_enabled)})</div>
          <div><strong>Policy Version:</strong> {status.policy_version} {status.requires_renewed_consent ? "(Renewed consent required)" : ""}</div>
          <div><strong>Local Queue:</strong> {status.queued_event_count} event(s), {status.queue_bytes} / {status.max_queue_bytes} bytes (max age {status.max_event_age_days} days)</div>
          <div><strong>Transmission Endpoint:</strong> {status.endpoint_configured ? status.endpoint_url : "Not configured (local-only mode)"}</div>
        </div>
      )}

      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 12 }}>
        <button type="button" onClick={() => void updateLevel("off")}>Disabled (Default)</button>
        <button type="button" onClick={() => void updateLevel("basic")}>Basic Diagnostics</button>
        <button type="button" onClick={() => void updateLevel("extended")}>Extended Diagnostics</button>
        <button type="button" onClick={() => void previewQueue()}>Preview Queue</button>
        <button type="button" onClick={() => void clearQueue()}>Clear Queue</button>
        <button type="button" onClick={() => void exportBundle()}>Export Local Bundle</button>
      </div>

      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 12 }}>
        <button type="button" onClick={() => void openLegal("license", "MIT License")}>View License</button>
        <button type="button" onClick={() => void openLegal("terms", "ULVO Terms of Use")}>View Terms of Use</button>
        <button type="button" onClick={() => void openLegal("privacy", "ULVO Privacy Policy")}>View Privacy Policy</button>
      </div>

      {message && <div style={{ fontSize: 12, marginBottom: 8 }}>{message}</div>}

      {queueJson && (
        <pre style={{ maxHeight: 160, overflow: "auto", fontSize: 11, padding: 8, background: "rgba(0,0,0,0.2)" }}>{queueJson}</pre>
      )}
      {bundleJson && (
        <pre style={{ maxHeight: 180, overflow: "auto", fontSize: 11, padding: 8, background: "rgba(0,0,0,0.2)" }}>{bundleJson}</pre>
      )}
      {legalDoc && (
        <div style={{ marginTop: 10 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <strong>{legalDoc.title}</strong>
            <button type="button" onClick={() => setLegalDoc(null)}>Close</button>
          </div>
          <pre style={{ maxHeight: 220, overflow: "auto", whiteSpace: "pre-wrap", fontSize: 11, padding: 8, background: "rgba(0,0,0,0.2)" }}>{legalDoc.content}</pre>
        </div>
      )}
    </div>
  );
}
