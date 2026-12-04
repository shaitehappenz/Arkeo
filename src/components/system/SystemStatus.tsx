import * as React from "react";
import { Wifi, WifiOff, RefreshCw, Download, Loader2, CheckCircle2, FolderSync } from "lucide-react";
import { api } from "@/lib/api";
import type { SyncStatus } from "@/lib/types";
import { useConnectivity } from "@/lib/connectivity";
import { useUpdater } from "@/lib/updater";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from "@/components/ui/dialog";

/** Sidebar footer: internet status, app version, and a manual update check. */
export function SystemStatus() {
  const { online, latencyMs, checking, recheck } = useConnectivity();
  const { phase, checkNow } = useUpdater();
  const [version, setVersion] = React.useState<string>("");
  const [sync, setSync] = React.useState<SyncStatus | null>(null);

  React.useEffect(() => {
    api.appVersion().then(setVersion).catch(() => setVersion(""));
  }, []);

  // Poll the sync client's status file so the indicator stays fresh.
  React.useEffect(() => {
    let active = true;
    const load = () => api.syncStatus().then((s) => active && setSync(s)).catch(() => {});
    void load();
    const id = window.setInterval(load, 20000);
    return () => {
      active = false;
      window.clearInterval(id);
    };
  }, []);

  const busy = phase === "checking";

  return (
    <div className="space-y-2 px-1">
      <div className="flex items-center justify-between gap-2 rounded-lg bg-white/5 px-3 py-2">
        <button
          type="button"
          onClick={() => void recheck()}
          title={
            online
              ? `Online${latencyMs != null ? ` · ${latencyMs} ms` : ""} — click to re-check`
              : "No internet — click to re-check"
          }
          className="flex items-center gap-2 text-xs text-sidebar-muted transition-colors hover:text-white"
        >
          <span
            className={cn(
              "flex h-2 w-2 rounded-full",
              online ? "bg-green-400" : "bg-red-400",
              checking && "animate-pulse",
            )}
          />
          {online ? (
            <Wifi className="h-3.5 w-3.5" />
          ) : (
            <WifiOff className="h-3.5 w-3.5" />
          )}
          <span>{online ? "Online" : "Offline"}</span>
        </button>
        {version && <span className="text-[11px] text-sidebar-muted">v{version}</span>}
      </div>

      {sync?.configured && (
        <div
          className="flex items-center gap-2 rounded-lg bg-white/5 px-3 py-2 text-xs text-sidebar-muted"
          title={
            sync.lastSuccess
              ? `Last successful sync: ${new Date(sync.lastSuccess).toLocaleString()}`
              : "No successful sync yet"
          }
        >
          <FolderSync className="h-3.5 w-3.5" />
          <span>
            {sync.online
              ? sync.lastSuccess
                ? `Synced ${relTime(sync.lastSuccess)}`
                : "Syncing…"
              : "Sync offline"}
          </span>
        </div>
      )}

      <Button
        variant="ghost"
        size="sm"
        className="w-full justify-start text-sidebar-muted hover:bg-white/10 hover:text-white"
        onClick={() => void checkNow()}
        disabled={busy || !online}
        title={!online ? "Connect to the internet to check for updates" : undefined}
      >
        <RefreshCw className={cn("h-4 w-4", busy && "animate-spin")} />
        {busy ? "Checking…" : "Check for updates"}
      </Button>
    </div>
  );
}

/** Short relative time like "just now", "3m ago", "2h ago", "5d ago". */
function relTime(iso: string): string {
  const then = new Date(iso).getTime();
  if (Number.isNaN(then)) return "recently";
  const secs = Math.max(0, Math.round((Date.now() - then) / 1000));
  if (secs < 45) return "just now";
  const mins = Math.round(secs / 60);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.round(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  return `${Math.round(hrs / 24)}d ago`;
}

/** Modal shown when an update is available / downloading / failed. Mounted once. */
export function UpdateDialog() {
  const { phase, version, notes, progress, error, installNow, dismiss } = useUpdater();
  const show = phase === "available" || phase === "downloading" || phase === "ready" || phase === "error";

  return (
    <Dialog
      open={show}
      onOpenChange={(v) => {
        // Allow closing only when not mid-download.
        if (!v && phase !== "downloading") dismiss();
      }}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            {phase === "error" ? (
              <>Update error</>
            ) : phase === "ready" ? (
              <>
                <CheckCircle2 className="h-5 w-5 text-green-600" /> Update installed
              </>
            ) : (
              <>
                <Download className="h-5 w-5 text-primary" /> Update available
                {version ? ` — v${version}` : ""}
              </>
            )}
          </DialogTitle>
        </DialogHeader>

        {phase === "available" && (
          <div className="space-y-3">
            <p className="text-sm text-muted-foreground">
              A new version of Arkeo is ready to install. The app will restart to
              finish updating.
            </p>
            {notes && (
              <div className="max-h-40 overflow-y-auto rounded-md border bg-muted/40 p-3 text-xs whitespace-pre-wrap">
                {notes}
              </div>
            )}
          </div>
        )}

        {phase === "downloading" && (
          <div className="space-y-3 py-2">
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" /> Downloading update…
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-muted">
              <div
                className="h-full rounded-full bg-primary transition-all"
                style={{ width: `${progress}%` }}
              />
            </div>
            <p className="text-right text-xs text-muted-foreground">{progress}%</p>
          </div>
        )}

        {phase === "ready" && (
          <p className="text-sm text-muted-foreground">
            Restarting Arkeo to apply the update…
          </p>
        )}

        {phase === "error" && (
          <p className="text-sm text-destructive">{error ?? "The update could not be completed."}</p>
        )}

        <DialogFooter>
          {phase === "available" && (
            <>
              <Button variant="outline" onClick={dismiss}>
                Later
              </Button>
              <Button onClick={() => void installNow()}>
                <Download className="h-4 w-4" /> Update now
              </Button>
            </>
          )}
          {phase === "error" && (
            <Button variant="outline" onClick={dismiss}>
              Close
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
