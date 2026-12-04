import { Badge } from "@/components/ui/badge";
import { STATUS_STYLES } from "@/lib/status";
import type { DocStatus } from "@/lib/types";
import { cn } from "@/lib/utils";

export function StatusBadge({ status }: { status: DocStatus }) {
  const s = STATUS_STYLES[status];
  return (
    <Badge className={cn(s.badge)}>
      <span className={cn("h-1.5 w-1.5 rounded-full", s.dot)} />
      {s.label}
    </Badge>
  );
}

/**
 * Rubber-stamp style status marker — a slightly rotated, bordered label that
 * reads like an office stamp (RELEASED, RETURNED, etc.), colored by status.
 */
export function StatusStamp({
  status,
  className,
}: {
  status: DocStatus;
  className?: string;
}) {
  const s = STATUS_STYLES[status];
  return (
    <span
      className={cn(
        "inline-flex -rotate-6 select-none items-center rounded-md border-2 px-2.5 py-1 text-xs font-extrabold uppercase tracking-wider opacity-90",
        s.stamp,
        className,
      )}
      style={{ letterSpacing: "0.08em" }}
    >
      {s.stampLabel}
    </span>
  );
}
