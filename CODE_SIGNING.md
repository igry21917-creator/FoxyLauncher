# Code signing policy

FoxyLauncher is preparing to apply to the [SignPath Foundation program](https://signpath.org/terms). Through version 0.1.3, the Windows installers have no Authenticode signature. Starting with 0.1.3, the launcher verifies a separate Tauri update signature before installing an update. This page describes the process for future Windows releases signed with SignPath.

For releases approved and signed under the program, the attribution is **Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/)**.

## Responsibilities

- [igry21917-creator](https://github.com/igry21917-creator) maintains the code and reviews external contributions.
- The same maintainer is the designated release approver. Before approving each request in SignPath, the maintainer checks the tag, commit, workflow run and requested file. Signing requires multi-factor authentication on both GitHub and SignPath for the team.
- The [Windows workflow](.github/workflows/windows-release.yml) uses GitHub-hosted runners to build the application from a tagged commit on main. SignPath receives two requests, first for the launcher and then for its NSIS installer. The job verifies both Authenticode signatures and timestamps before making the installer available in GitHub Releases.
- The maintainer publishes the source code and a SHA-256 checksum with each release. Report suspected tampering through [GitHub Issues](https://github.com/igry21917-creator/FoxyLauncher/issues) without including credentials or personal data.

See the [launcher privacy policy](PRIVACY.md) and [build instructions](SIGNING.md).
