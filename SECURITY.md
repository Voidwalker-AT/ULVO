# ULVO Security Policy

## Reporting a Vulnerability
Do not open public GitHub issues for undisclosed security vulnerabilities. Report suspected vulnerabilities privately via GitHub Security Advisories at `https://github.com/Voidwalker-AT/ULVO/security/advisories/new`.

## Security Boundaries
- ULVO enforces path containment, NTFS junction/symlink escape rejection, and `plan_id`-bound approval for destructive reclamation.
- ULVO is **not** a hardened security sandbox for executing untrusted code.
- Optional telemetry never transmits credentials, environment variables, project paths, or source code, and rejects untrusted TLS certificates.
