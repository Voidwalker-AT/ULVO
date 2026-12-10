import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface SessionListDto {
  raw_json: unknown;
  ok: boolean;
  error: string | null;
}

export const SessionsPanel: React.FC = () => {
  const [data, setData] = useState<SessionListDto | null>(null);
  const [loading, setLoading] = useState(false);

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

  useEffect(() => {
    void refresh();
  }, []);

  return (
    <section className="eng-panel" aria-label="ULVO Active Sessions">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
        <h3>Active ULVO Scoped Sessions</h3>
        <button onClick={refresh} disabled={loading}>
          {loading ? "Refreshing..." : "Refresh"}
        </button>
      </div>
      {data?.error && <div className="eng-badge eng-badge-fail">{data.error}</div>}
      <pre className="eng-terminal">
        {data ? JSON.stringify(data.raw_json, null, 2) : "Loading sessions..."}
      </pre>
    </section>
  );
};
