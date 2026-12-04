import * as React from "react";
import { AlertTriangle, Archive } from "lucide-react";
import { api } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import {
  ALL_STATUSES,
  type DocStatus,
  type MonitoringDto,
  type OfficeDto,
} from "@/lib/types";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { StatusBadge, StatusStamp } from "@/components/StatusBadge";
import { formatDate, formatDateTime } from "@/lib/utils";

export function Monitoring() {
  const { token } = useAuth();
  const [data, setData] = React.useState<MonitoringDto | null>(null);
  const [offices, setOffices] = React.useState<OfficeDto[]>([]);
  const [status, setStatus] = React.useState<DocStatus | "all">("all");
  const [office, setOffice] = React.useState<string>("all");
  const [dateFrom, setDateFrom] = React.useState("");
  const [dateTo, setDateTo] = React.useState("");

  React.useEffect(() => {
    if (!token) return;
    api.listOffices(token).then(setOffices).catch(() => setOffices([]));
  }, [token]);

  const load = React.useCallback(() => {
    if (!token) return;
    void api
      .monitoringPanel(token, {
        status: status === "all" ? null : status,
        office: office === "all" ? null : office,
        dateFrom: dateFrom || null,
        dateTo: dateTo || null,
      })
      .then(setData)
      .catch(() => {});
  }, [token, status, office, dateFrom, dateTo]);

  React.useEffect(() => {
    const t = setTimeout(load, 200);
    return () => clearTimeout(t);
  }, [load]);

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Monitoring</h1>
        <p className="text-sm text-muted-foreground">
          Overdue in-process items and recent archives. Filter by date, status, and office.
        </p>
      </div>

      <Card className="animate-in-up">
        <CardContent className="flex flex-wrap items-end gap-3 pt-6">
          <div className="w-40 space-y-1.5">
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
          <div className="w-48 space-y-1.5">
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

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card className="animate-in-up delay-1">
          <CardHeader className="pb-2">
            <CardTitle className="flex items-center gap-2 text-base text-status-pending">
              <AlertTriangle className="h-4 w-4" /> Overdue (in-process)
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2">
            {(data?.overduePending ?? []).length === 0 && (
              <p className="text-sm text-muted-foreground">Nothing overdue.</p>
            )}
            {data?.overduePending.map((d) => (
              <div
                key={d.id}
                className="flex items-center justify-between rounded-md border border-amber-200 bg-amber-50/50 px-3 py-2 text-sm"
              >
                <div className="min-w-0">
                  <div className="truncate font-medium">{d.documentType}</div>
                  <div className="truncate text-xs text-muted-foreground">
                    {d.office || d.sender} · received {formatDate(d.dateReceived)}
                  </div>
                </div>
                <StatusBadge status={d.status} />
              </div>
            ))}
          </CardContent>
        </Card>

        <Card className="animate-in-up delay-2">
          <CardHeader className="pb-2">
            <CardTitle className="flex items-center gap-2 text-base text-status-archived">
              <Archive className="h-4 w-4" /> Recently archived
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2">
            {(data?.recentlyArchived ?? []).length === 0 && (
              <p className="text-sm text-muted-foreground">No archives yet.</p>
            )}
            {data?.recentlyArchived.map((d) => (
              <div
                key={d.id}
                className="flex items-center justify-between gap-3 rounded-md border px-3 py-2 text-sm"
              >
                <div className="min-w-0">
                  <div className="truncate font-medium">{d.documentType}</div>
                  <div className="truncate text-xs text-muted-foreground">
                    {d.office || d.sender} ·{" "}
                    {formatDateTime(d.archivedAt ?? d.updatedAt)}
                  </div>
                </div>
                <StatusStamp status={d.status} />
              </div>
            ))}
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
