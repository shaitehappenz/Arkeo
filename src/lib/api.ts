import { invoke } from "@tauri-apps/api/core";
import type {
  AppErrorShape,
  AuditDto,
  BudgetDto,
  BudgetKind,
  BudgetOverviewDto,
  BudgetTransactionDto,
  DashboardDto,
  DocFilter,
  DocumentDto,
  DocStatus,
  MonitoringDto,
  NotificationDto,
  OfficeDto,
  ScanMetadata,
  ScannerStatus,
  SessionInfo,
  SettingsDto,
  SettingsPatch,
  InternetStatus,
  SyncStatus,
  BackupInfo,
  EmailOverview,
  UserInfo,
} from "./types";

/** A normalized, user-facing error thrown by all api.* calls. */
export class ApiError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "ApiError";
    this.code = code;
  }
}

const FRIENDLY: Record<string, string> = {
  ErrUnauthorized: "Your session has expired. Please sign in again.",
  ErrForbidden: "You do not have permission to perform this action.",
  ErrInactiveAccount: "This account is inactive. Contact your administrator.",
  ErrPasswordChangeRequired: "You must change your password before continuing.",
  ErrInternal: "Something went wrong. Please try again.",
};

function toApiError(raw: unknown): ApiError {
  // Tauri serializes the AppError enum as { code, message } thanks to serde tag/content.
  if (raw && typeof raw === "object" && "code" in raw) {
    const e = raw as AppErrorShape;
    const friendly =
      FRIENDLY[e.code] ?? e.message ?? "An unexpected error occurred.";
    return new ApiError(e.code, friendly);
  }
  if (typeof raw === "string") {
    // Some errors may arrive as plain strings.
    try {
      const parsed = JSON.parse(raw) as AppErrorShape;
      if (parsed.code) {
        return new ApiError(
          parsed.code,
          FRIENDLY[parsed.code] ?? parsed.message ?? raw,
        );
      }
    } catch {
      /* not JSON */
    }
    return new ApiError("ErrUnknown", raw);
  }
  return new ApiError("ErrUnknown", "An unexpected error occurred.");
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (raw) {
    throw toApiError(raw);
  }
}

