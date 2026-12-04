import * as React from "react";
import { Search, RefreshCw, CheckCircle2, XCircle } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { AuditDto, NotificationDto } from "@/lib/types";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { toast } from "@/components/ui/use-toast";
import { formatDateTime } from "@/lib/utils";

export function Audit() {
  const { token } = useAuth();
  const [tab, setTab] = React.useState<"audit" | "notifications">("audit");
  const [audit, setAudit] = React.useState<AuditDto[]>([]);
  const [notes, setNotes] = React.useState<NotificationDto[]>([]);
  const [search, setSearch] = React.useState("");

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      if (tab === "audit") {
        setAudit(await api.listAudit(token, search.trim() || null));
      } else {
        setNotes(await api.listNotifications(token));
      }
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token, tab, search]);

  React.useEffect(() => {
    const t = setTimeout(() => void load(), 200);
    return () => clearTimeout(t);
  }, [load]);

  async function resend(n: NotificationDto) {
    if (!token) return;
    try {
      await api.resendNotification(token, n.id);
      toast({ variant: "success", title: "Notification resent" });
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Resend failed", description: err.message });
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Audit &amp; notifications</h1>
        <p className="text-sm text-muted-foreground">
          Full activity trail and email delivery log.
        </p>
      </div>

      <div className="flex gap-2">
        <Button
          variant={tab === "audit" ? "default" : "outline"}
          size="sm"
          onClick={() => setTab("audit")}
        >
          Audit log
        </Button>
        <Button
          variant={tab === "notifications" ? "default" : "outline"}
          size="sm"
          onClick={() => setTab("notifications")}
        >
          Notifications
        </Button>
      </div>

      {tab === "audit" ? (
        <Card>
          <CardHeader className="pb-2">
            <div className="relative max-w-sm">
              <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-muted-foreground" />
              <Input
                className="pl-8"
                placeholder="Search action, target, actor"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
          </CardHeader>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>When</TableHead>
                  <TableHead>Actor</TableHead>
                  <TableHead>Action</TableHead>
                  <TableHead>Target</TableHead>
                  <TableHead>Details</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {audit.length === 0 && (
                  <TableRow>
                    <TableCell colSpan={5} className="py-10 text-center text-muted-foreground">
                      No audit entries.
                    </TableCell>
                  </TableRow>
                )}
                {audit.map((a) => (
                  <TableRow key={a.id}>
                    <TableCell className="whitespace-nowrap text-muted-foreground">
                      {formatDateTime(a.createdAt)}
                    </TableCell>
                    <TableCell>{a.actor ?? "—"}</TableCell>
                    <TableCell className="font-medium">{a.action}</TableCell>
                    <TableCell>{a.target ?? "—"}</TableCell>
                    <TableCell className="max-w-[260px] truncate text-muted-foreground">
                      {a.details ?? "—"}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      ) : (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">Email delivery</CardTitle>
          </CardHeader>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>When</TableHead>
                  <TableHead>Type</TableHead>
                  <TableHead>Subject</TableHead>
                  <TableHead>Recipient</TableHead>
                  <TableHead>Result</TableHead>
                  <TableHead className="text-right">Action</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {notes.length === 0 && (
                  <TableRow>
                    <TableCell colSpan={6} className="py-10 text-center text-muted-foreground">
                      No notifications sent yet.
                    </TableCell>
                  </TableRow>
                )}
                {notes.map((n) => (
                  <TableRow key={n.id}>
                    <TableCell className="whitespace-nowrap text-muted-foreground">
                      {formatDateTime(n.sentAt)}
                    </TableCell>
                    <TableCell>{n.type}</TableCell>
                    <TableCell
                      className="max-w-[240px] truncate text-muted-foreground"
                      title={n.body ?? n.subject ?? undefined}
                    >
                      {n.subject ?? "—"}
                    </TableCell>
                    <TableCell>{n.recipient}</TableCell>
                    <TableCell>
                      {n.status === "success" ? (
                        <span className="inline-flex items-center gap-1 text-green-600">
                          <CheckCircle2 className="h-4 w-4" /> Sent
                        </span>
                      ) : (
                        <span
                          className="inline-flex items-center gap-1 text-destructive"
                          title={n.error ?? undefined}
                        >
                          <XCircle className="h-4 w-4" /> Failed
                        </span>
                      )}
                    </TableCell>
                    <TableCell className="text-right">
                      <Button variant="ghost" size="sm" onClick={() => resend(n)}>
                        <RefreshCw className="h-4 w-4" /> Resend
                      </Button>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
