import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface SessionListDto {
  raw_json: unknown;
  ok: boolean;
  error: string | null;
}

interface ExecutionReceiptDto {
  command: string[];
  exit_code: number;
  duration_ms: number;
  stdout: string;
  stderr: string;
  ok: boolean;
}

export const SessionsPanel: React.FC = () => {
  const [data, setData] = useState<SessionListDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [actionReceipt, setActionReceipt] = useState<string | null>(null);
  const [closeId, setCloseId] = useState("");

  const refresh = async () => {
    setLoading(true);
    try {
      const res = await invoke<SessionListDto>("list_ulvo_sessions");
      setData(res);
    } catch (e) {
      setData({ raw_json: [], ok: false, error: String(e) });
    } finally {
      setLoading(false);
    }
  };

  const sweepOrphans = async () => {
    setLoading(true);
    setActionReceipt(null);
    try {
      const res = await invoke<ExecutionReceiptDto>("run_ulvo_command", {
        args: ["--json", "session", "gc"],
        projectDir: null,
      });
      setActionReceipt(res.stdout || res.stderr || `Exit ${res.exit_code}`);
      await refresh();
    } catch (e) {
      setActionReceipt(`Sweep error: ${e}`);
    } finally {
      setLoading(false);
    }
  };

  const closeSession = async (id: string) => {
    if (!id.trim()) return;
    setLoading(true);
    setActionReceipt(null);
    try {
      const res = await invoke<ExecutionReceiptDto>("close_ulvo_session", {
        sessionId: id.trim(),
      });
      setActionReceipt(res.stdout || res.stderr || `Exit ${res.exit_code}`);
      setCloseId("");
      await refresh();
    } catch (e) {
      setActionReceipt(`Close error: ${e}`);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void refresh();
  }, []);

  return (
    <section className="eng-panel" aria-label="ULVO Active Sessions">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
        <h3>Active ULVO Scoped Sessions</h3>
        <div style={{ display: "flex", gap: 8 }}>
          <button onClick={sweepOrphans} disabled={loading}>
            Sweep Orphans (session gc)
          </button>
          <button onClick={refresh} disabled={loading}>
            {loading ? "Refreshing..." : "Refresh"}
          </button>
        </div>
      </div>
      <div style={{ display: "flex", gap: 8, margin: "8px 0" }}>
        <input
          value={closeId}
          onChange={(e) => setCloseId(e.target.value)}
          placeholder="Session ID to close"
          style={{ flex: 1 }}
        />
        <button onClick={() => closeSession(closeId)} disabled={loading || !closeId.trim()}>
          Close Session
        </button>
      </div>
      {data?.error && <div className="eng-badge eng-badge-fail">{data.error}</div>}
      {actionReceipt && (
        <pre className="eng-terminal" style={{ marginBottom: 8 }}>
          {actionReceipt}
        </pre>
      )}
      <pre className="eng-terminal">
        {data ? JSON.stringify(data.raw_json, null, 2) : "Loading sessions..."}
      </pre>
    </section>
  );
};
