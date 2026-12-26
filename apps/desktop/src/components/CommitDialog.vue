<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import { tr } from "../i18n";
import { kindKey, kindLabel, type CommitResult, type StatusEntry, type TapdConfig, type TapdItem, type TreeConflictInfo } from "../types";

const props = defineProps<{
  root: string;
  scope?: string | null;
  entries: StatusEntry[];
  preselect?: string | null;
  standalone?: boolean;
  repoUrl?: string | null;
}>();
const emit = defineEmits<{
  (e: "close"): void;
  (e: "committed", result: CommitResult): void;
}>();

const selected = ref<Set<string>>(new Set());
const message = ref("");
const commitMsgEl = ref<HTMLTextAreaElement | null>(null);
const busy = ref(false);
const phase = ref<"" | "update" | "delete" | "add" | "commit">("");
const errorText = ref("");
const result = ref<CommitResult | null>(null);
const history = ref<string[]>([]);
const resolvingConflict = ref<string | null>(null);
const conflictNotice = ref("");
/** 提交前自动更新后，用实时 status 替换打开窗口时的快照。 */
const liveEntries = ref<StatusEntry[]>([...props.entries]);
const updateNotice = ref("");

/* ---------------- 提交列表右键屏蔽 ---------------- */
interface HiddenRule {
  path: string;
  folder: boolean;
}
const hiddenRules = ref<HiddenRule[]>([]);
const hiddenOpen = ref(false);
const rowMenu = ref<{ x: number; y: number; entry: StatusEntry; isFolder: boolean; parentDir: string } | null>(null);
const pendingDelete = ref<{ entry: StatusEntry; isFolder: boolean } | null>(null);
const deletingRow = ref(false);
const deleteNotice = ref("");

const COMMITTABLE_KINDS = ["modified", "added", "deleted", "replaced", "unversioned", "missing", "normal"];
const DEFAULT_SELECTED_KINDS = ["modified", "added", "deleted", "replaced", "normal"];

function isUnversioned(e: StatusEntry) {
  return kindKey(e.kind) === "unversioned";
}

function isMissing(e: StatusEntry) {
  return kindKey(e.kind) === "missing";
}

function isCommittable(e: StatusEntry) {
  return COMMITTABLE_KINDS.includes(kindKey(e.kind));
}

function hiddenStorageKey() {
  return `colasvn.commitHidden.v1:${props.root.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase()}`;
}

function normRelPath(path: string) {
  return path.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
}

function loadHiddenRules() {
  try {
    const raw = localStorage.getItem(hiddenStorageKey());
    const parsed = raw ? JSON.parse(raw) : [];
    if (Array.isArray(parsed)) {
      hiddenRules.value = parsed
        .filter((r) => r && typeof r.path === "string" && r.path.trim())
        .map((r) => ({ path: normRelPath(r.path), folder: Boolean(r.folder) }));
    }
  } catch {
    hiddenRules.value = [];
  }
}

function saveHiddenRules() {
  try {
    localStorage.setItem(hiddenStorageKey(), JSON.stringify(hiddenRules.value));
  } catch {
    /* ignore storage errors */
  }
}

function isPathHidden(relPath: string) {
  const target = normRelPath(relPath).toLowerCase();
  return hiddenRules.value.some((rule) => {
    const rp = normRelPath(rule.path).toLowerCase();
    if (!rp) return false;
    return rule.folder ? target === rp || target.startsWith(`${rp}/`) : target === rp;
  });
}

function isHiddenEntry(e: StatusEntry) {
  return isPathHidden(e.relPath);
}

function isDirectoryEntry(e: StatusEntry) {
  const rel = `${normRelPath(e.relPath).toLowerCase()}/`;
  return liveEntries.value.some((other) => normRelPath(other.relPath).toLowerCase().startsWith(rel));
}

function openRowMenu(ev: MouseEvent, e: StatusEntry) {
  const rel = normRelPath(e.relPath);
  const idx = rel.lastIndexOf("/");
  const parentDir = idx > 0 ? rel.slice(0, idx) : "";
  const maxX = Math.max(8, window.innerWidth - 284);
  const menuHeight = e.conflicted ? 320 : isUnversioned(e) ? 230 : 140;
  const maxY = Math.max(8, window.innerHeight - menuHeight);
  rowMenu.value = {
    x: Math.min(ev.clientX, maxX),
    y: Math.min(ev.clientY, maxY),
    entry: e,
    isFolder: isDirectoryEntry(e),
    parentDir,
  };
}

function closeRowMenu() {
  rowMenu.value = null;
}

function hidePath(path: string, folder: boolean) {
  const clean = normRelPath(path);
  if (!clean) return;
  const lower = clean.toLowerCase();
  const exists = hiddenRules.value.some(
    (r) => normRelPath(r.path).toLowerCase() === lower && r.folder === folder,
  );
  if (!exists) hiddenRules.value = [...hiddenRules.value, { path: clean, folder }];
  saveHiddenRules();
  // 被屏蔽项不再参与本次勾选。
  const next = new Set(
    [...selected.value].filter((p) => {
      const entry = liveEntries.value.find((e) => e.path === p);
      return !entry || !isHiddenEntry(entry);
    }),
  );
  selected.value = next;
  closeRowMenu();
}

function hideFromRow(folderOverride?: string) {
  const menu = rowMenu.value;
  if (!menu) return;
  if (folderOverride) hidePath(folderOverride, true);
  else hidePath(menu.entry.relPath, menu.isFolder);
}

function restoreHiddenRule(index: number) {
  const [removed] = hiddenRules.value.splice(index, 1);
  hiddenRules.value = [...hiddenRules.value];
  saveHiddenRules();
  if (removed) {
    // 恢复后，受控的可提交项回到默认勾选状态；未受控项仍默认不勾。
    const next = new Set(selected.value);
    for (const e of liveEntries.value) {
      if (isHiddenEntry(e) || !isCommittable(e)) continue;
      if (DEFAULT_SELECTED_KINDS.includes(kindKey(e.kind))) next.add(e.path);
    }
    selected.value = next;
  }
}

function askDeleteRow() {
  const menu = rowMenu.value;
  if (!menu || !isUnversioned(menu.entry)) return;
  deleteNotice.value = "";
  pendingDelete.value = { entry: menu.entry, isFolder: menu.isFolder };
  closeRowMenu();
}

async function confirmDeleteRow() {
  const target = pendingDelete.value;
  if (!target || busy.value || deletingRow.value) return;
  deletingRow.value = true;
  errorText.value = "";
  try {
    await api.deleteLocalPath(props.root, target.entry.path);
    const refreshed = await api.status(props.root, props.scope || null, false);
    liveEntries.value = refreshed.entries;
    selected.value = newSelectedPaths(refreshed.entries);
    deleteNotice.value = `已从磁盘删除：${target.entry.relPath}`;
    await api.notifyWorkingCopyChanged(props.root).catch(() => undefined);
  } catch (err) {
    errorText.value = `删除失败（${target.entry.relPath}）：${err}`;
  } finally {
    deletingRow.value = false;
    pendingDelete.value = null;
  }
}

function refreshAfterConflictResolve(resolvedPath?: string) {
  return api.status(props.root, props.scope || null, false).then((refreshed) => {
    liveEntries.value = refreshed.entries;
    const next = newSelectedPaths(refreshed.entries);
    if (resolvedPath) {
      const justResolved = refreshed.entries.find((x) => x.path === resolvedPath);
      if (justResolved && isCommittable(justResolved) && !justResolved.conflicted && !isHiddenEntry(justResolved)) {
        next.add(resolvedPath);
      }
    }
    selected.value = next;
    void loadTreeConflictInfos();
    return api.notifyWorkingCopyChanged(props.root).catch(() => undefined);
  });
}

/* ---------------- 树冲突详情与解决 ---------------- */
const treeInfos = ref<Record<string, TreeConflictInfo>>({});

async function loadTreeConflictInfos() {
  const targets = visibleEntries.value.filter((e) => e.treeConflicted);
  const paths = new Set(targets.map((t) => t.path));
  const kept: Record<string, TreeConflictInfo> = {};
  for (const [k, v] of Object.entries(treeInfos.value)) {
    if (paths.has(k)) kept[k] = v;
  }
  treeInfos.value = kept;
  await Promise.all(
    targets.map(async (t) => {
      try {
        const info = await api.treeConflictInfo(t.path);
        treeInfos.value = { ...treeInfos.value, [t.path]: info };
      } catch {
        /* 详情读取失败不阻塞解决 */
      }
    }),
  );
}

function treeConflictDesc(entry: StatusEntry) {
  return treeInfos.value[entry.path]?.description || "树冲突：本地文件状态与服务端变更冲突";
}

function openConflictDir(entry: StatusEntry) {
  const p = entry.path;
  const idx = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
  void api.openPath(idx > 0 ? p.slice(0, idx) : p);
}

async function resolveTreeConflictEntry(entry: StatusEntry, choice: "theirs" | "working") {
  if (busy.value || resolvingConflict.value) return;
  resolvingConflict.value = entry.path;
  errorText.value = "";
  conflictNotice.value = "";
  closeRowMenu();
  try {
    const res = await api.resolveTreeConflict(entry.path, choice);
    await refreshAfterConflictResolve(entry.path);
    const label = choice === "theirs" ? "已采用 SVN 上的版本解决树冲突" : "已保留本地状态并清除树冲突";
    const backupNote = res.backupPath ? "；原文件已备份" : "";
    conflictNotice.value = `${label}：${entry.relPath}${backupNote}`;
  } catch (err) {
    errorText.value = `解决树冲突失败（${entry.relPath}）：${err}`;
    await refreshAfterConflictResolve().catch(() => undefined);
  } finally {
    resolvingConflict.value = null;
  }
}

