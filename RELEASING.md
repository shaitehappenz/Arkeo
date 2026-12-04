# Releasing Arkeo (auto-update)

Arkeo updates itself from GitHub Releases. You never reinstall — you push a new
version and every installed copy offers the update on next launch (and via
**Check for updates** in the sidebar).

## One-time setup (already done once)

1. A signing keypair was generated. The **public** key is in
   `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). The **private** key
   lives outside the repo at `%USERPROFILE%\.arkeo-signing\arkeo.key` — keep it
   safe; losing it means you can't ship updates.
2. Two GitHub repository secrets must exist (set via `gh secret set`):
   - `TAURI_SIGNING_PRIVATE_KEY` — contents of `arkeo.key`.
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — the key password.
3. The release workflow is `.github/workflows/release.yml`.

## Shipping an update

From the project root, run **one** command with the new version number:

```powershell
./scripts/release.ps1 0.2.0
```

That bumps the version in `tauri.conf.json`, `package.json`, and `Cargo.toml`,
commits, tags `v0.2.0`, and pushes. GitHub Actions then builds and signs the
Windows installer and publishes the release. Within a minute or two it's live.

Open Arkeo on any machine: the sidebar shows **Online** and, if a newer version
exists, an **Update available** dialog appears (or click **Check for updates**).
Choosing **Update now** downloads, installs, and relaunches into the new version.

> The version you tag must be **higher** than what's installed, or the updater
> correctly reports "up to date". `release.ps1` always bumps all three files
> together so they stay in sync.

## How it fits together

- `plugins.updater.endpoints` points at
  `https://github.com/shaitehappenz/Arkeo/releases/latest/download/latest.json`.
- The workflow uploads that `latest.json` (plus the signed `.exe`) to each
  release, so `/latest/` always resolves to the newest non-draft release.
- The app verifies the download against the embedded public key before
  installing, so only releases signed with your private key are accepted.

## Internet checker

The sidebar shows a live **Online/Offline** indicator backed by a real TCP probe
(not just a LAN link). It re-checks every 30 seconds, on OS network changes, and
on click. The update checker is disabled while offline.
