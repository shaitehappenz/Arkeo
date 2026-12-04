// Minimal toast store adapted from the shadcn/ui pattern.
import * as React from "react";

type ToastVariant = "default" | "success" | "destructive";

export interface ToastData {
  id: string;
  title?: string;
  description?: string;
  variant?: ToastVariant;
  open: boolean;
}

type Action =
  | { type: "ADD"; toast: ToastData }
  | { type: "DISMISS"; id: string }
  | { type: "REMOVE"; id: string };

const listeners: Array<(state: ToastData[]) => void> = [];
let memoryState: ToastData[] = [];

function dispatch(action: Action) {
  switch (action.type) {
    case "ADD":
      memoryState = [action.toast, ...memoryState].slice(0, 4);
      break;
    case "DISMISS":
      memoryState = memoryState.map((t) =>
        t.id === action.id ? { ...t, open: false } : t,
      );
      break;
    case "REMOVE":
      memoryState = memoryState.filter((t) => t.id !== action.id);
      break;
  }
  listeners.forEach((l) => l(memoryState));
}

export function toast(opts: {
  title?: string;
  description?: string;
  variant?: ToastVariant;
}) {
  const id = Math.random().toString(36).slice(2);
  dispatch({ type: "ADD", toast: { id, open: true, ...opts } });
  setTimeout(() => dispatch({ type: "DISMISS", id }), 5000);
  setTimeout(() => dispatch({ type: "REMOVE", id }), 5500);
  return id;
}

export function useToast() {
  const [state, setState] = React.useState<ToastData[]>(memoryState);
  React.useEffect(() => {
    listeners.push(setState);
    return () => {
      const i = listeners.indexOf(setState);
      if (i > -1) listeners.splice(i, 1);
    };
  }, []);
  return {
    toasts: state,
    toast,
    dismiss: (id: string) => dispatch({ type: "DISMISS", id }),
  };
}
