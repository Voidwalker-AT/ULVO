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

#[test]
fn test_cli_cache_history() {
    let fix = CliTestFixture::new("history");

    // 1. Initially empty
    let out = fix.cmd().arg("cache").arg("history").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("ULVO Cache Cleanup History"));

    // 2. Perform a clear --apply to produce a receipt
    let cand_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/hist_cand");
    fs::create_dir_all(&cand_dir).unwrap();
    fs::write(cand_dir.join("hist.bin"), b"history data").unwrap();

    let plan_out = fix.cmd().arg("cache").arg("clear").arg("--json").output().unwrap();
    let plan_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&plan_out.stdout).trim()).unwrap();
    let plan_id = plan_json["plan_id"].as_str().unwrap();

    let apply_out = fix.cmd().arg("cache").arg("clear").arg("--apply").arg("--plan").arg(plan_id).arg("--json").output().unwrap();
    assert!(apply_out.status.success());

    // 3. Inspect history JSON
    let hist_json_out = fix.cmd().arg("cache").arg("history").arg("--json").output().unwrap();
    assert!(hist_json_out.status.success());
    let hist_array: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&hist_json_out.stdout).trim()).unwrap();
    assert!(hist_array.is_array());
    assert_eq!(hist_array.as_array().unwrap().len(), 1);
    assert_eq!(hist_array[0]["plan_id"], plan_id);

    // 4. Inspect human presentation table
    let hist_table = fix.cmd().arg("cache").arg("history").arg("--no-color").output().unwrap();
    assert!(hist_table.status.success());
    let table_stdout = String::from_utf8_lossy(&hist_table.stdout);
    assert!(table_stdout.contains("Operation ID"));
    assert!(table_stdout.contains("Plan ID"));
    assert!(table_stdout.contains(plan_id));
}

#[test]
fn test_cli_cache_clear_ecosystem_flags() {
    let fix = CliTestFixture::new("ecosystems");

    // Test --python
    let py_out = fix.cmd().arg("cache").arg("clear").arg("--python").arg("--json").output().unwrap();
    assert!(py_out.status.success());
    let py_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&py_out.stdout).trim()).unwrap();
    assert_eq!(py_json["target_scope"], "Python");

    // Test --rust
    let rust_out = fix.cmd().arg("cache").arg("clear").arg("--rust").arg("--json").output().unwrap();
    assert!(rust_out.status.success());
    let rust_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&rust_out.stdout).trim()).unwrap();
    assert_eq!(rust_json["target_scope"], "Rust");

    // Test --node
    let node_out = fix.cmd().arg("cache").arg("clear").arg("--node").arg("--json").output().unwrap();
    assert!(node_out.status.success());
    let node_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&node_out.stdout).trim()).unwrap();
    assert_eq!(node_json["target_scope"], "Node.js");

    // Test --cpp
    let cpp_out = fix.cmd().arg("cache").arg("clear").arg("--cpp").arg("--json").output().unwrap();
    assert!(cpp_out.status.success());
    let cpp_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&cpp_out.stdout).trim()).unwrap();
    assert_eq!(cpp_json["target_scope"], "C/C++");

    // Test --ruby
    let ruby_out = fix.cmd().arg("cache").arg("clear").arg("--ruby").arg("--json").output().unwrap();
    assert!(ruby_out.status.success());
    let ruby_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&ruby_out.stdout).trim()).unwrap();
    assert_eq!(ruby_json["target_scope"], "Ruby");

    // Test --java
    let java_out = fix.cmd().arg("cache").arg("clear").arg("--java").arg("--json").output().unwrap();
    assert!(java_out.status.success());
    let java_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&java_out.stdout).trim()).unwrap();
    assert_eq!(java_json["target_scope"], "Java");

    // Test --go
    let go_out = fix.cmd().arg("cache").arg("clear").arg("--go").arg("--json").output().unwrap();
    assert!(go_out.status.success());
    let go_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&go_out.stdout).trim()).unwrap();
    assert_eq!(go_json["target_scope"], "Go");
    assert_eq!(go_json["total_candidates"], 0);

    // Test --dotnet
    let dotnet_out = fix.cmd().arg("cache").arg("clear").arg("--dotnet").arg("--json").output().unwrap();
    assert!(dotnet_out.status.success());
    let dotnet_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&dotnet_out.stdout).trim()).unwrap();
    assert_eq!(dotnet_json["target_scope"], ".NET");
    assert_eq!(dotnet_json["total_candidates"], 0);

    // Test --all
    let all_out = fix.cmd().arg("cache").arg("clear").arg("--all").arg("--json").output().unwrap();
    assert!(all_out.status.success());
    let all_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&all_out.stdout).trim()).unwrap();
    assert_eq!(all_json["target_scope"], "All");

    // Test --ecosystem python alias
    let eco_out = fix.cmd().arg("cache").arg("clear").arg("--ecosystem").arg("python").arg("--json").output().unwrap();
    assert!(eco_out.status.success());
    let eco_json: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&eco_out.stdout).trim()).unwrap();
    assert_eq!(eco_json["target_scope"], "Python");
}
