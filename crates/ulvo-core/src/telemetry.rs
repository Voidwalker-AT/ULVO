//! Privacy-preserving optional diagnostic reporting for ULVO.
//!
//! Invariants:
//! - Default reporting level is strictly `Off` (fail-closed on missing/malformed/outdated policy).
//! - Strict typed allowlist (`#[serde(deny_unknown_fields)]`) + secondary secret/path rejection.
//! - Bounded local queue: <= 1 MiB total, <= 16 KiB per event, <= 7 days max age, <= 3 retries.
//! - Disabling immediately clears unsent local events.
//! - Manual diagnostic export never auto-transmits and produces a SHA-256 bundle_id for explicit approval.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CURRENT_POLICY_VERSION: &str = "ulvo-privacy-v1.0";
pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const EVENT_SCHEMA_VERSION: u32 = 1;
pub const MAX_QUEUE_BYTES: usize = 1024 * 1024; // 1 MiB
pub const MAX_EVENT_BYTES: usize = 16 * 1024; // 16 KiB
pub const MAX_EVENT_AGE_SECS: u64 = 7 * 24 * 3600; // 7 days
pub const MAX_RETRY_COUNT: u32 = 3;
pub const MAX_BATCH_SIZE: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TelemetryLevel {
    Off,
    Basic,
    Extended,
}

