import * as React from "react";
import { useNavigate } from "react-router-dom";
import { useAuth } from "@/lib/auth-context";
import { ApiError } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Card, CardContent } from "@/components/ui/card";
import apayaoSeal from "@/assets/Seal_of_Apayao.png";
import arkeoLogo from "@/assets/Arkeo Document Tracking Emblem.png";

export function Login() {
  const { login } = useAuth();
  const navigate = useNavigate();
  const [username, setUsername] = React.useState("");
  const [password, setPassword] = React.useState("");
  const [error, setError] = React.useState<string | null>(null);
  const [loading, setLoading] = React.useState(false);

  async function onSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setLoading(true);
    try {
      const info = await login(username.trim(), password);
      if (info.forcePwChange) {
        navigate("/force-password-change", { replace: true });
      } else {
        navigate("/", { replace: true });
      }
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : "Unable to sign in. Try again.",
      );
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="bg-aurora relative flex min-h-screen items-center justify-center overflow-hidden px-4">
      {/* Blurred Apayao provincial seal as the backdrop */}
      <div
        className="pointer-events-none absolute inset-0 bg-center bg-no-repeat bg-contain opacity-25 blur-xl scale-110"
        style={{ backgroundImage: `url(${apayaoSeal})` }}
      />
      {/* Navy wash over the seal so the form stays readable */}
      <div className="pointer-events-none absolute inset-0 bg-[hsl(222_47%_11%)]/55" />

      {/* Soft floating orbs for depth */}
      <div className="pointer-events-none absolute -left-24 top-10 h-72 w-72 rounded-full bg-sky-400/10 blur-3xl animate-float" />
      <div className="pointer-events-none absolute -right-20 bottom-10 h-80 w-80 rounded-full bg-indigo-400/10 blur-3xl animate-float" style={{ animationDelay: "1.5s" }} />

      <div className="relative w-full max-w-sm">
        <div className="mb-8 flex flex-col items-center text-center">
          <div className="animate-in-scale mb-4 h-24 w-24 overflow-hidden rounded-full bg-white shadow-2xl ring-2 ring-white/40 animate-float">
            <img
              src={arkeoLogo}
              alt="Arkeo"
              className="h-full w-full rounded-full object-cover"
            />
          </div>
          <h1 className="animate-in-up delay-1 text-3xl font-semibold tracking-tight text-white">
            Arkeo
          </h1>
          <p className="animate-in-up delay-2 mt-1.5 text-sm text-slate-300">
            Records &amp; Budget Management · Office of the Provincial Administrator
          </p>
        </div>

        <Card className="animate-in-up delay-3 glass overflow-hidden border-white/40 shadow-2xl">
          {/* Shimmer accent line */}
          <div className="relative h-1 w-full overflow-hidden bg-primary/10">
            <div className="absolute inset-y-0 -left-full w-1/2 bg-gradient-to-r from-transparent via-primary/60 to-transparent animate-shimmer" />
          </div>
          <CardContent className="pt-6">
            <form onSubmit={onSubmit} className="space-y-4">
              <div className="animate-in-up delay-4 space-y-2">
                <Label htmlFor="username">Username</Label>
                <Input
                  id="username"
                  autoFocus
                  autoComplete="username"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  required
                />
              </div>
              <div className="animate-in-up delay-5 space-y-2">
                <Label htmlFor="password">Password</Label>
                <Input
                  id="password"
                  type="password"
                  autoComplete="current-password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  required
                />
              </div>
              {error && (
                <div
                  role="alert"
                  className="animate-in-fade rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive"
                >
                  {error}
                </div>
              )}
              <Button
                type="submit"
                className="animate-in-up delay-6 w-full transition-transform duration-150 hover:-translate-y-0.5 active:translate-y-0"
                disabled={loading}
              >
                {loading ? "Signing in…" : "Sign in"}
              </Button>
            </form>
          </CardContent>
        </Card>

        <p className="animate-in-fade delay-6 mt-6 text-center text-xs text-slate-400">
          Office of the Provincial Administrator
        </p>
      </div>
    </div>
  );
}
