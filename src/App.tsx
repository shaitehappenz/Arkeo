import { Routes, Route, Navigate } from "react-router-dom";
import { useAuth } from "./lib/auth-context";
import { AppShell } from "./components/layout/AppShell";
import { RoleGuard } from "./components/RoleGuard";
import { Login } from "./routes/Login";
import { ForcePasswordChange } from "./routes/ForcePasswordChange";
import { Home } from "./routes/Home";
import { Documents } from "./routes/Documents";
import { Dashboard } from "./routes/Dashboard";
import { Budget } from "./routes/Budget";
import { Monitoring } from "./routes/Monitoring";
import { Users } from "./routes/Users";
import { Settings } from "./routes/Settings";
import { Audit } from "./routes/Audit";
import { Notifications } from "./routes/Notifications";

export default function App() {
  const { token, forcePwChange } = useAuth();

  // Unauthenticated: only the login screen.
  if (!token) {
    return (
      <Routes>
        <Route path="/login" element={<Login />} />
        <Route path="*" element={<Navigate to="/login" replace />} />
      </Routes>
    );
  }

  // Authenticated but must change password first.
  if (forcePwChange) {
    return (
      <Routes>
        <Route path="/force-password-change" element={<ForcePasswordChange />} />
        <Route path="*" element={<Navigate to="/force-password-change" replace />} />
      </Routes>
    );
  }

  return (
    <AppShell>
      <Routes>
        <Route path="/" element={<Home />} />
        <Route path="/documents" element={<Documents />} />
        <Route path="/budget" element={<Budget />} />
        <Route
          path="/dashboard"
          element={
            <RoleGuard allow={["SuperAdmin", "Admin"]}>
              <Dashboard />
            </RoleGuard>
          }
        />
        <Route
          path="/monitoring"
          element={
            <RoleGuard allow={["SuperAdmin", "Admin"]}>
              <Monitoring />
            </RoleGuard>
          }
        />
        <Route
          path="/notifications"
          element={
            <RoleGuard allow={["SuperAdmin", "Admin"]}>
              <Notifications />
            </RoleGuard>
          }
        />
        <Route
          path="/users"
          element={
            <RoleGuard allow={["SuperAdmin"]}>
              <Users />
            </RoleGuard>
          }
        />
        <Route
          path="/settings"
          element={
            <RoleGuard allow={["SuperAdmin"]}>
              <Settings />
            </RoleGuard>
          }
        />
        <Route
          path="/audit"
          element={
            <RoleGuard allow={["SuperAdmin"]}>
              <Audit />
            </RoleGuard>
          }
        />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </AppShell>
  );
}