async function resolveConflictEntry(entry: StatusEntry, choice: "mine-full" | "theirs-full") {
  if (busy.value || resolvingConflict.value) return;
  resolvingConflict.value = entry.path;
  errorText.value = "";
  conflictNotice.value = "";
  closeRowMenu();
  try {
    const res = await api.resolveConflict(entry.path, choice);
    await refreshAfterConflictResolve(entry.path);
    const backupNote = res.backupPath ? "；原文件已备份" : "";
    conflictNotice.value = `已用${choice === "theirs-full" ? " SVN 上的版本" : "我的版本"}解决冲突：${entry.relPath}${backupNote}`;
  } catch (err) {
    errorText.value = `解决冲突失败（${entry.relPath}）：${err}`;
    await refreshAfterConflictResolve().catch(() => undefined);
  } finally {
    resolvingConflict.value = null;
  }
}

async function resolveAllConflicts(choice: "mine-full" | "theirs-full") {
  if (busy.value || resolvingConflict.value) return;
  const targets = conflicts.value.slice();
  if (!targets.length) return;
  resolvingConflict.value = "__batch__";
  errorText.value = "";
  conflictNotice.value = "";
  closeRowMenu();
  let ok = 0;
  const failed: string[] = [];
  for (const entry of targets) {
    try {
      if (entry.treeConflicted) {
        await api.resolveTreeConflict(entry.path, choice === "theirs-full" ? "theirs" : "working");
      } else {
        await api.resolveConflict(entry.path, choice);
      }
      ok += 1;
    } catch (err) {
      failed.push(`${entry.relPath}（${err}）`);
    }
  }
  await refreshAfterConflictResolve().catch((err) => {
    errorText.value = `刷新状态失败：${err}`;
  });
  resolvingConflict.value = null;
  if (ok) {
    conflictNotice.value = `已用${choice === "theirs-full" ? " SVN 上的版本" : "我的版本"}解决 ${ok} 个冲突${failed.length ? `，${failed.length} 个失败` : ""}。`;
  }
  if (failed.length) {
    errorText.value = `以下冲突解决失败：\n${failed.join("\n")}`;
  }
}

async function manualResolveEntry(entry: StatusEntry) {
  if (busy.value || resolvingConflict.value) return;
  resolvingConflict.value = entry.path;
  errorText.value = "";
  conflictNotice.value = "";
  closeRowMenu();
  try {
    await api.resolve(entry.path);
    await refreshAfterConflictResolve(entry.path);
    conflictNotice.value = `已标记为解决（保留当前内容）：${entry.relPath}`;
  } catch (err) {
    errorText.value = `标记为解决失败（${entry.relPath}）：${err}`;
    await refreshAfterConflictResolve().catch(() => undefined);
  } finally {
    resolvingConflict.value = null;
  }
}

const commitTabs = ["开发", "测试", "策划", "美术"] as const;
type CommitTab = (typeof commitTabs)[number];
const TAB_STORAGE_KEY = "colasvn.commitTab";
const TAB_PREFIX_RE = /^【(开发|测试|策划|美术)】/;
const activeTab = ref<CommitTab>("开发");

function loadCommitTab(): CommitTab {
  try {
    const saved = localStorage.getItem(TAB_STORAGE_KEY);
    if (saved && (commitTabs as readonly string[]).includes(saved)) {
      return saved as CommitTab;
    }
  } catch {
    /* ignore */
  }
  return "开发";
}

function saveCommitTab(tab: CommitTab) {
  try {
    localStorage.setItem(TAB_STORAGE_KEY, tab);
  } catch {
    /* ignore */
  }
}

function applyTabPrefix(tab: CommitTab) {
  const prefix = `【${tab}】`;
  if (TAB_PREFIX_RE.test(message.value)) {
    message.value = message.value.replace(TAB_PREFIX_RE, prefix);
  } else if (!message.value.trim()) {
    message.value = prefix;
  } else {
    message.value = `${prefix}${message.value}`;
  }
}

function selectTab(tab: CommitTab) {
  activeTab.value = tab;
  saveCommitTab(tab);
  applyTabPrefix(tab);
}

function useHistoryMessage(m: string) {
  // 历史消息前面的【开发/测试/策划/美术】不插入输入框；保留当前选中的分类前缀。
  const body = m.replace(TAB_PREFIX_RE, "").trim();
  message.value = body;
  applyTabPrefix(activeTab.value);
}

function commitMessageBody() {
  return message.value.replace(TAB_PREFIX_RE, "").trim();
}

/** 来自 svn:ignore / global-ignores（TortoiseSVN 等工具写入）的自动忽略项。 */
const autoIgnoredEntries = computed(() =>
  liveEntries.value.filter((e) => kindKey(e.kind) === "ignored" && !isHiddenEntry(e)),
);
const visibleEntries = computed(() =>
  liveEntries.value.filter((e) => !isHiddenEntry(e) && kindKey(e.kind) !== "ignored"),
);
const hiddenEntries = computed(() =>
  liveEntries.value.filter((e) => isHiddenEntry(e) || kindKey(e.kind) === "ignored"),
);
const conflicts = computed(() => visibleEntries.value.filter((e) => e.conflicted));
/** 树冲突（文件/目录增删冲突）与内容冲突（文本/二进制/属性冲突）分开处理。 */
const treeConflicts = computed(() => conflicts.value.filter((e) => e.treeConflicted));
const contentConflicts = computed(() => conflicts.value.filter((e) => !e.treeConflicted));
const eligible = computed(() => visibleEntries.value.filter((e) => isCommittable(e)));
const nonEligible = computed(() =>
  visibleEntries.value.filter((e) => !isCommittable(e)),
);
const allSelected = computed(
  () => eligible.value.length > 0 && eligible.value.every((e) => selected.value.has(e.path)),
);
const selectedEntries = computed(() => eligible.value.filter((e) => selected.value.has(e.path)));
const selectedDeleteEntries = computed(() =>
  selectedEntries.value.filter((e) => ["deleted", "missing"].includes(kindKey(e.kind))),
);
const canSubmit = computed(
  () =>
    !busy.value &&
    !conflicts.value.length &&
    selectedEntries.value.length > 0 &&
    commitMessageBody().length > 0,
);

function toggle(path: string, checked: boolean) {
  const next = new Set(selected.value);
  if (checked) next.add(path);
  else next.delete(path);
  selected.value = next;
}
function toggleAll() {
  if (allSelected.value) selected.value = new Set();
  else selected.value = new Set(eligible.value.map((e) => e.path));
}

onMounted(() => {
  loadHiddenRules();
  void loadTapdConfig();
  void loadTreeConflictInfos();
  activeTab.value = loadCommitTab();
  message.value = `【${activeTab.value}】`;
  const preset = props.preselect ? props.preselect.toLowerCase() : "";
  let initial = eligible.value.filter((e) => {
    if (preset) {
      return e.path.toLowerCase() === preset || e.relPath.toLowerCase() === preset;
    }
    return DEFAULT_SELECTED_KINDS.includes(kindKey(e.kind));
  });
  if (!initial.length) {
    initial = eligible.value.filter((e) => DEFAULT_SELECTED_KINDS.includes(kindKey(e.kind)));
  }
  selected.value = new Set(initial.map((e) => e.path));
  try {
    const saved = JSON.parse(localStorage.getItem("colasvn.commitMessages") || localStorage.getItem("rustsvn.commitMessages") || "[]");
    if (Array.isArray(saved)) history.value = saved.slice(0, 8);
  } catch {
    history.value = [];
  }
  window.addEventListener("click", closeRowMenu);
  window.addEventListener("keydown", onDialogKeydown);
});

function onDialogKeydown(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  if (tapdOpen.value) {
    e.stopPropagation();
    closeTapdPicker();
    return;
  }
  if (pendingDelete.value) {
    e.stopPropagation();
    if (!deletingRow.value) pendingDelete.value = null;
    return;
  }
  if (rowMenu.value) {
    e.stopPropagation();
    closeRowMenu();
  }
}

onBeforeUnmount(() => {
  window.removeEventListener("click", closeRowMenu);
  window.removeEventListener("keydown", onDialogKeydown);
  if (tapdSearchTimer !== null) window.clearTimeout(tapdSearchTimer);
});

function newSelectedPaths(nextEntries: StatusEntry[]) {
  const committablePaths = new Set(
    nextEntries
      .filter((e) => isCommittable(e) && !isHiddenEntry(e))
      .map((e) => e.path),
  );
  return new Set([...selected.value].filter((p) => committablePaths.has(p)));
}

