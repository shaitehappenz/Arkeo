import * as React from "react";
import { Search } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { AuditDto } from "@/lib/types";
import { Card, CardContent, CardHeader } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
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
  const [audit, setAudit] = React.useState<AuditDto[]>([]);
  const [search, setSearch] = React.useState("");

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      setAudit(await api.listAudit(token, search.trim() || null));
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token, search]);

  React.useEffect(() => {
    const t = setTimeout(() => void load(), 200);
    return () => clearTimeout(t);
  }, [load]);

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Audit log</h1>
        <p className="text-sm text-muted-foreground">
          Full activity trail. Email delivery now lives under Notifications.
        </p>
      </div>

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
    </div>
  );
}
