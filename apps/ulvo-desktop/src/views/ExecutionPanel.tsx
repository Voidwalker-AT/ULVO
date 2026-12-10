import React, { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface ExecutionReceiptDto {
  command: string[];
  project_dir: string | null;
  exit_code: number;
  duration_ms: number;
  stdout: string;
  stderr: string;
  truncated: boolean;
  cancelled: boolean;
  ok: boolean;
}

export const ExecutionPanel: React.FC = () => {
  const [argsText, setArgsText] = useState("--json doctor");
  const [projectDir, setProjectDir] = useState("");
  const [running, setRunning] = useState(false);
  const [receipt, setReceipt] = useState<ExecutionReceiptDto | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleRun = async () => {
    const tokens = argsText.trim().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return;
    setRunning(true);
    setError(null);
    try {
      const res = await invoke<ExecutionReceiptDto>("run_ulvo_command", {
        args: tokens,
        projectDir: projectDir.trim() || null,
      });
      setReceipt(res);
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
    }
  };

  const handleCancel = async () => {
    try {
      await invoke<boolean>("cancel_ulvo_command");
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <section className="eng-panel" aria-label="ULVO Command Execution">
      <h3>Bounded ULVO Execution &amp; Receipts</h3>
      <div style={{ display: "flex", gap: 8, marginBottom: 8, flexWrap: "wrap" }}>
        <input
          value={argsText}
          onChange={(e) => setArgsText(e.target.value)}
          placeholder="ulvo args (e.g. --json doctor)"
          style={{ flex: 2, minWidth: 220 }}
        />
        <input
          value={projectDir}
          onChange={(e) => setProjectDir(e.target.value)}
          placeholder="Optional project dir"
          style={{ flex: 1, minWidth: 180 }}
        />
        <button onClick={handleRun} disabled={running}>
          {running ? "Running..." : "Execute"}
        </button>
        {running && (
          <button onClick={handleCancel} className="eng-badge-fail">
            Cancel
          </button>
        )}
      </div>
      {error && <div className="eng-badge eng-badge-fail">{error}</div>}
      {receipt && (
        <div>
          <div style={{ display: "flex", gap: 8, alignItems: "center", marginBottom: 6 }}>
            <span className={`eng-badge ${receipt.ok ? "eng-badge-pass" : "eng-badge-fail"}`}>
              {receipt.cancelled ? "CANCELLED" : receipt.ok ? "OK" : `EXIT ${receipt.exit_code}`}
            </span>
            <span>{receipt.duration_ms} ms</span>
            {receipt.truncated && <span className="eng-badge eng-badge-warn">OUTPUT BOUNDED (64 KiB)</span>}
          </div>
          <pre className="eng-terminal">{receipt.stdout || receipt.stderr || "(no output)"}</pre>
        </div>
      )}
    </section>
  );
};
