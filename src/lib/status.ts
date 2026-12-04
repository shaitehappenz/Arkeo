import type { DocStatus } from "./types";

interface StatusStyle {
  label: string;
  /** Stamp label (uppercase, for the rubber-stamp look). */
  stampLabel: string;
  /** Tailwind classes for the pill badge. */
  badge: string;
  /** Tailwind classes for the status dot. */
  dot: string;
  /** Tailwind classes for the rubber-stamp overlay (border + text color). */
  stamp: string;
}

export const STATUS_STYLES: Record<DocStatus, StatusStyle> = {
  Received: {
    label: "Received",
    stampLabel: "RECEIVED",
    badge: "bg-slate-100 text-slate-700 border-slate-300",
    dot: "bg-slate-500",
    stamp: "border-slate-500 text-slate-600",
  },
  Pending: {
    label: "Pending",
    stampLabel: "PENDING",
    badge: "bg-amber-50 text-amber-700 border-amber-200",
    dot: "bg-amber-500",
    stamp: "border-amber-500 text-amber-600",
  },
  "For Approval": {
    label: "For Approval",
    stampLabel: "FOR APPROVAL",
    badge: "bg-blue-50 text-blue-700 border-blue-200",
    dot: "bg-blue-500",
    stamp: "border-blue-500 text-blue-600",
  },
  Released: {
    label: "Released",
    stampLabel: "RELEASED",
    badge: "bg-green-50 text-green-700 border-green-200",
    dot: "bg-green-500",
    stamp: "border-green-600 text-green-700",
  },
  Returned: {
    label: "Returned",
    stampLabel: "RETURNED",
    badge: "bg-red-50 text-red-700 border-red-200",
    dot: "bg-red-500",
    stamp: "border-red-600 text-red-700",
  },
};

export const STATUS_CHART_COLORS: Record<DocStatus, string> = {
  Received: "hsl(215 16% 47%)",
  Pending: "hsl(38 92% 50%)",
  "For Approval": "hsl(217 91% 60%)",
  Released: "hsl(142 71% 45%)",
  Returned: "hsl(0 72% 51%)",
};
