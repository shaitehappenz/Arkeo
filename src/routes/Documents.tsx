import * as React from "react";
import {
  Search,
  FileText,
  Eye,
  ExternalLink,
  Trash2,
  AlertTriangle,
  Archive,
  ArchiveRestore,
  Files,
  Mail,
} from "lucide-react";
import { DocumentViewer } from "@/components/DocumentViewer";
import { DocumentNotifications } from "@/components/DocumentNotifications";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import {
  ALL_STATUSES,
  type DocStatus,
  type DocumentDto,
  type OfficeDto,
} from "@/lib/types";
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
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { StatusBadge } from "@/components/StatusBadge";
import { toast } from "@/components/ui/use-toast";
import { formatDate, formatDateTime } from "@/lib/utils";

type ArchivedFilter = "all" | "archived" | "active";

export function Documents() {
  const { token, role } = useAuth();
  const [docs, setDocs] = React.useState<DocumentDto[]>([]);
  const [offices, setOffices] = React.useState<OfficeDto[]>([]);
  const [search, setSearch] = React.useState("");
  const [status, setStatus] = React.useState<DocStatus | "all">("all");
  const [office, setOffice] = React.useState<string>("all");
  const [archivedFilter, setArchivedFilter] = React.useState<ArchivedFilter>("all");
  const [dateFrom, setDateFrom] = React.useState("");
  const [dateTo, setDateTo] = React.useState("");
  const [flashId, setFlashId] = React.useState<number | null>(null);
  const [deleteTarget, setDeleteTarget] = React.useState<DocumentDto | null>(null);
  const [deleteFile, setDeleteFile] = React.useState(false);
  const [viewTarget, setViewTarget] = React.useState<DocumentDto | null>(null);
  const [notifTarget, setNotifTarget] = React.useState<DocumentDto | null>(null);

  const canDelete = role === "SuperAdmin";

  React.useEffect(() => {
    if (!token) return;
    api.listOffices(token).then(setOffices).catch(() => setOffices([]));
  }, [token]);

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      const rows = await api.listDocuments(token, {
        search: search.trim() || null,
        status: status === "all" ? null : status,
        office: office === "all" ? null : office,
        archived:
          archivedFilter === "all" ? null : archivedFilter === "archived",
        dateFrom: dateFrom || null,
        dateTo: dateTo || null,
      });
      setDocs(rows);
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token, search, status, office, archivedFilter, dateFrom, dateTo]);

  React.useEffect(() => {
    const t = setTimeout(() => void load(), 200);
    return () => clearTimeout(t);
  }, [load]);

  async function changeStatus(doc: DocumentDto, next: DocStatus) {
    if (!token || next === doc.status) return;
    try {
      await api.changeStatus(token, doc.id, next);
      setFlashId(doc.id);
      setTimeout(() => setFlashId(null), 1200);
      toast({
        variant: "success",
        title: "Status updated",
        description: `${doc.documentType} → ${next}`,
      });
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Could not update", description: err.message });
    }
  }

  async function toggleArchive(doc: DocumentDto) {
    if (!token) return;
    try {
      await api.setArchived(token, doc.id, !doc.archived);
      setFlashId(doc.id);
      setTimeout(() => setFlashId(null), 1200);
      toast({
        variant: "success",
        title: doc.archived ? "Unarchived" : "Archived",
        description: doc.archived
          ? `${doc.documentType} removed from the archive.`
          : `${doc.documentType} archived. Notification sent if configured.`,
      });
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Archive failed", description: err.message });
    }
  }

  async function openPdf(doc: DocumentDto) {
    if (!token) return;
    try {
      await api.openDocument(token, doc.id);
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Cannot open", description: err.message });
    }
  }

  async function confirmDelete() {
    if (!token || !deleteTarget) return;
    try {
      await api.deleteDocument(token, deleteTarget.id, deleteFile);
      toast({ variant: "success", title: "Deleted", description: "Record removed." });
      setDeleteTarget(null);
      setDeleteFile(false);
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Delete failed", description: err.message });
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Documents</h1>
        <p className="text-sm text-muted-foreground">
          Search, filter, update status, and archive documents.
        </p>
      </div>

      <Card className="animate-in-up">
        <CardContent className="flex flex-wrap items-end gap-3 pt-6">
          <div className="min-w-[200px] flex-1 space-y-1.5">
            <Label>Search</Label>
            <div className="relative">
              <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-muted-foreground" />
              <Input
                className="pl-8"
                placeholder="Type or office"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
          </div>
          <div className="w-36 space-y-1.5">
            <Label>Status</Label>
            <Select value={status} onValueChange={(v) => setStatus(v as DocStatus | "all")}>
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">All</SelectItem>
                {ALL_STATUSES.map((s) => (
                  <SelectItem key={s} value={s}>
                    {s}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="w-44 space-y-1.5">
            <Label>Office</Label>
            <Select value={office} onValueChange={setOffice}>
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">All offices</SelectItem>
                {offices.map((o) => (
                  <SelectItem key={o.id} value={o.name}>
                    {o.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="w-32 space-y-1.5">
            <Label>Archive</Label>
            <Select
              value={archivedFilter}
              onValueChange={(v) => setArchivedFilter(v as ArchivedFilter)}
            >
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">All</SelectItem>
                <SelectItem value="archived">Archived</SelectItem>
                <SelectItem value="active">Not archived</SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div className="w-36 space-y-1.5">
            <Label>From</Label>
            <Input type="date" value={dateFrom} onChange={(e) => setDateFrom(e.target.value)} />
          </div>
          <div className="w-36 space-y-1.5">
            <Label>To</Label>
            <Input type="date" value={dateTo} onChange={(e) => setDateTo(e.target.value)} />
          </div>
        </CardContent>
      </Card>

      <Card className="animate-in-up delay-1">
        <CardContent className="pt-6">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Type</TableHead>
                <TableHead>Office</TableHead>
                <TableHead>Received</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="text-right">Actions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {docs.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="py-10 text-center text-muted-foreground">
                    <FileText className="mx-auto mb-2 h-6 w-6 opacity-50" />
                    No documents match your filters.
                  </TableCell>
                </TableRow>
              )}
              {docs.map((d) => (
                <TableRow
                  key={d.id}
                  className={flashId === d.id ? "animate-status-flash" : undefined}
                >
                  <TableCell className="font-medium">
                    <div className="flex items-center gap-2">
                      {d.documentType}
                      {d.pageCount > 1 && (
                        <span className="inline-flex items-center gap-0.5 rounded bg-muted px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                          <Files className="h-3 w-3" /> {d.pageCount}
                        </span>
                      )}
                      {d.archived && (
                        <span className="inline-flex items-center gap-0.5 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] font-medium text-primary">
                          <Archive className="h-3 w-3" /> archived
                        </span>
                      )}
                    </div>
                    {d.overdue && (
                      <span className="mt-0.5 inline-flex items-center gap-1 text-xs text-status-pending">
                        <AlertTriangle className="h-3 w-3" /> overdue
                      </span>
                    )}
                  </TableCell>
                  <TableCell>{d.office || d.sender || "—"}</TableCell>
                  <TableCell>
                    <div>{formatDate(d.dateReceived)}</div>
                    <div className="text-xs text-muted-foreground">
                      by {d.scannedByName} · {formatDateTime(d.scannedAt)}
                    </div>
                  </TableCell>
                  <TableCell>
                    <Select
                      value={d.status}
                      onValueChange={(v) => changeStatus(d, v as DocStatus)}
                    >
                      <SelectTrigger className="h-8 w-[150px] border-0 bg-transparent p-0 shadow-none focus:ring-0">
                        <StatusBadge status={d.status} />
                      </SelectTrigger>
                      <SelectContent>
                        {ALL_STATUSES.map((s) => (
                          <SelectItem key={s} value={s}>
                            {s}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </TableCell>
                  <TableCell className="text-right">
                    <div className="flex justify-end gap-1">
                      <Button
                        variant="ghost"
                        size="icon"
                        onClick={() => toggleArchive(d)}
                        title={d.archived ? "Unarchive" : "Archive"}
                      >
                        {d.archived ? (
                          <ArchiveRestore className="h-4 w-4 text-primary" />
                        ) : (
                          <Archive className="h-4 w-4" />
                        )}
                      </Button>
                      <Button variant="ghost" size="icon" onClick={() => setViewTarget(d)} title="View in app">
                        <Eye className="h-4 w-4" />
                      </Button>
                      <Button variant="ghost" size="icon" onClick={() => setNotifTarget(d)} title="Email history">
                        <Mail className="h-4 w-4" />
                      </Button>
                      <Button variant="ghost" size="icon" onClick={() => openPdf(d)} title="Open externally">
                        <ExternalLink className="h-4 w-4" />
                      </Button>
                      {canDelete && (
                        <Button
                          variant="ghost"
                          size="icon"
                          onClick={() => setDeleteTarget(d)}
                          title="Delete"
                        >
                          <Trash2 className="h-4 w-4 text-destructive" />
                        </Button>
                      )}
                    </div>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      <DocumentViewer
        documentId={viewTarget?.id ?? null}
        title={viewTarget ? `${viewTarget.documentType} · ${viewTarget.office || viewTarget.sender}` : undefined}
        onClose={() => setViewTarget(null)}
      />

      <DocumentNotifications
        documentId={notifTarget?.id ?? null}
        title={notifTarget ? `${notifTarget.documentType} · ${notifTarget.office || notifTarget.sender}` : undefined}
        onClose={() => setNotifTarget(null)}
      />

      <Dialog open={!!deleteTarget} onOpenChange={(v) => !v && setDeleteTarget(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2 text-destructive">
              <AlertTriangle className="h-5 w-5" /> Delete document
            </DialogTitle>
          </DialogHeader>
          <p className="text-sm text-muted-foreground">
            This permanently removes the record for{" "}
            <span className="font-medium text-foreground">
              {deleteTarget?.documentType}
            </span>
            . This cannot be undone.
          </p>
          <label className="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={deleteFile}
              onChange={(e) => setDeleteFile(e.target.checked)}
            />
            Also delete the PDF file from disk
          </label>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDeleteTarget(null)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={confirmDelete}>
              Delete
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
