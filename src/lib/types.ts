// DTO mirrors of the Rust backend types. Keep in sync with src-tauri/src.

export type Role = "SuperAdmin" | "Admin" | "Officer" | "Receiving";

export type DocStatus =
  | "Received"
  | "Pending"
  | "For Approval"
  | "Released"
  | "Returned";

export const ALL_STATUSES: DocStatus[] = [
  "Received",
  "Pending",
  "For Approval",
  "Released",
  "Returned",
];

// Paper source: flatbed glass, ADF one-sided, or ADF two-sided (duplex).
export type ScanMode = "single" | "batch" | "duplex";

export interface OfficeDto {
  id: number;
  name: string;
  isActive: boolean;
}

export interface SessionInfo {
  token: string;
  role: Role;
  username: string;
  forcePwChange: boolean;
}

export interface UserInfo {
  id: number;
  username: string;
  role: Role;
  isActive: boolean;
  forcePwChange: boolean;
  createdAt: string;
}

export interface DocumentDto {
  id: number;
  documentType: string;
  sender: string;
  office: string;
  dateReceived: string;
  scannedBy: number;
  scannedByName: string;
  scannedAt: string;
  status: DocStatus;
  pageCount: number;
  archived: boolean;
  archivedAt: string | null;
  ownerEmail: string | null;
  remarks: string | null;
  updatedAt: string;
  overdue: boolean;
}

export interface ScanMetadata {
  documentType: string;
  sender: string;
  office: string | null;
  dateReceived: string;
  ownerEmail: string | null;
  remarks: string | null;
  scanMode: ScanMode;
}

export interface DocFilter {
  search?: string | null;
  status?: DocStatus | null;
  office?: string | null;
  dateFrom?: string | null;
  dateTo?: string | null;
  archived?: boolean | null;
}

export interface SettingsDto {
  archiveFolder: string;
  scannerPath: string;
  scannerProfile: string;
  scannerDriver: string;
  scannerDevice: string;
  scannerPageSize: string;
  scannerDpi: number;
  scannerBitDepth: string;
  scannerDeskew: boolean;
  smtpSender: string;
  smtpPasswordSet: boolean;
  recipients: string[];
  notifyOnAnyStatus: boolean;
  overdueHours: number;
  idleTimeoutMinutes: number;
  loginMaxFails: number;
  loginCooldownMinutes: number;
}

export interface SettingsPatch {
  archiveFolder?: string;
  scannerPath?: string;
  scannerProfile?: string;
  scannerDriver?: string;
  scannerDevice?: string;
  scannerPageSize?: string;
  scannerDpi?: number;
  scannerBitDepth?: string;
  scannerDeskew?: boolean;
  smtpSender?: string;
  recipients?: string[];
  notifyOnAnyStatus?: boolean;
  overdueHours?: number;
  idleTimeoutMinutes?: number;
  loginMaxFails?: number;
  loginCooldownMinutes?: number;
}

export interface ScannerDevice {
  driver: string; // "wia" | "twain"
  name: string;
}

export interface InternetStatus {
  online: boolean;
  latencyMs: number | null;
  via: string;
}

export interface SyncStatus {
  configured: boolean;
  online: boolean;
  lastAttempt: string | null;
  lastSuccess: string | null;
  pushed: number;
  pulled: number;
  deferred: number;
  instanceId: string | null;
}

export interface BackupInfo {
  name: string;
  path: string;
  createdAt: string;
  full: boolean;
  documents: number;
  instanceId: string;
}

export interface EmailOverview {
  sender: string;
  passwordSet: boolean;
  recipients: string[];
  notifyOnAnyStatus: boolean;
  total: number;
  sent: number;
  failed: number;
  last24h: number;
}

export interface ScannerStatus {
  toolFound: boolean;
  path: string;
  autoDetected: boolean;
  devices: ScannerDevice[];
  selectedDriver: string;
  selectedDevice: string;
}

export interface DashboardDto {
  countsByStatus: Record<DocStatus, number>;
  overdueCount: number;
  total: number;
  recentActivity: ActivityItem[];
}

export interface ActivityItem {
  action: string;
  target: string | null;
  actor: string | null;
  createdAt: string;
}

export interface MonitoringDto {
  overduePending: DocumentDto[];
  recentlyArchived: DocumentDto[];
}

export interface AuditDto {
  id: number;
  userId: number | null;
  actor: string | null;
  action: string;
  target: string | null;
  details: string | null;
  createdAt: string;
}

export interface NotificationDto {
  id: number;
  documentId: number | null;
  type: string;
  recipient: string;
  status: string;
  sentAt: string;
  error: string | null;
  subject: string | null;
  body: string | null;
}

export type BudgetKind = "SUPPLEMENT" | "DEDUCTION";
export type BudgetHealth = "healthy" | "low" | "empty";

export interface BudgetDto {
  id: number;
  title: string;
  description: string | null;
  initialAmount: number; // centavos
  totalSupplemented: number; // centavos
  totalSpent: number; // centavos
  balance: number; // centavos
  health: BudgetHealth;
  createdBy: number;
  createdByName: string;
  createdAt: string;
  updatedAt: string;
}

export interface BudgetTransactionDto {
  id: number;
  budgetId: number;
  kind: BudgetKind;
  amount: number; // centavos
  signedAmount: number; // centavos, signed
  txnDate: string; // YYYY-MM-DD
  particulars: string;
  payee: string | null;
  category: string | null;
  reference: string | null;
  createdBy: number;
  createdByName: string;
  createdAt: string;
}

export interface BudgetSummaryDto {
  totalOriginal: number;
  totalSupplemented: number;
  totalSpent: number;
  totalRemaining: number;
}

export interface BudgetOverviewDto {
  summary: BudgetSummaryDto;
  budgets: BudgetDto[];
}

// Error shape returned by the backend (serde tag = "code").
export interface AppErrorShape {
  code: string;
  message?: string;
}
