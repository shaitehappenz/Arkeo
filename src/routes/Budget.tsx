import * as React from "react";
import {
  BarChart,
  Bar,
  XAxis,
  YAxis,
  Tooltip,
  Legend,
  ResponsiveContainer,
  CartesianGrid,
} from "recharts";
import { Plus, Trash2, PlusCircle, MinusCircle } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type {
  BudgetDto,
  BudgetHealth,
  BudgetKind,
  BudgetOverviewDto,
  BudgetTransactionDto,
} from "@/lib/types";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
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
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Badge } from "@/components/ui/badge";
import { toast } from "@/components/ui/use-toast";
import { formatDateTime, formatPeso, pesosToCentavos } from "@/lib/utils";

interface HealthStyle {
  label: string;
  badge: string;
  text: string;
}

const HEALTH_STYLES: Record<BudgetHealth, HealthStyle> = {
  healthy: {
    label: "Healthy",
    badge: "bg-green-50 text-green-700 border-green-200",
    text: "text-green-700",
  },
  low: {
    label: "Low",
    badge: "bg-amber-50 text-amber-700 border-amber-200",
    text: "text-amber-700",
  },
  empty: {
    label: "Empty",
    badge: "bg-red-50 text-red-700 border-red-200",
    text: "text-red-700",
  },
};

const BUDGET_CHART_COLORS = {
  allocated: "hsl(215 16% 47%)",
  spent: "hsl(0 72% 51%)",
  remaining: "hsl(142 71% 45%)",
};

