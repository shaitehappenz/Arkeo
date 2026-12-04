import * as React from "react";
import { useSearchParams, useNavigate } from "react-router-dom";
import {
  ScanLine,
  Clock,
  Archive,
  CheckCircle2,
  XCircle,
} from "lucide-react";
import { api } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { DocumentDto, ScannerStatus } from "@/lib/types";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { StatusBadge } from "@/components/StatusBadge";
import { ScanDialog } from "./ScanDialog";
import { formatDate } from "@/lib/utils";

export function Home() {
  const { token, role } = useAuth();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const [scanOpen, setScanOpen] = React.useState(false);
  const [pending, setPending] = React.useState<DocumentDto[]>([]);
  const [recent, setRecent] = React.useState<DocumentDto[]>([]);
  const [scanner, setScanner] = React.useState<ScannerStatus | null>(null);

  const canScan = role === "Receiving" || role === "Officer" || role === "SuperAdmin";
  const canSeeStatus = role === "SuperAdmin"; // scanner status check is a settings read

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      const pend = await api.listDocuments(token, {
        search: null,
        status: "Received",
        dateFrom: null,
        dateTo: null,
      });
      setPending(pend.slice(0, 6));
      const arch = await api.listDocuments(token, {
        search: null,
        archived: true,
        dateFrom: null,
        dateTo: null,
      });
      setRecent(arch.slice(0, 6));
    } catch {
      /* surfaced elsewhere */
    }
    if (canSeeStatus) {
      try {
        setScanner(await api.scannerStatus(token));
      } catch {
        /* ignore */
      }
    }
  }, [token, canSeeStatus]);

  React.useEffect(() => {
    void load();
  }, [load]);

  // Open scan dialog from Ctrl+N (?scan=1).
  React.useEffect(() => {
    if (params.get("scan") === "1" && canScan) {
      setScanOpen(true);
      params.delete("scan");
      setParams(params, { replace: true });
    }
  }, [params, canScan, setParams]);

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Welcome to Arkeo</h1>
        <p className="text-sm text-muted-foreground">
          The Provincial Administrator's Document Vault
        </p>
      </div>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        {/* Large scan action card */}
        <Card className="animate-in-up delay-1 bg-sidebar-gradient relative md:col-span-2 md:row-span-2 flex flex-col justify-between overflow-hidden border-0 text-white shadow-lg">
          {/* Decorative glow + oversized icon */}
          <div className="pointer-events-none absolute -right-10 -top-10 h-48 w-48 rounded-full bg-sidebar-active/20 blur-3xl" />
          <ScanLine className="pointer-events-none absolute -bottom-6 -right-4 h-40 w-40 text-white/5" />
          <CardHeader className="relative">
            <CardTitle className="text-2xl text-white">
              Scan New Document
            </CardTitle>
            <p className="text-sm text-slate-300">
              Capture a document to PDF and file it in the vault. Shortcut: Ctrl+N
            </p>
          </CardHeader>
          <CardContent className="relative">
            {canScan ? (
              <Button
                size="lg"
                variant="secondary"
                className="gap-2 shadow-md transition-transform duration-150 hover:-translate-y-0.5 active:translate-y-0"
                onClick={() => setScanOpen(true)}
              >
                <ScanLine className="h-5 w-5" /> Start a scan
              </Button>
            ) : (
              <p className="text-sm text-slate-300">
                Your role monitors documents. Scanning is done by Receiving and
                Officer staff.
              </p>
            )}
          </CardContent>
        </Card>

        {/* System status card */}
        <Card className="animate-in-up delay-2 hover:-translate-y-0.5 hover:shadow-md">
          <CardHeader className="pb-2">
            <CardTitle className="text-sm">System status</CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm">
            {canSeeStatus ? (
              <>
                <div className="flex items-center gap-2">
                  {scanner?.toolFound ? (
                    <CheckCircle2 className="h-4 w-4 text-green-600" />
                  ) : (
                    <XCircle className="h-4 w-4 text-destructive" />
                  )}
                  <span>
                    Scanner tool {scanner?.toolFound ? "detected" : "not installed"}
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  {scanner && scanner.devices.length > 0 ? (
                    <CheckCircle2 className="h-4 w-4 text-green-600" />
                  ) : (
                    <XCircle className="h-4 w-4 text-muted-foreground" />
                  )}
                  <span className="text-muted-foreground">
                    {scanner && scanner.devices.length > 0
                      ? `${scanner.devices.length} device(s) connected`
                      : "No scanner device connected"}
                  </span>
                </div>
              </>
            ) : (
              <p className="text-muted-foreground">
                Status is managed by the Super Admin.
              </p>
            )}
          </CardContent>
        </Card>
      </div>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        {/* Pending card */}
        <Card className="animate-in-up delay-3 hover:-translate-y-0.5 hover:shadow-md">
          <CardHeader className="flex flex-row items-center justify-between pb-2">
            <CardTitle className="flex items-center gap-2 text-sm">
              <Clock className="h-4 w-4 text-status-pending" /> Incoming (Received)
            </CardTitle>
            <Button variant="ghost" size="sm" onClick={() => navigate("/documents")}>
              View all
            </Button>
          </CardHeader>
          <CardContent className="space-y-2">
            {pending.length === 0 && (
              <p className="text-sm text-muted-foreground">Nothing pending.</p>
            )}
            {pending.map((d) => (
              <div
                key={d.id}
                className="flex items-center justify-between rounded-md border px-3 py-2 text-sm transition-colors hover:bg-accent/60"
              >
                <div className="min-w-0">
                  <div className="truncate font-medium">{d.documentType}</div>
                  <div className="truncate text-xs text-muted-foreground">
                    {d.office || d.sender} · {formatDate(d.dateReceived)}
                  </div>
                </div>
                <StatusBadge status={d.status} />
              </div>
            ))}
          </CardContent>
        </Card>

        {/* Recent archives card */}
        <Card className="animate-in-up delay-4 hover:-translate-y-0.5 hover:shadow-md">
          <CardHeader className="flex flex-row items-center justify-between pb-2">
            <CardTitle className="flex items-center gap-2 text-sm">
              <Archive className="h-4 w-4 text-status-archived" /> Recent archives
            </CardTitle>
            <Button variant="ghost" size="sm" onClick={() => navigate("/documents")}>
              View all
            </Button>
          </CardHeader>
          <CardContent className="space-y-2">
            {recent.length === 0 && (
              <p className="text-sm text-muted-foreground">No archives yet.</p>
            )}
            {recent.map((d) => (
              <div
                key={d.id}
                className="flex items-center justify-between rounded-md border px-3 py-2 text-sm transition-colors hover:bg-accent/60"
              >
                <div className="min-w-0">
                  <div className="truncate font-medium">{d.documentType}</div>
                  <div className="truncate text-xs text-muted-foreground">
                    {d.office || d.sender} · {formatDate(d.updatedAt)}
                  </div>
                </div>
                <StatusBadge status={d.status} />
              </div>
            ))}
          </CardContent>
        </Card>
      </div>

      <ScanDialog
        open={scanOpen}
        onOpenChange={setScanOpen}
        onScanned={load}
      />
    </div>
  );
}
