import * as React from "react";
import {
  BarChart,
  Bar,
  PieChart,
  Pie,
  Cell,
  XAxis,
  YAxis,
  Tooltip,
  ResponsiveContainer,
  CartesianGrid,
} from "recharts";
import { FileText, Clock, Archive, AlertTriangle } from "lucide-react";
import { api } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { DashboardDto, DocStatus } from "@/lib/types";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { STATUS_CHART_COLORS } from "@/lib/status";
import { formatDateTime } from "@/lib/utils";

const STATUS_ORDER: DocStatus[] = [
  "Received",
  "Pending",
  "For Approval",
  "Released",
  "Returned",
];

export function Dashboard() {
  const { token } = useAuth();
  const [data, setData] = React.useState<DashboardDto | null>(null);

  React.useEffect(() => {
    if (!token) return;
    void api.dashboardSummary(token).then(setData).catch(() => {});
  }, [token]);

  const chartData = React.useMemo(
    () =>
      data
        ? STATUS_ORDER.map((s) => ({
            status: s,
            count: data.countsByStatus[s] ?? 0,
          }))
        : [],
    [data],
  );

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Dashboard</h1>
        <p className="text-sm text-muted-foreground">
          Document activity across the vault.
        </p>
      </div>

      <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
        <StatCard icon={FileText} label="Total" value={data?.total ?? 0} />
        <StatCard
          icon={Clock}
          label="Pending"
          value={data?.countsByStatus.Pending ?? 0}
          color="text-status-pending"
        />
        <StatCard
          icon={Archive}
          label="Released"
          value={data?.countsByStatus.Released ?? 0}
          color="text-status-archived"
        />
        <StatCard
          icon={AlertTriangle}
          label="Overdue"
          value={data?.overdueCount ?? 0}
          color="text-destructive"
        />
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle className="text-base">Documents by status</CardTitle>
          </CardHeader>
          <CardContent>
            <ResponsiveContainer width="100%" height={260}>
              <BarChart data={chartData}>
                <CartesianGrid strokeDasharray="3 3" vertical={false} stroke="#eef1f4" />
                <XAxis dataKey="status" tickLine={false} axisLine={false} fontSize={12} />
                <YAxis allowDecimals={false} tickLine={false} axisLine={false} fontSize={12} />
                <Tooltip />
                <Bar dataKey="count" radius={[6, 6, 0, 0]}>
                  {chartData.map((e) => (
                    <Cell key={e.status} fill={STATUS_CHART_COLORS[e.status]} />
                  ))}
                </Bar>
              </BarChart>
            </ResponsiveContainer>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="text-base">Status distribution</CardTitle>
          </CardHeader>
          <CardContent>
            <ResponsiveContainer width="100%" height={260}>
              <PieChart>
                <Pie
                  data={chartData.filter((d) => d.count > 0)}
                  dataKey="count"
                  nameKey="status"
                  innerRadius={55}
                  outerRadius={90}
                  paddingAngle={2}
                >
                  {chartData.map((e) => (
                    <Cell key={e.status} fill={STATUS_CHART_COLORS[e.status]} />
                  ))}
                </Pie>
                <Tooltip />
              </PieChart>
            </ResponsiveContainer>
          </CardContent>
        </Card>
      </div>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">Recent activity</CardTitle>
        </CardHeader>
        <CardContent className="space-y-2">
          {(data?.recentActivity ?? []).length === 0 && (
            <p className="text-sm text-muted-foreground">No recent activity.</p>
          )}
          {data?.recentActivity.map((a, i) => (
            <div
              key={i}
              className="flex items-center justify-between border-b py-2 text-sm last:border-0"
            >
              <div>
                <span className="font-medium">{a.action}</span>
                {a.target && (
                  <span className="text-muted-foreground"> · {a.target}</span>
                )}
              </div>
              <div className="text-xs text-muted-foreground">
                {a.actor ? `${a.actor} · ` : ""}
                {formatDateTime(a.createdAt)}
              </div>
            </div>
          ))}
        </CardContent>
      </Card>
    </div>
  );
}

function StatCard({
  icon: Icon,
  label,
  value,
  color = "text-primary",
}: {
  icon: React.ComponentType<{ className?: string }>;
  label: string;
  value: number;
  color?: string;
}) {
  return (
    <Card className="animate-in-up hover:-translate-y-0.5 hover:shadow-md">
      <CardContent className="flex items-center gap-3 pt-6">
        <div className={`rounded-lg bg-muted p-2 ${color}`}>
          <Icon className="h-5 w-5" />
        </div>
        <div>
          <div className="text-2xl font-semibold tabular-nums">{value}</div>
          <div className="text-xs text-muted-foreground">{label}</div>
        </div>
      </CardContent>
    </Card>
  );
}
