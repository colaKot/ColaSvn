import { locale } from "./i18n";

export type ChangeKind =
  | "modified"
  | "added"
  | "deleted"
  | "conflicted"
  | "unversioned"
  | "missing"
  | "replaced"
  | "ignored"
  | "external"
  | "normal"
  | { other: string };

export interface WorkingCopyInfo {
  path: string;
  root: string;
  url: string;
  repoRoot: string;
  repoUuid: string;
  revision: number;
  nodeKind?: string | null;
  lastChangedRev?: number | null;
  lastChangedAuthor?: string | null;
  lastChangedDate?: string | null;
}

export interface StatusEntry {
  path: string;
  relPath: string;
  name: string;
  dir: string;
  kind: ChangeKind;
  propsModified: boolean;
  conflicted: boolean;
  treeConflicted?: boolean;
  revision: number | null;
}

export interface TreeConflictInfo {
  path: string;
  reason: string;
  action: string;
  operation: string;
  incomingRevision: number | null;
  localSummary: string;
  incomingSummary: string;
  description: string;
  keepLocalNote: string;
  acceptIncomingNote: string;
  localFileExists: boolean;
  localFileSize: number | null;
}

export interface StatusResponse {
  info: WorkingCopyInfo;
  entries: StatusEntry[];
}

/** 某个路径被忽略的原因（svn:ignore / 全局 global-ignores）。 */
export interface IgnoreInfo {
  path: string;
  parent: string;
  name: string;
  svnIgnorePatterns: string[];
  svnIgnorePattern: string | null;
  globalIgnorePattern: string | null;
  globalIgnoreSource: string | null;
}

/** 新增 / 取消忽略后的结果。 */
export interface IgnoreEdit {
  parent: string;
  name: string;
  patterns: string[];
  added: string[];
  removed: string[];
  output: string;
}

export interface InlineSegment {
  text: string;
  changed: boolean;
}

export type DiffRowKind = "equal" | "insert" | "delete" | "replace";

export interface DiffRow {
  kind: DiffRowKind;
  leftNo: number | null;
  rightNo: number | null;
  leftText: string;
  rightText: string;
  leftSegments: InlineSegment[] | null;
  rightSegments: InlineSegment[] | null;
}

export interface HunkRange {
  id: number;
  startRow: number;
  endRow: number;
  kind: string;
}

export interface DiffStats {
  hunks: number;
  inserts: number;
  deletes: number;
  modifies: number;
}

export type ConflictResolveChoice = "mine-full" | "theirs-full";

export interface ConflictResolveResult {
  path: string;
  choice: string;
  backupPath: string | null;
  output: string;
}

export interface CompareResult {
  path: string;
  fileName: string;
  relPath: string;
  statusKind: string;
  leftTitle: string;
  leftSubtitle: string;
  rightTitle: string;
  rightSubtitle: string;
  rows: DiffRow[];
  hunks: HunkRange[];
  stats: DiffStats;
  encoding: string;
  eol: string;
  binary: boolean;
  binaryNote: string | null;
  leftSize: number | null;
  rightSize: number | null;
  notice: string | null;
}

export interface ConflictBlock {
  id: number;
  startLine: number;
  endLine: number;
  mine: string[];
  base: string[];
  theirs: string[];
}

export interface ConflictFileModel {
  path: string;
  fileName: string;
  relPath: string;
  conflictType: string;
  encoding: string;
  eol: string;
  totalLines: number;
  blocks: ConflictBlock[];
  contexts: string[][];
  binaryNote: string | null;
  mineSize: number | null;
  theirsSize: number | null;
  hasConflictMarkers: boolean;
}

export interface BlockResolutionInput {
  id: number;
  choice: string;
  manualText?: string | null;
  bothOrder?: string | null;
}

export interface ConflictApplyResult {
  path: string;
  backupPath: string | null;
  resolved: boolean;
  output: string;
  resolveError: string | null;
}

export interface UpdateResult {
  revision: number | null;
  output: string;
  conflicts: number;
}

