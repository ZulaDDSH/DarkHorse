# Security Policy

## Supported Versions

Security updates are provided for the latest release on the `main` branch.

| Version | Supported |
| ------- | --------- |
| Latest (`0.1.x`) | Yes |
| Older releases | No |

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues, discussions, or pull requests.**

Instead, report vulnerabilities privately through GitHub's built-in **Private Vulnerability Reporting** feature:

- Open a private security advisory at:
  **https://github.com/ZulaDDSH/DarkHorse/security/advisories/new**

All communication and coordinated disclosure happen directly inside the private GitHub Security Advisory thread.

### What to Include

To help reproduce and resolve the issue quickly, please include:

- A clear description of the vulnerability and its potential impact.
- Affected crate, component, or file path (e.g., `agent-harness`, `agent-tools`, `agent-desktop`).
- Step-by-step reproduction instructions or a minimal proof of concept.
- DarkHorse version and operating system (Windows, macOS, or Linux).
- Any suggested mitigation or patch, if available.

### What to Expect

- **Acknowledgment:** Within 72 hours of submission inside the private advisory thread.
- **Triage & Updates:** Regular status updates while the report is investigated and a fix is prepared.
- **Coordinated Disclosure:** Once a fix is released, the advisory may be published with credit to the reporter (if desired) after users have had a reasonable window to update.

## Scope Notes

In-scope areas include:

- Sandbox policy enforcement and approval bypasses (`agent-harness`, `agent-tools`).
- Credential storage, OAuth token handling, and secret redaction (`agent-core`, `agent-desktop`).
- Desktop IPC / Tauri command authorization, path traversal, and command injection (`agent-desktop`).
- Local CLI and headless execution security (`agent-cli`).

Out-of-scope areas include vulnerabilities exclusively within third-party LLM providers, external MCP servers, or user-installed hooks/scripts.
