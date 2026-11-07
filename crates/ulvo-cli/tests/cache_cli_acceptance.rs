use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct CliTestFixture {
    temp_dir: PathBuf,
    vault_root: PathBuf,
    config_root: PathBuf,
}

impl CliTestFixture {
    fn new(name: &str) -> Self {
        let temp_dir = std::env::temp_dir().join(format!("ulvo_cli_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&temp_dir);
        let vault_root = temp_dir.join("vault");
        let config_root = temp_dir.join("config");
        fs::create_dir_all(vault_root.join("packages/python/uv-cache/archive-v0")).unwrap();
        fs::create_dir_all(vault_root.join("environments/python")).unwrap();
        fs::create_dir_all(&config_root).unwrap();
        Self {
            temp_dir,
            vault_root,
            config_root,
        }
    }

    fn cmd(&self) -> Command {
        let bin_path = env!("CARGO_BIN_EXE_ulvo");
        let mut c = Command::new(bin_path);
        c.env("ULVO_VAULT", &self.vault_root);
        c.env("ULVO_CONFIG", &self.config_root);
        c.arg("--vault-root").arg(&self.vault_root);
        c.arg("--config-root").arg(&self.config_root);
        c
    }
}

impl Drop for CliTestFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.temp_dir);
    }
}

#[test]
fn test_cli_cache_defaults_to_ls() {
    let fix = CliTestFixture::new("default_ls");
    let out = fix.cmd().arg("cache").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("ULVO Cache Inventory & Governance"));
}

#[test]
fn test_cli_cache_ls_json() {
    let fix = CliTestFixture::new("ls_json");
    let out = fix.cmd().arg("cache").arg("ls").arg("--json").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).expect("must be valid JSON");
    assert_eq!(v["schema_version"], 1);
    assert!(v["entries"].is_array());
}

#[test]
fn test_cli_cache_clear_dry_run_and_apply_flow() {
    let fix = CliTestFixture::new("clear_flow");

    // Create an unreferenced archive
    let cand_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/disposable_cand");
    fs::create_dir_all(&cand_dir).unwrap();
    let sample = cand_dir.join("sample.py");
    fs::write(&sample, b"dummy code").unwrap();

    // 1. Dry run via ulvo cache clear --json
    let dry_run = fix.cmd().arg("cache").arg("clear").arg("--json").output().unwrap();
    assert!(dry_run.status.success());
    let dry_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&dry_run.stdout).trim()).unwrap();
    let plan_id = dry_json["plan_id"].as_str().unwrap();
    assert!(plan_id.starts_with("plan_cache_"));
    assert_eq!(dry_json["total_candidates"], 1);
    assert!(sample.is_file(), "File must still exist after dry run");

    // 2. Reject apply without --plan
    let reject_apply = fix.cmd().arg("cache").arg("clear").arg("--apply").output().unwrap();
    assert_eq!(reject_apply.status.code(), Some(1), "Missing plan ID must exit with code 1");
    let reject_stderr = String::from_utf8_lossy(&reject_apply.stderr);
    assert!(reject_stderr.contains("--apply requires a valid, reviewed plan ID"));

    // 3. Reject --all --apply without --plan
    let reject_all_apply = fix.cmd().arg("cache").arg("clear").arg("--all").arg("--apply").output().unwrap();
    assert_eq!(reject_all_apply.status.code(), Some(1));

    // 4. Successful apply via ulvo cache clear --apply --plan <id> --json
    let apply_run = fix.cmd().arg("cache").arg("clear").arg("--apply").arg("--plan").arg(plan_id).arg("--json").output().unwrap();
    assert!(apply_run.status.success());
    let receipt: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&apply_run.stdout).trim()).unwrap();
    let op_id = receipt["operation_id"].as_str().unwrap();
    assert_eq!(receipt["resources_removed"], 1);
    assert_eq!(receipt["exit_status"], "SUCCESS");
    assert!(!sample.exists(), "File must be deleted after apply");
    assert!(!cand_dir.exists(), "Candidate directory must be removed after apply");

    // 5. Inspect operation via ulvo logs show <op-id>
    let logs_show = fix.cmd().arg("logs").arg("show").arg(op_id).arg("--json").output().unwrap();
    assert!(logs_show.status.success());
    let show_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&logs_show.stdout).trim()).unwrap();
    assert_eq!(show_json["operation_id"], op_id);
    assert_eq!(show_json["plan_id"], plan_id);

    // 6. Inspect logs listing via ulvo logs
    let logs_list = fix.cmd().arg("logs").output().unwrap();
    assert!(logs_list.status.success());
    let list_stdout = String::from_utf8_lossy(&logs_list.stdout);
    assert!(list_stdout.contains("ULVO Operations & Diagnostics Log"));
}

#[test]
fn test_cli_cache_clear_human_presentation() {
    let fix = CliTestFixture::new("presentation");

    let cand_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/human_cand");
    fs::create_dir_all(&cand_dir).unwrap();
    fs::write(cand_dir.join("test.bin"), b"human bytes").unwrap();

    let out = fix.cmd().arg("cache").arg("clear").arg("--no-color").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("ULVO Cache Cleanup Plan Preview"));
    assert!(stdout.contains("This is a preview dry run. No files have been deleted."));
    assert!(stdout.contains("ulvo cache clear --apply --plan"));
}
