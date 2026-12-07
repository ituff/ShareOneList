/**
 * Frontend TypeScript types mirroring the Rust backend data models.
 * These interfaces are serialized/deserialized across the Tauri IPC bridge.
 * Property names use camelCase; the Rust models use serde rename_all = "camelCase".
 */

// ─── File & Drive Models ────────────────────────────────────────────────────

/** A reference to the parent item in the drive hierarchy. */
export interface ParentReference {
  driveId: string;
  id: string;
  path: string | null;
  name: string | null;
}

/** Represents a file or folder in OneDrive/SharePoint. */
export interface DriveItem {
  id: string;
  name: string;
  size: number | null;
  lastModified: string;
  isFolder: boolean;
  mimeType: string | null;
  webUrl: string | null;
  parentReference: ParentReference | null;
  downloadUrl: string | null;
  createdDateTime: string | null;
}

/** Represents a OneDrive or SharePoint document library drive. */
export interface Drive {
  id: string;
  name: string;
  driveType: string;
  quota: DriveQuota | null;
}

/** Storage quota information for a drive. */
export interface DriveQuota {
  total: number;
  used: number;
  remaining: number;
}

/** Represents a SharePoint site. */
export interface Site {
  id: string;
  displayName: string;
  webUrl: string;
}

/** Whether a Teams recording is the user's own or shared with them. */
export type RecordingSource = "own" | "shared";

/** A Teams meeting recording aggregated across the user's drives. */
export interface MeetingRecording {
  /** Drive holding the recording file (used for thumbnails/downloads). */
  driveId: string;
  /** The recording file itself. */
  item: DriveItem;
  sourceType: RecordingSource;
  /** Originating site name; empty for OneDrive recordings. */
  sourceName: string;
}

/** Result of exporting a recording's transcript to a local .txt file. */
export interface TranscriptExport {
  /** Number of timestamped script lines written to the file. */
  entryCount: number;
  /** Name of the source .vtt transcript the script was built from. */
  sourceName: string;
}

/** A meeting transcript converted to the plain-text script, held in memory
 * (input for the AI meeting-minutes pipeline). */
export interface TranscriptScript {
  /** The full script text, one utterance per line. */
  script: string;
  /** Number of timestamped script lines. */
  entryCount: number;
  /** Name of the source (drive file or "player-capture"). */
  sourceName: string;
}

// ─── Navigation & UI State ──────────────────────────────────────────────────

/** A single breadcrumb entry for folder path navigation. */
export interface BreadcrumbItem {
  id: string;
  name: string;
}

/** The cloud environment type for authentication and API routing. */
export type CloudEnvironment = "global" | "china";

/** Layout mode for the file browser view. */
export type LayoutMode = "list" | "grid" | "gallery";

/** File list sort column. */
export type SortKey = "name" | "size" | "modified";

/** Per-tab state for multi-tab file browsing. */
export interface TabState {
  id: string;
  /** Whether this tab browses a drive, previews a file, or lists meeting recordings. */
  kind: "drive" | "preview" | "recordings";
  driveId: string;
  driveName: string;
  cloudEnv: CloudEnvironment;
  homeAccountId: string;
  /** The file being previewed when kind is "preview". */
  previewItem?: DriveItem;
  /** True when the preview was opened from the meeting-recordings page;
   * enables recording-only actions such as the transcript download. */
  fromRecordings?: boolean;
  currentFolderId: string;
  breadcrumbs: BreadcrumbItem[];
  items: DriveItem[];
  /** Current sort column and direction for the file listing. */
  sortKey: SortKey;
  sortAsc: boolean;
  layoutMode: LayoutMode;
  isLoading: boolean;
  error: string | null;
}

// ─── Configuration ──────────────────────────────────────────────────────────

/** Theme mode preference. */
export type ThemeMode = "light" | "dark" | "system";

/** Persisted window position and dimensions. */
export interface WindowState {
  x: number;
  y: number;
  width: number;
  height: number;
  isMaximized: boolean;
}

/** Cloud OneDrive folder that receives automatic config backups. The user
 * picks the owning account first, then a folder inside its OneDrive. */
