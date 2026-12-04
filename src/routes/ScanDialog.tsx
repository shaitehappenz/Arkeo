import * as React from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Loader2,
  ScanLine,
  CheckCircle2,
  AlertCircle,
  FileText,
  Files,
  Layers,
} from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import type { OfficeDto, ScanMode } from "@/lib/types";
import { toast } from "@/components/ui/use-toast";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from "@/components/ui/dialog";
import { cn } from "@/lib/utils";

type Phase = "form" | "scanning" | "done" | "error";

export function ScanDialog({
  open,
  onOpenChange,
  onScanned,
}: {
  open: boolean;
  onOpenChange: (v: boolean) => void;
  onScanned?: () => void;
}) {
  const { token } = useAuth();
  const [documentType, setDocumentType] = React.useState("");
  const [office, setOffice] = React.useState("");
  const [offices, setOffices] = React.useState<OfficeDto[]>([]);
  const [ownerEmail, setOwnerEmail] = React.useState("");
  const [dateReceived, setDateReceived] = React.useState(
    new Date().toISOString().slice(0, 10),
  );
  const [remarks, setRemarks] = React.useState("");
  // Default to the feeder (one-sided): it works on sheet-fed document scanners
  // like the Epson WorkForce DS-530 II, which have no flatbed glass.
  const [scanMode, setScanMode] = React.useState<ScanMode>("batch");
  const [phase, setPhase] = React.useState<Phase>("form");
  const [message, setMessage] = React.useState("");

  // Load the office list for the picker when the dialog opens.
  React.useEffect(() => {
    if (!open || !token) return;
    api
      .listOffices(token)
      .then(setOffices)
      .catch(() => setOffices([]));
  }, [open, token]);

  // Listen for scanner progress events emitted by the Rust backend.
  React.useEffect(() => {
    if (!open) return;
    const unlisten = listen<string>("scan://progress", (ev) => {
      setMessage(String(ev.payload));
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [open]);

  function reset() {
    setPhase("form");
    setMessage("");
    setDocumentType("");
    setOffice("");
    setOwnerEmail("");
    setRemarks("");
    setScanMode("batch");
    setDateReceived(new Date().toISOString().slice(0, 10));
  }

  async function onScan(e: React.FormEvent) {
    e.preventDefault();
    if (!token) return;
    if (!documentType.trim() || !office.trim() || !dateReceived) {
      setMessage("Document type, office, and date received are required.");
      return;
    }
    if (!ownerEmail.trim()) {
      setMessage("Owner email is required for notifications.");
      return;
    }
    if (!/^\S+@\S+\.\S+$/.test(ownerEmail.trim())) {
      setMessage("Enter a valid owner email address.");
      return;
    }
    setPhase("scanning");
    setMessage("Starting scanner…");
    try {
      await api.scanDocument(token, {
        documentType: documentType.trim(),
        // The office is the single source/destination unit; sender mirrors it.
        sender: office.trim(),
        office: office.trim(),
        dateReceived,
        ownerEmail: ownerEmail.trim(),
        remarks: remarks.trim() || null,
        scanMode,
      });
      setPhase("done");
      setMessage("Document scanned and saved.");
      toast({
        variant: "success",
        title: "Scan saved",
        description: "Status set to Received.",
      });
      onScanned?.();
    } catch (err) {
      setPhase("error");
      setMessage(
        err instanceof ApiError ? err.message : "Scan failed. Please try again.",
      );
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(v) => {
        if (!v) reset();
        onOpenChange(v);
      }}
    >
      <DialogContent className="max-h-[90vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <ScanLine className="h-5 w-5 text-primary" /> Scan New Document
          </DialogTitle>
        </DialogHeader>

        {phase === "form" && (
          <form onSubmit={onScan} className="space-y-4">
            {/* Paper source */}
            <div className="space-y-2">
              <Label>Paper source</Label>
              <div className="grid grid-cols-3 gap-2">
                <ModeCard
                  active={scanMode === "batch"}
                  onClick={() => setScanMode("batch")}
                  icon={Files}
                  title="Feeder"
                  desc="ADF, one-sided"
                />
                <ModeCard
                  active={scanMode === "duplex"}
                  onClick={() => setScanMode("duplex")}
                  icon={Layers}
                  title="Duplex"
                  desc="ADF, two-sided"
                />
                <ModeCard
                  active={scanMode === "single"}
                  onClick={() => setScanMode("single")}
                  icon={FileText}
                  title="Flatbed"
                  desc="Glass, one page"
                />
              </div>
              <p className="text-xs text-muted-foreground">
                Sheet-fed scanners (e.g. Epson WorkForce DS-530 II) use the
                feeder — Duplex captures both sides in one pass. Flatbed only
                works on scanners that have a glass bed.
              </p>
            </div>

            <div className="space-y-2">
              <Label htmlFor="dtype">Document type *</Label>
              <Input
                id="dtype"
                autoFocus
                value={documentType}
                onChange={(e) => setDocumentType(e.target.value)}
                placeholder="e.g. Memorandum, Request Letter"
              />
            </div>
            <div className="space-y-2">
              <Label>Office (source / destination) *</Label>
              <Select value={office} onValueChange={setOffice}>
                <SelectTrigger>
                  <SelectValue placeholder="Select an office" />
                </SelectTrigger>
                <SelectContent>
                  {offices.length === 0 && (
                    <SelectItem value="__none" disabled>
                      No offices configured — add one in Settings
                    </SelectItem>
                  )}
                  {offices.map((o) => (
                    <SelectItem key={o.id} value={o.name}>
                      {o.name}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <p className="text-xs text-muted-foreground">
                The office the document is from, and the end user it is released to.
              </p>
            </div>
            <div className="space-y-2">
              <Label htmlFor="owner">Owner email *</Label>
              <Input
                id="owner"
                type="email"
                value={ownerEmail}
                onChange={(e) => setOwnerEmail(e.target.value)}
                placeholder="owner@example.com"
              />
              <p className="text-xs text-muted-foreground">
                Notifications about this document are also sent here.
              </p>
            </div>
            <div className="space-y-2">
              <Label htmlFor="date">Date received *</Label>
              <Input
                id="date"
                type="date"
                value={dateReceived}
                onChange={(e) => setDateReceived(e.target.value)}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="remarks">Remarks</Label>
              <Input
                id="remarks"
                value={remarks}
                onChange={(e) => setRemarks(e.target.value)}
                placeholder="Optional notes"
              />
            </div>
            {message && <p className="text-sm text-destructive">{message}</p>}
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => onOpenChange(false)}
              >
                Cancel
              </Button>
              <Button type="submit">
                <ScanLine className="h-4 w-4" /> Start scan
              </Button>
            </DialogFooter>
          </form>
        )}

        {phase === "scanning" && (
          <div className="flex flex-col items-center gap-3 py-8 text-center">
            <Loader2 className="h-8 w-8 animate-spin text-primary" />
            <p className="text-sm text-muted-foreground">{message}</p>
            {scanMode !== "single" && (
              <p className="text-xs text-muted-foreground">
                Place all pages in the feeder; they'll be combined into one PDF
                {scanMode === "duplex" ? " (both sides captured)." : "."}
              </p>
            )}
          </div>
        )}

        {phase === "done" && (
          <div className="flex flex-col items-center gap-3 py-8 text-center">
            <CheckCircle2 className="h-10 w-10 text-green-600" />
            <p className="text-sm">{message}</p>
            <DialogFooter className="w-full">
              <Button variant="outline" onClick={reset}>
                Scan another
              </Button>
              <Button
                onClick={() => {
                  reset();
                  onOpenChange(false);
                }}
              >
                Done
              </Button>
            </DialogFooter>
          </div>
        )}

        {phase === "error" && (
          <div className="flex flex-col items-center gap-3 py-8 text-center">
            <AlertCircle className="h-10 w-10 text-destructive" />
            <p className="text-sm text-destructive">{message}</p>
            <DialogFooter className="w-full">
              <Button variant="outline" onClick={() => onOpenChange(false)}>
                Close
              </Button>
              <Button onClick={() => setPhase("form")}>Try again</Button>
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

function ModeCard({
  active,
  onClick,
  icon: Icon,
  title,
  desc,
}: {
  active: boolean;
  onClick: () => void;
  icon: React.ComponentType<{ className?: string }>;
  title: string;
  desc: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "flex flex-col items-start gap-1 rounded-lg border p-3 text-left transition-all",
        active
          ? "border-primary bg-primary/5 ring-1 ring-primary"
          : "hover:border-primary/40 hover:bg-accent/50",
      )}
    >
      <Icon className={cn("h-5 w-5", active ? "text-primary" : "text-muted-foreground")} />
      <span className="text-sm font-medium">{title}</span>
      <span className="text-xs text-muted-foreground">{desc}</span>
    </button>
  );
}