function normAbsPath(path: string) {
  return path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

function isPathInside(childPath: string, parentPath: string) {
  const child = normAbsPath(childPath);
  const parent = normAbsPath(parentPath);
  return child !== parent && child.startsWith(`${parent}/`);
}

/** 未受控文件夹被 svn add 后，连同其下被新加入的子项一起纳入本次提交（提交时后端使用 --depth empty，不会顺带未勾选内容）。 */
function selectionAfterAdd(nextEntries: StatusEntry[], addedRoots: string[]) {
  const next = newSelectedPaths(nextEntries);
  const roots = addedRoots.map(normAbsPath);
  for (const e of nextEntries) {
    if (isHiddenEntry(e) || kindKey(e.kind) !== "added") continue;
    if (roots.some((root) => isPathInside(e.path, root))) next.add(e.path);
  }
  return next;
}

async function submit() {
  if (!canSubmit.value) return;
  busy.value = true;
  errorText.value = "";
  updateNotice.value = "";
  const commitMessage = message.value.trim();
  const updateTarget = props.scope || props.root;
  let missingPaths: string[] = [];
  let deleteOut = "";
  let missingMarked = false;
  try {
    // 1) 勾选的缺失项必须在自动更新之前标为删除：svn update 会把磁盘上缺失的受控文件重新拉回来。
    missingPaths = selectedEntries.value
      .filter((e) => isMissing(e))
      .map((e) => e.path);
    if (missingPaths.length) {
      phase.value = "delete";
      deleteOut = ((await api.deletePaths(props.root, missingPaths, props.scope || null)) || "").trim();
      missingMarked = true;
      const afterDelete = await api.status(props.root, props.scope || null, false);
      liveEntries.value = afterDelete.entries;
      selected.value = newSelectedPaths(afterDelete.entries);
      await api.notifyWorkingCopyChanged(props.root).catch(() => undefined);
    }

    // 2) 提交前先自动更新：把服务端新变更合并到本地，避免 Out-of-date。
    phase.value = "update";
    const updateRes = await api.update(updateTarget);
    const refreshed = await api.status(props.root, props.scope || null, false);
    liveEntries.value = refreshed.entries;
    selected.value = newSelectedPaths(refreshed.entries);
    await api.notifyWorkingCopyChanged(props.root).catch(() => undefined);

    const conflictList = refreshed.entries.filter((e) => e.conflicted && !isHiddenEntry(e));
    if (updateRes.conflicts > 0 || conflictList.length > 0) {
      const count = conflictList.length || updateRes.conflicts;
      errorText.value = `自动更新发现 ${count} 个冲突，提交已取消；请先解决上方冲突文件并标记为已解决，再重新提交。`;
      return;
    }

    // 3) 勾选的未受控项：提交前自动 svn add（未受控目录会递归加入其下文件）。
    const chosenBeforeAdd = selectedEntries.value;
    const unversionedPaths = chosenBeforeAdd
      .filter((e) => isUnversioned(e))
      .map((e) => e.path);
    let addOut = "";
    if (unversionedPaths.length) {
      phase.value = "add";
      addOut = ((await api.add(unversionedPaths)) || "").trim();
      const afterAdd = await api.status(props.root, props.scope || null, false);
      liveEntries.value = afterAdd.entries;
      selected.value = selectionAfterAdd(afterAdd.entries, unversionedPaths);
      await api.notifyWorkingCopyChanged(props.root).catch(() => undefined);
    }

    // 4) 更新、标记删除和自动加入都没有问题，继续提交本次勾选的修改。
    const paths = selectedEntries.value.map((e) => e.path);
    if (!paths.length) {
      errorText.value = "提交前没有可提交的选中项，请重新勾选要提交的文件。";
      return;
    }
    phase.value = "commit";
    const res = await api.commit(props.root, paths, commitMessage, props.scope || null);
    const updateOut = (updateRes.output || "").trim();
    const sections: string[] = [];
    if (missingPaths.length) {
      sections.push(`【标记删除】\n${deleteOut || `已标记 ${missingPaths.length} 个缺失项为删除`}`);
    }
    if (updateOut) sections.push(`【自动更新】\n${updateOut}`);
    if (unversionedPaths.length) {
      sections.push(`【自动加入版本控制】\n${addOut || `已加入 ${unversionedPaths.length} 项`}`);
    }
    sections.push(`【提交】\n${res.output}`);
    const combined: CommitResult = { ...res, output: sections.join("\n\n") };
    const nextHistory = [
      commitMessage,
      ...history.value.filter((m) => m !== commitMessage),
    ].slice(0, 8);
    localStorage.setItem("colasvn.commitMessages", JSON.stringify(nextHistory));
    history.value = nextHistory;
    const noticeParts: string[] = [];
    if (missingPaths.length) noticeParts.push(`已先把 ${missingPaths.length} 个缺失项标记为删除`);
    noticeParts.push(updateOut ? "已自动更新工作副本" : "工作副本已是最新");
    if (unversionedPaths.length) noticeParts.push(`自动加入 ${unversionedPaths.length} 项版本控制`);
    updateNotice.value = `${noticeParts.join("、")}，并完成提交。`;
    result.value = combined;
    emit("committed", combined);
  } catch (e) {
    errorText.value =
      phase.value === "update"
        ? `${missingMarked ? "缺失项已先标记为删除；" : ""}自动更新失败，已取消提交：${e}`
        : phase.value === "delete"
          ? `自动标记删除失败，已取消提交：${e}`
          : phase.value === "add"
            ? `自动加入版本控制失败，已取消提交：${e}`
            : String(e);
    if (phase.value === "add" || phase.value === "delete" || phase.value === "update") {
      try {
        const refreshedAfterError = await api.status(props.root, props.scope || null, false);
        liveEntries.value = refreshedAfterError.entries;
        selected.value = newSelectedPaths(refreshedAfterError.entries);
      } catch {
        /* ignore refresh error */
      }
    }
  } finally {
    busy.value = false;
    phase.value = "";
  }
}

const STATUS_ICON_PATHS: Record<string, string> = {
  modified: '<path d="M4 20h4l10.5-10.5-4-4L4 16v4z"/><path d="M14.5 5.5l4 4"/>',
  added: '<circle cx="12" cy="12" r="9"/><path d="M12 8v8M8 12h8"/>',
  deleted: '<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 13h10l1-13"/><path d="M10 11v5M14 11v5"/>',
  replaced: '<path d="M4 8h15l-3.5-3.5"/><path d="M20 16H5l3.5 3.5"/>',
  conflicted: '<path d="M12 3l10 18H2L12 3z"/><path d="M12 9v5"/><circle cx="12" cy="17.5" r=".8" fill="currentColor" stroke="none"/>',
  unversioned: '<rect x="4" y="4" width="16" height="16" rx="2" stroke-dasharray="3 3"/><path d="M9.8 9.5a2.3 2.3 0 1 1 3.6 1.9c-.8.5-1.4 1-1.4 2"/><circle cx="12" cy="17" r=".8" fill="currentColor" stroke="none"/>',
  missing: '<path d="M12 3l10 18H2L12 3z"/><path d="M9.5 9.5l5 5M14.5 9.5l-5 5"/>',
  ignored: '<circle cx="12" cy="12" r="9"/><path d="M6 6l12 12"/>',
  normal: '<path d="M4 6h16v12H4z"/><path d="M8 10h8M8 14h5"/>',
  external: '<path d="M14 4h6v6"/><path d="M20 4l-9 9"/><path d="M18 14v5H5V6h5"/>',
  other: '<circle cx="12" cy="12" r="9"/><path d="M8 12h8"/>',
};

function statusIcon(kind: StatusEntry["kind"]) {
  return STATUS_ICON_PATHS[kindKey(kind)] || STATUS_ICON_PATHS.other;
}

function formatKind(e: StatusEntry) {
  return kindLabel(e.kind);
}

function openCompareEntry(e: StatusEntry) {
  if (busy.value) return;
  if (e.treeConflicted) {
    openConflictDir(e);
    return;
  }
  const k = kindKey(e.kind);
  if (e.conflicted || k === "conflicted") {
    void api.openMergeWindow(e.path);
    return;
  }
  if (["modified", "added", "deleted", "replaced", "unversioned", "missing"].includes(k)) {
    void api.openCompareWindow(e.path);
  }
}

/* ---------------- TAPD 关联 ---------------- */
const tapdCfg = ref<TapdConfig | null>(null);
const tapdOpen = ref(false);
const tapdTab = ref<"todo" | "story" | "bug">("todo");
const tapdQuery = ref("");
const tapdLoading = ref(false);
const tapdError = ref("");
const tapdItems = ref<TapdItem[]>([]);
const tapdPicked = ref<Map<string, TapdItem>>(new Map());
const tapdPickedList = computed(() => [...tapdPicked.value.values()]);
const tapdNotice = ref("");
/** 只有设置里填过 TAPD 个人访问令牌，提交窗口才显示「TAPD 关联」按钮。 */
const tapdEnabled = computed(() => Boolean(tapdCfg.value?.token.trim()));
let tapdSearchTimer: number | null = null;

async function loadTapdConfig() {
  try {
    tapdCfg.value = await api.tapdGetConfig();
  } catch {
    tapdCfg.value = null;
  }
}

function tapdKey(item: TapdItem) {
  return `${item.kind}:${item.id}`;
}

function tapdKindLabel(item: TapdItem) {
  return item.kind === "bug" ? "缺陷" : "需求";
}

function tapdMarker(item: TapdItem) {
  return item.kind === "bug" ? "--bug" : "--story";
}

function isTapdPicked(item: TapdItem) {
  return tapdPicked.value.has(tapdKey(item));
}

function toggleTapdPick(item: TapdItem) {
  const next = new Map(tapdPicked.value);
  const key = tapdKey(item);
  if (next.has(key)) next.delete(key);
  else next.set(key, item);
  tapdPicked.value = next;
}

async function loadTapdItems() {
  const cfg = tapdCfg.value;
  if (!cfg || !cfg.token.trim() || !cfg.workspace_id.trim()) return;
  tapdLoading.value = true;
  tapdError.value = "";
  try {
    if (tapdTab.value === "todo") {
      tapdItems.value = await api.tapdMyItems(cfg.workspace_id, cfg.username || "");
    } else {
      tapdItems.value = await api.tapdSearchItems(
        cfg.workspace_id,
        cfg.username || "",
        tapdTab.value,
        tapdQuery.value.trim(),
      );
    }
  } catch (e) {
    tapdItems.value = [];
    tapdError.value = String(e);
  } finally {
    tapdLoading.value = false;
  }
}

async function openTapdPicker() {
  if (busy.value) return;
  tapdNotice.value = "";
  try {
    tapdCfg.value = await api.tapdGetConfig();
  } catch (e) {
    tapdNotice.value = `读取 TAPD 配置失败：${e}`;
    return;
  }
  const cfg = tapdCfg.value;
  if (!cfg || !cfg.token.trim() || !cfg.workspace_id.trim()) {
    tapdNotice.value = "请先在「设置 → TAPD 集成」里填写个人访问令牌并选择项目";
    return;
  }
  tapdOpen.value = true;
  tapdTab.value = "todo";
  tapdQuery.value = "";
  tapdItems.value = [];
  tapdPicked.value = new Map();
  await loadTapdItems();
}

function closeTapdPicker() {
  tapdOpen.value = false;
  tapdError.value = "";
}

function switchTapdTab(tab: "todo" | "story" | "bug") {
  if (tapdTab.value === tab) return;
  tapdTab.value = tab;
  tapdQuery.value = "";
  tapdItems.value = [];
  void loadTapdItems();
}

function onTapdQueryInput() {
  if (tapdSearchTimer !== null) window.clearTimeout(tapdSearchTimer);
  tapdSearchTimer = window.setTimeout(() => {
    tapdSearchTimer = null;
    void loadTapdItems();
  }, 350);
}

function insertTapdLinks() {
  const picked = tapdPickedList.value;
  if (!picked.length) return;
  const user = (tapdCfg.value?.username || "").trim();
  const blocks: string[] = [];
  for (const item of picked) {
    const lines: string[] = [];
    if (!message.value.includes(item.id)) {
      lines.push(`【${tapdKindLabel(item)} ${item.id}】${item.title}`);
    }
    if (!message.value.includes(`${tapdMarker(item)}=${item.id}`)) {
      lines.push(user ? `${tapdMarker(item)}=${item.id} --user=${user}` : `${tapdMarker(item)}=${item.id}`);
    }
    if (lines.length) blocks.push(lines.join("\n"));
  }
  if (!blocks.length) {
    tapdNotice.value = "所选单据已经在提交说明里了";
  } else {
    // 第一张单直接接在现有内容（如【测试】前缀）后面，不另起一行；多选时其余单据各占一行
    const base = message.value.replace(/\s+$/, "");
    message.value = `${base}${blocks.join("\n")}`;
    tapdNotice.value = `已写入 ${picked.length} 条 TAPD 关联`;
    void nextTick(() => {
      const el = commitMsgEl.value;
      if (el) el.scrollTop = el.scrollHeight;
    });
  }
  tapdOpen.value = false;
}
</script>

<template>
  <div class="modal-mask" :class="{ standalone }" @mousedown.self="emit('close')">
    <section class="commit-dialog" :class="{ 'has-conflicts': conflicts.length > 0 }" @keydown.tab.prevent>
      <header class="dlg-head">
        <div>
          <span class="eyebrow">COMMIT</span>
          <h2>提交修改</h2>
          <div v-if="repoUrl" class="commit-to">
            <span>提交到</span>
            <code data-no-i18n :title="repoUrl">{{ repoUrl }}</code>
          </div>
          <p>{{ root }}</p>
        </div>
        <button class="icon-btn" @click="emit('close')">✕</button>
      </header>

      <div v-if="conflicts.length" class="block-banner">
        <div class="block-banner-head">
          <div>
            <b>有 {{ conflicts.length }} 个冲突未解决，提交已阻塞</b>
            <span v-if="contentConflicts.length">内容冲突：用它的 = 采用 SVN 上的版本（覆盖本地）；用我的 = 保留本地版本。两种方式都会清除冲突状态并自动备份原文件。</span>
            <span v-if="treeConflicts.length">树冲突（文件增删层面的冲突）：不能用「用它的 / 用我的」，请用树冲突专属的「采用 SVN 版本」或「保留本地」。</span>
          </div>
          <div class="conflict-batch-actions">
            <button type="button" class="conflict-btn theirs" :disabled="busy || Boolean(resolvingConflict)" title="内容冲突采用 SVN 上的版本；树冲突备份本地文件后还原并更新为服务端版本" @click="resolveAllConflicts('theirs-full')">全部采用 SVN 版本</button>
            <button type="button" class="conflict-btn mine" :disabled="busy || Boolean(resolvingConflict)" title="内容冲突保留本地版本；树冲突只清除冲突标记、保留当前工作副本状态" @click="resolveAllConflicts('mine-full')">全部保留本地</button>
          </div>
        </div>
        <div v-if="treeConflicts.length" class="conflict-list">
          <div class="conflict-group-title">树冲突 · {{ treeConflicts.length }} 项 <small>按文件 / 目录增删冲突处理</small></div>
          <div v-for="c in treeConflicts" :key="c.path" class="conflict-item tree">
            <div class="conflict-main">
              <code :title="c.relPath">{{ c.relPath }}</code>
              <small class="conflict-desc">{{ treeConflictDesc(c) }}</small>
              <small v-if="treeInfos[c.path]" class="conflict-sub">
                采用 SVN 版本：{{ treeInfos[c.path].acceptIncomingNote }}　保留本地：{{ treeInfos[c.path].keepLocalNote }}
              </small>
            </div>
            <div class="conflict-item-actions">
              <button type="button" class="conflict-btn theirs" :disabled="busy || Boolean(resolvingConflict)" title="备份本地文件，然后还原并更新为服务端版本" @click.stop="resolveTreeConflictEntry(c, 'theirs')">{{ resolvingConflict === c.path ? "处理中…" : "采用 SVN 版本" }}</button>
              <button type="button" class="conflict-btn mine" :disabled="busy || Boolean(resolvingConflict)" title="保留当前工作副本状态，只清除冲突标记" @click.stop="resolveTreeConflictEntry(c, 'working')">保留本地</button>
              <button type="button" class="conflict-btn merge" :disabled="busy || Boolean(resolvingConflict)" title="在资源管理器中打开冲突文件所在目录" @click.stop="openConflictDir(c)">打开所在目录</button>
            </div>
          </div>
        </div>
        <div v-if="contentConflicts.length" class="conflict-list">
          <div v-if="treeConflicts.length" class="conflict-group-title">内容冲突 · {{ contentConflicts.length }} 项 <small>文本 / 二进制 / 属性冲突</small></div>
          <div v-for="c in contentConflicts" :key="c.path" class="conflict-item">
            <code :title="c.relPath">{{ c.relPath }}</code>
            <div class="conflict-item-actions">
              <button type="button" class="conflict-btn theirs" :disabled="busy || Boolean(resolvingConflict)" @click.stop="resolveConflictEntry(c, 'theirs-full')">用它的（SVN 上的）</button>
              <button type="button" class="conflict-btn mine" :disabled="busy || Boolean(resolvingConflict)" @click.stop="resolveConflictEntry(c, 'mine-full')">用我的</button>
              <button type="button" class="conflict-btn merge" :disabled="busy || Boolean(resolvingConflict)" @click.stop="openCompareEntry(c)">打开合并…</button>
            </div>
          </div>
        </div>
      </div>
      <div v-if="conflictNotice" class="conflict-notice">{{ conflictNotice }}</div>
      <div v-if="deleteNotice" class="conflict-notice">{{ deleteNotice }}</div>
      <div v-if="errorText" class="error-box banner-error">{{ errorText }}</div>

      <div v-if="result" class="success-box">
        <div class="success-head">
          <b>提交完成{{ result.revision ? ` · r${result.revision}` : "" }}</b>
          <small v-if="updateNotice" class="success-note">{{ updateNotice }}</small>
        </div>
        <pre class="success-log" tabindex="0" data-no-i18n>{{ result.output }}</pre>
        <div class="success-foot">
          <button class="btn primary" @click="emit('close')">{{ tr("确定", "OK") }}</button>
        </div>
      </div>

      <template v-else>
        <div class="commit-grid">
          <div class="commit-files">
            <div class="files-head">
              <label class="chk"><input type="checkbox" :checked="allSelected" :disabled="busy || !eligible.length" @change="toggleAll" /> 本次要提交的 {{ selectedEntries.length }} 项</label>
              <div class="files-head-right">
                <button
                  v-if="hiddenRules.length || autoIgnoredEntries.length"
                  type="button"
                  class="hidden-toggle"
                  :class="{ open: hiddenOpen }"
                  @click="hiddenOpen = !hiddenOpen"
                >
                  已屏蔽 {{ hiddenEntries.length }} 项 {{ hiddenOpen ? "▾" : "▸" }}
                </button>
                <span v-if="nonEligible.length">{{ nonEligible.length }} 项不纳入</span>
              </div>
            </div>
            <div v-if="selectedDeleteEntries.length" class="delete-scope-hint">
              删除范围保护：只处理已勾选的 {{ selectedDeleteEntries.length }} 个删除项；单个文件只删该文件，文件夹只删该文件夹及其子文件夹/文件，不会提交未勾选的修改。
            </div>
            <div v-if="hiddenOpen && (hiddenRules.length || autoIgnoredEntries.length)" class="hidden-panel">
              <div class="hidden-panel-title">
                <span>提交屏蔽清单 <small>本机屏蔽规则 + SVN 忽略规则（svn:ignore / global-ignores）</small></span>
                <button type="button" class="link-btn" @click="hiddenOpen = false">收起</button>
              </div>
              <div v-for="(r, i) in hiddenRules" :key="`${r.folder}-${r.path}`" class="hidden-rule">
                <span class="hidden-rule-path">
                  <code>{{ r.path }}{{ r.folder ? "/" : "" }}</code>
                  <em>{{ r.folder ? "文件夹（本机屏蔽）" : "文件（本机屏蔽）" }}</em>
                </span>
                <button type="button" class="mini-btn" @click="restoreHiddenRule(i)">恢复</button>
              </div>
              <div v-for="e in autoIgnoredEntries" :key="`auto-${e.path}`" class="hidden-rule">
                <span class="hidden-rule-path">
                  <code :title="e.path">{{ e.relPath }}</code>
                  <em>SVN 忽略规则</em>
                </span>
                <span class="hidden-auto-tag">自动屏蔽</span>
              </div>
            </div>
            <div class="files-list" @contextmenu.prevent>
              <label
                v-for="e in eligible"
                :key="e.path"
                class="file-row"
                :class="{ conflict: e.conflicted, 'unversioned-row': isUnversioned(e), 'missing-row': isMissing(e) }"
                @contextmenu.prevent.stop="openRowMenu($event, e)"
                @dblclick.prevent.stop="openCompareEntry(e)"
              >
                <input type="checkbox" :checked="selected.has(e.path)" :disabled="busy || e.conflicted" @change="toggle(e.path, ($event.target as HTMLInputElement).checked)" />
                <span class="st-cell" :class="kindKey(e.kind)">
                  <span class="st-ico" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" v-html="statusIcon(e.kind)"></svg></span>
                  <span class="st">{{ formatKind(e) }}</span>
                </span>
                <span class="path" :title="e.path">{{ e.relPath }}</span>
                <small v-if="isUnversioned(e)" class="row-hint">勾选后提交时自动加入版本控制</small>
                <small v-else-if="isMissing(e)" class="row-hint">{{ isDirectoryEntry(e) ? "文件夹已不在磁盘，勾选后只删除该文件夹及其子内容" : "文件已不在磁盘，勾选后只删除该文件" }}</small>
                <small v-else-if="kindKey(e.kind) === 'normal'" class="row-hint">SVN 属性变更（如 svn:ignore 等排除规则），勾选后提交属性修改</small>
              </label>
              <div
                v-for="e in nonEligible"
                :key="e.path"
                class="file-row muted"
                :class="{ conflict: e.conflicted }"
                @contextmenu.prevent.stop="openRowMenu($event, e)"
                @dblclick.prevent.stop="openCompareEntry(e)"
              >
                <input type="checkbox" disabled />
                <span class="st-cell" :class="kindKey(e.kind)">
                  <span class="st-ico" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" v-html="statusIcon(e.kind)"></svg></span>
                  <span class="st">{{ formatKind(e) }}</span>
                </span>
                <span class="path" :title="e.path">{{ e.relPath }}</span>
                <small v-if="kindKey(e.kind) === 'conflicted'">{{ e.treeConflicted ? treeConflictDesc(e) : "需先解决冲突" }}</small>
                <small v-else>不纳入提交</small>
                <div v-if="kindKey(e.kind) === 'conflicted' || e.conflicted" class="conflict-row-actions" @click.stop>
                  <template v-if="e.treeConflicted">
                    <button type="button" class="conflict-btn theirs" :disabled="busy || Boolean(resolvingConflict)" title="备份本地文件，然后还原并更新为服务端版本" @click.stop="resolveTreeConflictEntry(e, 'theirs')">
                      {{ resolvingConflict === e.path ? "处理中…" : "采用 SVN 版本" }}
                    </button>
                    <button type="button" class="conflict-btn mine" :disabled="busy || Boolean(resolvingConflict)" title="保留当前工作副本状态，只清除冲突标记" @click.stop="resolveTreeConflictEntry(e, 'working')">保留本地</button>
                    <button type="button" class="conflict-btn merge" :disabled="busy || Boolean(resolvingConflict)" title="在资源管理器中打开所在目录" @click.stop="openConflictDir(e)">打开所在目录</button>
                  </template>
                  <template v-else>
                    <button type="button" class="conflict-btn theirs" :disabled="busy || Boolean(resolvingConflict)" @click.stop="resolveConflictEntry(e, 'theirs-full')">
                      {{ resolvingConflict === e.path ? "处理中…" : "用它的（SVN 上的）" }}
                    </button>
                    <button type="button" class="conflict-btn mine" :disabled="busy || Boolean(resolvingConflict)" @click.stop="resolveConflictEntry(e, 'mine-full')">用我的</button>
                    <button type="button" class="conflict-btn merge" :disabled="busy || Boolean(resolvingConflict)" @click.stop="openCompareEntry(e)">打开合并…</button>
                  </template>
                </div>
              </div>
              <div v-if="!eligible.length && !nonEligible.length" class="empty-line">
                {{ hiddenEntries.length ? "当前变更已被屏蔽，可在上方「已屏蔽」中恢复。" : "没有需要提交的本地变更。" }}
              </div>
            </div>
          </div>

          <div class="commit-message">
            <div class="commit-tabs" role="tablist" aria-label="提交分类">
              <button
                v-for="tab in commitTabs"
                :key="tab"
                type="button"
                role="tab"
                class="commit-tab"
                :class="{ active: activeTab === tab }"
                :aria-selected="activeTab === tab"
                @click="selectTab(tab)"
              >
                {{ `【${tab}】` }}
              </button>
            </div>
            <div class="commit-msg-head">
              <label for="commit-msg">提交说明 <small>必填</small></label>
              <button v-if="tapdEnabled" type="button" class="tapd-link" :disabled="busy" title="从 TAPD 选择需求 / 缺陷并写入提交说明" @click="openTapdPicker">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/></svg>
                TAPD 关联
              </button>
            </div>
            <div v-if="tapdNotice" class="tapd-notice">{{ tapdNotice }}</div>
            <textarea id="commit-msg" ref="commitMsgEl" v-model="message" :disabled="busy" rows="4" placeholder="说明这次提交改了什么，以及为什么。" @keydown.ctrl.enter.prevent="submit" @keydown.meta.enter.prevent="submit"></textarea>
            <div v-if="history.length" class="history">
              <span>历史消息</span>
              <button v-for="(m, i) in history" :key="i" class="hist-item" :disabled="busy" @click="useHistoryMessage(m)" :title="m">{{ m.split('\n')[0].slice(0, 42) }}</button>
            </div>
            <div v-if="errorText && !conflicts.length" class="error-box">{{ errorText }}</div>
            <div class="commit-foot">
              <span class="hint">
                <template v-if="phase === 'delete'">① 正在把缺失项标记为 SVN 删除…</template>
                <template v-else-if="phase === 'update'">② 正在先自动更新工作副本…</template>
                <template v-else-if="phase === 'add'">③ 正在把未受控项加入版本控制…</template>
                <template v-else-if="phase === 'commit'">④ 正在提交…</template>
                <template v-else>提交前自动更新 · 未受控项自动加入 · 点「缺失」可勾选删除 · 右键可屏蔽/删除 · Ctrl / Cmd + Enter 提交</template>
              </span>
              <div>
                <button class="btn" :disabled="busy" @click="emit('close')">取消</button>
                <button class="btn primary" :disabled="!canSubmit" @click="submit">
                  {{ busy ? (phase === "delete" ? "标记删除中…" : phase === "update" ? "更新中…" : phase === "add" ? "加入中…" : "提交中…") : `提交 ${selectedEntries.length} 项…` }}
                </button>
              </div>
            </div>
          </div>
        </div>
      </template>
    </section>
    <div
      v-if="rowMenu"
      class="row-menu"
      :style="{ left: `${rowMenu.x}px`, top: `${rowMenu.y}px` }"
      @click.stop
      @contextmenu.prevent
    >
      <template v-if="rowMenu.entry.conflicted && rowMenu.entry.treeConflicted">
        <button type="button" class="row-menu-btn conflict-menu-btn theirs" :disabled="busy || Boolean(resolvingConflict)" @click="resolveTreeConflictEntry(rowMenu.entry, 'theirs')">
          <span>采用 SVN 版本</span>
          <code>备份本地文件 → 还原 → 更新为服务端版本</code>
        </button>
        <button type="button" class="row-menu-btn conflict-menu-btn mine" :disabled="busy || Boolean(resolvingConflict)" @click="resolveTreeConflictEntry(rowMenu.entry, 'working')">
          <span>保留本地</span>
          <code>保留当前工作副本状态，只清除冲突标记</code>
        </button>
        <button type="button" class="row-menu-btn" :disabled="busy || Boolean(resolvingConflict)" @click="closeRowMenu(); openConflictDir(rowMenu.entry)">
          <span>打开所在目录</span>
          <code>{{ rowMenu.entry.dir || "资源管理器" }}</code>
        </button>
        <div class="row-menu-sep"></div>
      </template>
      <template v-else-if="rowMenu.entry.conflicted">
        <button type="button" class="row-menu-btn conflict-menu-btn theirs" :disabled="busy || Boolean(resolvingConflict)" @click="resolveConflictEntry(rowMenu.entry, 'theirs-full')">
          <span>用它的（SVN 上的）</span>
          <code>采用仓库版本并清除冲突</code>
        </button>
        <button type="button" class="row-menu-btn conflict-menu-btn mine" :disabled="busy || Boolean(resolvingConflict)" @click="resolveConflictEntry(rowMenu.entry, 'mine-full')">
          <span>用我的</span>
          <code>保留本地版本并清除冲突</code>
        </button>
        <button type="button" class="row-menu-btn" :disabled="busy || Boolean(resolvingConflict)" @click="closeRowMenu(); openCompareEntry(rowMenu.entry)">
          <span>打开冲突合并…</span>
          <code>逐块 3-Way 合并</code>
        </button>
        <button type="button" class="row-menu-btn" :disabled="busy || Boolean(resolvingConflict)" @click="manualResolveEntry(rowMenu.entry)">
          <span>标记为解决（保留当前内容）</span>
          <code>不再替换文件，仅清除冲突状态</code>
        </button>
        <div class="row-menu-sep"></div>
      </template>
      <button v-if="isUnversioned(rowMenu.entry)" type="button" class="row-menu-btn danger" :disabled="busy || deletingRow" @click="askDeleteRow()">
        <span>删除{{ rowMenu.isFolder ? "此文件夹" : "此文件" }}（从磁盘）…</span>
        <code>{{ rowMenu.entry.relPath }}</code>
      </button>
      <div v-if="isUnversioned(rowMenu.entry)" class="row-menu-tip">未受控项：永久删除本地磁盘文件，不会提交到 SVN</div>
      <button type="button" class="row-menu-btn" @click="hideFromRow()">
        <span>屏蔽{{ rowMenu.isFolder ? "此文件夹" : "此文件" }}</span>
        <code>{{ rowMenu.entry.relPath }}</code>
      </button>
      <button v-if="rowMenu.parentDir" type="button" class="row-menu-btn" @click="hideFromRow(rowMenu.parentDir)">
        <span>屏蔽所在文件夹</span>
        <code>{{ rowMenu.parentDir }}/</code>
      </button>
      <div class="row-menu-tip">屏蔽后该路径及其下全部文件不再出现在提交列表</div>
    </div>

    <div v-if="pendingDelete" class="del-confirm-mask" @mousedown.self="deletingRow || (pendingDelete = null)">
      <div class="del-confirm" role="alertdialog" aria-modal="true">
        <b>永久删除{{ pendingDelete.isFolder ? "未受控文件夹" : "未受控文件" }}？</b>
        <p>
          将从磁盘永久删除「<code>{{ pendingDelete.entry.relPath }}</code>」。
          <template v-if="pendingDelete.isFolder">该文件夹及其下全部内容会一起删除。</template>
          此文件未纳入 SVN 版本控制，删除只影响本地磁盘、不会提交到 SVN，且不可恢复。
        </p>
        <div class="del-confirm-foot">
          <button type="button" class="btn" :disabled="deletingRow" @click="pendingDelete = null">取消</button>
          <button type="button" class="btn danger-btn" :disabled="deletingRow" @click="confirmDeleteRow">
            {{ deletingRow ? "删除中…" : "永久删除" }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="tapdOpen" class="tapd-mask" @mousedown.self="closeTapdPicker">
      <section class="tapd-picker" role="dialog" aria-modal="true" aria-label="关联 TAPD 单据">
        <header class="tp-head">
          <div>
            <b>关联 TAPD 单据</b>
            <small>{{ tapdCfg?.workspace_name || tapdCfg?.workspace_id }}<template v-if="tapdCfg?.username"> · {{ tapdCfg.username }}</template></small>
          </div>
          <button type="button" class="icon-btn" title="关闭" @click="closeTapdPicker">✕</button>
        </header>
        <div class="tp-tabs">
          <button type="button" class="tp-tab" :class="{ active: tapdTab === 'todo' }" @click="switchTapdTab('todo')">我的待办</button>
          <button type="button" class="tp-tab" :class="{ active: tapdTab === 'story' }" @click="switchTapdTab('story')">需求</button>
          <button type="button" class="tp-tab" :class="{ active: tapdTab === 'bug' }" @click="switchTapdTab('bug')">缺陷</button>
        </div>
        <input
          v-if="tapdTab !== 'todo'"
          v-model="tapdQuery"
          class="tp-search"
          type="text"
          :placeholder="tapdTab === 'bug' ? '按缺陷标题或编号搜索，留空显示全部我处理的缺陷' : '按需求名称或编号搜索，留空显示全部我负责的需求'"
          @input="onTapdQueryInput"
        />
        <div v-else class="tp-tip">待办需求 + 我处理的缺陷；切到「需求 / 缺陷」可按名称或编号搜索。</div>
        <div class="tp-list">
          <div v-if="tapdLoading" class="tp-empty">加载中…</div>
          <div v-else-if="tapdError" class="tp-error">{{ tapdError }}</div>
          <div v-else-if="!tapdItems.length" class="tp-empty">没有找到单据</div>
          <template v-else>
            <label v-for="item in tapdItems" :key="tapdKey(item)" class="tp-row" :class="{ picked: isTapdPicked(item) }">
              <input type="checkbox" :checked="isTapdPicked(item)" @change="toggleTapdPick(item)" />
              <span class="tp-kind" :class="item.kind">{{ tapdKindLabel(item) }}</span>
              <span class="tp-id">{{ item.id }}</span>
              <span class="tp-title" :title="item.title">{{ item.title }}</span>
              <em v-if="item.status" class="tp-status">{{ item.status }}</em>
            </label>
          </template>
        </div>
        <footer class="tp-foot">
          <span>已选 {{ tapdPickedList.length }} 项 · 写入提交说明时带上编号、名称和 --story / --bug 标记</span>
          <div>
            <button type="button" class="btn" @click="closeTapdPicker">取消</button>
            <button type="button" class="btn primary" :disabled="!tapdPickedList.length" @click="insertTapdLinks">插入到提交说明</button>
          </div>
        </footer>
      </section>
    </div>
  </div>
</template>

<style scoped>
.modal-mask{position:fixed;inset:0;background:rgba(12,18,15,.55);display:grid;place-items:center;z-index:85;padding:22px}
.commit-dialog{width:min(980px,100%);max-height:min(760px,100%);overflow:auto;background:var(--surface);border:1px solid var(--line-strong);box-shadow:0 30px 80px rgba(0,0,0,.35);color:var(--ink);display:flex;flex-direction:column;
  --st-modified:#2563eb;--st-added:#15803d;--st-deleted:#991b1b;--st-replaced:#0ea5e9;--st-conflicted:#ff0000;--st-unversioned:#475569;--st-missing:#9f1239;--st-ignored:#6b7280;--st-normal:#7c3aed;--st-external:#0e7490;--st-other:#475569}
:global(body[data-theme="dark"]) .commit-dialog{--st-modified:#60a5fa;--st-added:#4ade80;--st-deleted:#f87171;--st-replaced:#38bdf8;--st-conflicted:#ff3b3b;--st-unversioned:#94a3b8;--st-missing:#fb7185;--st-ignored:#9ca3af;--st-normal:#a78bfa;--st-external:#22d3ee;--st-other:#94a3b8}
.dlg-head{display:flex;justify-content:space-between;align-items:flex-start;padding:18px 22px 14px;border-bottom:1px solid var(--line);flex:none}
.eyebrow{font-size:10px;letter-spacing:.14em;color:var(--accent-ink);font-weight:700}
.dlg-head h2{font-size:26px;line-height:1.15;margin-top:3px;font-family:var(--display);letter-spacing:-.01em}
.dlg-head p{font-size:12.5px;color:var(--ink-muted);margin-top:5px;font-family:var(--mono);word-break:break-all}
.commit-to{display:flex;align-items:baseline;gap:7px;margin-top:8px;font-size:12.5px;color:var(--ink-soft)}
.commit-to span{font-weight:700;color:var(--accent-ink);white-space:nowrap}
.commit-to code{font-family:var(--mono);font-size:12px;color:var(--ink);word-break:break-all}
.block-banner{margin:12px 22px 0;padding:10px 12px;background:var(--danger-bg);border-left:3px solid var(--danger);color:var(--danger-ink);font-size:13px;display:flex;flex-direction:column;gap:3px;flex:none}
.block-banner ul{margin:4px 0 0 18px;padding:0}
.block-banner code{font-family:var(--mono);font-size:11.5px}
.success-box{margin:18px 22px;padding:16px;background:var(--ok-bg);border-left:3px solid var(--ok);color:var(--ok-ink);display:flex;flex-direction:column;gap:10px;font-size:13.5px;flex:1;min-height:0;overflow:hidden}
.success-head{display:flex;flex-direction:column;gap:3px;flex:none}
.success-note{font-size:11px;color:var(--ink-soft);opacity:.9}
.success-log{flex:1 1 auto;min-height:0;overflow-y:auto;overscroll-behavior:contain;scrollbar-gutter:stable;font-family:var(--mono);font-size:11.5px;line-height:1.55;white-space:pre-wrap;word-break:break-word;margin:0;padding:10px 12px;color:var(--ink-soft);background:rgba(255,255,255,.5);border:1px solid var(--line);border-radius:3px;scrollbar-width:auto;scrollbar-color:var(--line-strong) transparent}
:global(body[data-theme="dark"]) .success-log{background:rgba(0,0,0,.22)}
.success-log:focus-visible{outline:2px solid var(--accent);outline-offset:1px}
.success-log::-webkit-scrollbar{width:12px;height:12px}
.success-log::-webkit-scrollbar-track{background:transparent}
.success-log::-webkit-scrollbar-thumb{background:var(--line-strong);border-radius:6px;border:3px solid transparent;background-clip:padding-box}
.success-log::-webkit-scrollbar-thumb:hover{background:var(--ink-muted);border:3px solid transparent;background-clip:padding-box}
.success-foot{flex:none;display:flex;justify-content:flex-end;align-items:center;gap:8px;padding-top:10px;border-top:1px solid var(--line)}
.commit-grid{display:grid;grid-template-columns:1.05fr 1fr;gap:0;min-height:0;flex:1}
.commit-files{border-right:1px solid var(--line);display:flex;flex-direction:column;min-height:340px}
.files-head{min-height:42px;display:flex;justify-content:space-between;align-items:center;padding:0 20px;background:var(--surface-raised);border-bottom:1px solid var(--line);font-size:13px;font-weight:600;flex:none}
.files-head-right{display:flex;align-items:center;gap:10px;font-weight:400}
.files-head-right span{color:var(--ink-muted);font-size:12px}
.delete-scope-hint{flex:none;padding:8px 20px;border-bottom:1px solid var(--line);background:rgba(153,27,27,.06);color:var(--st-deleted);font-size:12px;line-height:1.45}
.hidden-toggle{border:0;background:transparent;color:var(--accent-ink);font-size:12px;font-weight:600;cursor:pointer;padding:2px 4px}
.hidden-toggle:hover{text-decoration:underline}
.hidden-panel{border-bottom:1px solid var(--line);background:var(--surface-sunken);padding:8px 16px 8px 20px;font-size:12px;max-height:150px;overflow:auto;flex:none}
.hidden-panel-title{display:flex;justify-content:space-between;align-items:center;color:var(--ink-soft);font-weight:600;margin-bottom:4px}
.hidden-panel-title small{font-weight:400;color:var(--ink-muted);margin-left:6px}
.hidden-rule{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:4px 0;border-top:1px dashed var(--line)}
.hidden-rule-path{display:flex;align-items:baseline;gap:8px;min-width:0}
.hidden-rule-path code{font-family:var(--mono);font-size:11.5px;color:var(--ink);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.hidden-rule-path em{font-style:normal;font-size:10.5px;color:var(--ink-muted);white-space:nowrap}
.hidden-auto-tag{font-size:10.5px;color:var(--ink-muted);white-space:nowrap;padding:2px 7px;border-radius:999px;background:var(--surface);border:1px solid var(--line)}
.mini-btn{border:1px solid var(--line-strong);background:var(--surface);color:var(--ink-soft);border-radius:3px;font-size:11px;height:24px;padding:0 8px;cursor:pointer;white-space:nowrap}
.mini-btn:hover{border-color:var(--accent-line);color:var(--accent-ink)}
.link-btn{border:0;background:transparent;color:var(--accent-ink);font-size:11.5px;font-weight:600;padding:0;cursor:pointer}
.link-btn:hover{text-decoration:underline}
.chk{display:flex;align-items:center;gap:7px;color:var(--ink-soft)}
.chk input[type="checkbox"]{width:15px;height:15px;accent-color:var(--accent);cursor:pointer}
.files-head span{color:var(--ink-muted);font-size:12px}
.files-list{overflow:auto;flex:1;max-height:430px;padding:4px 0}
.file-row{display:grid;grid-template-columns:22px 124px 1fr;gap:10px;align-items:center;padding:9px 20px;font-size:13.5px;cursor:pointer}
.file-row input[type="checkbox"]{width:15px;height:15px;accent-color:var(--accent);cursor:pointer}
.file-row:hover{background:var(--surface-raised)}
.file-row.muted{cursor:default}
.file-row.conflict{background:var(--danger-bg)}
.st-cell{display:inline-flex;align-items:center;gap:7px;min-width:0;font-weight:700;font-size:12.5px;color:var(--st-other);white-space:nowrap}
.st-ico{width:17px;height:17px;flex:none;display:inline-grid;place-items:center}
.st-ico svg{width:17px;height:17px;display:block}
.st-cell.modified{color:var(--st-modified)}
.st-cell.added{color:var(--st-added)}
.st-cell.deleted{color:var(--st-deleted)}
.st-cell.replaced{color:var(--st-replaced)}
.st-cell.conflicted{color:var(--st-conflicted)}
.st-cell.unversioned{color:var(--st-unversioned)}
.st-cell.missing{color:var(--st-missing)}
.st-cell.ignored{color:var(--st-ignored)}
.st-cell.normal{color:var(--st-normal)}
.st-cell.external{color:var(--st-external)}
.file-row.muted .st-cell{opacity:.92}
.file-row .path{font-family:var(--mono);font-size:12.5px;color:var(--ink);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.file-row.muted .path{color:var(--ink-soft)}
.file-row small{grid-column:3;font-size:11.5px;color:var(--ink-muted);margin-top:-4px}
.file-row .row-hint{color:var(--ink-muted)}
.row-menu{position:fixed;z-index:9999;min-width:236px;max-width:300px;background:var(--surface);border:1px solid var(--line-strong);box-shadow:0 12px 30px rgba(15,23,20,.22);padding:4px;display:flex;flex-direction:column;gap:2px}
.row-menu-btn{display:flex;flex-direction:column;align-items:flex-start;gap:2px;width:100%;border:0;background:transparent;text-align:left;padding:6px 9px;font-size:12.5px;color:var(--ink);cursor:pointer;border-radius:3px}
.row-menu-btn:hover{background:var(--accent-soft);color:var(--accent-ink)}
.row-menu-btn code{font-family:var(--mono);font-size:10.5px;color:var(--ink-muted);max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.row-menu-btn:hover code{color:var(--accent-ink)}
.row-menu-tip{padding:5px 9px 4px;border-top:1px solid var(--line);font-size:10px;line-height:1.5;color:var(--ink-muted)}
.empty-line{padding:30px 20px;color:var(--ink-muted);font-size:13px}
.commit-message{padding:18px 22px;display:flex;flex-direction:column;gap:9px}
.commit-tabs{display:flex;align-items:flex-end;gap:4px;border-bottom:1px solid var(--line-strong);padding-bottom:0}
.commit-tab{position:relative;top:1px;height:32px;padding:0 11px;border:1px solid var(--line-strong);border-bottom:0;border-radius:3px 3px 0 0;background:var(--surface-raised);color:var(--ink-soft);font-size:12.5px;cursor:pointer;white-space:nowrap}
.commit-tab:hover{color:var(--ink);background:var(--surface)}
.commit-tab.active{background:var(--surface);color:var(--accent-ink);font-weight:700;box-shadow:inset 0 2px 0 var(--accent)}
.commit-message label{font-size:13px;font-weight:600;color:var(--ink-soft)}
.commit-message label small{font-weight:400;color:var(--ink-muted)}
textarea{width:100%;resize:vertical;padding:10px;font-size:14px;line-height:1.65;background:var(--surface);border:1px solid var(--line-strong);border-radius:3px;color:var(--ink);font-family:inherit}
textarea:focus{outline:2px solid var(--accent);outline-offset:1px}
.history{display:flex;flex-direction:column;gap:4px;font-size:11.5px;color:var(--ink-muted)}
.hist-item{border:0;background:var(--surface-raised);text-align:left;padding:5px 7px;font-size:11.5px;color:var(--ink-soft);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;cursor:pointer}
.hist-item:hover{background:var(--surface-sunken)}
.error-box{padding:10px 12px;background:var(--danger-bg);color:var(--danger-ink);font-size:12.5px;border-left:3px solid var(--danger);white-space:pre-wrap}
.commit-foot{margin-top:auto;display:flex;justify-content:space-between;align-items:center;gap:10px;padding-top:8px}
.commit-foot .hint{flex:1;min-width:0;font-size:11px;color:var(--ink-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.commit-foot>div{display:flex;gap:8px;flex:none;white-space:nowrap}
.btn{height:32px;padding:0 14px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:13px;white-space:nowrap}
.btn:hover{border-color:var(--ink-muted);color:var(--ink)}
.btn:disabled{opacity:.45;cursor:not-allowed}
.btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.modal-mask.standalone{position:static;inset:auto;background:transparent;padding:0;display:block;height:100vh}
.modal-mask.standalone .dlg-head .icon-btn{display:none}
.modal-mask.standalone .commit-dialog{width:100%;height:100vh;max-height:none;border:0;box-shadow:none;overflow:hidden}
.modal-mask.standalone .commit-grid{overflow:hidden;height:100%}
.modal-mask.standalone .commit-files{min-height:0}
.modal-mask.standalone .files-list{max-height:none}
.modal-mask.standalone .commit-message{overflow:auto}

/* Graphite & Cobalt modern commit dialog */
.modal-mask{background:rgba(15,23,42,.45);backdrop-filter:blur(3px);padding:20px}
.commit-dialog{width:min(1060px,100%);border-radius:14px;border:1px solid var(--line);box-shadow:var(--shadow-pop);background:var(--surface);color:var(--ink)}
.dlg-head{padding:20px 24px 14px;border-bottom:1px solid var(--line)}
.eyebrow{font-size:9.5px;letter-spacing:.14em;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:2px 7px;border-radius:999px;font-weight:750}
.dlg-head h2{font-family:var(--ui);font-size:22px;font-weight:750;margin-top:7px;letter-spacing:-.01em}
.dlg-head p{font-size:11.5px;color:var(--ink-muted);margin-top:4px}
.commit-to{margin-top:7px;font-size:12px;color:var(--ink-muted);background:var(--surface-raised);border:1px solid var(--line);border-radius:8px;padding:5px 9px;display:inline-flex;max-width:100%}
.commit-to span{color:var(--accent-ink);font-weight:650}
.commit-to code{font-size:11px;color:var(--ink-soft)}
.dlg-head .icon-btn{width:32px;height:32px;border-radius:8px;border:0;background:transparent;color:var(--ink-muted);font-size:14px}
.dlg-head .icon-btn:hover{background:var(--surface-sunken);color:var(--ink)}
.block-banner{margin:12px 24px 0;padding:12px 14px;border-radius:10px;border-left:0;border:1px solid var(--danger);background:var(--danger-bg);font-size:12.5px}
.success-box{margin:16px 24px 20px;padding:16px;border-radius:12px;border-left:0;border:1px solid var(--ok);background:var(--ok-bg)}
.success-head b{font-size:14px}
.success-log{border-radius:9px;border-color:var(--line);font-size:12px;padding:12px 14px}
.success-foot{border-top-color:var(--line);padding-top:12px}
.commit-files{border-right-color:var(--line)}
.files-head{min-height:46px;padding:0 24px;background:var(--surface-raised);font-size:12.5px;border-bottom-color:var(--line)}
.files-head span{font-size:11.5px;color:var(--ink-muted)}
.chk{font-size:12.5px;gap:8px}
.chk input[type="checkbox"],.file-row input[type="checkbox"]{accent-color:var(--accent)}
.delete-scope-hint{padding:9px 24px;font-size:12px;border-bottom-color:var(--line)}
.hidden-toggle{font-size:12px;color:var(--accent-ink)}
.hidden-panel{padding:10px 18px 10px 24px;border-bottom-color:var(--line);background:var(--surface-sunken)}
.mini-btn{height:27px;border-radius:7px;border-color:var(--line);font-size:11.5px}
.link-btn{font-size:12px;color:var(--accent-ink)}
.files-list{padding:6px 0;max-height:440px}
.file-row{padding:9px 24px;gap:10px;font-size:13px;grid-template-columns:22px 120px 1fr;transition:background .1s ease}
.file-row:hover{background:var(--surface-raised)}
.file-row.conflict{background:var(--danger-bg)}
.st-cell{gap:7px;font-size:12px;font-weight:650;padding:2px 8px 2px 5px;border-radius:999px;background:color-mix(in srgb,currentColor 10%,transparent);justify-self:start}
.st-ico{width:16px;height:16px}
.st-ico svg{width:16px;height:16px}
.file-row .path{font-size:12.5px;color:var(--ink)}
.file-row small{font-size:11.5px;color:var(--ink-muted);margin-top:-3px}
.row-menu{border-radius:12px;border-color:var(--line);box-shadow:var(--shadow-pop);padding:6px;min-width:256px}
.row-menu-btn{padding:8px 10px;border-radius:8px;font-size:12.5px}
.row-menu-btn code{font-size:10.5px}
.row-menu-tip{padding:7px 10px 5px;font-size:10.5px;border-top-color:var(--line)}
.empty-line{padding:40px 24px;color:var(--ink-muted);font-size:13px}
.commit-message{padding:18px 22px 20px;gap:10px;min-width:0;min-height:0}
.commit-tabs{display:flex;gap:6px;border-bottom:0;padding:0;flex-wrap:wrap}
.commit-tab{height:30px;padding:0 11px;border:1px solid var(--line);border-radius:999px;background:var(--surface);color:var(--ink-muted);font-size:12px;top:0}
.commit-tab:hover{background:var(--surface-raised);color:var(--ink)}
.commit-tab.active{background:var(--accent-soft);border-color:var(--accent-line);color:var(--accent-ink);font-weight:650;box-shadow:none}
.commit-message label{font-size:12.5px;font-weight:650;color:var(--ink-soft)}
.commit-message label small{font-weight:400;color:var(--ink-faint);margin-left:4px}
textarea{resize:vertical;padding:12px 13px;font-size:13.5px;line-height:1.7;border-radius:10px;border-color:var(--line);background:var(--surface);color:var(--ink);min-height:116px;flex:0 0 auto}
textarea:focus{outline:none;border-color:var(--accent);box-shadow:var(--focus-ring)}
.history{gap:5px;font-size:11.5px;flex:1 1 auto;min-height:0;max-height:none;overflow-y:auto;overscroll-behavior:contain;scrollbar-gutter:stable;padding-right:2px}
.history>span{flex:none}
.history::-webkit-scrollbar{width:10px}
.history::-webkit-scrollbar-track{background:transparent}
.history::-webkit-scrollbar-thumb{background:var(--line-strong);border-radius:6px;border:3px solid transparent;background-clip:padding-box}
.history::-webkit-scrollbar-thumb:hover{background:var(--ink-muted);border:3px solid transparent;background-clip:padding-box}
.commit-dialog.has-conflicts textarea{min-height:116px}
.commit-dialog.has-conflicts .history{max-height:none;min-height:0}
.hist-item{padding:6px 9px;border-radius:8px;background:var(--surface-raised);border:1px solid var(--line);font-size:11.5px;color:var(--ink-soft);flex:none}
.hist-item:hover{background:var(--accent-soft);border-color:var(--accent-line);color:var(--accent-ink)}
.error-box{padding:10px 12px;border-radius:9px;border-left:0;border:1px solid var(--danger);font-size:12px}
.commit-foot{padding-top:10px;gap:12px}
.commit-foot .hint{font-size:11px;color:var(--ink-faint);line-height:1.5}
.commit-foot>div{gap:8px}
.btn{height:34px;padding:0 15px;border-radius:8px;border-color:var(--line);background:var(--surface);font-size:12.5px;font-weight:500;display:inline-flex;align-items:center;justify-content:center}
.btn:hover{border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.btn.primary:hover{background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}

/* Conflict quick resolution */
.block-banner-head{display:flex;align-items:flex-start;justify-content:space-between;gap:12px;flex-wrap:wrap}
.block-banner-head>div:first-child{display:flex;flex-direction:column;gap:3px;min-width:240px;flex:1}
.block-banner-head b{font-size:13px}
.block-banner-head span{color:var(--danger-ink);opacity:.88;line-height:1.5}
.conflict-batch-actions{display:flex;gap:6px;flex:none;flex-wrap:wrap}
.conflict-list{margin-top:8px;display:flex;flex-direction:column;gap:5px;max-height:142px;overflow:auto;padding-right:2px}
.conflict-item{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:6px 8px;border:1px solid color-mix(in srgb,var(--danger) 26%,transparent);border-radius:8px;background:var(--surface)}
.conflict-item code{font-family:var(--mono);font-size:11.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0;color:var(--ink)}
.conflict-item-actions{display:flex;gap:5px;flex:none;flex-wrap:wrap;justify-content:flex-end}
.conflict-btn{height:26px;padding:0 9px;border:1px solid var(--line-strong);border-radius:7px;background:var(--surface);color:var(--ink-soft);font-size:11.5px;font-weight:600;cursor:pointer;white-space:nowrap}
.conflict-btn:hover:not(:disabled){border-color:var(--accent);color:var(--accent-ink)}
.conflict-btn:disabled{opacity:.45;cursor:not-allowed}
.conflict-btn.theirs{border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink)}
.conflict-btn.mine{border-color:color-mix(in srgb,var(--ok) 32%,var(--line));background:var(--ok-bg);color:var(--ok-ink)}
.conflict-btn.merge{background:var(--surface-raised)}
.conflict-notice{margin:10px 24px 0;padding:9px 12px;border:1px solid var(--ok);background:var(--ok-bg);color:var(--ok-ink);border-radius:9px;font-size:12px;line-height:1.5}
.banner-error{margin:10px 24px 0}
.conflict-row-actions{grid-column:2 / -1;display:flex;gap:6px;flex-wrap:wrap;margin-top:4px}
.row-menu-sep{height:1px;background:var(--line);margin:4px 4px}
.row-menu-btn:disabled{opacity:.45;cursor:not-allowed}
.row-menu-btn:disabled:hover{background:transparent;color:var(--ink)}
.row-menu-btn.danger{color:var(--danger-ink)}
.row-menu-btn.danger:hover{background:var(--danger-bg);color:var(--danger-ink)}
.row-menu-btn.danger code{color:var(--danger-ink);opacity:.75}

/* 树冲突 */
.conflict-list + .conflict-list{margin-top:10px}
.conflict-group-title{display:flex;align-items:baseline;gap:8px;padding:2px 2px 6px;font-size:12px;font-weight:700;color:var(--ink-soft)}
.conflict-group-title small{font-weight:400;font-size:11px;color:var(--ink-muted)}
.conflict-item.tree{align-items:flex-start}
.conflict-main{flex:1;min-width:0;display:flex;flex-direction:column;gap:3px}
.conflict-main code{font-family:var(--mono);font-size:11.5px;color:var(--ink);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.conflict-desc{font-size:11.5px;line-height:1.5;color:var(--danger-ink)}
.conflict-sub{font-size:11px;line-height:1.5;color:var(--ink-muted)}
.conflict-item.tree .conflict-item-actions{align-self:center}
.del-confirm-mask{position:fixed;inset:0;z-index:10000;background:rgba(15,23,42,.45);display:grid;place-items:center;padding:20px}
.del-confirm{width:min(440px,100%);background:var(--surface);color:var(--ink);border:1px solid var(--line);border-radius:14px;box-shadow:var(--shadow-pop);padding:18px 20px;display:flex;flex-direction:column;gap:10px}
.del-confirm b{font-size:14px}
.del-confirm p{margin:0;font-size:12.5px;line-height:1.65;color:var(--ink-soft);word-break:break-word}
.del-confirm p code{font-family:var(--mono);font-size:11.5px;color:var(--ink)}
.del-confirm-foot{display:flex;justify-content:flex-end;gap:8px;margin-top:4px}
.btn.danger-btn{background:var(--danger);border-color:var(--danger);color:#fff;font-weight:700}
.btn.danger-btn:hover{filter:brightness(.94);color:#fff}

/* TAPD 关联 */
.commit-msg-head{display:flex;align-items:center;justify-content:space-between;gap:10px}
.tapd-link{display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 10px;border:1px solid var(--accent-line);border-radius:999px;background:var(--accent-soft);color:var(--accent-ink);font-size:12px;font-weight:650;cursor:pointer;white-space:nowrap}
.tapd-link:hover:not(:disabled){border-color:var(--accent)}
.tapd-link:disabled{opacity:.45;cursor:not-allowed}
.tapd-link svg{width:13px;height:13px;flex:none}
.tapd-notice{font-size:11.5px;line-height:1.5;color:var(--accent-ink)}
.tapd-mask{position:fixed;inset:0;z-index:10001;background:rgba(15,23,42,.45);display:grid;place-items:center;padding:20px}
.tapd-picker{width:min(780px,100%);max-height:min(640px,100%);background:var(--surface);color:var(--ink);border:1px solid var(--line);border-radius:14px;box-shadow:var(--shadow-pop);display:flex;flex-direction:column;overflow:hidden}
.tp-head{display:flex;align-items:flex-start;justify-content:space-between;gap:12px;padding:16px 20px 10px}
.tp-head b{display:block;font-size:15px}
.tp-head small{display:block;margin-top:3px;font-size:11.5px;color:var(--ink-muted)}
.tp-head .icon-btn{width:30px;height:30px;border:0;border-radius:8px;background:transparent;color:var(--ink-muted);cursor:pointer;font-size:14px}
.tp-head .icon-btn:hover{background:var(--surface-sunken);color:var(--ink)}
.tp-tabs{display:flex;gap:6px;padding:0 20px 10px}
.tp-tab{height:29px;padding:0 12px;border:1px solid var(--line);border-radius:999px;background:var(--surface);color:var(--ink-muted);font-size:12px;cursor:pointer}
.tp-tab:hover{background:var(--surface-raised);color:var(--ink)}
.tp-tab.active{background:var(--accent-soft);border-color:var(--accent-line);color:var(--accent-ink);font-weight:650}
.tp-search{margin:0 20px 8px;height:34px;padding:0 11px;border:1px solid var(--line);border-radius:9px;background:var(--surface);color:var(--ink);font-size:12.5px}
.tp-search:focus{outline:none;border-color:var(--accent);box-shadow:var(--focus-ring)}
.tp-tip{padding:0 20px 8px;font-size:11.5px;color:var(--ink-faint)}
.tp-list{flex:1;min-height:150px;max-height:380px;overflow:auto;border-top:1px solid var(--line);border-bottom:1px solid var(--line);padding:4px 0}
.tp-empty,.tp-error{padding:34px 20px;text-align:center;font-size:12.5px;color:var(--ink-muted)}
.tp-error{color:var(--danger-ink)}
.tp-row{display:grid;grid-template-columns:18px 42px 168px 1fr auto;align-items:center;gap:9px;padding:8px 20px;cursor:pointer;font-size:12.5px}
.tp-row:hover{background:var(--surface-raised)}
.tp-row.picked{background:var(--accent-soft)}
.tp-row input[type="checkbox"]{width:15px;height:15px;accent-color:var(--accent);cursor:pointer}
.tp-kind{justify-self:start;font-size:10.5px;font-weight:700;padding:2px 7px;border-radius:999px;background:var(--accent-soft);color:var(--accent-ink);border:1px solid var(--accent-line)}
.tp-kind.bug{background:var(--danger-bg);color:var(--danger-ink);border-color:color-mix(in srgb,var(--danger) 30%,transparent)}
.tp-id{font-family:var(--mono);font-size:11px;color:var(--ink-muted)}
.tp-title{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--ink)}
.tp-status{font-style:normal;font-size:10.5px;color:var(--ink-muted);padding:2px 7px;border:1px solid var(--line);border-radius:999px;white-space:nowrap}
.tp-foot{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:11px 20px;font-size:11.5px;color:var(--ink-muted)}
.tp-foot>div{display:flex;gap:8px;flex:none}
</style>