export interface AutoBackupTarget {
  /** Signed-in identity owning the target OneDrive. */
  homeAccountId: string;
  /** Cloud the account lives in (token + Graph base URL selection). */
  cloudEnv: CloudEnvironment;
  /** The account's OneDrive drive id. */
  driveId: string;
  /** Id of the chosen destination folder. */
  folderId: string;
  /** Display path of the chosen folder (e.g. "/Apps/ShareOneList"). */
  folderPath: string;
}

/** One optional data section a backup can include. Secret-bearing sections
 * are always encrypted inside the backup payload. Mirrors the Rust
 * `BackupItem` (snake_case). */
export type BackupItem =
  | "tokens"
  | "llm_config"
  | "llm_keys"
  | "chat_history"
  | "catalog"
  | "webdav_mounts"
  | "download_tasks";

/** Application-level configuration stored on disk. */
export interface AppConfig {
  theme: ThemeMode;
  language: string;
  window: WindowState;
  /** Last directory used by the native save dialog for downloads. */
  lastDownloadPath: string | null;
  /** Concurrent segment fetches for the recording stream pipeline (1-16). */
  segmentDownloadConcurrency: number;
  /** Update channel: "stable" or "beta" (prereleases included). */
  updateChannel: "stable" | "beta";
  /** Cloud OneDrive folder receiving automatic config backups; null disables. */
  autoBackupTarget: AutoBackupTarget | null;
  /** Optional data sections included in backups. */
  autoBackupItems: BackupItem[];
  /** Closing the main window hides it to the tray instead of exiting. */
  closeToTray: boolean;
}

// ─── LLM Providers (AI assistant) ───────────────────────────────────────────

/** Wire protocol of the model provider endpoint. */
export type LlmProviderKind = "openai_compatible" | "azure_openai";

/** Built-in provider presets; values only pre-fill the config form. */
export type LlmProviderPreset =
  | "openai"
  | "azure-openai"
  | "deepseek"
  | "dashscope"
  | "moonshot"
  | "zhipu"
  | "ollama"
  | "custom";

/** A model exposed by a provider. For Azure, modelId is the deployment name. */
export interface LlmModelConfig {
  id: string;
  modelId: string;
  displayName: string;
}

/** Reference to one model across all providers. */
export interface LlmModelRef {
  providerId: string;
  modelId: string;
}

/** A configured model provider. The API key itself is stored in the keyring. */
export interface LlmProviderConfig {
  id: string;
  name: string;
  preset: LlmProviderPreset;
  kind: LlmProviderKind;
  baseUrl: string;
  apiVersion?: string | null;
  models: LlmModelConfig[];
  /** True when an API key exists in the keyring. */
  hasApiKey: boolean;
}

/** Memory feature settings. */
export interface LlmMemoryConfig {
  enabled: boolean;
  extractEvery: number;
}

/** Root of the persisted LLM configuration. */
export interface LlmConfig {
  providers: LlmProviderConfig[];
  defaultModel: LlmModelRef | null;
  memory: LlmMemoryConfig;
}

/** LLM config plus masked key previews keyed by provider id. */
export interface LlmConfigSnapshot {
  config: LlmConfig;
  maskedKeys: Record<string, string>;
}

/** A single conversation message. */
export interface LlmChatMessage {
  role: "system" | "user" | "assistant";
  content: string;
}

/** A cloud file surfaced to the model as context for the current question,
 * found by searching the user's OneDrive / SharePoint drives. */
export interface LlmContextFile {
  name: string;
  path: string;
  webUrl: string;
  accountName: string;
  /** Truncated text content for small text-based files; null for name-only hits. */
  excerpt?: string | null;
}

// ─── Chat history (SQLite persistence) ──────────────────────────────────────

/** A cloud file attached to a persisted chat message (citation chips). */
export interface StoredContextFile {
  item: DriveItem;
  driveId: string;
  cloudEnv: CloudEnvironment;
  homeAccountId: string;
  accountName: string;
  path: string;
  excerpt?: string | null;
}

/** One persisted chat message. */
export interface StoredChatMessage {
  role: "user" | "assistant";
  content: string;
  reasoning?: string | null;
  contextFiles: StoredContextFile[];
  createdAt: number;
}

/** Conversation list entry. */
export interface ChatConversationMeta {
  id: string;
  title: string;
  updatedAt: number;
}

