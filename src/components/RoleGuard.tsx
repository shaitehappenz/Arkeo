import { Navigate } from "react-router-dom";
import { useAuth } from "@/lib/auth-context";
import type { Role } from "@/lib/types";

/**
 * Cosmetic route guard. Authoritative checks live in the Rust backend;
 * this only prevents rendering pages the role cannot use.
 */
export function RoleGuard({
  allow,
  children,
}: {
  allow: Role[];
  children: React.ReactNode;
}) {
  const { role, token } = useAuth();
  if (!token) return <Navigate to="/login" replace />;
  if (role && !allow.includes(role)) return <Navigate to="/" replace />;
  return <>{children}</>;
}