export function Budget() {
  const { token, role } = useAuth();
  const [overview, setOverview] = React.useState<BudgetOverviewDto | null>(null);
  const [createOpen, setCreateOpen] = React.useState(false);
  const [editTarget, setEditTarget] = React.useState<BudgetDto | null>(null);
  const [detailTarget, setDetailTarget] = React.useState<BudgetDto | null>(null);
  const [deleteTarget, setDeleteTarget] = React.useState<BudgetDto | null>(null);

  const isSuperAdmin = role === "SuperAdmin";

  const load = React.useCallback(async () => {
    if (!token) return;
    try {
      setOverview(await api.budgetOverview(token));
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token]);

  React.useEffect(() => {
    void load();
  }, [load]);

  // Keep the open detail dialog's budget object in sync with fresh data.
  React.useEffect(() => {
    if (!detailTarget || !overview) return;
    const fresh = overview.budgets.find((b) => b.id === detailTarget.id);
    if (fresh && fresh !== detailTarget) setDetailTarget(fresh);
    if (!fresh) setDetailTarget(null);
  }, [overview]); // eslint-disable-line react-hooks/exhaustive-deps

  const summary = overview?.summary;

  const chartData = React.useMemo(
    () =>
      (overview?.budgets ?? []).map((b) => ({
        title: b.title,
        allocated: b.initialAmount / 100,
        spent: b.totalSpent / 100,
        remaining: b.balance / 100,
      })),
    [overview],
  );

  async function confirmDeleteBudget() {
    if (!token || !deleteTarget) return;
    try {
      await api.deleteBudget(token, deleteTarget.id);
      toast({ variant: "success", title: "Budget deleted" });
      setDeleteTarget(null);
      if (detailTarget?.id === deleteTarget.id) setDetailTarget(null);
      void load();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Delete failed", description: err.message });
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div className="animate-in-up">
          <h1 className="text-2xl font-semibold tracking-tight">Budget</h1>
          <p className="text-sm text-muted-foreground">
            Track office budgets, supplements and deductions with live balances.
          </p>
        </div>
        <Button onClick={() => setCreateOpen(true)}>
          <Plus className="h-4 w-4" /> New budget
        </Button>
      </div>

      <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
        <SummaryCard label="Total allocated" centavos={summary?.totalAllocated ?? 0} delay={0} />
        <SummaryCard
          label="Supplemented"
          centavos={summary?.totalSupplemented ?? 0}
          delay={75}
          color="text-green-600"
        />
        <SummaryCard
          label="Spent"
          centavos={summary?.totalSpent ?? 0}
          delay={150}
          color="text-red-600"
        />
        <SummaryCard
          label="Remaining"
          centavos={summary?.totalRemaining ?? 0}
          delay={225}
          color="text-primary"
        />
      </div>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">Budget monitor</CardTitle>
        </CardHeader>
        <CardContent>
          {chartData.length === 0 ? (
            <p className="py-10 text-center text-sm text-muted-foreground">
              No budgets yet. Create one to see the monitor.
            </p>
          ) : (
            <ResponsiveContainer width="100%" height={300}>
              <BarChart data={chartData}>
                <CartesianGrid strokeDasharray="3 3" vertical={false} stroke="#eef1f4" />
                <XAxis dataKey="title" tickLine={false} axisLine={false} fontSize={12} />
                <YAxis allowDecimals={false} tickLine={false} axisLine={false} fontSize={12} />
                <Tooltip formatter={(v: number) => formatPeso(Math.round(v * 100))} />
                <Legend />
                <Bar dataKey="allocated" name="Allocated" fill={BUDGET_CHART_COLORS.allocated} radius={[6, 6, 0, 0]} />
                <Bar dataKey="spent" name="Spent" fill={BUDGET_CHART_COLORS.spent} radius={[6, 6, 0, 0]} />
                <Bar dataKey="remaining" name="Remaining" fill={BUDGET_CHART_COLORS.remaining} radius={[6, 6, 0, 0]} />
              </BarChart>
            </ResponsiveContainer>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardContent className="pt-6">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Title</TableHead>
                <TableHead className="text-right">Allocated</TableHead>
                <TableHead className="text-right">Spent</TableHead>
                <TableHead className="text-right">Balance</TableHead>
                <TableHead>Health</TableHead>
                {isSuperAdmin && <TableHead className="text-right">Actions</TableHead>}
              </TableRow>
            </TableHeader>
            <TableBody>
              {(overview?.budgets ?? []).length === 0 && (
                <TableRow>
                  <TableCell colSpan={isSuperAdmin ? 6 : 5} className="text-center text-muted-foreground">
                    No budgets yet.
                  </TableCell>
                </TableRow>
              )}
              {overview?.budgets.map((b) => (
                <TableRow
                  key={b.id}
                  className="cursor-pointer"
                  onClick={() => setDetailTarget(b)}
                >
                  <TableCell className="font-medium">{b.title}</TableCell>
                  <TableCell className="text-right tabular-nums">
                    {formatPeso(b.initialAmount)}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {formatPeso(b.totalSpent)}
                  </TableCell>
                  <TableCell
                    className={`text-right font-semibold tabular-nums ${HEALTH_STYLES[b.health].text}`}
                  >
                    {formatPeso(b.balance)}
                  </TableCell>
                  <TableCell>
                    <Badge className={HEALTH_STYLES[b.health].badge}>
                      {HEALTH_STYLES[b.health].label}
                    </Badge>
                  </TableCell>
                  {isSuperAdmin && (
                    <TableCell className="text-right">
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={(e) => {
                          e.stopPropagation();
                          setDeleteTarget(b);
                        }}
                      >
                        <Trash2 className="h-4 w-4" />
                      </Button>
                    </TableCell>
                  )}
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      <CreateBudgetDialog open={createOpen} onOpenChange={setCreateOpen} onDone={load} />
      <EditBudgetDialog target={editTarget} onClose={() => setEditTarget(null)} onDone={load} />
      <BudgetDetailDialog
        budget={detailTarget}
        isSuperAdmin={isSuperAdmin}
        onClose={() => setDetailTarget(null)}
        onEdit={(b) => setEditTarget(b)}
        onMutated={load}
      />

      <Dialog open={!!deleteTarget} onOpenChange={(v) => !v && setDeleteTarget(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete budget</DialogTitle>
            <DialogDescription>
              Delete this budget and all its transactions? This cannot be undone.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDeleteTarget(null)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={() => void confirmDeleteBudget()}>
              Delete
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function SummaryCard({
  label,
  centavos,
  delay,
  color = "text-foreground",
}: {
  label: string;
  centavos: number;
  delay: number;
  color?: string;
}) {
  return (
    <Card
      className="animate-in-up hover:-translate-y-0.5 hover:shadow-md"
      style={{ animationDelay: `${delay}ms` }}
    >
      <CardContent className="pt-6">
        <div className={`text-2xl font-semibold tabular-nums ${color}`}>
          {formatPeso(centavos)}
        </div>
        <div className="text-xs text-muted-foreground">{label}</div>
      </CardContent>
    </Card>
  );
}

function CreateBudgetDialog({
  open,
  onOpenChange,
  onDone,
}: {
  open: boolean;
  onOpenChange: (v: boolean) => void;
  onDone: () => void;
}) {
  const { token } = useAuth();
  const [title, setTitle] = React.useState("");
  const [description, setDescription] = React.useState("");
  const [amount, setAmount] = React.useState("");
  const [error, setError] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (open) {
      setTitle("");
      setDescription("");
      setAmount("");
      setError(null);
    }
  }, [open]);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!token) return;
    setError(null);
    const centavos = pesosToCentavos(amount);
    if (centavos === null) {
      setError("Enter a valid amount (e.g. 1000.00).");
      return;
    }
    try {
      await api.createBudget(token, title.trim(), description.trim() || null, centavos);
      toast({ variant: "success", title: "Budget created" });
      onOpenChange(false);
      onDone();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Could not create budget.");
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New budget</DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} className="space-y-4">
          <div className="space-y-2">
            <Label htmlFor="bt">Title</Label>
            <Input id="bt" value={title} onChange={(e) => setTitle(e.target.value)} required />
          </div>
          <div className="space-y-2">
            <Label htmlFor="bd">Description</Label>
            <Input
              id="bd"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="ba">Initial amount (₱)</Label>
            <Input
              id="ba"
              inputMode="decimal"
              placeholder="0.00"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              required
            />
          </div>
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit">Create</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function EditBudgetDialog({
  target,
  onClose,
  onDone,
}: {
  target: BudgetDto | null;
  onClose: () => void;
  onDone: () => void;
}) {
  const { token } = useAuth();
  const [title, setTitle] = React.useState("");
  const [description, setDescription] = React.useState("");
  const [error, setError] = React.useState<string | null>(null);

  React.useEffect(() => {
    setTitle(target?.title ?? "");
    setDescription(target?.description ?? "");
    setError(null);
  }, [target]);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!token || !target) return;
    setError(null);
    try {
      await api.updateBudget(token, target.id, title.trim(), description.trim() || null);
      toast({ variant: "success", title: "Budget updated" });
      onClose();
      onDone();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Could not update budget.");
    }
  }

  return (
    <Dialog open={!!target} onOpenChange={(v) => !v && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Edit budget</DialogTitle>
          <DialogDescription>
            The initial allocation is fixed. Use a supplement to add funds.
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={submit} className="space-y-4">
          <div className="space-y-2">
            <Label htmlFor="et">Title</Label>
            <Input id="et" value={title} onChange={(e) => setTitle(e.target.value)} required />
          </div>
          <div className="space-y-2">
            <Label htmlFor="ed">Description</Label>
            <Input
              id="ed"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </div>
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit">Save</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function BudgetDetailDialog({
  budget,
  isSuperAdmin,
  onClose,
  onEdit,
  onMutated,
}: {
  budget: BudgetDto | null;
  isSuperAdmin: boolean;
  onClose: () => void;
  onEdit: (b: BudgetDto) => void;
  onMutated: () => void;
}) {
  const { token } = useAuth();
  const [transactions, setTransactions] = React.useState<BudgetTransactionDto[]>([]);
  const [txKind, setTxKind] = React.useState<BudgetKind | null>(null);
  const [deleteTx, setDeleteTx] = React.useState<BudgetTransactionDto | null>(null);

  const loadTx = React.useCallback(async () => {
    if (!token || !budget) return;
    try {
      setTransactions(await api.listBudgetTransactions(token, budget.id));
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Error", description: err.message });
    }
  }, [token, budget]);

  React.useEffect(() => {
    if (budget) void loadTx();
    else setTransactions([]);
  }, [budget, loadTx]);

  async function refreshAll() {
    onMutated();
    await loadTx();
  }

  async function confirmDeleteTx() {
    if (!token || !deleteTx) return;
    try {
      await api.deleteBudgetTransaction(token, deleteTx.id);
      toast({ variant: "success", title: "Transaction deleted" });
      setDeleteTx(null);
      await refreshAll();
    } catch (err) {
      if (err instanceof ApiError)
        toast({ variant: "destructive", title: "Delete failed", description: err.message });
    }
  }

  if (!budget) return null;
  const health = HEALTH_STYLES[budget.health];

  return (
    <>
      <Dialog open={!!budget} onOpenChange={(v) => !v && onClose()}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>{budget.title}</DialogTitle>
            {budget.description && (
              <DialogDescription>{budget.description}</DialogDescription>
            )}
          </DialogHeader>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className={`text-2xl font-semibold tabular-nums ${health.text}`}>
                {formatPeso(budget.balance)}
              </div>
              <div className="text-xs text-muted-foreground">
                Allocated {formatPeso(budget.initialAmount)} · Supplemented{" "}
                {formatPeso(budget.totalSupplemented)} · Spent {formatPeso(budget.totalSpent)}
              </div>
            </div>
            <div className="flex gap-2">
              <Button variant="outline" size="sm" onClick={() => setTxKind("SUPPLEMENT")}>
                <PlusCircle className="h-4 w-4" /> Supplement
              </Button>
              <Button variant="outline" size="sm" onClick={() => setTxKind("DEDUCTION")}>
                <MinusCircle className="h-4 w-4" /> Deduction
              </Button>
              <Button variant="ghost" size="sm" onClick={() => onEdit(budget)}>
                Edit
              </Button>
            </div>
          </div>

          <div className="max-h-[50vh] overflow-auto">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Date</TableHead>
                  <TableHead>Type</TableHead>
                  <TableHead className="text-right">Amount</TableHead>
                  <TableHead>Particulars</TableHead>
                  <TableHead>Reference</TableHead>
                  <TableHead>By</TableHead>
                  {isSuperAdmin && <TableHead className="text-right">Actions</TableHead>}
                </TableRow>
              </TableHeader>
              <TableBody>
                {transactions.length === 0 && (
                  <TableRow>
                    <TableCell colSpan={isSuperAdmin ? 7 : 6} className="text-center text-muted-foreground">
                      No transactions yet.
                    </TableCell>
                  </TableRow>
                )}
                {transactions.map((t) => (
                  <TableRow key={t.id}>
                    <TableCell className="whitespace-nowrap text-muted-foreground">
                      {formatDateTime(t.createdAt)}
                    </TableCell>
                    <TableCell>
                      <Badge
                        className={
                          t.kind === "SUPPLEMENT"
                            ? "bg-green-50 text-green-700 border-green-200"
                            : "bg-red-50 text-red-700 border-red-200"
                        }
                      >
                        {t.kind === "SUPPLEMENT" ? "Supplement" : "Deduction"}
                      </Badge>
                    </TableCell>
                    <TableCell
                      className={`text-right font-medium tabular-nums ${
                        t.signedAmount < 0 ? "text-red-700" : "text-green-700"
                      }`}
                    >
                      {formatPeso(t.signedAmount)}
                    </TableCell>
                    <TableCell>{t.particulars}</TableCell>
                    <TableCell className="text-muted-foreground">{t.reference ?? "—"}</TableCell>
                    <TableCell className="text-muted-foreground">{t.createdByName}</TableCell>
                    {isSuperAdmin && (
                      <TableCell className="text-right">
                        <Button variant="ghost" size="sm" onClick={() => setDeleteTx(t)}>
                          <Trash2 className="h-4 w-4" />
                        </Button>
                      </TableCell>
                    )}
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        </DialogContent>
      </Dialog>

      <AddTransactionDialog
        budget={budget}
        kind={txKind}
        onClose={() => setTxKind(null)}
        onDone={refreshAll}
      />

      <Dialog open={!!deleteTx} onOpenChange={(v) => !v && setDeleteTx(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete transaction</DialogTitle>
            <DialogDescription>
              Delete this transaction? This cannot be undone.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDeleteTx(null)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={() => void confirmDeleteTx()}>
              Delete
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

function AddTransactionDialog({
  budget,
  kind,
  onClose,
  onDone,
}: {
  budget: BudgetDto | null;
  kind: BudgetKind | null;
  onClose: () => void;
  onDone: () => Promise<void> | void;
}) {
  const { token } = useAuth();
  const [amount, setAmount] = React.useState("");
  const [particulars, setParticulars] = React.useState("");
  const [reference, setReference] = React.useState("");
  const [error, setError] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (kind) {
      setAmount("");
      setParticulars("");
      setReference("");
      setError(null);
    }
  }, [kind]);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!token || !budget || !kind) return;
    setError(null);
    const centavos = pesosToCentavos(amount);
    if (centavos === null) {
      setError("Enter a valid amount (e.g. 1000.00).");
      return;
    }
    try {
      await api.addBudgetTransaction(
        token,
        budget.id,
        kind,
        centavos,
        particulars.trim(),
        reference.trim() || null,
      );
      toast({ variant: "success", title: "Transaction added" });
      onClose();
      await onDone();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Could not add transaction.");
    }
  }

  return (
    <Dialog open={!!kind} onOpenChange={(v) => !v && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {kind === "DEDUCTION" ? "Add deduction" : "Add supplement"}
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} className="space-y-4">
          <div className="space-y-2">
            <Label htmlFor="ta">Amount (₱)</Label>
            <Input
              id="ta"
              inputMode="decimal"
              placeholder="0.00"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              required
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="tp">Particulars</Label>
            <Input
              id="tp"
              value={particulars}
              onChange={(e) => setParticulars(e.target.value)}
              required
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="tr">Reference</Label>
            <Input id="tr" value={reference} onChange={(e) => setReference(e.target.value)} />
          </div>
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit">Add</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