/** A conversation with its full message list. */
export interface ChatConversationDetail {
  id: string;
  messages: StoredChatMessage[];
}

// ─── Drive Catalog ──────────────────────────────────────────────────────────

/** Registry entry for one indexed drive. */
export interface CatalogDrive {
  accountId: string;
  cloudEnv: string;
  driveId: string;
  kind: string;
  name: string;
  siteName: string;
  status: string;
  nodeCount: number;
  lastUsedAt: number;
}

/** One item listed while browsing a folder (writeback input). */
export interface CatalogBrowseItem {
  itemId: string;
  name: string;
  path: string;
  kind: "folder" | "file";
}

/** One search/grounding hit (writeback input). */
export interface CatalogHitInput {
  path: string;
  itemId?: string;
  name: string;
  kind: "folder" | "file";
  desc?: string;
}

/** One catalog query hit. */
export interface CatalogHit {
  accountId: string;
  cloudEnv: string;
  driveId: string;
  driveName: string;
  siteName: string;
  path: string;
  itemId: string;
  name: string;
  kind: "folder" | "file";
  desc: string;
  visitCount: number;
}

/** Response of starting a chat request. */
export interface LlmChatStart {
  requestId: string;
  /** Memories actually injected into this turn's system prompt. */
  usedMemories: string[];
}

/** Streaming chat event payload pushed from the backend. */
export interface LlmChatEvent {
  requestId: string;
  /** "reasoning" carries chain-of-thought from reasoning models. */
  kind: "delta" | "reasoning" | "done" | "error";
  delta?: string | null;
  message?: string | null;
}

/** A persisted account entry linking a user to a specific drive. */
/** Whether a Microsoft identity is a consumer or a work/school account. */
export type AccountType = "personal" | "organization";

export interface AccountEntry {
  homeAccountId: string;
  driveId: string;
  cloudType: CloudEnvironment;
  displayName: string;
  /** Personal vs organizational; global accounts only, `null` for legacy entries. */
  accountType?: AccountType | null;
  /** User-set alias shown instead of the display name; absent when unset. */
  alias?: string | null;
  /** Identifier of the user-chosen icon from the built-in icon library. */
  icon?: string | null;
}

/** Result returned when a download batch is created. */
export interface BatchInfo {
  batchId: string;
  batchName: string;
}

/** A single file to include in a batch download. */
export interface DownloadFileSpec {
  itemId: string;
  fileName: string;
  fileSize: number;
}

/** A user bookmark pointing to a file or folder in a drive. */
export interface BookmarkEntry {
  id: string;
  name: string;
  driveId: string;
  driveName: string;
  itemId: string;
  cloudEnv: CloudEnvironment;
  homeAccountId: string;
  isFolder: boolean;
  createdAt: string;
}

/** A failed child file inside a download batch, with its actual error. */
export interface FailedFileInfo {
  fileName: string;
  message: string;
}

/** Result of verifying one downloaded file against the cloud copy. */
export interface FileVerifyResult {
  fileName: string;
  status: string;
  detail: string | null;
}

/** Snapshot of a persisted download batch used to restore tasks on startup. */
export interface BatchSnapshot {
  id: string;
  name: string;
  status: TaskStatus;
  totalBytes: number;
  downloadedBytes: number;
  speedBps: number;
  elapsedSecs: number;
  error: string | null;
  localPath: string;
  cloudEnv: CloudEnvironment;
  driveId: string;
  homeAccountId: string;
  failedFiles: FailedFileInfo[];
}

// ─── Account Info ───────────────────────────────────────────────────────────

/** Information returned after a successful login. */
export interface AccountInfo {
  homeAccountId: string;
  displayName: string;
  driveId: string;
  cloudEnv: CloudEnvironment;
  /** Personal vs organizational; global accounts only. */
  accountType?: AccountType | null;
}

// ─── File Operations ────────────────────────────────────────────────────────

/** Options for creating a share link. */
export interface ShareOptions {
  linkType: "view" | "edit";
  expiration: string | null;
  password: string | null;
}

/** Properties/metadata of a drive item. */
export interface ItemProperties {
  name: string;
  size: number | null;
  createdDateTime: string | null;
  lastModifiedDateTime: string | null;
  webUrl: string | null;
}

