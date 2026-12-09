import * as React from "react";
import {
  Save,
  Mail,
  ScanLine,
  Building2,
  Plus,
  RefreshCw,
  CheckCircle2,
  XCircle,
  Usb,
  Sliders,
  ExternalLink,
  Database,
} from "lucide-react";
import { relaunch } from "@tauri-apps/plugin-process";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { BackupInfo, OfficeDto, ScannerStatus, SettingsDto } from "@/lib/types";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { toast } from "@/components/ui/use-toast";

export function Settings() {
  const { token, setIdleTimeout } = useAuth();
  const [s, setS] = React.useState<SettingsDto | null>(null);
  const [recipients, setRecipients] = React.useState("");
  const [appPassword, setAppPassword] = React.useState("");
  const [saving, setSaving] = React.useState(false);

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      const data = await api.getSettings(token);
      setS(data);
      setRecipients(data.recipients.join(", "));
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token]);

  React.useEffect(() => {
    void load();
  }, [load]);

  function field<K extends keyof SettingsDto>(key: K, value: SettingsDto[K]) {
    setS((prev) => (prev ? { ...prev, [key]: value } : prev));
  }

  async function save() {
    if (!token || !s) return;
    setSaving(true);
    try {
      const updated = await api.updateSettings(token, {
        archiveFolder: s.archiveFolder,
        scannerPath: s.scannerPath,
        scannerProfile: s.scannerProfile,
        scannerPageSize: s.scannerPageSize,
        scannerDpi: s.scannerDpi,
        scannerBitDepth: s.scannerBitDepth,
        scannerDeskew: s.scannerDeskew,
        smtpSender: s.smtpSender,
        recipients: recipients
          .split(",")
          .map((r) => r.trim())
          .filter(Boolean),
        notifyOnAnyStatus: s.notifyOnAnyStatus,
        overdueHours: s.overdueHours,
        idleTimeoutMinutes: s.idleTimeoutMinutes,
        loginMaxFails: s.loginMaxFails,
        loginCooldownMinutes: s.loginCooldownMinutes,
      });
      setS(updated);
      setRecipients(updated.recipients.join(", "));
      setIdleTimeout(updated.idleTimeoutMinutes);
      if (appPassword.trim()) {
        await api.setGmailPassword(token, appPassword.trim());
        setAppPassword("");
      }
      toast({ variant: "success", title: "Settings saved" });
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Save failed", description: err.message });
    } finally {
      setSaving(false);
    }
  }

  async function sendTest() {
    if (!token) return;
    try {
      await api.testEmail(token);
      toast({ variant: "success", title: "Test email sent" });
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Email failed", description: err.message });
    }
  }

  if (!s) return <p className="text-sm text-muted-foreground">Loading settings…</p>;

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">Settings</h1>
          <p className="text-sm text-muted-foreground">
            System configuration. Changes are audited.
          </p>
        </div>
        <Button onClick={save} disabled={saving}>
          <Save className="h-4 w-4" /> {saving ? "Saving…" : "Save changes"}
        </Button>
      </div>

      <ScannerCard
        archiveFolder={s.archiveFolder}
        overdueHours={s.overdueHours}
        pageSize={s.scannerPageSize}
        dpi={s.scannerDpi}
        bitDepth={s.scannerBitDepth}
        deskew={s.scannerDeskew}
        onField={field}
      />

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <Mail className="h-4 w-4" /> Gmail notifications
          </CardTitle>
        </CardHeader>
        <CardContent className="grid gap-4 sm:grid-cols-2">
          <Field label="Sender address">
            <Input
              type="email"
              value={s.smtpSender}
              onChange={(e) => field("smtpSender", e.target.value)}
              placeholder="office@gmail.com"
            />
          </Field>
          <Field label={`App password ${s.smtpPasswordSet ? "(set)" : "(not set)"}`}>
            <Input
              type="password"
              value={appPassword}
              onChange={(e) => setAppPassword(e.target.value)}
              placeholder={s.smtpPasswordSet ? "••••••••  leave blank to keep" : "Enter App Password"}
            />
          </Field>
          <Field label="Recipients (comma separated)" full>
            <Input
              value={recipients}
              onChange={(e) => setRecipients(e.target.value)}
              placeholder="admin@gmail.com, records@gmail.com"
            />
          </Field>
          <div className="flex items-center gap-2">
            <input
              id="notifyany"
              type="checkbox"
              checked={s.notifyOnAnyStatus}
              onChange={(e) => field("notifyOnAnyStatus", e.target.checked)}
            />
            <Label htmlFor="notifyany">Notify on any status change</Label>
          </div>
          <div className="flex items-end">
            <Button variant="outline" onClick={sendTest} type="button">
              <Mail className="h-4 w-4" /> Send test email
            </Button>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">Security</CardTitle>
        </CardHeader>
        <CardContent className="grid gap-4 sm:grid-cols-3">
          <Field label="Idle auto-lock (minutes)">
            <Input
              type="number"
              min={1}
              value={s.idleTimeoutMinutes}
              onChange={(e) => field("idleTimeoutMinutes", Number(e.target.value))}
            />
          </Field>
          <Field label="Max failed logins">
            <Input
              type="number"
              min={1}
              value={s.loginMaxFails}
              onChange={(e) => field("loginMaxFails", Number(e.target.value))}
            />
          </Field>
          <Field label="Lockout cooldown (minutes)">
            <Input
              type="number"
              min={1}
              value={s.loginCooldownMinutes}
              onChange={(e) => field("loginCooldownMinutes", Number(e.target.value))}
            />
          </Field>
        </CardContent>
      </Card>

      <OfficesCard />

      <BackupCard />
    </div>
  );
}

