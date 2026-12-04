import * as React from "react";
import { Loader2, AlertCircle, ExternalLink } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";

/**
 * In-app PDF viewer. Fetches the document bytes from the backend (base64),
 * builds a Blob URL, and renders it in an iframe using the WebView's built-in
 * PDF viewer — no third-party application involved.
 */
export function DocumentViewer({
  documentId,
  title,
  onClose,
}: {
  documentId: number | null;
  title?: string;
  onClose: () => void;
}) {
  const { token } = useAuth();
  const [url, setUrl] = React.useState<string | null>(null);
  const [error, setError] = React.useState<string | null>(null);
  const [loading, setLoading] = React.useState(false);

  React.useEffect(() => {
    let revoked: string | null = null;
    let cancelled = false;

    async function load() {
      if (!token || documentId == null) return;
      setLoading(true);
      setError(null);
      setUrl(null);
      try {
        const b64 = await api.readDocumentBase64(token, documentId);
        const bin = atob(b64);
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        const blob = new Blob([bytes], { type: "application/pdf" });
        const objectUrl = URL.createObjectURL(blob);
        revoked = objectUrl;
        if (!cancelled) setUrl(objectUrl);
      } catch (err) {
        if (!cancelled)
          setError(err instanceof ApiError ? err.message : "Could not open the document.");
      } finally {
        if (!cancelled) setLoading(false);
      }
    }

    void load();
    return () => {
      cancelled = true;
      if (revoked) URL.revokeObjectURL(revoked);
    };
  }, [token, documentId]);

  async function openExternally() {
    if (!token || documentId == null) return;
    try {
      await api.openDocument(token, documentId);
    } catch {
      /* ignore — the in-app view is the primary path */
    }
  }

  return (
    <Dialog open={documentId != null} onOpenChange={(v) => !v && onClose()}>
      <DialogContent className="flex h-[88vh] w-[92vw] max-w-6xl flex-col">
        <DialogHeader className="flex-row items-center justify-between gap-2 pr-8">
          <DialogTitle className="truncate">{title ?? "Document"}</DialogTitle>
          <Button variant="outline" size="sm" onClick={openExternally}>
            <ExternalLink className="h-4 w-4" /> Open externally
          </Button>
        </DialogHeader>

        <div className="relative min-h-0 flex-1 overflow-hidden rounded-md border bg-muted/30">
          {loading && (
            <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-muted-foreground">
              <Loader2 className="h-6 w-6 animate-spin" />
              <span className="text-sm">Loading document…</span>
            </div>
          )}
          {error && (
            <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-destructive">
              <AlertCircle className="h-6 w-6" />
              <span className="text-sm">{error}</span>
            </div>
          )}
          {url && (
            <iframe
              title={title ?? "Document"}
              src={url}
              className="h-full w-full"
            />
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