export interface RevertRevisionResult {
  revision: number;
  changed: boolean;
  conflicts: number;
  output: string;
}

export interface MergeRevisionsResult {
  revisions: number[];
  sourceUrl: string;
  target: string;
  conflicts: number;
  output: string;
}

export interface CommitResult {
  revision: number | null;
  output: string;
}

export interface LogQuery {
  target: string;
  pegRevision: number | null;
  startRevision: number | null;
  endRevision: number | null;
  limit: number;
  stopOnCopy: boolean;
  includeMerged: boolean;
  includePaths: boolean;
}

export interface ChangedPath {
  action: string;
  kind: string | null;
  path: string;
  copyFromPath: string | null;
  copyFromRev: number | null;
}

export interface LogEntry {
  revision: number;
  author: string | null;
  date: string | null;
  message: string;
  paths: ChangedPath[];
  pathCount: number | null;
  copyFromPath: string | null;
  copyFromRev: number | null;
}

export interface LogEventPayload {
  jobId: string;
  phase: "waiting" | "batch" | "done" | "stopped" | "error" | "progress";
  entries: LogEntry[];
  hitCopyBoundary: boolean;
  error: string | null;
}

export interface RevisionPaths {
  revision: number;
  total: number;
  protected: boolean;
  directories: { dir: string; count: number }[];
  paths: ChangedPath[];
}

export interface SvnDetection {
  available: boolean;
  path: string | null;
  version?: string | null;
}

export interface SvnCandidate {
  path: string;
  version: string | null;
  source: string;
}

export interface ShellMenuStatus {
  installed: boolean;
  exePath: string | null;
  currentExe: string | null;
}

export interface TapdConfig {
  token: string;
  workspace_id: string;
  workspace_name: string;
  username: string;
}

export interface TapdProject {
  id: string;
  name: string;
}

export interface TapdItem {
  kind: "story" | "bug";
  id: string;
  title: string;
  status: string;
  owner: string;
  iteration_id: string;
}

export interface ShellAction {
  action:
    | "update"
    | "commit"
    | "show_log"
    | "diff"
    | "revert"
    | "resolve"
    | "cleanup"
    | "checkout"
    | "switch"
    | "settings"
    | "repo_browser"
    | "open"
    | "main";
  path: string;
}

export interface RepoEntry {
  name: string;
  kind: string;
  size: number | null;
  revision: number | null;
  author: string | null;
  date: string | null;
}

export interface RecentEntry {
  path: string;
  name: string;
  url: string;
  revision: number;
}

export interface CommitResultInfo {
  revision?: number | null;
  output?: string;
}

export function kindKey(kind: ChangeKind): string {
  if (typeof kind === "string") return kind;
  return kind.other || "other";
}

export function kindLabel(kind: ChangeKind): string {
  const en = locale.value === "en";
  switch (kindKey(kind)) {
    case "modified":
      return en ? "Modified" : "已修改";
    case "added":
      return en ? "Added" : "已新增";
    case "deleted":
      return en ? "Deleted" : "已删除";
    case "conflicted":
      return en ? "Conflicted" : "冲突";
    case "unversioned":
      return en ? "Unversioned" : "未受控";
    case "missing":
      return en ? "Missing" : "缺失";
    case "replaced":
      return en ? "Replaced" : "已替换";
    case "ignored":
      return en ? "Ignored" : "已忽略";
    case "external":
      return en ? "External" : "外部";
    case "normal":
      return en ? "Property change" : "属性变更";
    default:
      return en ? "Other" : "其他";
  }
}

export function kindGlyph(kind: ChangeKind): string {
  switch (kindKey(kind)) {
    case "modified":
      return "M";
    case "added":
      return "A";
    case "deleted":
      return "D";
    case "conflicted":
      return "C";
    case "unversioned":
      return "?";
    case "missing":
      return "!";
    case "replaced":
      return "R";
    case "ignored":
      return "I";
    case "normal":
      return "P";
    default:
      return "·";
  }
}

export function basename(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] || path;
}