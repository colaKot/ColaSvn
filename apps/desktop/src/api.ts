import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  BlockResolutionInput,
  CommitResult,
  CompareResult,
  ConflictApplyResult,
  ConflictFileModel,
  ConflictResolveResult,
  IgnoreEdit,
  IgnoreInfo,
  LogEventPayload,
  LogQuery,
  MergeRevisionsResult,
  RepoEntry,
  RevertRevisionResult,
  RevisionPaths,
  ShellAction,
  ShellMenuStatus,
  StatusResponse,
  SvnCandidate,
  SvnDetection,
  TapdConfig,
  TapdItem,
  TapdProject,
  TreeConflictInfo,
  UpdateResult,
  WorkingCopyInfo,
} from "./types";

export const api = {
  detectSvn: () => invoke<SvnDetection>("detect_svn"),
  autoDetectSvn: () => invoke<SvnCandidate[]>("auto_detect_svn"),
  setSvnPath: (path: string | null) => invoke<SvnDetection>("set_svn_path", { path }),
  getStartupAction: () => invoke<ShellAction | null>("get_startup_action"),
  info: (path: string) => invoke<WorkingCopyInfo>("svn_info", { path }),
  status: (root: string, scope?: string | null, includeIgnored?: boolean) =>
    invoke<StatusResponse>("svn_status", { root, scope: scope || null, includeIgnored: Boolean(includeIgnored) }),
  repoList: (url: string) => invoke<RepoEntry[]>("svn_repo_list", { url }),
  update: (path: string) => invoke<UpdateResult>("svn_update", { path }),
  commit: (root: string, paths: string[], message: string, scope?: string | null) =>
    invoke<CommitResult>("svn_commit", { root, paths, message, scope: scope || null }),
  diff: (path: string) => invoke<string>("svn_diff", { path }),
  compareData: (path: string, kind?: string | null, ignoreWhitespace = false, ignoreCase = false) =>
    invoke<CompareResult>("svn_compare_data", {
      path,
      kind: kind || null,
      ignoreWhitespace,
      ignoreCase,
    }),
  conflictModel: (path: string) => invoke<ConflictFileModel>("svn_conflict_model", { path }),
  conflictApply: (
    path: string,
    resolutions: BlockResolutionInput[],
    markResolved = true,
    binaryChoice?: string | null,
  ) =>
    invoke<ConflictApplyResult>("svn_conflict_apply", {
      path,
      resolutions,
      markResolved,
      binaryChoice: binaryChoice || null,
    }),
  openCompareWindow: (path: string) => invoke<void>("open_compare_window", { path }),
  openMergeWindow: (path: string) => invoke<void>("open_merge_window", { path }),
  add: (paths: string[]) => invoke<string>("svn_add", { paths }),
  switchTo: (
    path: string,
    url: string,
    opts?: { revision?: string; depth?: string; ignoreExternals?: boolean; ignoreAncestry?: boolean },
  ) =>
    invoke<string>("svn_switch", {
      path,
      url,
      revision: opts?.revision ?? null,
      depth: opts?.depth ?? null,
      ignoreExternals: opts?.ignoreExternals ?? false,
      ignoreAncestry: opts?.ignoreAncestry ?? false,
    }),
  addForce: (paths: string[]) => invoke<string>("svn_add_force", { paths }),
  ignoreExplain: (path: string) => invoke<IgnoreInfo>("svn_ignore_explain", { path }),
  ignoreAdd: (path: string) => invoke<IgnoreEdit>("svn_ignore_add", { path }),
  ignoreRemove: (path: string) => invoke<IgnoreEdit>("svn_ignore_remove", { path }),
  ignoreAddPatterns: (dir: string, patterns: string[]) =>
    invoke<IgnoreEdit>("svn_ignore_add_patterns", { dir, patterns }),
  deletePaths: (root: string, paths: string[], scope?: string | null) =>
    invoke<string>("svn_delete", { root, paths, scope: scope || null }),
  revert: (paths: string[]) => invoke<string>("svn_revert", { paths }),
  revertToRevision: (path: string, revision: number) =>
    invoke<RevertRevisionResult>("svn_revert_to_revision", { path, revision }),
  mergeRevisions: (
    source: string,
    target: string,
    revisions: number[],
    opts?: { ignoreAncestry?: boolean; ignoreExternals?: boolean },
  ) =>
    invoke<MergeRevisionsResult>("svn_merge_revisions", {
      source,
      target,
      revisions,
      ignoreAncestry: opts?.ignoreAncestry ?? false,
      ignoreExternals: opts?.ignoreExternals ?? false,
    }),
  cleanup: (root: string) => invoke<string>("svn_cleanup", { root }),
  resolve: (path: string) => invoke<string>("svn_resolve", { path }),
  resolveConflict: (path: string, choice: "mine-full" | "theirs-full") =>
    invoke<ConflictResolveResult>("svn_resolve_conflict", { path, choice }),
  treeConflictInfo: (path: string) => invoke<TreeConflictInfo>("svn_tree_conflict_info", { path }),
  resolveTreeConflict: (path: string, choice: "theirs" | "working") =>
    invoke<ConflictResolveResult>("svn_resolve_tree_conflict", { path, choice }),
  checkout: (
    url: string,
    dest: string,
    opts?: { revision?: string; depth?: string; ignoreExternals?: boolean },
  ) =>
    invoke<string>("svn_checkout", {
      url,
      dest,
      revision: opts?.revision ?? null,
      depth: opts?.depth ?? null,
      ignoreExternals: opts?.ignoreExternals ?? false,
    }),
  logStart: (query: LogQuery) => invoke<string>("log_start", { query }),
  logCancel: (jobId: string) => invoke<boolean>("log_cancel", { jobId }),
  fetchRevisionPaths: (target: string, revision: number) =>
    invoke<RevisionPaths>("fetch_revision_paths", { target, revision }),
  exportRevisionPaths: (target: string, revision: number, format: string) =>
    invoke<string>("export_revision_paths", { target, revision, format }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  deleteLocalPath: (root: string, path: string) =>
    invoke<void>("delete_local_path", { root, path }),
  closeWindow: () => invoke<void>("close_current_window"),
  notifyWorkingCopyChanged: (path: string) =>
    invoke<void>("notify_working_copy_changed", { path }),
  installShellMenu: () => invoke<ShellMenuStatus>("install_shell_menu"),
  uninstallShellMenu: () => invoke<ShellMenuStatus>("uninstall_shell_menu"),
  shellMenuStatus: () => invoke<ShellMenuStatus>("shell_menu_status"),
  onLogEvent: (cb: (payload: LogEventPayload) => void): Promise<UnlistenFn> =>
    listen<LogEventPayload>("log-event", (ev) => cb(ev.payload)),
  onShellAction: (cb: (action: ShellAction) => void): Promise<UnlistenFn> =>
    listen<ShellAction>("shell-action", (ev) => cb(ev.payload)),
  onOpenSettings: (cb: () => void): Promise<UnlistenFn> =>
    listen("open-settings", () => cb()),
  onWorkingCopyChanged: (cb: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("working-copy-changed", (ev) => cb(ev.payload)),
  tapdGetConfig: () => invoke<TapdConfig>("tapd_get_config"),
  tapdSaveConfig: (config: TapdConfig) => invoke<TapdConfig>("tapd_save_config", { config }),
  tapdVerifyToken: (token: string) => invoke<string>("tapd_verify_token", { token }),
  tapdListProjects: (token: string) => invoke<TapdProject[]>("tapd_list_projects", { token }),
  tapdMyItems: (workspaceId: string, username: string) =>
    invoke<TapdItem[]>("tapd_my_items", { workspaceId, username }),
  tapdSearchItems: (workspaceId: string, username: string, kind: "story" | "bug", keyword: string) =>
    invoke<TapdItem[]>("tapd_search_items", { workspaceId, username, kind, keyword }),
};

import { locale } from "./i18n";

export async function pickFolder(): Promise<string | null> {
  const title = locale.value === "en" ? "Choose an SVN working copy or folder" : "选择 SVN 工作副本或目录";
  const result = await open({ directory: true, multiple: false, title });
  return typeof result === "string" ? result : null;
}

export async function pickFile(): Promise<string | null> {
  const result = await open({ directory: false, multiple: false, title: "选择文件" });
  return typeof result === "string" ? result : null;
}