function BackupCard() {
  const { token } = useAuth();
  const [busy, setBusy] = React.useState(false);
  const [lastPath, setLastPath] = React.useState<string | null>(null);
  const [backups, setBackups] = React.useState<BackupInfo[]>([]);
  const [selected, setSelected] = React.useState("");
  const [confirming, setConfirming] = React.useState(false);
  const [restoring, setRestoring] = React.useState(false);

  const loadBackups = React.useCallback(async () => {
    if (!token) return;
    try {
      setBackups(await api.listBackups(token));
    } catch {
      /* ignore */
    }
  }, [token]);

  React.useEffect(() => {
    void loadBackups();
  }, [loadBackups]);

  async function exportBundle() {
    if (!token) return;
    setBusy(true);
    try {
      const path = await api.exportBackup(token, true);
      setLastPath(path);
      toast({
        variant: "success",
        title: "Migration bundle exported",
        description: "Copy this folder to the server when it arrives.",
      });
      void loadBackups();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Backup failed", description: err.message });
    } finally {
      setBusy(false);
    }
  }

  async function doRestore() {
    if (!token || !selected) return;
    setRestoring(true);
    try {
      await api.restoreBackup(token, selected);
      toast({
        variant: "success",
        title: "Restoring…",
        description: "Arkeo will restart to finish restoring this backup.",
      });
      setTimeout(() => {
        void relaunch();
      }, 1200);
    } catch (err) {
      setRestoring(false);
      setConfirming(false);
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Restore failed", description: err.message });
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <Database className="h-4 w-4" /> Backup &amp; migration
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          Arkeo backs up this PC's database automatically every day. Export a
          migration bundle (database + all scanned PDFs) to move or restore this
          PC, or to import into the dedicated server when it arrives.
        </p>
      </CardHeader>
      <CardContent className="space-y-5">
        <div className="space-y-2">
          <Button onClick={exportBundle} disabled={busy}>
            <Database className="h-4 w-4" />
            {busy ? "Exporting…" : "Export migration bundle"}
          </Button>
          {lastPath && (
            <p className="break-all text-xs text-muted-foreground">
              Saved to: <span className="font-mono">{lastPath}</span>
            </p>
          )}
          <p className="text-xs text-muted-foreground">
            Daily backups are kept under <span className="font-mono">%APPDATA%\Arkeo\Backups</span>.
          </p>
        </div>

        {/* Restore this PC from a backup */}
        <div className="space-y-2 rounded-lg border border-destructive/30 p-3">
          <Label className="text-sm font-medium">Restore this PC from a backup</Label>
          <p className="text-xs text-muted-foreground">
            Replaces this machine's current data with the selected backup, then
            restarts. Your current data is saved to a <span className="font-mono">pre-restore</span> backup first.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <Select value={selected} onValueChange={(v) => { setSelected(v); setConfirming(false); }}>
              <SelectTrigger className="w-full sm:w-96">
                <SelectValue placeholder={backups.length ? "Choose a backup" : "No backups found yet"} />
              </SelectTrigger>
              <SelectContent>
                {backups.map((b) => (
                  <SelectItem key={b.path} value={b.path}>
                    {b.name}  ·  {b.documents} docs{b.full ? "  · full" : ""}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          {selected && !confirming && (
            <Button variant="outline" onClick={() => setConfirming(true)}>
              Restore selected…
            </Button>
          )}
          {confirming && (
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-xs text-destructive">
                This overwrites current data and restarts Arkeo. Continue?
              </span>
              <Button variant="destructive" onClick={doRestore} disabled={restoring}>
                {restoring ? "Restoring…" : "Confirm restore & restart"}
              </Button>
              <Button variant="ghost" onClick={() => setConfirming(false)} disabled={restoring}>
                Cancel
              </Button>
            </div>
          )}
        </div>
      </CardContent>
    </Card>
  );
}

function ScannerCard({
  archiveFolder,
  overdueHours,
  pageSize,
  dpi,
  bitDepth,
  deskew,
  onField,
}: {
  archiveFolder: string;
  overdueHours: number;
  pageSize: string;
  dpi: number;
  bitDepth: string;
  deskew: boolean;
  onField: <K extends keyof SettingsDto>(key: K, value: SettingsDto[K]) => void;
}) {
  const { token } = useAuth();
  const [status, setStatus] = React.useState<ScannerStatus | null>(null);
  const [detecting, setDetecting] = React.useState(false);

  const refresh = React.useCallback(async () => {
    if (!token) return;
    try {
      setStatus(await api.scannerStatus(token));
    } catch {
      /* ignore */
    }
  }, [token]);

  React.useEffect(() => {
    void refresh();
  }, [refresh]);

  async function detect() {
    if (!token) return;
    setDetecting(true);
    try {
      const s = await api.detectScanner(token);
      setStatus(s);
      onField("scannerPath", s.path); // keep the saved form in sync
      toast({
        variant: "success",
        title: "Scanner tool detected",
        description:
          s.devices.length > 0
            ? `${s.devices.length} device(s) connected.`
            : "NAPS2 found. No device connected yet.",
      });
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Not found", description: err.message });
    } finally {
      setDetecting(false);
    }
  }

  async function selectDevice(key: string) {
    if (!token) return;
    const [driver, ...rest] = key.split(":");
    const device = rest.join(":");
    try {
      await api.selectScannerDevice(token, driver, device);
      onField("scannerDriver", driver);
      onField("scannerDevice", device);
      await refresh();
      toast({
        variant: "success",
        title: "Scanner selected",
        description: `${device} (${driver.toUpperCase()}) will be used for scanning.`,
      });
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Could not select", description: err.message });
    }
  }

  async function openUi() {
    if (!token) return;
    try {
      await api.openScannerUi(token);
      toast({
        variant: "success",
        title: "Opening scanner settings",
        description: "The NAPS2 window will appear. Edit a profile to reach the Epson driver options.",
      });
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Could not open", description: err.message });
    }
  }

  const found = status?.toolFound ?? false;
  const devices = status?.devices ?? [];
  const selectedKey =
    status?.selectedDevice && status?.selectedDriver
      ? `${status.selectedDriver}:${status.selectedDevice}`
      : "";

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <ScanLine className="h-4 w-4" /> Scanner
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          Install NAPS2 and Arkeo detects it automatically — no path to type.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        {/* Tool status */}
        <div className="flex items-center justify-between rounded-lg border p-3">
          <div className="flex items-center gap-3">
            {found ? (
              <CheckCircle2 className="h-5 w-5 text-green-600" />
            ) : (
              <XCircle className="h-5 w-5 text-destructive" />
            )}
            <div>
              <div className="text-sm font-medium">
                {found ? "Scanner tool detected (NAPS2)" : "NAPS2 not found"}
              </div>
              <div className="max-w-md truncate text-xs text-muted-foreground">
                {found ? status?.path : "Install NAPS2, then click Detect."}
              </div>
            </div>
          </div>
          <Button variant="outline" size="sm" onClick={detect} disabled={detecting}>
            <RefreshCw className={`h-4 w-4 ${detecting ? "animate-spin" : ""}`} />
            {detecting ? "Detecting…" : "Detect scanner"}
          </Button>
        </div>

        {/* Connected devices — pick the one Arkeo scans from */}
        {found && (
          <div className="rounded-lg border p-3">
            <div className="mb-2 flex items-center gap-2 text-sm font-medium">
              <Usb className="h-4 w-4 text-muted-foreground" /> Connected scanners
            </div>
            {devices.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                No scanner connected. Make sure the scanner (e.g. Epson
                WorkForce) is powered on and its driver is installed, then click
                Detect scanner again.
              </p>
            ) : (
              <div className="space-y-2">
                <Select
                  value={selectedKey}
                  onValueChange={(v) => void selectDevice(v)}
                >
                  <SelectTrigger>
                    <SelectValue placeholder="Choose the scanner to use" />
                  </SelectTrigger>
                  <SelectContent>
                    {devices.map((d) => (
                      <SelectItem key={`${d.driver}:${d.name}`} value={`${d.driver}:${d.name}`}>
                        {d.name}  ·  {d.driver.toUpperCase()}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                {status?.selectedDevice ? (
                  <p className="text-xs text-green-700">
                    Scanning will use: <strong>{status.selectedDevice}</strong>{" "}
                    ({status.selectedDriver.toUpperCase()})
                  </p>
                ) : (
                  <p className="text-xs text-muted-foreground">
                    Select a scanner so every scan goes straight to it — no NAPS2
                    window.
                  </p>
                )}
              </div>
            )}
          </div>
        )}

        {/* Scan quality — fixes cut-off scans by setting the right page size */}
        <div className="rounded-lg border p-3">
          <div className="mb-3 flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-sm font-medium">
              <Sliders className="h-4 w-4 text-muted-foreground" /> Scan quality
            </div>
            {found && (
              <Button variant="outline" size="sm" type="button" onClick={openUi}>
                <ExternalLink className="h-4 w-4" /> Advanced (NAPS2)
              </Button>
            )}
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label="Page size">
              <Select
                value={pageSize || "__default"}
                onValueChange={(v) =>
                  onField("scannerPageSize", v === "__default" ? "" : v)
                }
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="legal">Legal — 8.5 × 14 in</SelectItem>
                  <SelectItem value="8.5x13in">Long / Folio — 8.5 × 13 in</SelectItem>
                  <SelectItem value="letter">Letter — 8.5 × 11 in</SelectItem>
                  <SelectItem value="a4">A4 — 210 × 297 mm</SelectItem>
                  <SelectItem value="a5">A5 — 148 × 210 mm</SelectItem>
                  <SelectItem value="a3">A3 — 297 × 420 mm</SelectItem>
                  <SelectItem value="__default">Driver default</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field label="Resolution">
              <Select
                value={String(dpi || 300)}
                onValueChange={(v) => onField("scannerDpi", Number(v))}
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="150">150 DPI — fast, smaller files</SelectItem>
                  <SelectItem value="200">200 DPI</SelectItem>
                  <SelectItem value="300">300 DPI — recommended</SelectItem>
                  <SelectItem value="600">600 DPI — high detail</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field label="Color mode">
              <Select
                value={bitDepth || "color"}
                onValueChange={(v) => onField("scannerBitDepth", v)}
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="color">Color</SelectItem>
                  <SelectItem value="gray">Grayscale</SelectItem>
                  <SelectItem value="bw">Black & white</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <div className="flex items-center gap-2 pt-6">
              <input
                id="deskew"
                type="checkbox"
                checked={deskew}
                onChange={(e) => onField("scannerDeskew", e.target.checked)}
              />
              <Label htmlFor="deskew">Auto-straighten (deskew)</Label>
            </div>
          </div>
          <p className="mt-2 text-xs text-muted-foreground">
            If scans come out cut off, the page size is too small. Legal (8.5 × 14
            in) covers Letter, Legal and Long bond paper. For the native Epson
            driver options (including auto size detection), use Advanced (NAPS2).
          </p>
        </div>

        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Archive folder">
            <Input
              value={archiveFolder}
              onChange={(e) => onField("archiveFolder", e.target.value)}
            />
          </Field>
          <Field label="Overdue threshold (hours)">
            <Input
              type="number"
              min={1}
              value={overdueHours}
              onChange={(e) => onField("overdueHours", Number(e.target.value))}
            />
          </Field>
        </div>
      </CardContent>
    </Card>
  );
}

function OfficesCard() {
  const { token } = useAuth();
  const [offices, setOffices] = React.useState<OfficeDto[]>([]);
  const [name, setName] = React.useState("");

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      setOffices(await api.listAllOffices(token));
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token]);

  React.useEffect(() => {
    void load();
  }, [load]);

  async function add(e: React.FormEvent) {
    e.preventDefault();
    if (!token || !name.trim()) return;
    try {
      await api.createOffice(token, name.trim());
      setName("");
      toast({ variant: "success", title: "Office added" });
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Could not add", description: err.message });
    }
  }

  async function toggle(o: OfficeDto) {
    if (!token) return;
    try {
      await api.setOfficeActive(token, o.id, !o.isActive);
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Update failed", description: err.message });
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <Building2 className="h-4 w-4" /> Offices
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          These appear in the scan form and in the office filters. Inactive
          offices are hidden from pickers but kept for historical records.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        <form onSubmit={add} className="flex gap-2">
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Add an office name"
          />
          <Button type="submit">
            <Plus className="h-4 w-4" /> Add
          </Button>
        </form>
        <div className="space-y-1.5">
          {offices.length === 0 && (
            <p className="text-sm text-muted-foreground">No offices yet.</p>
          )}
          {offices.map((o) => (
            <div
              key={o.id}
              className="flex items-center justify-between rounded-md border px-3 py-2 text-sm"
            >
              <span className={o.isActive ? "" : "text-muted-foreground line-through"}>
                {o.name}
              </span>
              <Button variant="outline" size="sm" onClick={() => toggle(o)}>
                {o.isActive ? "Deactivate" : "Activate"}
              </Button>
            </div>
          ))}
        </div>
      </CardContent>
    </Card>
  );
}

function Field({
  label,
  children,
  full,
}: {
  label: string;
  children: React.ReactNode;
  full?: boolean;
}) {
  return (
    <div className={`space-y-1.5 ${full ? "sm:col-span-2" : ""}`}>
      <Label>{label}</Label>
      {children}
    </div>
  );
}
