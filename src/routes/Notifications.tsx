import * as React from "react";
import { useNavigate } from "react-router-dom";
import {
  Mail,
  Send,
  RefreshCw,
  CheckCircle2,
  XCircle,
  Search,
  Settings as SettingsIcon,
  Inbox,
} from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { EmailOverview, NotificationDto } from "@/lib/types";
import { Card, CardContent } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/use-toast";
import { formatDateTime } from "@/lib/utils";
import { cn } from "@/lib/utils";

const TYPE_LABELS: Record<string, string> = {
  overdue: "Overdue",
  status_change: "Status change",
  archived: "Archived",
  test: "Test",
};

export function Notifications() {
  const { token, role } = useAuth();
  const navigate = useNavigate();
  const [overview, setOverview] = React.useState<EmailOverview | null>(null);
  const [notes, setNotes] = React.useState<NotificationDto[]>([]);
  const [search, setSearch] = React.useState("");
  const [statusFilter, setStatusFilter] = React.useState("all");
  const [typeFilter, setTypeFilter] = React.useState("all");
  const [selected, setSelected] = React.useState<NotificationDto | null>(null);
  const [resending, setResending] = React.useState(false);
  const [testing, setTesting] = React.useState(false);

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      const [ov, list] = await Promise.all([
        api.emailOverview(token),
        api.listNotifications(token),
      ]);
      setOverview(ov);
      setNotes(list);
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token]);

  React.useEffect(() => {
    void load();
  }, [load]);

  const filtered = notes.filter((n) => {
    if (statusFilter === "sent" && n.status !== "success") return false;
    if (statusFilter === "failed" && n.status === "success") return false;
    if (typeFilter !== "all" && n.type !== typeFilter) return false;
    if (search.trim()) {
      const q = search.toLowerCase();
      const hay = `${n.recipient} ${n.subject ?? ""} ${n.body ?? ""}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  async function resend(n: NotificationDto) {
    if (!token) return;
    setResending(true);
    try {
      await api.resendNotification(token, n.id);
      toast({ variant: "success", title: "Email resent", description: n.recipient });
      await load();
      setSelected(null);
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Resend failed", description: err.message });
    } finally {
      setResending(false);
    }
  }

  async function sendTest() {
    if (!token) return;
    setTesting(true);
    try {
      await api.testEmail(token);
      toast({ variant: "success", title: "Test email sent" });
      await load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Test failed", description: err.message });
    } finally {
      setTesting(false);
    }
  }

  const configured = overview && overview.sender.trim() && overview.passwordSet;

  return (
    <div className="space-y-6">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="flex items-center gap-2 text-2xl font-semibold tracking-tight">
            <Mail className="h-6 w-6 text-primary" /> Notifications
          </h1>
          <p className="text-sm text-muted-foreground">
            Every email Arkeo sends, with full details and delivery status.
          </p>
        </div>
        {role === "SuperAdmin" && (
          <div className="flex gap-2">
            <Button variant="outline" onClick={() => navigate("/settings")}>
              <SettingsIcon className="h-4 w-4" /> Email settings
            </Button>
            <Button onClick={sendTest} disabled={testing || !configured}>
              <Send className="h-4 w-4" /> {testing ? "Sending…" : "Send test email"}
            </Button>
          </div>
        )}
      </div>

      {/* Email status / configuration */}
      <Card>
        <CardContent className="grid gap-4 py-4 sm:grid-cols-4">
          <Stat label="Status">
            {configured ? (
              <span className="inline-flex items-center gap-1 text-green-600">
                <CheckCircle2 className="h-4 w-4" /> Ready
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 text-amber-600">
                <XCircle className="h-4 w-4" /> Not configured
              </span>
            )}
          </Stat>
          <Stat label="Sender">
            <span className="text-sm">{overview?.sender || "—"}</span>
          </Stat>
          <Stat label="Recipients">
            <span className="text-sm">{overview?.recipients.length ?? 0} configured</span>
          </Stat>
          <Stat label="Sent (24h)">
            <span className="text-sm">{overview?.last24h ?? 0}</span>
          </Stat>
        </CardContent>
      </Card>

      {!configured && (
        <div className="rounded-lg border border-amber-500/40 bg-amber-500/5 p-3 text-sm text-amber-700">
          Email isn't fully set up yet. A Super Admin can add the sender address and
          Gmail App Password in <strong>Settings → Gmail notifications</strong>, then
          use <strong>Send test email</strong> to confirm it works.
        </div>
      )}

      {/* Summary counts */}
      <div className="grid grid-cols-3 gap-3">
        <CountCard label="Total" value={overview?.total ?? 0} />
        <CountCard label="Delivered" value={overview?.sent ?? 0} tone="good" />
        <CountCard label="Failed" value={overview?.failed ?? 0} tone="bad" />
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative max-w-xs flex-1">
          <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-muted-foreground" />
          <Input
            className="pl-8"
            placeholder="Search recipient or subject"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>
        <Select value={statusFilter} onValueChange={setStatusFilter}>
          <SelectTrigger className="w-36"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem value="all">All results</SelectItem>
            <SelectItem value="sent">Delivered</SelectItem>
            <SelectItem value="failed">Failed</SelectItem>
          </SelectContent>
        </Select>
        <Select value={typeFilter} onValueChange={setTypeFilter}>
          <SelectTrigger className="w-40"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem value="all">All types</SelectItem>
            <SelectItem value="overdue">Overdue</SelectItem>
            <SelectItem value="status_change">Status change</SelectItem>
            <SelectItem value="archived">Archived</SelectItem>
            <SelectItem value="test">Test</SelectItem>
          </SelectContent>
        </Select>
        <Button variant="ghost" size="sm" onClick={() => void load()}>
          <RefreshCw className="h-4 w-4" /> Refresh
        </Button>
      </div>

      {/* Table */}
      <Card>
        <CardContent className="pt-4">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>When</TableHead>
                <TableHead>Type</TableHead>
                <TableHead>Subject</TableHead>
                <TableHead>Recipient</TableHead>
                <TableHead>Result</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {filtered.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="py-12 text-center text-muted-foreground">
                    <Inbox className="mx-auto mb-2 h-6 w-6 opacity-50" />
                    No emails match.
                  </TableCell>
                </TableRow>
              )}
              {filtered.map((n) => (
                <TableRow
                  key={n.id}
                  className="cursor-pointer"
                  onClick={() => setSelected(n)}
                >
                  <TableCell className="whitespace-nowrap text-muted-foreground">
                    {formatDateTime(n.sentAt)}
                  </TableCell>
                  <TableCell>{TYPE_LABELS[n.type] ?? n.type}</TableCell>
                  <TableCell className="max-w-[260px] truncate">{n.subject ?? "—"}</TableCell>
                  <TableCell>{n.recipient}</TableCell>
                  <TableCell>
                    {n.status === "success" ? (
                      <span className="inline-flex items-center gap-1 text-green-600">
                        <CheckCircle2 className="h-4 w-4" /> Sent
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1 text-destructive">
                        <XCircle className="h-4 w-4" /> Failed
                      </span>
                    )}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      {/* Detail dialog */}
      <Dialog open={!!selected} onOpenChange={(v) => !v && setSelected(null)}>
        <DialogContent className="max-h-[90vh] overflow-y-auto">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <Mail className="h-5 w-5 text-primary" /> Email details
            </DialogTitle>
          </DialogHeader>
          {selected && (
            <div className="space-y-3 text-sm">
              <DetailRow label="Status">
                {selected.status === "success" ? (
                  <span className="text-green-600">Delivered</span>
                ) : (
                  <span className="text-destructive">Failed{selected.error ? `: ${selected.error}` : ""}</span>
                )}
              </DetailRow>
              <DetailRow label="Type">{TYPE_LABELS[selected.type] ?? selected.type}</DetailRow>
              <DetailRow label="Recipient">{selected.recipient}</DetailRow>
              <DetailRow label="When">{formatDateTime(selected.sentAt)}</DetailRow>
              {selected.documentId != null && (
                <DetailRow label="Document">
                  <button
                    className="text-primary underline-offset-2 hover:underline"
                    onClick={() => { setSelected(null); navigate("/documents"); }}
                  >
                    Document #{selected.documentId}
                  </button>
                </DetailRow>
              )}
              <DetailRow label="Subject">{selected.subject ?? "—"}</DetailRow>
              <div>
                <div className="mb-1 text-xs font-medium text-muted-foreground">Message</div>
                <pre className="max-h-64 overflow-y-auto whitespace-pre-wrap rounded-md border bg-muted/40 p-3 text-xs">
                  {selected.body ?? "(no stored body)"}
                </pre>
              </div>
            </div>
          )}
          <DialogFooter>
            <Button variant="outline" onClick={() => setSelected(null)}>Close</Button>
            {selected && (
              <Button onClick={() => void resend(selected)} disabled={resending}>
                <RefreshCw className="h-4 w-4" /> {resending ? "Resending…" : "Resend"}
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function Stat({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div>
      <div className="text-xs uppercase tracking-wide text-muted-foreground">{label}</div>
      <div className="mt-0.5 font-medium">{children}</div>
    </div>
  );
}

function CountCard({ label, value, tone }: { label: string; value: number; tone?: "good" | "bad" }) {
  return (
    <Card>
      <CardContent className="py-4">
        <div className="text-xs uppercase tracking-wide text-muted-foreground">{label}</div>
        <div
          className={cn(
            "mt-1 text-2xl font-semibold",
            tone === "good" && "text-green-600",
            tone === "bad" && value > 0 && "text-destructive",
          )}
        >
          {value}
        </div>
      </CardContent>
    </Card>
  );
}

function DetailRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex gap-3">
      <div className="w-24 shrink-0 text-xs font-medium text-muted-foreground">{label}</div>
      <div className="flex-1 break-words">{children}</div>
    </div>
  );
}