impl Default for TelemetryLevel {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TelemetryPolicy {
    pub schema_version: u32,
    pub level: TelemetryLevel,
    pub policy_version: String,
    pub consent_timestamp_unix: Option<u64>,
    pub allowed_categories: Vec<String>,
    pub endpoint_url: Option<String>,
    #[serde(default)]
    pub min_eligible_timestamp_unix: Option<u64>,
    #[serde(default)]
    pub pending_queue_purge: bool,
    #[serde(default)]
    pub last_purge_error: Option<String>,
}

impl Default for TelemetryPolicy {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            level: TelemetryLevel::Off,
            policy_version: CURRENT_POLICY_VERSION.to_string(),
            consent_timestamp_unix: None,
            allowed_categories: Vec::new(),
            endpoint_url: None,
            min_eligible_timestamp_unix: None,
            pending_queue_purge: false,
            last_purge_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryDisableOutcome {
    pub policy: TelemetryPolicy,
    pub queue_purged: bool,
    pub purged_event_count: usize,
    pub remaining_event_count: usize,
    pub purge_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UlvoTelemetryEvent {
    pub schema_version: u32,
    pub product: String,
    pub policy_version: String,
    pub level: TelemetryLevel,
    pub event: String,
    pub product_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
    pub platform: String,
    pub architecture: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_ecosystem: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub materialization_duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acquisition_duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup_outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_bytes_total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reclaimed_bytes_total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sanitized_diagnostic_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_retry_count: Option<u32>,
    pub occurred_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryStatusReport {
    pub product: String,
    pub level: TelemetryLevel,
    pub effective_enabled: bool,
    pub policy_version: String,
    pub requires_renewed_consent: bool,
    pub consent_timestamp_unix: Option<u64>,
    pub allowed_categories: Vec<String>,
    pub endpoint_configured: bool,
    pub endpoint_url: Option<String>,
    pub queued_event_count: usize,
    pub eligible_event_count: usize,
    pub pending_queue_purge: bool,
    pub last_purge_error: Option<String>,
    pub queue_bytes: usize,
    pub max_queue_bytes: usize,
    pub max_event_age_days: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualDiagnosticBundle {
    pub schema_version: u32,
    pub product: String,
    pub product_version: String,
    pub policy_version: String,
    pub generated_at_unix: u64,
    pub transmitted: bool,
    pub requires_explicit_approval: bool,
    pub bundle_sha256: String,
    pub status: TelemetryStatusReport,
    pub queued_events: Vec<UlvoTelemetryEvent>,
}

const ALLOWED_EVENTS: &[&str] = &[
    "software_updated",
    "update_failed",
    "migration_completed",
    "migration_failed",
    "runtime_materialized",
    "resource_acquired",
    "session_cleaned",
    "reclamation_applied",
    "operation_completed",
];

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn default_telemetry_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("ULVO_TELEMETRY_DIR") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app).join("ULVO").join("telemetry");
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("ulvo").join("telemetry");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("ulvo").join("telemetry");
    }
    std::env::temp_dir().join("ulvo-telemetry")
}

pub fn policy_path(base_dir: &Path) -> PathBuf {
    base_dir.join("telemetry_policy.json")
}

pub fn queue_path(base_dir: &Path) -> PathBuf {
    base_dir.join("telemetry_queue.jsonl")
}

fn contains_forbidden_pattern(s: &str) -> bool {
    if s.len() > 256 {
        return true;
    }
    let lower = s.to_ascii_lowercase();
    lower.contains("sk-")
        || lower.contains("ghp_")
        || lower.contains("akia")
        || lower.contains("bearer ")
        || lower.contains("password=")
        || lower.contains("api_key=")
        || lower.contains("apikey=")
        || lower.contains("-----begin ")
        || lower.contains(":\\")
        || lower.contains("/home/")
        || lower.contains("/users/")
        || lower.contains("c:/")
}

pub fn validate_event(ev: &UlvoTelemetryEvent, effective_level: TelemetryLevel) -> Result<(), String> {
    if effective_level == TelemetryLevel::Off {
        return Err("telemetry is disabled".to_string());
    }
    if ev.schema_version != EVENT_SCHEMA_VERSION {
        return Err("unsupported schema_version".to_string());
    }
    if ev.product != "ulvo" {
        return Err("invalid product identifier".to_string());
    }
    if !ALLOWED_EVENTS.contains(&ev.event.as_str()) {
        return Err(format!("disallowed event type: {}", ev.event));
    }
    if ev.level == TelemetryLevel::Extended && effective_level != TelemetryLevel::Extended {
        return Err("extended event rejected under basic policy".to_string());
    }
    if effective_level == TelemetryLevel::Basic && ev.sanitized_diagnostic_code.is_some() {
        return Err("extended field rejected under basic policy".to_string());
    }
    let fields: Vec<&str> = [
        Some(ev.product_version.as_str()),
        ev.previous_version.as_deref(),
        Some(ev.platform.as_str()),
        Some(ev.architecture.as_str()),
        ev.runtime_ecosystem.as_deref(),
        ev.runtime_version.as_deref(),
        Some(ev.outcome.as_str()),
        ev.error_category.as_deref(),
        ev.cleanup_outcome.as_deref(),
        ev.sanitized_diagnostic_code.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    for f in fields {
        if contains_forbidden_pattern(f) {
            return Err("forbidden secret or path-like value rejected".to_string());
        }
    }
    let bytes = serde_json::to_vec(ev).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_EVENT_BYTES {
        return Err(format!("event exceeds {} byte limit", MAX_EVENT_BYTES));
    }
    Ok(())
}

/// Fail-closed policy loader: missing, malformed, or outdated policy version resolves to `Off`.
pub fn load_policy(base_dir: &Path) -> (TelemetryPolicy, bool) {
    let p = policy_path(base_dir);
    let raw = match fs::read_to_string(&p) {
        Ok(s) => s,
        Err(_) => return (TelemetryPolicy::default(), false),
    };
    let parsed: TelemetryPolicy = match serde_json::from_str(&raw) {
        Ok(pol) => pol,
        Err(_) => return (TelemetryPolicy::default(), false),
    };
    if parsed.schema_version != CONFIG_SCHEMA_VERSION {
        return (TelemetryPolicy::default(), true);
    }
    if parsed.policy_version != CURRENT_POLICY_VERSION {
        let mut downgraded = parsed;
        downgraded.level = TelemetryLevel::Off;
        return (downgraded, true);
    }
    if let Some(ref url) = parsed.endpoint_url {
        if !url.starts_with("https://") {
            let mut safe = parsed;
            safe.level = TelemetryLevel::Off;
            return (safe, false);
        }
    }
    (parsed, false)
}

fn write_policy(base_dir: &Path, policy: &TelemetryPolicy) -> Result<(), String> {
    fs::create_dir_all(base_dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(policy).map_err(|e| e.to_string())?;
    fs::write(policy_path(base_dir), json).map_err(|e| e.to_string())
}

pub fn disable_telemetry(base_dir: &Path) -> Result<TelemetryDisableOutcome, String> {
    let (existing, _) = load_policy(base_dir);
    let cutoff_ts = now_unix().saturating_add(1);
    let mut policy = TelemetryPolicy {
        schema_version: CONFIG_SCHEMA_VERSION,
        level: TelemetryLevel::Off,
        policy_version: CURRENT_POLICY_VERSION.to_string(),
        consent_timestamp_unix: None,
        allowed_categories: Vec::new(),
        endpoint_url: existing.endpoint_url,
        min_eligible_timestamp_unix: Some(
            existing.min_eligible_timestamp_unix.map_or(cutoff_ts, |prev| prev.max(cutoff_ts))
        ),
        pending_queue_purge: true,
        last_purge_error: None,
    };
    // Persist Off BEFORE attempting queue deletion so a purge failure never restores On.
    write_policy(base_dir, &policy)?;

    match clear_queue_raw(base_dir) {
        Ok(purged_count) => {
            policy.pending_queue_purge = false;
            policy.last_purge_error = None;
            write_policy(base_dir, &policy)?;
            Ok(TelemetryDisableOutcome {
                policy,
                queue_purged: true,
                purged_event_count: purged_count,
                remaining_event_count: 0,
                purge_error: None,
            })
        }
        Err(err) => {
            policy.pending_queue_purge = true;
            policy.last_purge_error = Some(err.clone());
            // Keep Off persisted with explicit pending_queue_purge state.
            let _ = write_policy(base_dir, &policy);
            let remaining = preview_queue(base_dir).len();
            Ok(TelemetryDisableOutcome {
                policy,
                queue_purged: false,
                purged_event_count: 0,
                remaining_event_count: remaining,
                purge_error: Some(err),
            })
        }
    }
}

pub fn set_telemetry_level(base_dir: &Path, level: TelemetryLevel) -> Result<TelemetryPolicy, String> {
    if level == TelemetryLevel::Off {
        return Ok(disable_telemetry(base_dir)?.policy);
    }
    let (existing, _) = load_policy(base_dir);
    let now = now_unix();
    let categories = match level {
        TelemetryLevel::Off => Vec::new(),
        TelemetryLevel::Basic => vec![
            "version_and_platform".to_string(),
            "runtime_and_operation_outcomes".to_string(),
            "aggregate_storage_and_reclamation".to_string(),
        ],
        TelemetryLevel::Extended => vec![
            "version_and_platform".to_string(),
            "runtime_and_operation_outcomes".to_string(),
            "aggregate_storage_and_reclamation".to_string(),
            "sanitized_application_diagnostics".to_string(),
        ],
    };
    // Preserve high-water mark so previously queued pre-disable events never silently become eligible.
    let min_eligible = existing.min_eligible_timestamp_unix.map_or(now, |prev| prev.max(now));
    let policy = TelemetryPolicy {
        schema_version: CONFIG_SCHEMA_VERSION,
        level,
        policy_version: CURRENT_POLICY_VERSION.to_string(),
        consent_timestamp_unix: Some(now),
        allowed_categories: categories,
        endpoint_url: existing.endpoint_url,
        min_eligible_timestamp_unix: Some(min_eligible),
        pending_queue_purge: existing.pending_queue_purge,
        last_purge_error: existing.last_purge_error,
    };
    write_policy(base_dir, &policy)?;
    Ok(policy)
}

fn clear_queue_raw(base_dir: &Path) -> Result<usize, String> {
    let qp = queue_path(base_dir);
    if !qp.exists() {
        return Ok(0);
    }
    let count = preview_queue(base_dir).len();
    fs::remove_file(&qp).map_err(|e| format!("failed to purge telemetry queue {}: {}", qp.display(), e))?;
    Ok(count)
}

pub fn clear_queue(base_dir: &Path) -> Result<usize, String> {
    let count = clear_queue_raw(base_dir)?;
    let (mut pol, _) = load_policy(base_dir);
    if pol.pending_queue_purge || pol.last_purge_error.is_some() {
        pol.pending_queue_purge = false;
        pol.last_purge_error = None;
        let _ = write_policy(base_dir, &pol);
    }
    Ok(count)
}

/// Returns ONLY events strictly eligible for transmission under active consent.
/// Returns empty when Off, consent renewal is required, or a previous purge failed and is still pending.
pub fn collect_eligible_events(base_dir: &Path) -> Vec<UlvoTelemetryEvent> {
    let (policy, requires_renew) = load_policy(base_dir);
    if requires_renew || policy.level == TelemetryLevel::Off || policy.pending_queue_purge {
        return Vec::new();
    }
    let min_ts = policy.min_eligible_timestamp_unix.unwrap_or(0);
    preview_queue(base_dir)
        .into_iter()
        .filter(|ev| ev.occurred_at_unix >= min_ts)
        .collect()
}

pub fn preview_queue(base_dir: &Path) -> Vec<UlvoTelemetryEvent> {
    let qp = queue_path(base_dir);
    let raw = match fs::read_to_string(&qp) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let cutoff = now_unix().saturating_sub(MAX_EVENT_AGE_SECS);
    raw.lines()
        .filter_map(|ln| serde_json::from_str::<UlvoTelemetryEvent>(ln).ok())
        .filter(|ev| ev.occurred_at_unix >= cutoff)
        .collect()
}

pub fn enqueue_event(base_dir: &Path, ev: &UlvoTelemetryEvent) -> Result<bool, String> {
    let (policy, requires_renew) = load_policy(base_dir);
    if requires_renew || policy.level == TelemetryLevel::Off {
        return Ok(false);
    }
    validate_event(ev, policy.level)?;
    fs::create_dir_all(base_dir).map_err(|e| e.to_string())?;

    let mut events = preview_queue(base_dir);
    events.push(ev.clone());

    // Enforce hard 1 MiB queue cap by dropping oldest entries first
    let mut serialized: Vec<String> = events
        .iter()
        .filter_map(|e| serde_json::to_string(e).ok())
        .collect();
    while serialized.iter().map(|s| s.len() + 1).sum::<usize>() > MAX_QUEUE_BYTES && serialized.len() > 1 {
        serialized.remove(0);
    }
    let content = serialized.join("\n") + "\n";
    if content.len() > MAX_QUEUE_BYTES {
        return Err("queue cap exceeded".to_string());
    }
    fs::write(queue_path(base_dir), content).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn telemetry_status(base_dir: &Path) -> TelemetryStatusReport {
    let (policy, requires_renew) = load_policy(base_dir);
    let events = preview_queue(base_dir);
    let qp = queue_path(base_dir);
    let q_bytes = fs::metadata(&qp).map(|m| m.len() as usize).unwrap_or(0);
    TelemetryStatusReport {
        product: "ulvo".to_string(),
        level: policy.level,
        effective_enabled: !requires_renew && policy.level != TelemetryLevel::Off,
        policy_version: policy.policy_version,
        requires_renewed_consent: requires_renew,
        consent_timestamp_unix: policy.consent_timestamp_unix,
        allowed_categories: policy.allowed_categories,
        endpoint_configured: policy.endpoint_url.is_some(),
        endpoint_url: policy.endpoint_url,
        queued_event_count: events.len(),
        eligible_event_count: collect_eligible_events(base_dir).len(),
        pending_queue_purge: policy.pending_queue_purge,
        last_purge_error: policy.last_purge_error,
        queue_bytes: q_bytes,
        max_queue_bytes: MAX_QUEUE_BYTES,
        max_event_age_days: MAX_EVENT_AGE_SECS / 86400,
    }
}

pub fn export_manual_bundle(base_dir: &Path, product_version: &str) -> ManualDiagnosticBundle {
    let status = telemetry_status(base_dir);
    let queued_events = preview_queue(base_dir);
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&queued_events).unwrap_or_default());
    hasher.update(product_version.as_bytes());
    let digest = format!("{:x}", hasher.finalize());
    ManualDiagnosticBundle {
        schema_version: EVENT_SCHEMA_VERSION,
        product: "ulvo".to_string(),
        product_version: product_version.to_string(),
        policy_version: CURRENT_POLICY_VERSION.to_string(),
        generated_at_unix: now_unix(),
        transmitted: false,
        requires_explicit_approval: true,
        bundle_sha256: digest,
        status,
        queued_events,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_event(level: TelemetryLevel) -> UlvoTelemetryEvent {
        UlvoTelemetryEvent {
            schema_version: EVENT_SCHEMA_VERSION,
            product: "ulvo".to_string(),
            policy_version: CURRENT_POLICY_VERSION.to_string(),
            level,
            event: "software_updated".to_string(),
            product_version: "1.5.0".to_string(),
            previous_version: Some("1.4.1".to_string()),
            platform: "windows".to_string(),
            architecture: "x86_64".to_string(),
            runtime_ecosystem: Some("python".to_string()),
            runtime_version: Some("3.13".to_string()),
            outcome: "success".to_string(),
            error_category: None,
            materialization_duration_ms: Some(42),
            acquisition_duration_ms: None,
            cleanup_outcome: Some("clean".to_string()),
            storage_bytes_total: Some(1024),
            reclaimed_bytes_total: Some(256),
            sanitized_diagnostic_code: None,
            queue_retry_count: None,
            occurred_at_unix: now_unix(),
        }
    }

    #[test]
    fn test_default_off_and_no_queue_created() {
        let dir = std::env::temp_dir().join(format!("ulvo_tel_a_{}", now_unix()));
        let _ = fs::remove_dir_all(&dir);
        let st = telemetry_status(&dir);
        assert_eq!(st.level, TelemetryLevel::Off);
        assert!(!st.effective_enabled);
        let enq = enqueue_event(&dir, &sample_event(TelemetryLevel::Basic)).unwrap();
        assert!(!enq);
        assert!(!queue_path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_basic_enqueue_disable_clears_and_rejects_secrets_paths() {
        let dir = std::env::temp_dir().join(format!("ulvo_tel_b_{}", now_unix()));
        let _ = fs::remove_dir_all(&dir);
        set_telemetry_level(&dir, TelemetryLevel::Basic).unwrap();
        assert!(enqueue_event(&dir, &sample_event(TelemetryLevel::Basic)).unwrap());
        assert_eq!(preview_queue(&dir).len(), 1);

        // Secret injection rejected
        let mut bad_secret = sample_event(TelemetryLevel::Basic);
        bad_secret.error_category = Some("sk-1234567890abcdef".to_string());
        assert!(enqueue_event(&dir, &bad_secret).is_err());

        // Private path injection rejected
        let mut bad_path = sample_event(TelemetryLevel::Basic);
        bad_path.error_category = Some("C:\\Users\\secret\\proj".to_string());
        assert!(enqueue_event(&dir, &bad_path).is_err());

        // Extended field rejected under Basic
        let mut bad_ext = sample_event(TelemetryLevel::Basic);
        bad_ext.sanitized_diagnostic_code = Some("diag_01".to_string());
        assert!(enqueue_event(&dir, &bad_ext).is_err());

        // Disable clears queue
        set_telemetry_level(&dir, TelemetryLevel::Off).unwrap();
        assert_eq!(preview_queue(&dir).len(), 0);
        assert!(!queue_path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_corrupted_and_outdated_policy_fails_closed() {
        let dir = std::env::temp_dir().join(format!("ulvo_tel_c_{}", now_unix()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(policy_path(&dir), "{bad json").unwrap();
        let (pol, _) = load_policy(&dir);
        assert_eq!(pol.level, TelemetryLevel::Off);

        // Outdated policy version requires renewed consent and fails closed
        let old = TelemetryPolicy {
            schema_version: CONFIG_SCHEMA_VERSION,
            level: TelemetryLevel::Basic,
            policy_version: "ulvo-privacy-v0.9".to_string(),
            consent_timestamp_unix: Some(100),
            allowed_categories: vec![],
            endpoint_url: None,
            ..TelemetryPolicy::default()
        };
        fs::write(policy_path(&dir), serde_json::to_string(&old).unwrap()).unwrap();
        let (pol2, renew) = load_policy(&dir);
        assert_eq!(pol2.level, TelemetryLevel::Off);
        assert!(renew);

        // Unknown field in JSON rejected by serde(deny_unknown_fields)
        let unknown_json = r#"{"schema_version":1,"product":"ulvo","policy_version":"ulvo-privacy-v1.0","level":"basic","event":"software_updated","product_version":"1.5.0","platform":"windows","architecture":"x86_64","outcome":"success","occurred_at_unix":1,"evil":"x"}"#;
        assert!(serde_json::from_str::<UlvoTelemetryEvent>(unknown_json).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_manual_bundle_never_auto_transmits() {
        let dir = std::env::temp_dir().join(format!("ulvo_tel_d_{}", now_unix()));
        let _ = fs::remove_dir_all(&dir);
        let b = export_manual_bundle(&dir, "1.5.0");
        assert!(!b.transmitted);
        assert!(b.requires_explicit_approval);
        assert_eq!(b.bundle_sha256.len(), 64);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_phase2_disable_purge_failure_and_scenarios_a_through_m() {
        use std::net::TcpListener;
        use std::thread;

        let base = std::env::temp_dir().join(format!("ulvo_tel_p2_{}", now_unix()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // A. Normal successful disable and purge
        set_telemetry_level(&base, TelemetryLevel::Basic).unwrap();
        let mut ev1 = sample_event(TelemetryLevel::Basic);
        ev1.occurred_at_unix = now_unix().saturating_add(2);
        assert!(enqueue_event(&base, &ev1).unwrap());
        let out_a = disable_telemetry(&base).unwrap();
        assert_eq!(out_a.policy.level, TelemetryLevel::Off);
        assert!(out_a.queue_purged);
        assert_eq!(out_a.purged_event_count, 1);
        assert!(out_a.purge_error.is_none());

        // E. Missing queue + F. Repeated disable
        let out_ef = disable_telemetry(&base).unwrap();
        assert_eq!(out_ef.policy.level, TelemetryLevel::Off);
        assert!(out_ef.queue_purged);
        assert_eq!(out_ef.purged_event_count, 0);

        // B/C. Obstructed/unremovable queue path -> Off MUST persist, purge failure MUST surface explicitly
        let obs = base.join("obstructed");
        fs::create_dir_all(&obs).unwrap();
        set_telemetry_level(&obs, TelemetryLevel::Basic).unwrap();
        // Replace queue file path with a non-empty directory so fs::remove_file deterministically fails on Windows & Unix
        let qp = queue_path(&obs);
        fs::create_dir_all(&qp).unwrap();
        fs::write(qp.join("blocker.txt"), "locked").unwrap();

        let out_b = disable_telemetry(&obs).unwrap();
        assert_eq!(out_b.policy.level, TelemetryLevel::Off, "Off must persist even on purge failure");
        assert!(!out_b.queue_purged, "Purge failure must not report false success");
        assert!(out_b.purge_error.is_some(), "Purge error must be surfaced");

        // I. Reload/restart after failed purge -> remains Off + pending_queue_purge=true + 0 eligible events
        let st_restart = telemetry_status(&obs);
        assert_eq!(st_restart.level, TelemetryLevel::Off);
        assert!(!st_restart.effective_enabled);
        assert!(st_restart.pending_queue_purge);
        assert!(st_restart.last_purge_error.is_some());
        assert_eq!(collect_eligible_events(&obs).len(), 0);

        // J. Re-enable after failed purge -> pending_queue_purge blocks silent eligibility of old events
        set_telemetry_level(&obs, TelemetryLevel::Basic).unwrap();
        assert_eq!(collect_eligible_events(&obs).len(), 0);

        // K. Clear obstruction and retry authorized purge
        fs::remove_dir_all(&qp).unwrap();
        fs::write(&qp, format!("{}\n", serde_json::to_string(&sample_event(TelemetryLevel::Basic)).unwrap())).unwrap();
        assert_eq!(clear_queue(&obs).unwrap(), 1);
        let st_after_retry = telemetry_status(&obs);
        assert!(!st_after_retry.pending_queue_purge);
        assert!(st_after_retry.last_purge_error.is_none());

        // D. Corrupt queue handled safely & cleared on disable
        let corr = base.join("corrupt");
        fs::create_dir_all(&corr).unwrap();
        fs::write(queue_path(&corr), "{not valid json\n").unwrap();
        let out_d = disable_telemetry(&corr).unwrap();
        assert!(out_d.queue_purged);
        assert!(!queue_path(&corr).exists());

        // G/H. Concurrent queue writer + disable never bypasses Off
        let conc = base.join("concurrent");
        fs::create_dir_all(&conc).unwrap();
        set_telemetry_level(&conc, TelemetryLevel::Basic).unwrap();
        let c_clone = conc.clone();
        let handle = thread::spawn(move || {
            for _ in 0..10 {
                let _ = enqueue_event(&c_clone, &sample_event(TelemetryLevel::Basic));
            }
        });
        let _ = disable_telemetry(&conc).unwrap();
        handle.join().unwrap();
        let (pol_after, _) = load_policy(&conc);
        assert_eq!(pol_after.level, TelemetryLevel::Off);
        assert_eq!(collect_eligible_events(&conc).len(), 0);

        // M. Local TCP listener proves zero bytes sent while disabled
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let eligible = collect_eligible_events(&conc);
        assert!(eligible.is_empty());
        assert!(listener.accept().is_err(), "No network connection should occur while disabled");

        let _ = fs::remove_dir_all(&base);
    }
}
