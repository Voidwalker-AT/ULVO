# ULVO Permanent Qualification Harness (UTAVO-Driven)

This directory contains the permanent, version-controlled qualification harness for ULVO, designed to run through UTAVO (`utavo workbench` and `utavo qualify`) without hardcoded workstation paths or external Python dependencies.

## Standard Workflow for Humans and AI Agents

1. **Register ULVO in UTAVO** (once per workstation; reuse existing registration if present):
   ```powershell
   utavo project list --json
   utavo project add <ULVO_REPO_ROOT> --name ULVO --json
   ```
2. **Discover Architecture**:
   ```powershell
   utavo workbench arch-discover <PROJECT_ID> --json
   utavo workbench arch-show <PROJECT_ID> --json
   ```
3. **Classify Applicable Domains**:
   ```powershell
   utavo qualify classify <PROJECT_ID> --domain systems --domain software --category systems.runtime_orchestrator --category software.cli_application --profile systems.runtime_orchestrator --profile software.cli_application --entrypoint ulvo --help-arg --help --benign-arg --version
   ```
4. **Create / Load Permanent Custom Tests in UTAVO Workbench**:
   ```powershell
   utavo workbench test-create <PROJECT_ID> <TEST_NAME> --type command --scope module --module <MODULE> --command "<PORTABLE_CMD>" --expected '{"exit_code": 0}'
   ```
5. **Validate Custom Tests**:
   ```powershell
   utavo workbench test-validate <TEST_ID>
   ```
6. **Approve Validated Tests** (bound to test definition hash; edits require reapproval):
   ```powershell
   utavo workbench test-approve <TEST_ID> --approved-by operator
   ```
7. **Run Module / Integration / Whole-Product Suites**:
   ```powershell
   utavo workbench test-run <PROJECT_ID> <TEST_ID> --timeout 120 --explicit-authorization
   ```
8. **Compare Against a Previous Release**:
   ```powershell
   utavo workbench run-list <PROJECT_ID>
   utavo workbench run-compare <RUN_ID_BASELINE> <RUN_ID_CANDIDATE>
   ```
9. **Inspect Evidence**:
   ```powershell
   utavo workbench run-get <RUN_ID>
   ```
10. **Add a New Regression Test & Reapprove Modified Tests**:
    Add the check to `qualification/scripts/run_ulvo_domain_suite.py` and `qualification/definitions/ulvo_qualification_matrix.json`, then re-run `utavo workbench test-validate` and `utavo workbench test-approve`.

## Safety Boundaries
- All suites execute inside a fresh disposable temporary vault (`--vault-root <temp>`) and never mutate the operator's canonical vault or global `PATH`/`JAVA_HOME`.
- Network-dependent acquisition tests are isolated behind `--allow-network`; offline/deterministic tests require zero network access.
