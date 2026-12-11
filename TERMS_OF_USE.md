# ULVO Terms of Use

**Effective Version:** 1.0 (ULVO v1.5.0)
**Product:** ULVO (Universal Local Virtualization & Orchestration)

> **Notice on Open-Source Licence Precedence:** ULVO is distributed under the MIT License (see [`LICENSE`](./LICENSE)). Nothing in these Terms of Use restricts, narrows, or contradicts any right granted to you under the MIT License. In the event of any conflict between these Terms of Use and the MIT License with respect to your rights to use, copy, modify, merge, publish, distribute, sublicense, or sell copies of the software, the MIT License prevails.
>
> **Separation from Privacy & Optional Telemetry:** Reading or accepting these Terms of Use does **not** enable diagnostic reporting or telemetry. Optional diagnostic reporting is governed separately by [`PRIVACY_POLICY.md`](./PRIVACY_POLICY.md) and [`TELEMETRY.md`](./TELEMETRY.md), and is **disabled (`off`) by default**.

## 1. Scope of Software
ULVO is a local-first runtime orchestration, canonical vault, and ephemeral execution environment manager. It operates locally on your machine without requiring network accounts, subscriptions, or telemetry.

## 2. Runtime Orchestration & Third-Party Components
When you instruct ULVO to discover, acquire, or materialize runtimes, toolchains, frameworks, or libraries (such as Python, `uv`, Node.js, or language packages), ULVO interacts with third-party registries, package indexes, and local toolchains on your behalf. Each third-party runtime or package remains subject to its own upstream licence and terms. You are responsible for reviewing licences of third-party components you acquire.

## 3. Canonical Vault Management & Ephemeral Execution
ULVO manages a canonical resource vault and ephemeral project execution environments. You are responsible for selecting and backing up your vault location and project directories.

## 4. Process Supervision & Isolation Limitations
ULVO provides bounded process supervision, lease tracking, and workspace path containment to reduce accidental resource leaks and cross-project interference. **ULVO is not a hardened security sandbox, hypervisor, or untrusted-code isolation boundary.** Do not execute untrusted or malicious code relying solely on ULVO for security containment.

## 5. User-Authorized Command Execution
Commands executed through ULVO run with the permissions of your local user account unless you separately configure OS-level sandboxing. You are solely responsible for commands you authorize ULVO or connected agents to execute.

## 6. Storage Reclamation, Automatic Maintenance & Destructive Operations
ULVO enforces explicit preview-and-apply approval (`plan_id`-bound reclamation plans) for destructive storage reclamation. Legacy unbound reclamation operations are disabled. Automatic non-destructive maintenance never intentionally deletes user-owned project source files; however, you should maintain independent backups before approving storage reclamation.

## 7. Software Updates
ULVO does not force silent automatic upgrades. Updates installed manually or through package managers preserve your local configuration and telemetry preferences.

## 8. User Project Ownership
You retain all rights, title, and ownership in your projects, source code, datasets, configurations, and outputs processed locally with ULVO.

## 9. Optional Diagnostic Reporting & Hosted Services
Optional diagnostic reporting is disabled by default and is never required to use ULVO. If a hosted telemetry or update-check service is operated in the future, it will be governed by an updated [`PRIVACY_POLICY.md`](./PRIVACY_POLICY.md) and require explicit opt-in consent. Currently, no production telemetry ingestion endpoint is deployed or enabled by default.

## 10. Security Reporting
Please report suspected security vulnerabilities responsibly as described in [`SECURITY.md`](./SECURITY.md).

## 11. Warranty & Liability Limitations
THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES, OR OTHER LIABILITY ARISING FROM THE SOFTWARE OR ITS USE, EXCEPT TO THE EXTENT SUCH LIMITATIONS ARE PROHIBITED BY APPLICABLE NON-WAIVABLE LAW.

## 12. Applicable Non-Waivable Rights & Policy Changes
Nothing in these Terms excludes statutory consumer or data-protection rights that cannot be waived under applicable law. Material changes to these Terms will be published with a new version identifier in the repository.

## 13. Operator & Contact Information (Publication Status)
- **Repository:** `https://github.com/Voidwalker-AT/ULVO`
- **Legal Operator / Data Controller Identity:** *[PENDING OPERATOR PUBLICATION DETAIL — must be populated before activating any hosted service]*
- **Registered Contact Address & Email:** *[PENDING OPERATOR PUBLICATION DETAIL — must be populated before activating any hosted service]*