// ─── Transfer & Progress ────────────────────────────────────────────────────

/** Status of a transfer task. */
export type TaskStatus =
  | "queued"
  | "downloading"
  | "uploading"
  | "paused"
  | "completed"
  | "failed"
  /** Set client-side when the user cancels; the task stays listed until removed. */
  | "cancelled";

/** Progress event emitted by the backend during downloads/uploads. */
export interface ProgressEvent {
  taskId: string;
  fileName: string;
  status: TaskStatus;
  totalBytes: number;
  transferredBytes: number;
  speedBps: number;
  elapsedSecs: number;
  error: string | null;
  /** Actual local path of the transferred file (downloads only). */
  localPath: string | null;
  /** Files failed so far in this download batch (downloads only). */
  failedFiles?: FailedFileInfo[];
}

// ─── External Downloader ────────────────────────────────────────────────────

/** Supported external downloader types. */
export type DownloaderType = "aria2" | "motrix" | "idm";

/** Configuration for pushing a download to an external downloader. */
export interface ExternalDownloaderConfig {
  downloaderType: DownloaderType;
  rpcUrl: string;
  secret: string | null;
  downloadUrl: string;
  fileName: string;
}

// ─── Application Update ─────────────────────────────────────────────────────

/** Information about an available application update. */
export interface UpdateInfo {
  version: string;
  changelog: string;
  downloadUrl: string;
}

// ─── Search ─────────────────────────────────────────────────────────────────

/** Search scope: current folder subtree or entire drive. */
export type SearchScope = "local" | "global";

// ─── User memory (AI assistant) ─────────────────────────────────────────────

/** One persisted memory entry. */
export interface MemoryEntry {
  id: string;
  content: string;
  sourceConversationId: string;
  enabled: boolean;
  pinned: boolean;
  useCount: number;
  lastUsedAt: number;
  createdAt: number;
  updatedAt: number;
}

/** A catalog node in the sitemap tree. */
export interface CatalogNode {
  itemId: string;
  path: string;
  name: string;
  kind: "folder" | "file";
  desc: string;
  visitCount: number;
  lastVisited: number;
}

/** Sitemap accumulation summary (usage ledger, last 7 days). */
export interface CatalogUsageSummary {
  browse: number;
  search: number;
  grounding: number;
  groundingRead: number;
  recentQuestions: string[];
}

// ─── WebDAV gateway (Explorer / Finder mounting) ────────────────────────────

/** One mountable cloud location bound to a single account. */
export interface WebDavMountEntry {
  mountId: string;
  cloudEnv: CloudEnvironment;
  homeAccountId: string;
  driveId: string;
  /** Graph item id of the exposed subtree; empty string = drive root. */
  rootItemId: string;
  label: string;
  /** Preferred Windows drive letter (e.g. "Z"); null = auto-pick at mount time. */
  driveLetter?: string | null;
}

/** A mount plus runtime info for the settings UI. */
export interface WebDavMountStatus extends WebDavMountEntry {
  /** Full WebDAV URL of the mount (gateway base + /m/{id}). */
  url: string;
  /** Best-effort OS-level mount detection. */
  mounted: boolean;
}

/** Gateway server status. */
export interface WebDavStatus {
  running: boolean;
  port: number;
  baseUrl: string;
  mounts: WebDavMountStatus[];
}

/** URL + gateway credentials for third-party WebDAV clients. */
export interface WebDavConnectionInfo {
  url: string;
  username: string;
  password: string;
}

/** Windows platform diagnosis for the OS WebDAV client (issue codes are
 * stable strings the UI maps to localized copy). */
export interface WebDavDiagnosis {
  platform: "windows" | "macos" | "other";
  /** "running" | "stopped" | "transition" | "not_installed" | "unknown" */
  webclientState: string | null;
  basicAuthLevel: number | null;
  fileSizeLimitInBytes: number | null;
  issues: string[];
  fixable: boolean;
}

/** Result of mounting in the OS: drive letter ("X:") on Windows, the
 * webdav:// URL handed to Finder on macOS. */
export interface WebDavMountResult {
  mountPoint: string;
}
