# Arkeo — Records & Budget Management

A standalone Windows desktop application for the Office of the Provincial Administrator: scan and track documents, route and monitor their status, manage office budgets, and get email notifications — with automatic daily backups. Fully offline except for Gmail notifications.

- **Shell:** Tauri 2 (Windows)
- **Backend:** Rust (SQLite via rusqlite, Argon2, lettre, keyring)
- **Frontend:** React + TypeScript + Vite + shadcn/ui + Tailwind + Recharts
- **Identifier:** `ph.gov.provincialadministrator.arkeo`

## Spec

Spec-driven docs live in `.kiro/specs/arkeo-document-vault/`:
- `requirements.md` — acceptance criteria per feature
- `design.md` — architecture, Rust modules, command surface, schema
- `tasks.md` — ordered implementation tasks

## Prerequisites

- Node.js 18+
- Rust (stable) with the MSVC toolchain
- Visual Studio Build Tools (Desktop development with C++) incl. the Windows SDK
- [NAPS2](https://www.naps2.com/) installed for scanning (configure its `NAPS2.Console.exe` path in Settings)

## Develop

```bash
npm install
npm run tauri dev
```

## Build a Windows installer

```bash
npm run tauri build
```

Produces `arkeo.exe` and an NSIS installer ("Arkeo Setup") under `src-tauri/target/release/bundle/`.

## First login

On first run the app seeds one Super Admin account:

- Username: `admin`
- Password: `ChangeMe!123`

You are required to change the password immediately on first login. No other accounts are seeded; create Admin, Officer, and Receiving users from the Users page.

## Roles

- **Super Admin** — full control: users, settings, deletion, audit, status override.
- **Admin** — dashboards, monitoring, view all documents, change status, budget monitor, resend notifications.
- **Officer** — scan documents, view all records, process documents (status/archive), and use the budget monitor.
- **Receiving** — scan documents and view only their own scans. No budget, monitoring, or admin access.

All authorization is enforced in the Rust backend; the UI only hides what a role cannot use.

## Configuration (Settings, Super Admin only)

- Archive folder (where PDFs are stored)
- NAPS2 console path and optional profile
- Gmail sender address and App Password (stored encrypted in the OS keychain)
- Notification recipients and "notify on any status change"
- Overdue threshold, idle auto-lock timeout, failed-login throttle

## Notifications

Gmail via SMTP (`smtp.gmail.com:587`, STARTTLS) using an App Password. Emails are sent on archive and on overdue-pending detection (deduplicated). Delivery is logged and surfaced in the Audit → Notifications view, where failures can be resent.

## Data

SQLite database and archive live under `%APPDATA%\Arkeo\`. Schema changes are handled by versioned migrations.