export const api = {
  // --- Auth ---
  login: (username: string, password: string) =>
    call<SessionInfo>("login", { username, password }),
  logout: (token: string) => call<void>("logout", { token }),
  currentUser: (token: string) => call<UserInfo>("current_user", { token }),
  changePassword: (token: string, oldPassword: string, newPassword: string) =>
    call<void>("change_password", { token, oldPassword, newPassword }),
  lockSession: (token: string) => call<void>("lock_session", { token }),

  // --- Users (SuperAdmin) ---
  listUsers: (token: string) => call<UserInfo[]>("list_users", { token }),
  createUser: (token: string, username: string, password: string, role: string) =>
    call<UserInfo>("create_user", { token, username, password, role }),
  updateUser: (
    token: string,
    userId: number,
    role: string | null,
    isActive: boolean | null,
  ) => call<UserInfo>("update_user", { token, userId, role, isActive }),
  resetPassword: (token: string, userId: number, newPassword: string) =>
    call<void>("reset_password", { token, userId, newPassword }),

  // --- Documents ---
  scanDocument: (token: string, metadata: ScanMetadata) =>
    call<DocumentDto>("scan_document", { token, metadata }),
  listDocuments: (token: string, filter: DocFilter) =>
    call<DocumentDto[]>("list_documents", { token, filter }),
  getDocument: (token: string, id: number) =>
    call<DocumentDto>("get_document", { token, id }),
  changeStatus: (token: string, id: number, newStatus: DocStatus) =>
    call<DocumentDto>("change_status", { token, id, newStatus }),
  setArchived: (token: string, id: number, archived: boolean) =>
    call<DocumentDto>("set_archived", { token, id, archived }),
  deleteDocument: (token: string, id: number, deleteFile: boolean) =>
    call<void>("delete_document", { token, id, deleteFile }),
  openDocument: (token: string, id: number) =>
    call<void>("open_document", { token, id }),
  readDocumentBase64: (token: string, id: number) =>
    call<string>("read_document_base64", { token, id }),

  // --- Offices ---
  listOffices: (token: string) => call<OfficeDto[]>("list_offices", { token }),
  listAllOffices: (token: string) =>
    call<OfficeDto[]>("list_all_offices", { token }),
  createOffice: (token: string, name: string) =>
    call<OfficeDto>("create_office", { token, name }),
  setOfficeActive: (token: string, id: number, active: boolean) =>
    call<void>("set_office_active", { token, id, active }),

  // --- Settings (SuperAdmin) ---
  getSettings: (token: string) => call<SettingsDto>("get_settings", { token }),
  updateSettings: (token: string, patch: SettingsPatch) =>
    call<SettingsDto>("update_settings", { token, patch }),
  setGmailPassword: (token: string, appPassword: string) =>
    call<void>("set_gmail_password", { token, appPassword }),
  testEmail: (token: string) => call<void>("test_email", { token }),
  scannerStatus: (token: string) =>
    call<ScannerStatus>("scanner_status", { token }),
  detectScanner: (token: string) =>
    call<ScannerStatus>("detect_scanner", { token }),
  openScannerUi: (token: string) => call<void>("open_scanner_ui", { token }),
  checkInternet: () => invoke<InternetStatus>("check_internet"),
  appVersion: () => invoke<string>("app_version"),
  syncStatus: () => invoke<SyncStatus>("sync_status"),
  exportBackup: (token: string, full: boolean) =>
    call<string>("export_backup", { token, full }),
  listBackups: (token: string) => call<BackupInfo[]>("list_backups", { token }),
  restoreBackup: (token: string, path: string) =>
    call<void>("restore_backup", { token, path }),
  selectScannerDevice: (token: string, driver: string, device: string) =>
    call<SettingsDto>("select_scanner_device", { token, driver, device }),

  // --- Dashboard / Monitoring ---
  dashboardSummary: (token: string) =>
    call<DashboardDto>("dashboard_summary", { token }),
  monitoringPanel: (token: string, filter?: DocFilter) =>
    call<MonitoringDto>("monitoring_panel", { token, filter: filter ?? null }),

  // --- Budget ---
  budgetOverview: (token: string) =>
    call<BudgetOverviewDto>("budget_overview", { token }),
  getBudget: (token: string, id: number) =>
    call<BudgetDto>("get_budget", { token, id }),
  listBudgetTransactions: (token: string, budgetId: number) =>
    call<BudgetTransactionDto[]>("list_budget_transactions", { token, budgetId }),
  createBudget: (
    token: string,
    title: string,
    description: string | null,
    initialAmount: number,
  ) => call<BudgetDto>("create_budget", { token, title, description, initialAmount }),
  updateBudget: (
    token: string,
    id: number,
    title: string,
    description: string | null,
  ) => call<BudgetDto>("update_budget", { token, id, title, description }),
  addBudgetTransaction: (
    token: string,
    budgetId: number,
    kind: BudgetKind,
    amount: number,
    txnDate: string | null,
    particulars: string,
    payee: string | null,
    category: string | null,
    reference: string | null,
  ) =>
    call<BudgetDto>("add_budget_transaction", {
      token,
      budgetId,
      kind,
      amount,
      txnDate,
      particulars,
      payee,
      category,
      reference,
    }),
  deleteBudget: (token: string, id: number) =>
    call<void>("delete_budget", { token, id }),
  deleteBudgetTransaction: (token: string, id: number) =>
    call<void>("delete_budget_transaction", { token, id }),

  // --- Audit / Notifications ---
  listAudit: (token: string, search: string | null) =>
    call<AuditDto[]>("list_audit", { token, search }),
  listNotifications: (token: string) =>
    call<NotificationDto[]>("list_notifications", { token }),
  emailOverview: (token: string) => call<EmailOverview>("email_overview", { token }),
  listDocumentNotifications: (token: string, documentId: number) =>
    call<NotificationDto[]>("list_document_notifications", { token, documentId }),
  resendNotification: (token: string, notificationId: number) =>
    call<void>("resend_notification", { token, notificationId }),
};
