import * as React from "react";
import { NavLink, useNavigate } from "react-router-dom";
import {
  LayoutDashboard,
  FileText,
  Activity,
  Users,
  Settings,
  ScrollText,
  LogOut,
  Lock,
  Home,
  Wallet,
  Mail,
} from "lucide-react";
import { useAuth } from "@/lib/auth-context";
import type { Role } from "@/lib/types";
import { cn } from "@/lib/utils";
import arkeoLogo from "@/assets/Arkeo Document Tracking Emblem.png";
import { Button } from "@/components/ui/button";
import { SystemStatus, UpdateDialog } from "@/components/system/SystemStatus";

interface NavItem {
  to: string;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
  roles: Role[];
}

const NAV: NavItem[] = [
  { to: "/", label: "Home", icon: Home, roles: ["SuperAdmin", "Admin", "Officer", "Receiving"] },
  { to: "/documents", label: "Documents", icon: FileText, roles: ["SuperAdmin", "Admin", "Officer", "Receiving"] },
  { to: "/budget", label: "Budget", icon: Wallet, roles: ["SuperAdmin", "Admin", "Officer"] },
  { to: "/dashboard", label: "Dashboard", icon: LayoutDashboard, roles: ["SuperAdmin", "Admin"] },
  { to: "/monitoring", label: "Monitoring", icon: Activity, roles: ["SuperAdmin", "Admin"] },
  { to: "/notifications", label: "Notifications", icon: Mail, roles: ["SuperAdmin", "Admin"] },
  { to: "/users", label: "Users", icon: Users, roles: ["SuperAdmin"] },
  { to: "/settings", label: "Settings", icon: Settings, roles: ["SuperAdmin"] },
  { to: "/audit", label: "Audit", icon: ScrollText, roles: ["SuperAdmin"] },
];

export function AppShell({ children }: { children: React.ReactNode }) {
  const { role, username, logout, lock } = useAuth();
  const navigate = useNavigate();

  const items = NAV.filter((n) => role && n.roles.includes(role));

  // Ctrl+N global shortcut for new scan (scanning roles land on Home scan).
  React.useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
        if (role === "Receiving" || role === "Officer" || role === "SuperAdmin") {
          e.preventDefault();
          navigate("/?scan=1");
        }
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [role, navigate]);

  return (
    <div className="flex h-screen bg-background">
      <aside className="flex w-64 flex-col bg-sidebar-gradient text-sidebar-foreground">
        <div className="flex items-center gap-3 px-6 py-6">
          <div className="h-10 w-10 overflow-hidden rounded-full bg-white shadow-lg ring-1 ring-white/20">
            <img
              src={arkeoLogo}
              alt="Arkeo"
              className="h-full w-full rounded-full object-cover"
            />
          </div>
          <div>
            <div className="text-lg font-semibold tracking-tight text-white">
              Arkeo
            </div>
            <div className="text-[11px] text-sidebar-muted">Records &amp; Budget</div>
          </div>
        </div>

        <div className="mx-6 mb-2 h-px bg-sidebar-border/60" />

        <nav className="flex-1 space-y-1 px-3 py-2">
          {items.map((item, i) => (
            <NavLink
              key={item.to}
              to={item.to}
              end={item.to === "/"}
              style={{ animationDelay: `${i * 45}ms` }}
              className={({ isActive }) =>
                cn(
                  "group animate-in-up relative flex items-center gap-3 rounded-lg px-3 py-2.5 text-sm font-medium transition-all duration-200",
                  isActive
                    ? "bg-white/10 text-white shadow-sm"
                    : "text-sidebar-muted hover:bg-white/5 hover:text-white",
                )
              }
            >
              {({ isActive }) => (
                <>
                  <span
                    className={cn(
                      "absolute left-0 top-1/2 h-5 w-1 -translate-y-1/2 rounded-r-full bg-sidebar-active transition-all duration-200",
                      isActive ? "opacity-100" : "opacity-0 group-hover:opacity-40",
                    )}
                  />
                  <item.icon
                    className={cn(
                      "h-4 w-4 transition-transform duration-200 group-hover:scale-110",
                      isActive ? "text-sidebar-active" : "",
                    )}
                  />
                  {item.label}
                </>
              )}
            </NavLink>
          ))}
        </nav>

        <div className="mx-6 h-px bg-sidebar-border/60" />
        <div className="px-4 pt-3">
          <SystemStatus />
        </div>
        <div className="px-4 py-4">
          <div className="mb-3 flex items-center gap-3 rounded-lg bg-white/5 px-3 py-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-full bg-sidebar-active/20 text-xs font-semibold uppercase text-white">
              {username?.slice(0, 2)}
            </div>
            <div className="min-w-0">
              <div className="truncate text-sm font-medium text-white">
                {username}
              </div>
              <div className="text-[11px] text-sidebar-muted">{role}</div>
            </div>
          </div>
          <div className="flex gap-1">
            <Button
              variant="ghost"
              size="sm"
              className="flex-1 justify-start text-sidebar-muted hover:bg-white/10 hover:text-white"
              onClick={() => void lock()}
            >
              <Lock className="h-4 w-4" /> Lock
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="flex-1 justify-start text-sidebar-muted hover:bg-white/10 hover:text-white"
              onClick={() => void logout()}
            >
              <LogOut className="h-4 w-4" /> Sign out
            </Button>
          </div>
        </div>
      </aside>
      <main className="flex-1 overflow-auto">
        <div className="mx-auto max-w-6xl animate-in-fade px-8 py-8">
          {children}
        </div>
      </main>
      <UpdateDialog />
    </div>
  );
}
