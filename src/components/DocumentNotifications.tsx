import * as React from "react";
import { Mail, RefreshCw, CheckCircle2, XCircle, Inbox } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { NotificationDto } from "@/lib/types";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/use-toast";
import { formatDateTime } from "@/lib/utils";

const TYPE_LABELS: Record<string, string> = {
  overdue: "Overdue",
  status_change: "Status change",
  archived: "Archived",
  test: "Test",
};

/** Email history for one document: every notification Arkeo sent about it. */
export function DocumentNotifications({
  documentId,
  title,
  onClose,
}: {
  documentId: number | null;
  title?: string;
  onClose: () => void;
}) {
  const { token, role } = useAuth();
  const [notes, setNotes] = React.useState<NotificationDto[]>([]);
  const [loading, setLoading] = React.useState(false);
  const [expanded, setExpanded] = React.useState<number | null>(null);
  const [resending, setResending] = React.useState<number | null>(null);

  const canResend = role === "SuperAdmin" || role === "Admin";

  const load = React.useCallback(async () => {
    if (!token || documentId == null) return;
    setLoading(true);
    try {
      setNotes(await api.listDocumentNotifications(token, documentId));
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    } finally {
      setLoading(false);
    }
  }, [token, documentId]);

  React.useEffect(() => {
    if (documentId != null) void load();
  }, [documentId, load]);

  async function resend(n: NotificationDto) {
    if (!token) return;
    setResending(n.id);
    try {
      await api.resendNotification(token, n.id);
      toast({ variant: "success", title: "Email resent", description: n.recipient });
      await load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Resend failed", description: err.message });
    } finally {
      setResending(null);
    }
  }

  return (
    <Dialog open={documentId != null} onOpenChange={(v) => !v && onClose()}>
      <DialogContent className="max-h-[90vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Mail className="h-5 w-5 text-primary" /> Email history
          </DialogTitle>
          {title && <p className="text-sm text-muted-foreground">{title}</p>}
        </DialogHeader>

        {loading ? (
          <p className="py-8 text-center text-sm text-muted-foreground">Loading…</p>
        ) : notes.length === 0 ? (
          <div className="py-10 text-center text-muted-foreground">
            <Inbox className="mx-auto mb-2 h-6 w-6 opacity-50" />
            No emails sent about this document yet.
          </div>
        ) : (
          <div className="space-y-2">
            {notes.map((n) => (
              <div key={n.id} className="rounded-lg border p-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 text-sm font-medium">
                      {n.status === "success" ? (
                        <CheckCircle2 className="h-4 w-4 shrink-0 text-green-600" />
                      ) : (
                        <XCircle className="h-4 w-4 shrink-0 text-destructive" />
                      )}
                      <span className="truncate">{n.subject ?? TYPE_LABELS[n.type] ?? n.type}</span>
                    </div>
                    <div className="mt-0.5 text-xs text-muted-foreground">
                      {TYPE_LABELS[n.type] ?? n.type} · to {n.recipient} · {formatDateTime(n.sentAt)}
                    </div>
                    {n.status !== "success" && n.error && (
                      <div className="mt-0.5 text-xs text-destructive">{n.error}</div>
                    )}
                  </div>
                  <div className="flex shrink-0 gap-1">
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => setExpanded(expanded === n.id ? null : n.id)}
                    >
                      {expanded === n.id ? "Hide" : "View"}
                    </Button>
                    {canResend && (
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => void resend(n)}
                        disabled={resending === n.id}
                      >
                        <RefreshCw className={`h-4 w-4 ${resending === n.id ? "animate-spin" : ""}`} />
                        Resend
                      </Button>
                    )}
                  </div>
                </div>
                {expanded === n.id && (
                  <pre className="mt-2 max-h-56 overflow-y-auto whitespace-pre-wrap rounded-md border bg-muted/40 p-3 text-xs">
                    {n.body ?? "(no stored body)"}
                  </pre>
                )}
              </div>
            ))}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
