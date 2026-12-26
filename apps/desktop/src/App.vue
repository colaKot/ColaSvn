<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api, pickFile, pickFolder } from "./api";
import { locale, switchLanguage } from "./i18n";
import { LOG_STYLES, logStyle, setLogStyle } from "./logStyles";
import AppIcon from "./components/AppIcon.vue";
import CommitDialog from "./components/CommitDialog.vue";
import CheckoutDialog from "./components/CheckoutDialog.vue";
import SwitchDialog from "./components/SwitchDialog.vue";
import LogDialog from "./components/LogDialog.vue";
import RepoBrowser from "./components/RepoBrowser.vue";
import {
  basename,
  kindGlyph,
  kindKey,
  kindLabel,
  type ChangeKind,
  type CommitResult,
  type IgnoreEdit,
  type IgnoreInfo,
  type LogQuery,
  type RecentEntry,
  type ShellAction,
  type ShellMenuStatus,
  type StatusEntry,
  type SvnCandidate,
  type SvnDetection,
  type TapdConfig,
  type TapdProject,
  type UpdateResult,
  type WorkingCopyInfo,
} from "./types";

const recents = ref<RecentEntry[]>([]);
const current = ref<WorkingCopyInfo | null>(null);
const scopePath = ref<string | null>(null);
const entries = ref<StatusEntry[]>([]);
const selectedPath = ref<string | null>(null);
const filter = ref("all");
const query = ref("");
const searchInput = ref<HTMLInputElement | null>(null);
const loading = ref(false);
const busyJob = ref("");
const resolvingConflict = ref<string | null>(null);
const toast = ref<{ kind: "ok" | "err" | "info"; text: string } | null>(null);
const errorBanner = ref("");
const svnState = ref<SvnDetection>({ available: false, path: null });
const shellState = ref<ShellMenuStatus>({ installed: false, exePath: null, currentExe: null });
const theme = ref<"light" | "dark">("light");

const diffText = ref("");
const diffLoading = ref(false);
const diffError = ref("");
const selectedTab = ref<"diff" | "detail">("diff");

const showCommit = ref(false);
const commitPreselect = ref<string | null>(null);
const logTarget = ref<string | null>(null);
const diffModal = ref<{ path: string; text: string; loading: boolean; error: string } | null>(null);
const jobModal = ref<{ title: string; ok: boolean; output: string } | null>(null);
const lastJob = ref<{ title: string; ok: boolean } | null>(null);
const showCheckout = ref(false);
const checkoutSeedUrl = ref("");
const checkoutSeedDest = ref("");
const showSwitch = ref(false);
const switchDirtyCount = computed(
  () => entries.value.filter((e) => kindKey(e.kind) !== "ignored").length,
);
const showSettings = ref(false);
const showIgnored = ref(false);
const svnPathInput = ref("");
const svnCandidates = ref<SvnCandidate[]>([]);
const svnSearching = ref(false);
const repoBrowser = ref<{ startUrl: string; repoRoot: string } | null>(null);

const confirmState = ref<{
  title: string;
  body: string;
  label: string;
  danger: boolean;
  run: () => Promise<void>;
} | null>(null);

const contextMenu = ref<{ x: number; y: number; entry: StatusEntry } | null>(null);

// 已忽略项管理：被选中忽略项的原因说明 + 「添加忽略规则」弹窗
const ignoreInfo = ref<IgnoreInfo | null>(null);
const ignoreInfoLoading = ref(false);
const ignoreDialog = ref<{ dir: string; patternsText: string; error: string; busy: boolean } | null>(null);

let toastTimer: number | null = null;
let unlistenShell: (() => void) | null = null;
let unlistenSettings: (() => void) | null = null;
let unlistenChanged: (() => void) | null = null;

const tabs = computed(() => {
  const c = counts.value;
  const list = [
    { key: "all", label: "全部", n: entries.value.length },
    { key: "modified", label: "已修改", n: c.modified },
    { key: "added", label: "已新增", n: c.added },
    { key: "deleted", label: "已删除", n: c.deleted },
    { key: "conflicted", label: "冲突", n: c.conflicted },
    { key: "unversioned", label: "未受控", n: c.unversioned },
    { key: "missing", label: "缺失", n: c.missing },
  ];
  if (showIgnored.value) list.push({ key: "ignored", label: "已忽略", n: c.ignored || 0 });
  return list;
});

const counts = computed(() => {
  const c: Record<string, number> = {
    modified: 0,
    added: 0,
    deleted: 0,
    conflicted: 0,
    unversioned: 0,
    missing: 0,
    replaced: 0,
    ignored: 0,
  };
  for (const e of entries.value) {
    const k = kindKey(e.kind);
    c[k] = (c[k] || 0) + 1;
  }
  return c;
});

const conflictCount = computed(() => entries.value.filter((e) => e.conflicted).length);
const commitEntryCount = computed(
  () => entries.value.filter((e) => kindKey(e.kind) !== "ignored").length,
);
const selectedEntry = computed(
  () => entries.value.find((e) => e.path === selectedPath.value) || null,
);
const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  return entries.value.filter((e) => {
    const k = kindKey(e.kind);
    if (filter.value !== "all" && k !== filter.value) return false;
    if (q && !e.relPath.toLowerCase().includes(q)) return false;
    return true;
  });
});
const hasWorkingCopy = computed(() => Boolean(current.value));
const wcRoot = computed(() => current.value?.root || "");
const scanTarget = computed(() => scopePath.value || wcRoot.value);
const wcUrl = computed(() => current.value?.url || "");
const wcRev = computed(() => current.value?.revision ?? 0);
const wcUuid = computed(() => current.value?.repoUuid || "");
const repoLabel = computed(() => {
  const url = wcUrl.value;
  return url.split("/").slice(-2).join(" / ") || basename(wcRoot.value);
});
const statusDistribution = computed(() => {
  const total = Math.max(entries.value.length, 1);
  const order = [
    ["modified", "var(--warning)"],
    ["added", "var(--ok)"],
    ["deleted", "var(--danger)"],
    ["conflicted", "var(--danger)"],
    ["unversioned", "var(--info)"],
    ["missing", "#8d8574"],
    ["ignored", "#a8aaa4"],
  ] as [string, string][];
  return order
    .map(([k, color]) => ({ k, color, n: counts.value[k] || 0, pct: ((counts.value[k] || 0) / total) * 100 }))
    .filter((x) => x.n > 0);
});
const diffLines = computed(() =>
  diffText.value.split(/\r?\n/).slice(0, 800).map((line) => {
    let cls = "";
    if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("Index:") || line.startsWith("===")) cls = "meta";
    else if (line.startsWith("@@")) cls = "hunk";
    else if (line.startsWith("+")) cls = "add";
    else if (line.startsWith("-")) cls = "rem";
    return { cls, line };
  }),
);

function notify(text: string, kind: "ok" | "err" | "info" = "info") {
  toast.value = { kind, text };
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = null;
  }, 4500);
}

function saveRecents() {
  localStorage.setItem("colasvn.recents", JSON.stringify(recents.value.slice(0, 10)));
}

const STATUS_CACHE_PREFIX = "colasvn.status.v2:";

function statusCacheKey(scope: string) {
  return `${STATUS_CACHE_PREFIX}${showIgnored.value ? "ign" : "std"}:${scope.toLowerCase()}`;
}

function readStatusCache(scope: string): { info: WorkingCopyInfo; entries: StatusEntry[] } | null {
  try {
    const raw = localStorage.getItem(statusCacheKey(scope));
    if (!raw) return null;
    const data = JSON.parse(raw);
    if (data && data.info && Array.isArray(data.entries)) {
      return { info: data.info as WorkingCopyInfo, entries: data.entries as StatusEntry[] };
    }
  } catch {
    // 本地快照损坏时忽略，按正常流程重新扫描。
  }
  return null;
}

function writeStatusCache(scope: string, info: WorkingCopyInfo, list: StatusEntry[]) {
  if (!scope) return;
  try {
    const capped = list.slice(0, 5000);
    const payload = JSON.stringify({ info, entries: capped, ts: Date.now() });
    if (payload.length < 1_500_000) localStorage.setItem(statusCacheKey(scope), payload);
  } catch {
    // localStorage 满了或不可用时不影响主流程。
  }
}

function trimTrailingSlash(path: string) {
  return path.length > 3 ? path.replace(/[\\/]+$/, "") : path;
}

function isAbsoluteLocalPath(path: string) {
  return /^[a-zA-Z]:[\\/]/.test(path) || path.startsWith("\\\\");
}

function recentKey(path: string) {
  return path.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
}

/** 把 "."、相对路径或非规范路径解析为本地绝对路径；无法解析时返回空串。 */
function normalizeRecentPath(raw: string, info?: WorkingCopyInfo | null): string {
  const p = (raw || "").trim();
  if (p && isAbsoluteLocalPath(p)) return trimTrailingSlash(p);
  if (info) {
    if (info.path && isAbsoluteLocalPath(info.path)) return trimTrailingSlash(info.path);
    if (info.root && isAbsoluteLocalPath(info.root)) {
      const rel = p.replace(/^\.([\\/]|$)/, "").replace(/[\\/]+$/, "");
      if (!rel || rel === ".") return trimTrailingSlash(info.root);
      return trimTrailingSlash(`${info.root.replace(/[\\/]+$/, "")}/${rel}`);
    }
  }
  return "";
}

function cleanRecents(list: RecentEntry[]): RecentEntry[] {
  const out: RecentEntry[] = [];
  const seen = new Set<string>();
  for (const r of list) {
    if (!r || typeof r.path !== "string") continue;
    const path = trimTrailingSlash(r.path.trim());
    if (!isAbsoluteLocalPath(path)) continue;
    const key = recentKey(path);
    if (seen.has(key)) continue;
    seen.add(key);
    const rawName = typeof r.name === "string" ? r.name.trim() : "";
    const name = rawName && rawName !== "." ? rawName : basename(path.replace(/\\/g, "/"));
    out.push({ path, name, url: r.url || "", revision: Number(r.revision) || 0 });
    if (out.length >= 10) break;
  }
  return out;
}

function isActiveRecent(path: string) {
  return recentKey(scopePath.value || "") === recentKey(path);
}

function addRecent(info: WorkingCopyInfo, scope = info.path || info.root) {
  const clean = normalizeRecentPath(scope, info);
  if (!clean || !isAbsoluteLocalPath(clean)) return;
  const item: RecentEntry = {
    path: clean,
    name: basename(clean.replace(/\\/g, "/")) || basename(info.root.replace(/\\/g, "/")),
    url: info.url,
    revision: info.revision,
  };
  recents.value = cleanRecents([item, ...recents.value.filter((r) => recentKey(r.path) !== recentKey(clean))]).slice(0, 10);
  saveRecents();
}

function removeRecent(path: string, ev: Event) {
  ev.stopPropagation();
  recents.value = recents.value.filter((r) => recentKey(r.path) !== recentKey(path));
  saveRecents();
  if (recentKey(scopePath.value || "") === recentKey(path)) {
    current.value = null;
    scopePath.value = null;
    entries.value = [];
    selectedPath.value = null;
  }
}

function setTheme(next: "light" | "dark") {
  theme.value = next;
  document.body.dataset.theme = next;
  localStorage.setItem("colasvn.theme", next);
}

async function refreshStatus() {
  if (!current.value) return;
  const target = scanTarget.value || current.value.root;
  loading.value = true;
  errorBanner.value = "";
  try {
    const res = await api.status(current.value.root, target, showIgnored.value);
    current.value = res.info;
    entries.value = res.entries;
    writeStatusCache(target, res.info, res.entries);
    addRecent(res.info, target);
    if (selectedPath.value && !res.entries.some((e) => e.path === selectedPath.value)) {
      selectedPath.value = null;
      diffText.value = "";
    }
    if (!selectedPath.value && res.entries.length) {
      selectEntry(res.entries[0]);
    }
  } catch (e) {
    errorBanner.value = String(e);
  } finally {
    loading.value = false;
  }
}

async function openPath(path: string, silent = false): Promise<WorkingCopyInfo | null> {
  if (!path) return null;
  loading.value = true;
  errorBanner.value = "";
  const cached = readStatusCache(path);
  if (cached) {
    current.value = cached.info;
    scopePath.value = normalizeRecentPath(path, cached.info) || (isAbsoluteLocalPath(path) ? trimTrailingSlash(path) : null);
    entries.value = cached.entries;
    selectedPath.value = null;
    diffText.value = "";
    if (cached.entries.length) selectEntry(cached.entries[0]);
  } else {
    entries.value = [];
    selectedPath.value = null;
    diffText.value = "";
  }
  try {
    const info = await api.info(path);
    const scope = normalizeRecentPath(path, info) || normalizeRecentPath(info.path, info);
    current.value = info;
    scopePath.value = scope || null;
    addRecent(info, scope);
    if (!cached) {
      const scopedCache = readStatusCache(scope);
      if (scopedCache) {
        entries.value = scopedCache.entries;
        if (scopedCache.entries.length) selectEntry(scopedCache.entries[0]);
      }
    }
    // 只扫描打开的这个目录/文件，避免大工作副本根目录拖慢首屏。
    const res = await api.status(info.root, scope, showIgnored.value);
    current.value = res.info;
    scopePath.value = scope;
    entries.value = res.entries;
    writeStatusCache(scope, res.info, res.entries);
    addRecent(res.info, scope);
    if (selectedPath.value && !res.entries.some((e) => e.path === selectedPath.value)) {
      selectedPath.value = null;
      diffText.value = "";
    }
    if (!selectedPath.value && res.entries.length) selectEntry(res.entries[0]);
    return res.info;
  } catch (e) {
    if (!silent) {
      errorBanner.value = String(e);
      notify(String(e), "err");
    }
    return null;
  } finally {
    loading.value = false;
  }
}

async function openFolder() {
  try {
    const path = await pickFolder();
    if (path) await openPath(path);
  } catch (e) {
    notify(String(e), "err");
  }
}

async function openRepoBrowser(target?: string) {
  try {
    const path = target || scanTarget.value;
    const info = path ? await api.info(path) : current.value;
    if (!info) {
      notify("请先打开一个工作副本，再浏览仓库。", "err");
      return;
    }
    repoBrowser.value = { startUrl: info.url || info.repoRoot, repoRoot: info.repoRoot || info.url };
  } catch (e) {
    notify(String(e), "err");
  }
}

function selectEntry(e: StatusEntry) {
  selectedPath.value = e.path;
  selectedTab.value = "diff";
  diffText.value = "";
  diffError.value = "";
  ignoreInfo.value = null;
  ignoreInfoLoading.value = false;
  const k = kindKey(e.kind);
  if (k === "unversioned" || k === "missing" || k === "ignored") {
    if (k === "unversioned") {
      diffText.value = "未受控文件尚未加入版本控制，暂时没有可比较的基准版本。可在右侧点「忽略」写入父目录的 svn:ignore，或「加入版本控制」。";
    } else if (k === "missing") {
      diffText.value = "这个版本控制文件在本地缺失。可以还原，或在确认后删除。";
    } else if (k === "ignored") {
      diffText.value = "这个文件或目录被 svn:ignore / 全局忽略规则屏蔽，不参与加入版本控制或提交。";
      void loadIgnoreInfo(e);
    }
    return;
  }
  diffLoading.value = true;
  api
    .diff(e.path)
    .then((text) => {
      if (selectedPath.value === e.path) diffText.value = text || "（没有文本差异，可能是属性或二进制文件。）";
    })
    .catch((err) => {
      if (selectedPath.value === e.path) diffError.value = String(err);
    })
    .finally(() => {
      if (selectedPath.value === e.path) diffLoading.value = false;
    });
}

async function openDiffModalForPath(path: string) {
  diffModal.value = { path, text: "", loading: true, error: "" };
  try {
    const text = await api.diff(path);
    diffModal.value = { path, text: text || "（没有文本差异，可能是属性或二进制文件。）", loading: false, error: "" };
  } catch (e) {
    diffModal.value = { path, text: "", loading: false, error: String(e) };
  }
}

async function updatePath(path: string) {
  if (!path) return;
  busyJob.value = "正在更新…";
  try {
    const res: UpdateResult = await api.update(path);
    const info = await api.info(path).catch(() => null);
    const sameCopy =
      Boolean(current.value && info && current.value.root.toLowerCase() === info.root.toLowerCase() && scopePath.value);
    if (sameCopy) {
      await refreshStatus();
    } else {
      await openPath(path, true);
    }
    if (res.conflicts > 0) {
      notify(`更新完成，但产生了 ${res.conflicts} 个冲突，请先处理再提交。`, "err");
    } else {
      notify(`更新完成${res.revision ? ` · r${res.revision}` : ""}`, "ok");
    }
    lastJob.value = { title: `更新 · ${basename(path)}${res.revision ? ` · r${res.revision}` : ""}`, ok: res.conflicts === 0 };
    jobModal.value = { title: lastJob.value.title, ok: res.conflicts === 0, output: res.output || "没有输出" };
  } catch (e) {
    notify(`更新失败：${e}`, "err");
    jobModal.value = { title: "更新失败", ok: false, output: String(e) };
  } finally {
    busyJob.value = "";
  }
}

function openCommit(preselect: string | null = null) {
  if (!current.value) return;
  if (!entries.value.length) {
    notify("当前工作副本没有需要提交的变更。");
    return;
  }
  commitPreselect.value = preselect;
  showCommit.value = true;
}

function onCommitted(res: CommitResult) {
  showCommit.value = false;
  notify(`提交完成${res.revision ? ` · r${res.revision}` : ""}`, "ok");
  jobModal.value = { title: `提交${res.revision ? ` · r${res.revision}` : ""}`, ok: true, output: res.output };
  void refreshStatus();
}

function askConfirm(title: string, body: string, label: string, danger: boolean, run: () => Promise<void>) {
  confirmState.value = { title, body, label, danger, run };
}

async function runConfirm() {
  if (!confirmState.value) return;
  const fn = confirmState.value.run;
  confirmState.value = null;
  try {
    await fn();
  } catch (e) {
    notify(String(e), "err");
  }
}

function revertEntry(entry: StatusEntry) {
  askConfirm(
    "还原本地修改？",
    `将丢弃 ${entry.relPath} 的本地修改，恢复到基准版本。此操作不可撤销。`,
    "还原…",
    true,
    async () => {
      const out = await api.revert([entry.path]);
      notify(`已还原 ${entry.name}`, "ok");
      jobModal.value = { title: `还原 · ${entry.name}`, ok: true, output: out || "还原完成" };
      await refreshStatus();
    },
  );
}

function revertPath(path: string) {
  askConfirm(
    "还原本地修改？",
    `将递归丢弃 ${path} 及其子目录中的所有本地修改，恢复到基准版本。此操作不可撤销。`,
    "还原…",
    true,
    async () => {
      const out = await api.revert([path]);
      notify(`已还原 ${basename(path)}`, "ok");
      await refreshStatus();
      jobModal.value = { title: `还原 · ${basename(path)}`, ok: true, output: out || "还原完成" };
    },
  );
}

function resolveEntry(entry: StatusEntry) {
  askConfirm(
    "标记为解决？",
    `确认 ${entry.relPath} 的冲突已经处理完，并执行“标记为解决”。这会保留当前文件内容并清除冲突状态。`,
    "标记为解决",
    false,
    async () => {
      const out = await api.resolve(entry.path);
      notify(`已标记为解决：${entry.name}`, "ok");
      await refreshStatus();
      jobModal.value = { title: `标记为解决 · ${entry.name}`, ok: true, output: out || "已标记为解决" };
    },
  );
}

async function resolveConflictEntry(entry: StatusEntry, choice: "mine-full" | "theirs-full") {
  if (busyJob.value || resolvingConflict.value) return;
  closeContext();
  resolvingConflict.value = entry.path;
  try {
    const res = await api.resolveConflict(entry.path, choice);
    const label = choice === "theirs-full" ? "用 SVN 上的版本" : "用我的版本";
    const backup = res.backupPath ? `；原文件已备份` : "";
    notify(`已${label}解决冲突：${entry.name}${backup}`, "ok");
    await refreshStatus();
  } catch (err) {
    notify(`解决冲突失败（${entry.relPath}）：${err}`, "err");
    await refreshStatus().catch(() => undefined);
  } finally {
    resolvingConflict.value = null;
  }
}

function resolvePath(path: string) {
  askConfirm(
    "标记为解决？",
    `确认 ${basename(path)} 的冲突已经处理完，并执行“标记为解决”。`,
    "标记为解决",
    false,
    async () => {
      const out = await api.resolve(path);
      notify(`已标记为解决：${basename(path)}`, "ok");
      await refreshStatus();
      jobModal.value = { title: `标记为解决 · ${basename(path)}`, ok: true, output: out || "已标记为解决" };
    },
  );
}

function cleanupCurrent() {
  if (!current.value) return;
  const root = current.value.root;
  askConfirm(
    "清理工作副本？",
    "将执行 svn cleanup 释放工作副本锁并清理中断的操作。它不会删除或还原任何业务文件。",
    "清理工作副本",
    false,
    async () => {
      const out = await api.cleanup(root);
      notify("清理工作副本完成", "ok");
      jobModal.value = { title: "清理工作副本", ok: true, output: out || "清理完成" };
      await refreshStatus();
    },
  );
}

function cleanupPath(path: string) {
  askConfirm(
    "清理工作副本？",
    `对 ${path} 执行 svn cleanup。它不会删除或还原业务文件。`,
    "清理工作副本",
    false,
    async () => {
      await api.info(path).then(async (info) => {
        const out = await api.cleanup(info.root);
        notify("清理工作副本完成", "ok");
        jobModal.value = { title: "清理工作副本", ok: true, output: out || "清理完成" };
        if (current.value && current.value.root.toLowerCase() === info.root.toLowerCase() && scopePath.value) {
          await refreshStatus();
        } else {
          await openPath(path, true);
        }
      });
    },
  );
}

async function addUnversioned(entry: StatusEntry) {
  try {
    const out = await api.add([entry.path]);
    notify(`已加入版本控制：${entry.name}`, "ok");
    jobModal.value = { title: `加入版本控制 · ${entry.name}`, ok: true, output: out || "已加入" };
    await refreshStatus();
    selectEntry(entry);
  } catch (e) {
    notify(String(e), "err");
  }
}

async function addPath(path: string) {
  try {
    await api.add([path]);
    notify(`已加入版本控制：${basename(path)}`, "ok");
    await openPath(path);
  } catch (e) {
    notify(String(e), "err");
  }
}

// ---------- 已忽略项管理（新增忽略 / 取消忽略 / 强制加入版本控制 / 手动规则） ----------

async function loadIgnoreInfo(e: StatusEntry) {
  ignoreInfoLoading.value = true;
  try {
    const info = await api.ignoreExplain(e.path);
    if (selectedPath.value === e.path) ignoreInfo.value = info;
  } catch {
    if (selectedPath.value === e.path) ignoreInfo.value = null;
  } finally {
    if (selectedPath.value === e.path) ignoreInfoLoading.value = false;
  }
}

function ignoreEditOutput(res: IgnoreEdit): string {
  const lines: string[] = [];
  lines.push(`规则目录：${res.parent}`);
  if (res.name) lines.push(`目标子项：${res.name}`);
  if (res.added.length) lines.push(`新增规则：${res.added.join("、")}`);
  if (res.removed.length) lines.push(`移除规则：${res.removed.join("、")}`);
  lines.push("当前 svn:ignore 规则：");
  lines.push(res.patterns.length ? res.patterns.map((p) => `  ${p}`).join("\n") : "  （无，已删除 svn:ignore 属性）");
  if (res.output) lines.push("", res.output);
  lines.push("", "提示：svn:ignore 是目录的版本化属性，会显示为「已修改 · 属性变更」；提交后其他同事才会生效。");
  return lines.join("\n");
}

/** 未受控项 → 加入忽略列表（把名字写入父目录 svn:ignore）。 */
async function ignoreEntry(entry: StatusEntry) {
  if (busyJob.value) return;
  busyJob.value = "正在写入忽略规则…";
  try {
    const res = await api.ignoreAdd(entry.path);
    // 加入后如果「已忽略」页签没开，条目会从当前列表消失，这里自动打开便于查看/撤销
    if (!showIgnored.value) showIgnored.value = true;
    if (res.added.length) {
      notify(`已忽略：${entry.name}（写入 ${res.parent} 的 svn:ignore）`, "ok");
    } else {
      notify(`「${entry.name}」已被现有规则匹配，无需重复添加`, "info");
    }
    jobModal.value = { title: `加入忽略 · ${entry.name}`, ok: true, output: ignoreEditOutput(res) };
    await refreshStatus();
  } catch (e) {
    notify(`加入忽略失败：${e}`, "err");
    jobModal.value = { title: "加入忽略失败", ok: false, output: String(e) };
  } finally {
    busyJob.value = "";
  }
}

/** 已忽略项 → 取消忽略（从目录 svn:ignore 删除匹配规则）。 */
function unignoreEntry(entry: StatusEntry) {
  if (busyJob.value) return;
  const info = selectedPath.value === entry.path ? ignoreInfo.value : null;
  if (info && !info.svnIgnorePattern && info.globalIgnorePattern) {
    notify(
      `「${entry.name}」由全局忽略规则「${info.globalIgnorePattern}」屏蔽，不在目录 svn:ignore 中；SVN 无法在单个目录取消全局忽略。可用「强制加入版本控制」，或修改 SVN 配置文件（${info.globalIgnoreSource || "global-ignores"}）。`,
      "err",
    );
    return;
  }
  const parent = info?.parent || (entry.dir && entry.dir !== "." ? entry.dir : scanTarget.value);
  const pat = info?.svnIgnorePattern || "";
  askConfirm(
    "取消忽略？",
    `将从「${parent}」的 svn:ignore 中移除能匹配「${entry.name}」的规则${pat ? `（当前命中：${pat}）` : ""}。` +
      `若是通配符规则（如 *.log），匹配同一规则的其他项也会一起不再被忽略；取消后该项会变为未受控。` +
      `规则是目录的版本化属性，提交后才会同步给其他同事。`,
    "取消忽略",
    false,
    async () => {
      const res = await api.ignoreRemove(entry.path);
      notify(`已取消忽略：${entry.name}`, "ok");
      jobModal.value = { title: `取消忽略 · ${entry.name}`, ok: true, output: ignoreEditOutput(res) };
      await refreshStatus();
    },
  );
}

/** 已忽略项 → svn add --force 强制纳入版本控制（全局忽略的项也适用）。 */
function addIgnoredForce(entry: StatusEntry) {
  askConfirm(
    "强制加入版本控制？",
    `「${entry.name}」当前被忽略规则屏蔽。将执行 svn add --force 把它（若是文件夹则连同其下全部内容）纳入版本控制；加入后它不再显示为已忽略，并会出现在待提交列表中。`,
    "加入版本控制",
    false,
    async () => {
      const out = await api.addForce([entry.path]);
      notify(`已加入版本控制：${entry.name}`, "ok");
      jobModal.value = { title: `加入版本控制 · ${entry.name}`, ok: true, output: out || "已加入版本控制" };
      await refreshStatus();
    },
  );
}

function openIgnoreDialog() {
  ignoreDialog.value = {
    dir: scanTarget.value || wcRoot.value || "",
    patternsText: "",
    error: "",
    busy: false,
  };
}

async function pickIgnoreDialogDir() {
  if (!ignoreDialog.value) return;
  try {
    const path = await pickFolder();
    if (path && ignoreDialog.value) ignoreDialog.value.dir = path;
  } catch (e) {
    notify(String(e), "err");
  }
}

/** 将磁盘上选中的文件或文件夹转成其父目录的 svn:ignore 规则。 */
function addIgnoreTargetPath(path: string) {
  const dlg = ignoreDialog.value;
  if (!dlg) return;
  const idx = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  const parent = idx > 0 ? path.slice(0, idx) : path;
  const name = idx >= 0 ? path.slice(idx + 1) : path;
  if (!name) return;
  dlg.dir = parent;
  const lines = dlg.patternsText
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (!lines.includes(name)) lines.push(name);
  dlg.patternsText = lines.join("\n");
  dlg.error = "";
}

async function pickIgnoreDialogFile() {
  if (!ignoreDialog.value || ignoreDialog.value.busy) return;
  try {
    const path = await pickFile();
    if (path) addIgnoreTargetPath(path);
  } catch (e) {
    notify(String(e), "err");
  }
}

async function pickIgnoreDialogFolder() {
  if (!ignoreDialog.value || ignoreDialog.value.busy) return;
  try {
    const path = await pickFolder();
    if (path) addIgnoreTargetPath(path);
  } catch (e) {
    notify(String(e), "err");
  }
}

function deleteIgnoredEntry(entry: StatusEntry) {
  if (busyJob.value) return;
  askConfirm(
    "删除已忽略的文件/文件夹？",
    `将从磁盘永久删除「${entry.relPath}」。` +
      `如果是文件夹，会连同其下全部内容一起删除；此操作不会提交到 SVN，删除后不可恢复。` +
      `如果只想恢复显示，请使用「取消忽略」。`,
    "永久删除",
    true,
    async () => {
      const root = wcRoot.value || current.value?.root || "";
      if (!root) throw new Error("找不到工作副本根目录");
      await api.deleteLocalPath(root, entry.path);
      notify(`已删除：${entry.relPath}`, "ok");
      await refreshStatus();
    },
  );
}

async function submitIgnoreDialog() {
  const dlg = ignoreDialog.value;
  if (!dlg || dlg.busy) return;
  const dir = dlg.dir.trim();
  const patterns = dlg.patternsText
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (!dir) {
    dlg.error = "请选择或填写规则所在目录。";
    return;
  }
  if (!patterns.length) {
    dlg.error = "请至少填写一条规则（文件名或通配符，每行一条）。";
    return;
  }
  dlg.busy = true;
  dlg.error = "";
  try {
    const res = await api.ignoreAddPatterns(dir, patterns);
    ignoreDialog.value = null;
    if (!showIgnored.value) showIgnored.value = true;
    if (res.added.length) {
      notify(`已写入 ${res.parent} 的 svn:ignore：新增 ${res.added.length} 条规则`, "ok");
      jobModal.value = { title: "添加忽略规则", ok: true, output: ignoreEditOutput(res) };
      await refreshStatus();
    } else {
      notify("没有新增规则（均为空或已存在）", "info");
      jobModal.value = { title: "添加忽略规则", ok: true, output: ignoreEditOutput(res) };
    }
  } catch (e) {
    dlg.error = String(e);
  } finally {
    dlg.busy = false;
  }
}

function openContext(e: MouseEvent, entry: StatusEntry) {
  e.preventDefault();
  contextMenu.value = { x: e.clientX, y: e.clientY, entry };
}

function closeContext() {
  contextMenu.value = null;
}

function ctxLog(entry: StatusEntry) {
  closeContext();
  logTarget.value = entry.path;
}
function ctxDiff(entry: StatusEntry) {
  closeContext();
  selectEntry(entry);
}
function ctxCommit(entry: StatusEntry) {
  closeContext();
  openCommit(entry.path);
}
function ctxRevert(entry: StatusEntry) {
  closeContext();
  revertEntry(entry);
}
function ctxResolve(entry: StatusEntry) {
  closeContext();
  resolveEntry(entry);
}
function ctxResolveConflict(entry: StatusEntry, choice: "mine-full" | "theirs-full") {
  closeContext();
  void resolveConflictEntry(entry, choice);
}
function ctxOpenMerge(entry: StatusEntry) {
  closeContext();
  void api.openMergeWindow(entry.path);
}
function ctxAdd(entry: StatusEntry) {
  closeContext();
  void addUnversioned(entry);
}
function ctxIgnore(entry: StatusEntry) {
  closeContext();
  void ignoreEntry(entry);
}
function ctxUnignore(entry: StatusEntry) {
  closeContext();
  unignoreEntry(entry);
}
function ctxAddForce(entry: StatusEntry) {
  closeContext();
  addIgnoredForce(entry);
}
function ctxDeleteIgnored(entry: StatusEntry) {
  closeContext();
  deleteIgnoredEntry(entry);
}
function ctxOpen(entry: StatusEntry) {
  closeContext();
  api.openPath(entry.path).catch((e) => notify(String(e), "err"));
}

function openEntryCompare(entry: StatusEntry) {
  const k = kindKey(entry.kind);
  if (entry.conflicted || k === "conflicted") {
    void api.openMergeWindow(entry.path);
    return;
  }
  if (["modified", "added", "deleted", "replaced", "unversioned", "missing"].includes(k)) {
    void api.openCompareWindow(entry.path);
    return;
  }
  if (k === "ignored") return; // 已忽略项没有基准版本，也没有日志，双击不弹日志窗口
  logTarget.value = entry.path;
}

async function handleShellAction(action: ShellAction) {
  closeContext();
  jobModal.value = null;
  diffModal.value = null;
  confirmState.value = null;
  showCommit.value = false;
  logTarget.value = null;
  const path = action.path;
  switch (action.action) {
    case "show_log":
      logTarget.value = path;
      break;
    case "diff":
      await openDiffModalForPath(path);
      break;
    case "update":
      await updatePath(path);
      break;
    case "commit": {
      const info = await openPath(path, true);
      if (info) {
        const hit = entries.value.find((e) => e.path.toLowerCase() === path.toLowerCase());
        openCommit(hit ? hit.path : null);
      } else {
        notify("无法打开该路径的 SVN 工作副本。", "err");
      }
      break;
    }
    case "revert":
      await openPath(path, true);
      revertPath(path);
      break;
    case "resolve":
      await openPath(path, true);
      resolvePath(path);
      break;
    case "cleanup":
      cleanupPath(path);
      break;
    case "settings":
      showSettings.value = true;
      if (!current.value && path) void openPath(path, true);
      break;
    case "repo_browser": {
      const info = await api.info(path).catch(() => null);
      if (!current.value) await openPath(path, true);
      if (info) {
        repoBrowser.value = {
          startUrl: info.url || info.repoRoot,
          repoRoot: info.repoRoot || info.url,
        };
      } else {
        notify("无法读取该路径的仓库 URL。", "err");
      }
      break;
    }
    case "checkout":
      openCheckout(undefined, path);
      break;
    case "switch": {
      const info = await api.info(path).catch(() => null);
      if (!info || !info.root) {
        notify("该目录不是 SVN 工作副本，无法切换分支；普通目录请使用「检出 / 迁出…」。", "err");
        break;
      }
      await openPath(info.path || path, true);
      if (current.value) openSwitch();
      break;
    }
    case "main":
      if (path) await openPath(path);
      break;
    default:
      await openPath(path);
  }
}

async function installShell() {
  try {
    shellState.value = await api.installShellMenu();
    notify("已注册资源管理器右键菜单：右键文件夹 → ColaSvn", "ok");
  } catch (e) {
    notify(`注册失败：${e}`, "err");
  }
}
async function uninstallShell() {
  try {
    shellState.value = await api.uninstallShellMenu();
    notify("已移除 ColaSvn 资源管理器右键菜单", "ok");
  } catch (e) {
    notify(`移除失败：${e}`, "err");
  }
}

async function loadShellStatus() {
  try {
    shellState.value = await api.shellMenuStatus();
  } catch {
    shellState.value = { installed: false, exePath: null, currentExe: null };
  }
}

/* ---------------- TAPD 集成 ---------------- */
const tapdCfg = ref<TapdConfig>({ token: "", workspace_id: "", workspace_name: "", username: "" });
const tapdProjects = ref<TapdProject[]>([]);
const tapdChecking = ref(false);
const tapdStatus = ref<{ kind: "ok" | "err" | "info"; text: string } | null>(null);

async function loadTapd() {
  try {
    const cfg = await api.tapdGetConfig();
    tapdCfg.value = {
      token: cfg.token ?? "",
      workspace_id: cfg.workspace_id ?? "",
      workspace_name: cfg.workspace_name ?? "",
      username: cfg.username ?? "",
    };
    if (tapdCfg.value.token.trim()) {
      tapdProjects.value = await api.tapdListProjects(tapdCfg.value.token).catch(() => []);
    } else {
      tapdProjects.value = [];
    }
  } catch {
    /* ignore */
  }
}

async function saveAndCheckTapd() {
  if (tapdChecking.value) return;
  const token = tapdCfg.value.token.trim();
  if (!token) {
    tapdStatus.value = { kind: "err", text: "请先粘贴 TAPD 个人访问令牌" };
    return;
  }
  tapdChecking.value = true;
  tapdStatus.value = { kind: "info", text: "正在校验令牌并获取项目列表…" };
  try {
    await api.tapdVerifyToken(token);
    const projects = await api.tapdListProjects(token);
    tapdProjects.value = projects;
    if (projects.length && !projects.some((p) => p.id === tapdCfg.value.workspace_id)) {
      tapdCfg.value.workspace_id = projects[0].id;
      tapdCfg.value.workspace_name = projects[0].name;
    }
    tapdCfg.value = await api.tapdSaveConfig({ ...tapdCfg.value, token });
    tapdStatus.value = { kind: "ok", text: `令牌有效，找到 ${projects.length} 个参与项目` };
  } catch (e) {
    tapdStatus.value = { kind: "err", text: String(e) };
  } finally {
    tapdChecking.value = false;
  }
}

async function saveTapdSelection() {
  const picked = tapdProjects.value.find((p) => p.id === tapdCfg.value.workspace_id);
  if (picked) tapdCfg.value.workspace_name = picked.name;
  try {
    tapdCfg.value = await api.tapdSaveConfig({ ...tapdCfg.value });
    tapdStatus.value = {
      kind: "ok",
      text: `已保存 TAPD 配置：项目「${tapdCfg.value.workspace_name || tapdCfg.value.workspace_id}」`,
    };
  } catch (e) {
    tapdStatus.value = { kind: "err", text: String(e) };
  }
}

async function refreshSvn() {
  try {
    svnState.value = await api.detectSvn();
    svnPathInput.value = svnState.value.path || "";
  } catch {
    svnState.value = { available: false, path: null, version: null };
  }
}

async function saveSvnPath() {
  try {
    svnState.value = await api.setSvnPath(svnPathInput.value.trim() || null);
    svnPathInput.value = svnState.value.path || "";
    notify(
      svnState.value.available
        ? `已保存 svn.exe 路径${svnState.value.version ? `（svn ${svnState.value.version}）` : ""}`
        : "未找到 svn.exe",
      svnState.value.available ? "ok" : "err",
    );
  } catch (e) {
    notify(String(e), "err");
  }
}

async function autoFindSvn() {
  if (svnSearching.value) return;
  svnSearching.value = true;
  try {
    svnCandidates.value = await api.autoDetectSvn();
    if (!svnCandidates.value.length) {
      notify("没有找到可用的 svn.exe，请手动指定路径。", "err");
    } else {
      notify(`找到 ${svnCandidates.value.length} 个 svn.exe 候选`, "ok");
    }
  } catch (e) {
    notify(String(e), "err");
  } finally {
    svnSearching.value = false;
  }
}

async function useSvnCandidate(candidate: SvnCandidate) {
  svnPathInput.value = candidate.path;
  await saveSvnPath();
}

async function resetSvnPath() {
  try {
    svnCandidates.value = [];
    svnState.value = await api.setSvnPath(null);
    svnPathInput.value = svnState.value.path || "";
    notify(
      svnState.value.available ? "已恢复自动检测 svn.exe" : "未找到可用的 svn.exe",
      svnState.value.available ? "ok" : "err",
    );
  } catch (e) {
    notify(String(e), "err");
  }
}

function openCheckout(url?: string, dest?: string) {
  checkoutSeedUrl.value = (url || "").trim();
  checkoutSeedDest.value = (dest || "").trim();
  showCheckout.value = true;
}

function openSwitch() {
  if (!current.value) {
    notify("请先打开一个工作副本，再切换分支或标签。", "err");
    return;
  }
  if (busyJob.value) return;
  showSwitch.value = true;
}

async function onSwitchDone(result: { output: string; destinationUrl: string; previousUrl: string }) {
  showSwitch.value = false;
  notify(`已切换到 ${result.destinationUrl}`, "ok");
  lastJob.value = { title: "切换分支/标签", ok: true };
  jobModal.value = { title: "切换完成", ok: true, output: result.output || "切换完成" };
  await refreshStatus();
  await api.notifyWorkingCopyChanged(wcRoot.value || scanTarget.value).catch(() => undefined);
}

async function onCheckoutDone(result: { url: string; dest: string; output: string }) {
  showCheckout.value = false;
  notify("检出完成", "ok");
  jobModal.value = { title: "检出完成", ok: true, output: result.output || "检出完成" };
  await openPath(result.dest);
}

function statusClass(kind: ChangeKind): string {
  return `k-${kindKey(kind)}`;
}

watch(showSettings, (open) => {
  if (open) void loadTapd();
});

watch(showIgnored, (val) => {
  localStorage.setItem("colasvn.showIgnored", val ? "1" : "0");
  if (!val && filter.value === "ignored") filter.value = "all";
  if (current.value) void refreshStatus();
});

onMounted(async () => {
  const savedTheme = localStorage.getItem("colasvn.theme") || localStorage.getItem("rustsvn.theme");
  setTheme(savedTheme === "dark" ? "dark" : "light");
  showIgnored.value = localStorage.getItem("colasvn.showIgnored") === "1";
  try {
    const saved = JSON.parse(localStorage.getItem("colasvn.recents") || localStorage.getItem("rustsvn.recents") || "[]");
    recents.value = Array.isArray(saved) ? cleanRecents(saved) : [];
    saveRecents();
  } catch {
    recents.value = [];
  }
  await Promise.all([refreshSvn(), loadShellStatus()]);
  unlistenShell = await api.onShellAction((action) => {
    void handleShellAction(action);
  });
  unlistenSettings = await api.onOpenSettings(() => {
    showSettings.value = true;
  });
  unlistenChanged = await api.onWorkingCopyChanged(() => {
    if (current.value) void refreshStatus();
  });
  window.addEventListener("click", closeContext);
  window.addEventListener("keydown", onKeydown);

  const startup = await api.getStartupAction().catch(() => null);
  if (startup) {
    await handleShellAction(startup);
  } else if (recents.value.length) {
    await openPath(recents.value[0].path, true);
  }
});

function onKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (e.key === "F5") {
    e.preventDefault();
    if (current.value) void refreshStatus();
    return;
  }
  if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    searchInput.value?.focus();
    return;
  }
  if (mod && e.key.toLowerCase() === "l") {
    e.preventDefault();
    if (current.value) logTarget.value = scanTarget.value;
    return;
  }
  if (e.key === "Escape") {
    if (contextMenu.value) closeContext();
    else if (ignoreDialog.value && !ignoreDialog.value.busy) ignoreDialog.value = null;
    else if (showSettings.value) showSettings.value = false;
  }
}

onBeforeUnmount(() => {
  if (unlistenShell) unlistenShell();
  if (unlistenSettings) unlistenSettings();
  if (unlistenChanged) unlistenChanged();
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  window.removeEventListener("click", closeContext);
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <div class="app-shell">
    <header class="topbar">
      <div class="brand">
        <span class="brand-mark"><img src="/icons/logo-tile.png" alt="ColaSvn" /></span>
        <b>ColaSvn</b>
        <span class="brand-sub">SVN DESKTOP</span>
      </div>
      <nav class="modes">
        <span class="mode active">▣ 工作副本</span>
      </nav>
      <div class="top-right">
        <button class="conn" :class="{ off: !svnState.available }" title="svn.exe 路径" @click="showSettings = true">
          <i></i>{{ svnState.available ? "SVN CLI 已就绪" : "未找到 svn.exe" }}
        </button>
        <div class="lang-switch" data-no-i18n>
          <button :class="{ active: locale === 'zh' }" @click="switchLanguage('zh')">中文</button>
          <button :class="{ active: locale === 'en' }" @click="switchLanguage('en')">EN</button>
        </div>
        <button class="top-action" :title="theme === 'light' ? '切换深色主题' : '切换浅色主题'" @click="setTheme(theme === 'light' ? 'dark' : 'light')">
          <AppIcon :name="theme === 'light' ? 'moon' : 'sun'" :size="15" />
          <span>{{ theme === "light" ? "深色" : "浅色" }}</span>
        </button>
        <button class="top-action" title="设置" @click="showSettings = true">
          <AppIcon name="settings" :size="15" />
          <span>设置</span>
        </button>
      </div>
    </header>

    <div class="app-body">
      <aside class="sidebar">
        <div class="side-head">
          <div>
            <span class="side-kicker">WORKING COPIES</span>
            <h2>工作副本 <small>{{ recents.length }}</small></h2>
          </div>
          <button class="side-add" title="打开工作副本" @click="openFolder"><AppIcon class="op-ico ai-add" name="add" :size="15" /></button>
        </div>
        <button class="open-btn" @click="openFolder">
          <span class="open-main"><AppIcon class="op-ico ai-open" name="open" :size="15" />打开工作副本…</span>
          <small>选择已检出的文件夹</small>
        </button>

        <div class="recent-list">
          <div
            v-for="r in recents"
            :key="r.path"
            class="recent"
            :class="{ active: isActiveRecent(r.path) }"
            :title="r.path"
            @click="openPath(r.path)"
          >
            <div class="recent-top">
              <b>{{ r.name }}</b>
              <button class="recent-x" title="移除记录" @click="removeRecent(r.path, $event)">×</button>
            </div>
            <span class="recent-path">{{ r.path }}</span>
            <div class="recent-meta">
              <span>r{{ r.revision }}</span>
              <span v-if="isActiveRecent(r.path) && loading && !entries.length">读取中…</span>
              <span v-else-if="isActiveRecent(r.path) && entries.length" :class="{ bad: conflictCount > 0 }">
                {{ entries.length }} 变更{{ conflictCount ? ` · ${conflictCount} 冲突` : "" }}
              </span>
              <span v-else-if="isActiveRecent(r.path)" class="ok">工作副本干净</span>
              <span v-else>{{ r.url }}</span>
            </div>
          </div>
          <div v-if="!recents.length" class="side-empty">
            还没有打开过工作副本。<br />点击上方选择文件夹，或从资源管理器右键打开。
          </div>
        </div>

        <div class="side-tools">
          <button class="side-tool" @click="openCheckout()">
            <span><AppIcon class="op-ico ai-checkout" name="checkout" :size="15" />检出新的工作副本…</span>
          </button>
          <div class="shell-card">
            <div class="shell-head">
              <span>资源管理器右键</span>
              <i :class="{ on: shellState.installed }">{{ shellState.installed ? "已注册" : "未注册" }}</i>
            </div>
            <p v-if="shellState.installed">右键工作副本文件夹 → ColaSvn → 更新 / 提交 / 还原 / 日志 / 清理 / 仓库浏览 / 主菜单 / 设置</p>
            <p v-else>注册后在资源管理器右键文件夹或文件即可直接操作，无需先打开本窗口。</p>
            <button v-if="!shellState.installed" class="side-btn" @click="installShell">注册右键菜单</button>
            <button v-else class="side-btn ghost" @click="uninstallShell">移除右键菜单</button>
          </div>
          <div class="svn-card" :class="{ bad: !svnState.available }">
            <span>{{ svnState.available ? "svn.exe" : "缺少 svn.exe" }}</span>
            <code :title="svnState.path || ''">{{ svnState.path || "点击设置" }}</code>
            <button class="side-btn ghost" @click="showSettings = true">{{ svnState.available ? "更改" : "去设置" }}</button>
          </div>
        </div>
      </aside>

      <main class="main">
        <div class="main-inner">
          <template v-if="hasWorkingCopy">
            <div class="command-bar">
              <div class="crumb" :title="scanTarget">
                <span class="repo">{{ repoLabel }}</span>
                <span class="sep">/</span>
                <span class="mono">{{ scanTarget }}</span>
              </div>
              <div class="cmd-actions">
                <button class="cmd" @click="logTarget = scanTarget"><AppIcon class="op-ico ai-log" name="log" :size="15" />日志</button>
                <button class="cmd" @click="openRepoBrowser()"><AppIcon class="op-ico ai-repobrowser" name="repobrowser" :size="15" />仓库浏览</button>
                <button class="cmd" @click="refreshStatus"><AppIcon class="op-ico ai-refresh" name="refresh" :size="15" />刷新</button>
                <button class="cmd" :disabled="!shellState.installed" @click="installShell" title="重新注册右键菜单"><img class="op-ico op-ico-logo" src="/icons/logo-tile.png" alt="" />右键菜单</button>
                <span class="spacer"></span>
                <button class="cmd" :disabled="Boolean(busyJob)" title="把工作副本切换到其他分支或标签" @click="openSwitch()"><AppIcon class="op-ico ai-switch" name="branch" :size="15" />切换…</button>
                <button class="cmd" :disabled="Boolean(busyJob)" @click="updatePath(scanTarget)"><AppIcon class="op-ico ai-update" name="update" :size="15" />更新</button>
                <button class="cmd primary" :disabled="Boolean(busyJob) || !commitEntryCount" @click="openCommit()">
                  <AppIcon class="op-ico ai-commit" name="commit" :size="15" />提交 {{ commitEntryCount }} 项…
                </button>
              </div>
            </div>

            <div v-if="errorBanner" class="banner error">
              <span>{{ errorBanner }}</span>
              <button class="link" @click="errorBanner = ''">关闭</button>
            </div>

            <section class="page-head">
              <div>
                <h1>检查修改</h1>
                <p class="page-sub">
                  <span class="mono">{{ scanTarget }}</span>
                  <span>· 与服务器比较</span>
                  <span v-if="loading" class="loading-tag">刷新中…</span>
                </p>
              </div>
              <div class="summary">
                <div class="sum-item"><b>{{ loading && !entries.length ? "…" : entries.length }}</b><span>项变更</span></div>
                <div class="sum-item bad"><b>{{ loading && !entries.length ? "…" : conflictCount }}</b><span>冲突</span></div>
                <div class="sum-item"><b>{{ loading && !entries.length ? "…" : (counts.unversioned || 0) }}</b><span>未受控</span></div>
                <div class="sum-item"><b>{{ loading && !entries.length ? "…" : (counts.missing || 0) }}</b><span>缺失</span></div>
                <div v-if="showIgnored" class="sum-item"><b>{{ loading && !entries.length ? "…" : (counts.ignored || 0) }}</b><span>已忽略</span></div>
              </div>
            </section>

            <div class="status-strip">
              <div class="strip-label">工作副本状态分布</div>
              <div class="strip-bar">
                <i v-for="s in statusDistribution" :key="s.k" :style="{ width: `${s.pct}%`, background: s.color }" :title="`${s.k}: ${s.n}`"></i>
                <i v-if="!statusDistribution.length" style="width: 100%; background: var(--surface-sunken)"></i>
              </div>
              <div class="strip-legend">
                <span v-if="loading && !entries.length">正在读取状态…</span>
                <span v-else-if="!entries.length">工作副本干净</span>
                <span v-else>{{ entries.length }} 项 · {{ conflictCount ? `${conflictCount} 项冲突` : "无冲突" }}</span>
              </div>
            </div>

            <div class="filter-row">
              <div class="tabs">
                <button v-for="t in tabs" :key="t.key" class="tab" :class="{ active: filter === t.key }" @click="filter = t.key">
                  {{ t.label }} <b>{{ t.n }}</b>
                </button>
              </div>
              <div class="filter-right">
                <button
                  v-if="filter === 'ignored'"
                  class="cmd ignore-add-btn"
                  type="button"
                  title="添加要忽略的文件名、文件夹名或通配符（写入 svn:ignore）"
                  @click="openIgnoreDialog"
                >
                  <AppIcon name="ignore" :size="14" />添加已忽略文件/文件夹…
                </button>
                <label class="search">
                  <span>⌕</span>
                  <input ref="searchInput" v-model="query" placeholder="筛选文件名或目录  Ctrl+F" />
                </label>
              </div>
            </div>

            <div class="content-grid" :class="{ 'no-inspector': !selectedEntry }">
              <section class="list-pane">
                <div class="list-wrap">
                  <table class="change-table">
                    <thead>
                      <tr><th>状态</th><th>名称</th><th>所在目录</th><th>版本</th></tr>
                    </thead>
                    <tbody>
                      <tr
                        v-for="e in filtered"
                        :key="e.path"
                        :class="{ active: selectedPath === e.path, conflict: e.conflicted }"
                        @click="selectEntry(e)"
                        @dblclick="openEntryCompare(e)"
                        @contextmenu="openContext($event, e)"
                      >
                        <td><span class="st" :class="statusClass(e.kind)"><i>{{ kindGlyph(e.kind) }}</i>{{ kindLabel(e.kind) }}</span></td>
                        <td><span class="fname">{{ e.name }}</span></td>
                        <td><span class="dir">{{ e.dir || "." }}</span></td>
                        <td><span class="rev">{{ e.revision ? `r${e.revision}` : "—" }}</span></td>
                      </tr>
                    </tbody>
                  </table>
                  <div v-if="!filtered.length" class="empty-state">
                    <template v-if="loading && !entries.length">
                      <div class="empty-mark spin">↻</div>
                      <h3>正在读取工作副本状态…</h3>
                      <p>正在扫描 {{ scanTarget }}，完成后会自动列出本地变更。</p>
                    </template>
                    <template v-else>
                      <div class="empty-mark">{{ entries.length ? "⌕" : "✓" }}</div>
                      <h3>{{ entries.length ? "没有匹配的文件" : "工作副本干净" }}</h3>
                      <p>{{ entries.length ? "换个筛选条件或清空搜索。" : "本地没有未提交的修改。可以更新到最新版本，或查看历史。" }}</p>
                      <div v-if="!entries.length" class="empty-actions">
                        <button class="cmd" :disabled="Boolean(busyJob)" @click="updatePath(scanTarget)"><AppIcon class="op-ico ai-update" name="update" :size="15" />更新</button>
                        <button class="cmd" @click="logTarget = scanTarget"><AppIcon class="op-ico ai-log" name="log" :size="15" />日志</button>
                      </div>
                    </template>
                  </div>
                </div>
                <div class="list-foot">
                  <span>{{ filtered.length }} / {{ entries.length }} 项</span>
                  <span class="mono">{{ scanTarget }}</span>
                </div>
              </section>

              <aside v-if="selectedEntry" class="inspector">
                <div class="ins-head">
                  <span>检查器</span>
                  <button class="link" @click="selectedPath = null">收起 →</button>
                </div>
                <div class="ins-file">
                  <div class="file-tile">▤</div>
                  <div class="file-meta">
                    <h2>{{ selectedEntry.name }}</h2>
                    <div class="fpath">{{ selectedEntry.dir || "." }}</div>
                    <span class="st small" :class="statusClass(selectedEntry.kind)"><i>{{ kindGlyph(selectedEntry.kind) }}</i>{{ kindLabel(selectedEntry.kind) }}</span>
                  </div>
                </div>
                <div class="ins-actions">
                  <template v-if="kindKey(selectedEntry.kind) === 'ignored'">
                    <button
                      class="btn-mini"
                      :disabled="Boolean(busyJob)"
                      title="从目录的 svn:ignore 中移除匹配本项的规则，移除后该项变为未受控"
                      @click="unignoreEntry(selectedEntry)"
                    >
                      <AppIcon class="op-ico ai-unignore" name="unignore" :size="15" />取消忽略
                    </button>
                    <button
                      class="btn-mini"
                      :disabled="Boolean(busyJob)"
                      title="执行 svn add --force，把被忽略规则屏蔽的项强制纳入版本控制"
                      @click="addIgnoredForce(selectedEntry)"
                    >
                      <AppIcon class="op-ico ai-add" name="add" :size="15" />强制加入版本控制
                    </button>
                    <button
                      class="btn-mini danger"
                      :disabled="Boolean(busyJob)"
                      title="从磁盘永久删除这个已忽略的文件或文件夹（不会提交到 SVN）"
                      @click="deleteIgnoredEntry(selectedEntry)"
                    >
                      <AppIcon class="op-ico" name="close" :size="15" />删除文件/文件夹…
                    </button>
                  </template>
                  <template v-else>
                    <button class="btn-mini" @click="logTarget = selectedEntry.path"><AppIcon class="op-ico ai-log" name="log" :size="15" />日志</button>
                    <button v-if="kindKey(selectedEntry.kind) === 'unversioned'" class="btn-mini" @click="addUnversioned(selectedEntry)"><AppIcon class="op-ico ai-add" name="add" :size="15" />加入版本控制</button>
                    <button v-else class="btn-mini" @click="revertEntry(selectedEntry)"><AppIcon class="op-ico ai-revert" name="revert" :size="15" />还原…</button>
                    <button
                      v-if="kindKey(selectedEntry.kind) === 'unversioned'"
                      class="btn-mini"
                      :disabled="Boolean(busyJob)"
                      title="把本项的名字追加到父目录的 svn:ignore，加入后不再出现在未受控列表"
                      @click="ignoreEntry(selectedEntry)"
                    >
                      <AppIcon class="op-ico ai-ignore" name="ignore" :size="15" />忽略
                    </button>
                    <template v-if="selectedEntry.conflicted">
                      <button
                        class="btn-mini resolve-theirs"
                        :disabled="Boolean(busyJob) || Boolean(resolvingConflict)"
                        title="采用 SVN 上的版本覆盖本地文件并清除冲突（会先备份当前文件）"
                        @click="resolveConflictEntry(selectedEntry, 'theirs-full')"
                      >
                        <AppIcon class="op-ico ai-resolve" name="resolve" :size="15" />{{ resolvingConflict === selectedEntry.path ? "处理中…" : "用它的（SVN 上的）" }}
                      </button>
                      <button
                        class="btn-mini resolve-mine"
                        :disabled="Boolean(busyJob) || Boolean(resolvingConflict)"
                        title="保留本地版本并清除冲突"
                        @click="resolveConflictEntry(selectedEntry, 'mine-full')"
                      >
                        <AppIcon class="op-ico ai-commit" name="commit" :size="15" />用我的
                      </button>
                      <button class="btn-mini" :disabled="Boolean(busyJob) || Boolean(resolvingConflict)" @click="api.openMergeWindow(selectedEntry.path)">
                        <AppIcon class="op-ico ai-diff" name="diff" :size="15" />打开合并
                      </button>
                      <button class="btn-mini danger" :disabled="Boolean(busyJob) || Boolean(resolvingConflict)" @click="resolveEntry(selectedEntry)"><AppIcon class="op-ico ai-resolve" name="resolve" :size="15" />标记为解决</button>
                    </template>
                  </template>
                  <button class="btn-mini" @click="api.openPath(selectedEntry.path)"><AppIcon class="op-ico ai-open" name="open" :size="15" />打开位置</button>
                </div>

                <div class="meta-grid">
                  <div><span>路径</span><code :title="selectedEntry.path">{{ selectedEntry.relPath }}</code></div>
                  <div><span>状态</span><b>{{ kindLabel(selectedEntry.kind) }}{{ selectedEntry.propsModified && kindKey(selectedEntry.kind) !== "normal" ? " · 属性变更" : "" }}{{ selectedEntry.treeConflicted ? " · 树冲突" : "" }}</b></div>
                  <div><span>基准版本</span><b>{{ selectedEntry.revision ? `r${selectedEntry.revision}` : "—" }}</b></div>
                </div>

                <div class="ins-tabs">
                  <button class="ins-tab" :class="{ active: selectedTab === 'diff' }" @click="selectedTab = 'diff'">差异</button>
                  <button class="ins-tab" :class="{ active: selectedTab === 'detail' }" @click="selectedTab = 'detail'">详情</button>
                </div>
                <div v-if="selectedTab === 'diff'" class="diff-pane">
                  <div class="diff-head">
                    <span class="mono">{{ selectedEntry.relPath }}</span>
                    <span v-if="kindKey(selectedEntry.kind) !== 'ignored' && diffText">{{ diffLines.filter((l) => l.cls === 'add').length }} + / {{ diffLines.filter((l) => l.cls === 'rem').length }} −</span>
                  </div>
                  <div v-if="kindKey(selectedEntry.kind) === 'ignored'" class="ignore-pane">
                    <div v-if="ignoreInfoLoading" class="pane-state">正在分析忽略规则…</div>
                    <dl v-else-if="ignoreInfo" class="kv ignore-kv">
                      <dt>忽略来源</dt>
                      <dd v-if="ignoreInfo.svnIgnorePattern">目录 svn:ignore</dd>
                      <dd v-else-if="ignoreInfo.globalIgnorePattern">全局忽略规则（{{ ignoreInfo.globalIgnoreSource }}）</dd>
                      <dd v-else>未找到匹配的忽略规则（可能来自上级目录或 svn:global-ignores）</dd>
                      <dt>匹配规则</dt>
                      <dd><code class="ignore-pat">{{ ignoreInfo.svnIgnorePattern || ignoreInfo.globalIgnorePattern || "—" }}</code></dd>
                      <dt>规则目录</dt>
                      <dd>{{ ignoreInfo.parent }}</dd>
                      <dt>该目录 svn:ignore</dt>
                      <dd>
                        <ul v-if="ignoreInfo.svnIgnorePatterns.length" class="ignore-rule-list">
                          <li v-for="p in ignoreInfo.svnIgnorePatterns" :key="p" :class="{ hit: p === ignoreInfo.svnIgnorePattern }"><code>{{ p }}</code></li>
                        </ul>
                        <span v-else>（未设置）</span>
                      </dd>
                    </dl>
                    <div v-else class="pane-state">这个文件或目录被 svn:ignore / 全局忽略规则屏蔽，不参与加入版本控制或提交。</div>
                    <p v-if="ignoreInfo && ignoreInfo.svnIgnorePattern" class="ignore-tip">点「取消忽略」会从该目录的 svn:ignore 中移除命中的规则，之后它变为未受控；规则是目录的版本化属性，提交后对其他同事生效。</p>
                    <p v-else-if="ignoreInfo && ignoreInfo.globalIgnorePattern" class="ignore-tip">全局忽略无法在单个目录取消；可点「强制加入版本控制」把它纳入版本控制，或修改 SVN 配置文件的 global-ignores。</p>
                  </div>
                  <div v-else-if="diffLoading" class="pane-state">正在读取差异…</div>
                  <div v-else-if="diffError" class="pane-state error">{{ diffError }}</div>
                  <div v-else class="diff-body">
                    <div v-for="(l, i) in diffLines" :key="i" class="dline" :class="l.cls">
                      <span class="no">{{ i + 1 }}</span>
                      <code>{{ l.line || " " }}</code>
                    </div>
                  </div>
                </div>
                <div v-else class="detail-pane">
                  <dl class="kv">
                    <dt>绝对路径</dt><dd>{{ selectedEntry.path }}</dd>
                    <dt>工作副本根</dt><dd>{{ wcRoot }}</dd>
                    <dt>仓库 URL</dt><dd>{{ wcUrl }}</dd>
                    <dt>仓库 UUID</dt><dd>{{ wcUuid }}</dd>
                    <dt>状态</dt><dd>{{ kindLabel(selectedEntry.kind) }}</dd>
                    <dt>属性修改</dt><dd>{{ selectedEntry.propsModified ? "是" : "否" }}</dd>
                    <dt>树冲突</dt><dd>{{ selectedEntry.treeConflicted ? "是" : "否" }}</dd>
                  </dl>
                </div>
              </aside>
            </div>
          </template>

          <section v-else class="welcome">
            <div class="welcome-mark"><img src="/icons/logo-tile.png" alt="ColaSvn" /></div>
            <h1>打开一个 SVN 工作副本</h1>
            <p>选择已经检出的文件夹，或者从资源管理器里右键工作副本文件夹 → ColaSvn。ColaSvn 会直接调用真实 <code>svn.exe</code> 读取状态、更新和提交。</p>
            <div class="welcome-actions">
              <button class="cmd primary" @click="openFolder"><AppIcon class="op-ico ai-open" name="open" :size="15" />打开工作副本…</button>
              <button class="cmd" @click="openCheckout()"><AppIcon class="op-ico ai-checkout" name="checkout" :size="15" />检出新的工作副本…</button>
              <button class="cmd" @click="showSettings = true"><AppIcon class="op-ico ai-settings" name="settings" :size="15" />配置 svn.exe</button>
            </div>
            <div class="welcome-cards">
              <div><b>右键更新</b><span>在文件夹右键 → ColaSvn → 更新，直接执行真实 svn update。</span></div>
              <div><b>右键提交</b><span>列出真实 svn status，冲突时阻止提交，提交后得到真实 revision。</span></div>
              <div><b>日志</b><span>默认 --stop-on-copy -l 30，无返回可停止并保留已有结果。</span></div>
            </div>
          </section>
        </div>

        <footer class="jobbar">
          <template v-if="lastJob">
            <span class="job-icon" :class="{ bad: !lastJob.ok }">{{ lastJob.ok ? "✓" : "!" }}</span>
            <span class="job-text">{{ lastJob.title }}</span>
            <button class="link" @click="jobModal = { title: lastJob.title, ok: lastJob.ok, output: jobModal?.output || '点击查看最近任务输出' }">查看输出</button>
          </template>
          <template v-else>
            <span class="job-icon">▤</span>
            <span class="job-text">{{ current ? `当前版本 r${current.revision} · ${entries.length} 项本地变更` : "没有打开工作副本" }}</span>
          </template>
          <span class="job-right">{{ busyJob || (loading ? "读取状态中…" : "") }}</span>
        </footer>
      </main>
    </div>

    <div v-if="contextMenu" class="ctx-menu" :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }" @click.stop>
      <template v-if="kindKey(contextMenu.entry.kind) === 'ignored'">
        <button @click="ctxUnignore(contextMenu.entry)"><AppIcon class="op-ico ai-unignore" name="unignore" :size="15" />取消忽略</button>
        <button @click="ctxAddForce(contextMenu.entry)"><AppIcon class="op-ico ai-add" name="add" :size="15" />强制加入版本控制</button>
        <hr />
        <button @click="ctxDeleteIgnored(contextMenu.entry)"><AppIcon class="op-ico ai-revert" name="revert" :size="15" />删除文件/文件夹…</button>
        <hr />
        <button @click="ctxOpen(contextMenu.entry)"><AppIcon class="op-ico ai-open" name="open" :size="15" />打开位置</button>
      </template>
      <template v-else>
        <template v-if="contextMenu.entry.conflicted">
          <button :disabled="Boolean(busyJob) || Boolean(resolvingConflict)" @click="ctxResolveConflict(contextMenu.entry, 'theirs-full')"><AppIcon class="op-ico ai-resolve" name="resolve" :size="15" />用它的（SVN 上的）</button>
          <button :disabled="Boolean(busyJob) || Boolean(resolvingConflict)" @click="ctxResolveConflict(contextMenu.entry, 'mine-full')"><AppIcon class="op-ico ai-commit" name="commit" :size="15" />用我的</button>
          <button :disabled="Boolean(busyJob) || Boolean(resolvingConflict)" @click="ctxOpenMerge(contextMenu.entry)"><AppIcon class="op-ico ai-diff" name="diff" :size="15" />打开冲突合并…</button>
          <hr />
        </template>
        <button @click="ctxLog(contextMenu.entry)"><AppIcon class="op-ico ai-log" name="log" :size="15" />日志</button>
        <button @click="ctxDiff(contextMenu.entry)"><AppIcon class="op-ico ai-diff" name="diff" :size="15" />查看差异</button>
        <hr />
        <button @click="ctxCommit(contextMenu.entry)"><AppIcon class="op-ico ai-commit" name="commit" :size="15" />提交…</button>
        <button v-if="kindKey(contextMenu.entry.kind) === 'unversioned'" @click="ctxAdd(contextMenu.entry)"><AppIcon class="op-ico ai-add" name="add" :size="15" />加入版本控制</button>
        <button v-else @click="ctxRevert(contextMenu.entry)"><AppIcon class="op-ico ai-revert" name="revert" :size="15" />还原…</button>
        <button v-if="kindKey(contextMenu.entry.kind) === 'unversioned'" @click="ctxIgnore(contextMenu.entry)"><AppIcon class="op-ico ai-ignore" name="ignore" :size="15" />忽略（加入 svn:ignore）</button>
        <button v-if="contextMenu.entry.conflicted" @click="ctxResolve(contextMenu.entry)"><AppIcon class="op-ico ai-resolve" name="resolve" :size="15" />标记为解决</button>
        <hr />
        <button @click="ctxOpen(contextMenu.entry)"><AppIcon class="op-ico ai-open" name="open" :size="15" />打开位置</button>
      </template>
    </div>

    <LogDialog v-if="logTarget" :target="logTarget" @close="logTarget = null" />

    <RepoBrowser
      v-if="repoBrowser"
      :start-url="repoBrowser.startUrl"
      :repo-root="repoBrowser.repoRoot"
      pick-label="检出此路径…"
      @close="repoBrowser = null"
      @pick="(url) => { repoBrowser = null; openCheckout(url); }"
    />

    <CommitDialog
      v-if="showCommit && current"
      :root="current.root"
      :scope="scopePath"
      :entries="entries"
      :preselect="commitPreselect"
      @close="showCommit = false"
      @committed="onCommitted"
    />

    <div v-if="diffModal" class="modal-mask" @mousedown.self="diffModal = null">
      <section class="simple-modal diff-modal">
        <header><b>差异 · {{ basename(diffModal.path) }}</b><button class="icon-btn" @click="diffModal = null">✕</button></header>
        <div class="modal-sub mono">{{ diffModal.path }}</div>
        <div class="diff-modal-body">
          <div v-if="diffModal.loading" class="pane-state">正在读取差异…</div>
          <div v-else-if="diffModal.error" class="pane-state error">{{ diffModal.error }}</div>
          <pre v-else>{{ diffModal.text }}</pre>
        </div>
      </section>
    </div>

    <div v-if="confirmState" class="modal-mask" @mousedown.self="confirmState = null">
      <section class="simple-modal confirm-modal">
        <header><b>{{ confirmState.title }}</b><button class="icon-btn" @click="confirmState = null">✕</button></header>
        <p>{{ confirmState.body }}</p>
        <footer>
          <button class="cmd" @click="confirmState = null">取消</button>
          <button class="cmd" :class="confirmState.danger ? 'danger' : 'primary'" @click="runConfirm">{{ confirmState.label }}</button>
        </footer>
      </section>
    </div>

    <div v-if="jobModal" class="modal-mask" @mousedown.self="jobModal = null">
      <section class="simple-modal job-modal">
        <header><b>{{ jobModal.title }}</b><button class="icon-btn" @click="jobModal = null">✕</button></header>
        <pre>{{ jobModal.output }}</pre>
        <footer><button class="cmd" @click="jobModal = null">关闭</button></footer>
      </section>
    </div>

    <SwitchDialog
      v-if="showSwitch && current"
      :root="current.root"
      :dirty-count="switchDirtyCount"
      @close="showSwitch = false"
      @done="onSwitchDone"
    />

    <CheckoutDialog
      v-if="showCheckout"
      :initial-url="checkoutSeedUrl"
      :initial-dest="checkoutSeedDest"
      :default-root-url="current?.url || current?.repoRoot || ''"
      @close="showCheckout = false"
      @done="onCheckoutDone"
    />

    <div v-if="ignoreDialog" class="modal-mask" @mousedown.self="!ignoreDialog.busy && (ignoreDialog = null)">
      <section class="simple-modal ignore-modal">
        <header><b>添加已忽略文件 / 文件夹</b><button class="icon-btn" :disabled="ignoreDialog.busy" @click="ignoreDialog = null">✕</button></header>
        <div class="ignore-form">
          <p class="ignore-desc">选择磁盘上的文件或文件夹，或直接填写文件名 / 文件夹名 / 通配符；规则会写入其所在目录的 <code>svn:ignore</code> 属性，只匹配该目录的<strong>直接子项</strong>。</p>
          <div class="ignore-pick-row">
            <button class="cmd primary" type="button" :disabled="ignoreDialog.busy" @click="pickIgnoreDialogFile">选择文件加入忽略…</button>
            <button class="cmd" type="button" :disabled="ignoreDialog.busy" @click="pickIgnoreDialogFolder">选择文件夹加入忽略…</button>
          </div>
          <label>规则所在目录
            <div class="ignore-dir-row">
              <input v-model="ignoreDialog.dir" class="mono" placeholder="例如 G:\gexuan\p4\client" spellcheck="false" :disabled="ignoreDialog.busy" />
              <button class="cmd" type="button" :disabled="ignoreDialog.busy" @click="pickIgnoreDialogDir">选择规则目录…</button>
            </div>
          </label>
          <label>要忽略的文件 / 文件夹名或通配符（每行一条）
            <textarea v-model="ignoreDialog.patternsText" rows="4" class="mono" placeholder="例如：debug.log、*.tmp、build（每行一条）" spellcheck="false" :disabled="ignoreDialog.busy"></textarea>
          </label>
          <p class="ignore-hint">例：<code>temp.log</code> 只忽略该目录下的同名文件；<code>*.log</code> 忽略该目录下所有 .log 文件；<code>cache</code> 忽略该目录下的 cache 文件夹及其全部内容。规则不能包含路径分隔符。</p>
          <div v-if="ignoreDialog.error" class="banner error">{{ ignoreDialog.error }}</div>
        </div>
        <footer>
          <button class="cmd" :disabled="ignoreDialog.busy" @click="ignoreDialog = null">取消</button>
          <button class="cmd primary" :disabled="ignoreDialog.busy" @click="submitIgnoreDialog">{{ ignoreDialog.busy ? "写入中…" : "写入 svn:ignore" }}</button>
        </footer>
      </section>
    </div>

    <div v-if="showSettings" class="modal-mask" @mousedown.self="showSettings = false">
      <section class="simple-modal settings-modal">
        <header><b>设置</b><button class="icon-btn" @click="showSettings = false">✕</button></header>
        <div class="settings-block">
          <b>日志界面风格</b>
          <p>A / C / D 为白天浅色，B 为黑夜深色。选择后所有日志窗口立即生效，并保存到本机。</p>
          <div class="log-style-grid">
            <button
              v-for="s in LOG_STYLES"
              :key="s.id"
              type="button"
              class="log-style-card"
              :class="[`style-${s.id}`, { active: logStyle === s.id }]"
              @click="setLogStyle(s.id)"
            >
              <span class="ls-preview" aria-hidden="true"><i></i><i></i><i></i></span>
              <span class="ls-body">
                <b>{{ s.name }}</b>
                <em>{{ s.mode === "dark" ? "黑夜" : "白天" }}</em>
                <small>{{ s.desc }}</small>
              </span>
            </button>
          </div>
        </div>
        <div class="settings-block">
          <b>svn.exe 路径</b>
          <p>ColaSvn 自带一份私有 SVN CLI 运行时，默认优先使用它；也可以在下面自动扫描系统查找本机 svn.exe，或手动填写路径。选择会保存到本机。</p>
          <div class="path-row">
            <input v-model="svnPathInput" placeholder="C:\Program Files\TortoiseSVN\bin\svn.exe" />
            <button class="cmd" @click="saveSvnPath">保存</button>
            <button class="cmd" :disabled="svnSearching" @click="autoFindSvn">{{ svnSearching ? "查找中…" : "自动查找" }}</button>
          </div>
          <div class="settings-status" :class="{ bad: !svnState.available }">
            {{ svnState.available ? `当前可用：${svnState.path}${svnState.version ? `（svn ${svnState.version}）` : ""}` : "当前未找到可用的 svn.exe" }}
            <button class="link" style="margin-left:8px" @click="resetSvnPath">恢复自动检测</button>
          </div>
          <div v-if="svnSearching" class="settings-status">正在扫描系统与固定磁盘，查找 svn.exe…</div>
          <div v-if="svnCandidates.length" class="svn-candidates">
            <div class="svn-cand-title">找到 {{ svnCandidates.length }} 个 svn.exe</div>
            <div v-for="c in svnCandidates" :key="c.path" class="svn-cand" :class="{ active: svnState.path === c.path }">
              <div class="svn-cand-main">
                <b class="mono">{{ c.path }}</b>
                <small>{{ c.source }}<template v-if="c.version"> · svn {{ c.version }}</template></small>
              </div>
              <button class="cmd" @click="useSvnCandidate(c)">{{ svnState.path === c.path ? "当前" : "使用" }}</button>
            </div>
          </div>
        </div>
        <div class="settings-block">
          <b>TAPD 集成</b>
          <p>
            在 TAPD 右上角「我的设置 → 个人访问令牌」创建令牌后粘贴到这里；令牌只保存在本机（%APPDATA%\ColaSvn\tapd.json），调用 api.tapd.cn。配置好后，提交窗口会显示「TAPD 关联」按钮，可选择需求 / 缺陷并把编号和名称写进提交说明。
          </p>
          <div class="path-row">
            <input v-model="tapdCfg.token" type="password" autocomplete="off" placeholder="粘贴 TAPD 个人访问令牌" />
            <button class="cmd primary" :disabled="tapdChecking" @click="saveAndCheckTapd">
              {{ tapdChecking ? "校验中…" : "保存并校验" }}
            </button>
          </div>
          <div v-if="tapdProjects.length" class="path-row">
            <select v-model="tapdCfg.workspace_id" class="tapd-select" @change="saveTapdSelection">
              <option v-for="p in tapdProjects" :key="p.id" :value="p.id">{{ p.name }}（{{ p.id }}）</option>
            </select>
            <input v-model="tapdCfg.username" placeholder="你的 TAPD 昵称，如 G葛玄" @keydown.enter="saveTapdSelection" />
            <button class="cmd" @click="saveTapdSelection">保存</button>
          </div>
          <div v-else-if="tapdCfg.workspace_id" class="path-row">
            <input :value="`${tapdCfg.workspace_name || tapdCfg.workspace_id}（${tapdCfg.workspace_id}）`" disabled />
          </div>
          <div v-if="tapdProjects.length" class="settings-status tapd-hint">
            选择项目；昵称用于筛选「我待办 / 我负责」的需求和缺陷，填 TAPD 上显示的名字（如 G葛玄）。
          </div>
          <div v-if="tapdStatus" class="settings-status" :class="{ bad: tapdStatus.kind === 'err' }">{{ tapdStatus.text }}</div>
        </div>
        <div class="settings-block">
          <b>检查修改</b>
          <p>被 svn:ignore 或全局忽略规则屏蔽的项默认不显示。开启后会向 svn status 传入 --no-ignore，可查看被忽略的文件和目录（大目录扫描会稍慢）。</p>
          <label class="settings-toggle">
            <input v-model="showIgnored" type="checkbox" />
            <span>显示被忽略 / 屏蔽的项</span>
          </label>
        </div>
        <div class="settings-block">
          <b>资源管理器右键菜单</b>
          <p>注册后可在资源管理器文件夹/文件右键 → ColaSvn 直接更新、提交、日志、仓库浏览、还原等。</p>
          <div class="settings-status" :class="{ bad: !shellState.installed }">
            {{ shellState.installed ? `已注册：${shellState.exePath || shellState.currentExe}` : "尚未注册" }}
          </div>
          <div class="settings-actions">
            <button v-if="!shellState.installed" class="cmd primary" @click="installShell">注册右键菜单</button>
            <button v-else class="cmd" @click="uninstallShell">移除右键菜单</button>
          </div>
        </div>
        <footer><button class="cmd" @click="showSettings = false">完成</button></footer>
      </section>
    </div>

    <div v-if="toast" class="toast" :class="toast.kind">{{ toast.text }}</div>
  </div>
</template>

<style scoped>
.app-shell{height:100vh;display:flex;flex-direction:column;background:var(--page);color:var(--ink)}
.topbar{height:48px;flex:none;display:flex;align-items:center;gap:22px;padding:0 14px;background:var(--surface);border-bottom:1px solid var(--line-strong)}
.brand{display:flex;align-items:center;gap:8px}
.brand-mark{width:28px;height:28px;display:grid;place-items:center;background:transparent;color:var(--on-accent);border-radius:6px;overflow:hidden;flex:none}
.brand-mark img{width:28px;height:28px;display:block;object-fit:contain}
.op-ico{width:14px;height:14px;display:inline-block;vertical-align:-2px;flex:none;border-radius:3px;object-fit:contain}
.op-ico-logo{width:15px;height:15px}
.icon-btn-img{width:16px;height:16px;display:block;border-radius:3px;object-fit:contain}
.brand b{font-family:var(--display);font-size:18px;letter-spacing:-.02em}
.brand-sub{font-size:10px;letter-spacing:.16em;color:var(--ink-muted);border-left:1px solid var(--line-strong);padding-left:9px;line-height:1.2}
.modes{display:flex;align-items:center;gap:4px;height:100%}
.mode{font-size:13px;font-weight:600;color:var(--ink-muted);padding:0 10px;height:100%;display:flex;align-items:center;border-bottom:2px solid transparent}
.mode.active{color:var(--ink);border-bottom-color:var(--accent)}
.top-right{margin-left:auto;display:flex;align-items:center;gap:5px}
.conn{display:flex;align-items:center;gap:7px;border:0;background:transparent;color:var(--ink-muted);font-size:11.5px;padding:4px 8px;border-right:1px solid var(--line);margin-right:4px}
.conn i{width:7px;height:7px;background:var(--ok);display:block;border-radius:50%}
.conn.off{color:var(--danger-ink)}
.conn.off i{background:var(--danger)}
.lang-switch{display:flex;align-items:center;border:1px solid var(--line-strong);border-radius:3px;overflow:hidden;height:26px;margin-right:4px}
.lang-switch button{border:0;background:transparent;color:var(--ink-muted);font-size:10.5px;padding:0 7px;height:100%;font-weight:600}
.lang-switch button.active{background:var(--ink);color:var(--page)}
.icon-btn{width:30px;height:30px;display:grid;place-items:center;border:0;background:transparent;color:var(--ink-soft);border-radius:3px;font-size:16px}
.icon-btn:hover{background:var(--surface-raised)}
.app-body{flex:1;display:flex;min-height:0}
.sidebar{width:230px;flex:none;background:var(--sidebar);color:var(--sidebar-text);display:flex;flex-direction:column;min-height:0}
.side-head{display:flex;justify-content:space-between;align-items:center;padding:14px 12px 8px}
.side-kicker{font-size:9px;letter-spacing:.18em;color:var(--sidebar-muted)}
.side-head h2{font-size:15px;font-weight:700;margin-top:2px}
.side-head small{font-weight:400;color:var(--sidebar-muted);font-family:var(--mono);margin-left:4px}
.side-add{width:28px;height:28px;background:var(--sidebar-hover);border:1px solid rgba(255,255,255,.12);color:var(--sidebar-text);border-radius:3px;font-size:17px;display:grid;place-items:center}
.open-btn{margin:0 12px 10px;border:1px solid rgba(255,255,255,.14);background:transparent;color:var(--sidebar-text);padding:7px 9px;border-radius:3px;display:flex;flex-direction:column;align-items:flex-start;gap:1px}
.open-btn:hover{background:var(--sidebar-hover)}
.open-btn span{font-size:12px;font-weight:600}
.open-btn .open-main{display:inline-flex;align-items:center;gap:6px}
.open-btn small{font-size:10px;color:var(--sidebar-muted)}
.recent-list{flex:1;overflow:auto;padding:0 6px}
.recent{padding:8px 8px 9px;border-left:3px solid transparent;cursor:pointer;border-radius:2px;margin-bottom:2px}
.recent:hover{background:var(--sidebar-hover)}
.recent.active{background:var(--sidebar-hover);border-left-color:var(--accent)}
.recent-top{display:flex;justify-content:space-between;gap:6px;align-items:center}
.recent b{font-size:12.5px;font-weight:650;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.recent-x{border:0;background:transparent;color:var(--sidebar-muted);font-size:14px;opacity:0;padding:0 2px}
.recent:hover .recent-x{opacity:1}
.recent-path{display:block;font-family:var(--mono);font-size:9.5px;color:var(--sidebar-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin:3px 0 5px}
.recent-meta{display:flex;gap:7px;font-size:10px;color:var(--sidebar-muted);align-items:center}
.recent-meta .bad{color:#f1a296;font-weight:600}
.recent-meta .ok{color:#90d0ae}
.side-empty{padding:16px 8px;font-size:10.5px;line-height:1.7;color:var(--sidebar-muted)}
.side-tools{flex:none;border-top:1px solid rgba(255,255,255,.1);padding:10px 12px 12px;display:flex;flex-direction:column;gap:9px}
.side-tool{border:0;background:transparent;color:var(--sidebar-text);text-align:left;font-size:11.5px;padding:2px 0;display:inline-flex;align-items:center}
.side-tool span{display:inline-flex;align-items:center;gap:6px}
.side-tool:hover{color:#fff}
.shell-card,.svn-card{border:1px solid rgba(255,255,255,.12);padding:8px 9px;display:flex;flex-direction:column;gap:5px;border-radius:3px}
.shell-head{display:flex;justify-content:space-between;font-size:10.5px;color:var(--sidebar-muted)}
.shell-head i{font-style:normal;color:#90d0ae}
.shell-head i.on{color:#90d0ae}
.shell-card p{font-size:10px;line-height:1.55;color:var(--sidebar-muted)}
.side-btn{height:25px;border:1px solid rgba(255,255,255,.18);background:var(--accent);color:var(--on-accent);font-size:10.5px;font-weight:600;border-radius:3px}
.side-btn.ghost{background:transparent;color:var(--sidebar-text)}
.svn-card.bad{border-color:rgba(241,162,150,.35)}
.svn-card span{font-size:10.5px;color:var(--sidebar-muted)}
.svn-card code{font-family:var(--mono);font-size:9px;color:var(--sidebar-text);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.main{flex:1;min-width:0;display:flex;flex-direction:column;background:var(--page)}
.main-inner{flex:1;overflow:auto;padding:12px 18px 0;min-height:0}
.command-bar{display:flex;align-items:center;gap:14px;height:38px;border-bottom:1px solid var(--line);margin-bottom:8px}
.crumb{display:flex;align-items:center;gap:7px;min-width:0;font-size:12px;color:var(--ink-soft)}
.crumb .repo{font-weight:700;color:var(--ink);white-space:nowrap}
.crumb .sep{color:var(--ink-muted)}
.crumb .mono{font-family:var(--mono);font-size:10.5px;color:var(--ink-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.cmd-actions{display:flex;align-items:center;gap:6px;margin-left:auto;flex:none}
.spacer{width:12px}
.cmd{height:30px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:11.5px;padding:0 10px;white-space:nowrap;display:inline-flex;align-items:center;gap:5px}
.cmd:hover{border-color:var(--ink-muted);color:var(--ink)}
.cmd:disabled{opacity:.4}
.cmd.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.cmd.primary:hover{background:var(--accent-hover)}
.cmd.danger{background:var(--danger);border-color:var(--danger);color:#fff;font-weight:700}
.banner{display:flex;justify-content:space-between;gap:12px;padding:8px 10px;font-size:12px;margin-bottom:8px;border-left:3px solid var(--danger);background:var(--danger-bg);color:var(--danger-ink)}
.link{border:0;background:transparent;color:var(--accent-ink);font-size:11.5px;padding:0 3px;font-weight:600}
.link:hover{text-decoration:underline}
.page-head{display:flex;justify-content:space-between;align-items:flex-end;gap:16px;padding:8px 0 6px}
.page-head h1{font-family:var(--display);font-size:31px;line-height:1.1;letter-spacing:-.025em;font-weight:700}
.page-sub{font-size:11px;color:var(--ink-muted);margin-top:6px;display:flex;gap:6px;align-items:center;flex-wrap:wrap}
.page-sub .mono{font-size:10.5px}
.loading-tag{color:var(--accent-ink)}
.summary{display:flex;gap:24px;align-items:flex-end;padding-bottom:3px}
.sum-item{display:flex;flex-direction:column;align-items:flex-end;gap:1px}
.sum-item b{font-family:var(--display);font-size:23px;line-height:1;font-weight:700}
.sum-item span{font-size:10.5px;color:var(--ink-muted)}
.sum-item.bad b{color:var(--danger)}
.status-strip{padding:8px 0 9px;border-bottom:1px solid var(--line)}
.strip-label{font-size:10.5px;color:var(--ink-muted);margin-bottom:6px}
.strip-bar{height:12px;display:flex;gap:1px;background:var(--surface-sunken)}
.strip-bar i{display:block;height:100%}
.strip-legend{margin-top:5px;font-size:10.5px;color:var(--ink-muted);text-align:right}
.filter-row{display:flex;justify-content:space-between;align-items:center;gap:14px;padding:8px 0;border-bottom:1px solid var(--line)}
.tabs{display:flex;gap:2px;flex-wrap:wrap}
.tab{height:25px;border:0;background:transparent;border-radius:3px;padding:0 8px;color:var(--ink-muted);font-size:11px;display:flex;align-items:center;gap:4px}
.tab b{font-family:var(--mono);font-size:9.5px;font-weight:500}
.tab:hover{background:var(--surface-raised)}
.tab.active{background:var(--ink);color:var(--page)}
.search{display:flex;align-items:center;gap:5px;border:1px solid var(--line-strong);background:var(--surface);border-radius:3px;padding:0 7px;height:27px;width:220px;flex:none}
.search span{color:var(--ink-muted)}
.search input{border:0;background:transparent;height:25px;width:100%;font-size:11.5px}
.content-grid{display:grid;grid-template-columns:minmax(0,1fr) 350px;gap:16px;align-items:start;padding-top:10px}
.content-grid.no-inspector{grid-template-columns:minmax(0,1fr)}
.list-pane{min-width:0;background:var(--surface);border:1px solid var(--line);display:flex;flex-direction:column}
.list-wrap{min-height:300px;max-height:calc(100vh - 360px);overflow:auto}
.change-table{width:100%;border-collapse:collapse;font-size:11.5px}
.change-table th{height:28px;text-align:left;font-weight:500;font-size:10px;color:var(--ink-muted);text-transform:uppercase;letter-spacing:.06em;border-bottom:1px solid var(--line);background:var(--surface-raised);padding:0 8px;position:sticky;top:0;z-index:1}
.change-table th:nth-child(1){width:82px}.change-table th:nth-child(4){width:58px;text-align:right}
.change-table td{padding:0 8px;height:37px;border-bottom:1px solid var(--line);white-space:nowrap}
.change-table tbody tr{cursor:default}
.change-table tbody tr:hover{background:var(--surface-raised)}
.change-table tbody tr.active{background:var(--accent-soft);box-shadow:inset 3px 0 0 var(--accent)}
.change-table tbody tr.conflict{background:rgba(161,45,34,.045)}
.change-table tbody tr.conflict.active{background:var(--danger-bg)}
.st{display:inline-flex;align-items:center;gap:4px;font-size:10.5px;font-weight:600}
.st i{font-style:normal;font-family:var(--mono);font-weight:700;display:inline-grid;place-items:center;width:14px;height:14px;font-size:10px}
.st.k-modified{color:var(--warning)}.st.k-added{color:var(--ok)}.st.k-deleted{color:var(--danger)}.st.k-conflicted{color:var(--danger-ink)}.st.k-unversioned{color:var(--info)}.st.k-missing{color:var(--ink-muted)}.st.k-ignored{color:var(--ink-muted);opacity:.75}
.fname{font-weight:650;color:var(--ink);font-size:11.5px}
.dir{font-family:var(--mono);font-size:10px;color:var(--ink-muted)}
.rev{font-family:var(--mono);font-size:10px;color:var(--ink-muted);display:block;text-align:right}
.empty-state{padding:54px 20px 60px;display:flex;flex-direction:column;align-items:center;gap:8px;text-align:center}
.empty-mark{width:42px;height:42px;display:grid;place-items:center;background:var(--surface-raised);border:1px solid var(--line);color:var(--ink-muted);font-size:20px}
.empty-mark.spin{animation:colasvn-spin 1.1s linear infinite;color:var(--accent-ink)}
@keyframes colasvn-spin{from{transform:rotate(0deg)}to{transform:rotate(360deg)}}
.empty-state h3{font-size:15px}
.empty-state p{font-size:11.5px;color:var(--ink-muted);max-width:360px;line-height:1.7}
.empty-actions{display:flex;gap:8px;margin-top:6px}
.list-foot{height:30px;display:flex;align-items:center;justify-content:space-between;padding:0 10px;border-top:1px solid var(--line);font-size:10px;color:var(--ink-muted);background:var(--surface-raised)}
.list-foot .mono{font-size:9.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin-left:12px}
.inspector{background:var(--surface);border:1px solid var(--line);min-width:0;max-height:calc(100vh - 142px);display:flex;flex-direction:column;overflow:auto}
.ins-head{height:30px;display:flex;align-items:center;justify-content:space-between;padding:0 10px 0 12px;border-bottom:1px solid var(--line);font-size:10px;letter-spacing:.08em;color:var(--ink-muted);text-transform:uppercase;flex:none}
.ins-file{display:flex;gap:10px;padding:12px 12px 8px;align-items:flex-start}
.file-tile{width:34px;height:34px;background:var(--surface-raised);border:1px solid var(--line);display:grid;place-items:center;color:var(--ink-soft);flex:none}
.file-meta{min-width:0}
.file-meta h2{font-size:14px;line-height:1.3;font-weight:700;word-break:break-all}
.fpath{font-family:var(--mono);font-size:9.5px;color:var(--ink-muted);margin:2px 0 4px}
.st.small{font-size:10px}
.ins-actions{display:flex;flex-wrap:wrap;gap:5px;padding:4px 12px 10px}
.btn-mini{height:25px;padding:0 8px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:10.5px;display:inline-flex;align-items:center;gap:4px}
.btn-mini:hover{border-color:var(--ink-muted);color:var(--ink)}
.btn-mini.danger{background:var(--danger);border-color:var(--danger);color:#fff;font-weight:600}
.meta-grid{padding:0 12px 10px;display:flex;flex-direction:column;gap:5px;border-bottom:1px solid var(--line)}
.meta-grid div{display:grid;grid-template-columns:56px minmax(0,1fr);gap:6px;align-items:baseline;font-size:10.5px}
.meta-grid span{color:var(--ink-muted)}
.meta-grid code{font-family:var(--mono);font-size:9.5px;color:var(--ink-soft);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.meta-grid b{font-weight:600;color:var(--ink-soft);font-size:10.5px}
.ins-tabs{display:flex;gap:0;border-bottom:1px solid var(--line);padding:0 8px;flex:none}
.ins-tab{border:0;background:transparent;padding:7px 8px;font-size:10.5px;color:var(--ink-muted);border-bottom:2px solid transparent}
.ins-tab.active{color:var(--ink);font-weight:700;border-bottom-color:var(--accent)}
.diff-pane{display:flex;flex-direction:column;min-height:180px;max-height:300px}
.diff-head{height:28px;display:flex;align-items:center;justify-content:space-between;gap:8px;padding:0 10px;font-size:9.5px;color:var(--ink-muted);flex:none}
.diff-head .mono{font-size:9.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.diff-body{overflow:auto;flex:1;font-family:var(--mono);font-size:9.5px;line-height:1.55;background:var(--surface)}
.dline{display:grid;grid-template-columns:26px 1fr;gap:4px;white-space:pre;padding:0 8px 0 0}
.dline .no{text-align:right;color:var(--ink-muted);opacity:.65;user-select:none;padding-right:4px}
.dline code{font-family:var(--mono);font-size:9.5px;white-space:pre;overflow:hidden;text-overflow:ellipsis}
.dline.add{background:var(--ok-bg)}.dline.add code{color:var(--ok-ink)}
.dline.rem{background:var(--danger-bg)}.dline.rem code{color:var(--danger-ink)}
.dline.hunk{background:var(--surface-raised);color:var(--ink-muted)}
.dline.meta code{color:var(--ink-muted)}
.pane-state{padding:24px 14px;text-align:center;font-size:11px;color:var(--ink-muted)}
.pane-state.error{color:var(--danger-ink);white-space:pre-wrap}
.detail-pane{padding:10px 12px}
.kv{display:flex;flex-direction:column;gap:6px}
.kv dt{font-size:9.5px;color:var(--ink-muted);text-transform:uppercase;letter-spacing:.06em}
.kv dd{font-family:var(--mono);font-size:9.5px;color:var(--ink-soft);word-break:break-all;margin-bottom:3px}
.welcome{min-height:calc(100vh - 120px);display:flex;flex-direction:column;align-items:center;justify-content:center;text-align:center;gap:10px;padding:30px}
.welcome-mark{width:64px;height:64px;display:grid;place-items:center;background:transparent;color:var(--on-accent);font-family:var(--display);font-size:27px;font-weight:800}
.welcome-mark img{width:60px;height:60px;display:block;object-fit:contain;border-radius:13px;box-shadow:var(--shadow-pop)}
.welcome h1{font-family:var(--display);font-size:29px;letter-spacing:-.02em;margin-top:4px}
.welcome p{max-width:590px;font-size:12.5px;line-height:1.85;color:var(--ink-muted)}
.welcome p code{font-family:var(--mono);font-size:11px;color:var(--ink-soft)}
.welcome-actions{display:flex;gap:8px;margin:8px 0 18px}
.welcome-cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0;max-width:760px;border-top:1px solid var(--line);text-align:left}
.welcome-cards div{padding:16px 18px 0 0;margin-right:18px;border-right:1px solid var(--line);display:flex;flex-direction:column;gap:5px}
.welcome-cards div:last-child{border-right:0;margin-right:0}
.welcome-cards b{font-size:12.5px}
.welcome-cards span{font-size:11px;line-height:1.7;color:var(--ink-muted)}
.jobbar{height:48px;flex:none;border-top:1px solid var(--line);background:var(--surface);display:flex;align-items:center;gap:9px;padding:0 16px;font-size:11px;color:var(--ink-soft)}
.job-icon{width:22px;height:22px;display:grid;place-items:center;background:var(--surface-raised);border:1px solid var(--line);color:var(--ok);font-size:11px}
.job-icon.bad{color:var(--danger)}
.job-text{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.job-right{margin-left:auto;color:var(--accent-ink);font-weight:600}
.ctx-menu{position:fixed;z-index:120;background:var(--surface);border:1px solid var(--line-strong);box-shadow:var(--shadow-pop);min-width:190px;padding:4px 0;display:flex;flex-direction:column}
.ctx-menu button{border:0;background:transparent;text-align:left;padding:7px 14px;font-size:12px;color:var(--ink-soft);display:flex;align-items:center;gap:8px;width:100%}
.ctx-menu button:hover{background:var(--accent-soft);color:var(--ink)}
.ctx-menu hr{border:0;border-top:1px solid var(--line);margin:4px 0}
.modal-mask{position:fixed;inset:0;background:rgba(12,18,15,.55);display:grid;place-items:center;z-index:100;padding:22px}
.simple-modal{background:var(--surface);border:1px solid var(--line-strong);box-shadow:0 30px 80px rgba(0,0,0,.35);color:var(--ink);display:flex;flex-direction:column;min-width:420px;max-width:min(720px,100%);max-height:min(760px,100%)}
.simple-modal header{display:flex;justify-content:space-between;align-items:center;padding:13px 16px;border-bottom:1px solid var(--line);font-size:13px;flex:none}
.simple-modal header b{font-size:13px}
.simple-modal footer{display:flex;justify-content:flex-end;gap:8px;padding:12px 16px;border-top:1px solid var(--line);flex:none}
.simple-modal p{padding:14px 16px;font-size:12px;line-height:1.75;color:var(--ink-soft)}
.confirm-modal{width:min(500px,100%)}
.diff-modal{width:min(900px,100%)}
.modal-sub{padding:8px 16px;font-family:var(--mono);font-size:10px;color:var(--ink-muted);border-bottom:1px solid var(--line);word-break:break-all}
.diff-modal-body{overflow:auto;min-height:300px;max-height:600px;background:var(--surface-raised);padding:10px 14px}
.diff-modal-body pre,.job-modal pre{font-family:var(--mono);font-size:10.5px;line-height:1.6;white-space:pre-wrap;word-break:break-word;color:var(--ink-soft);margin:0}
.job-modal{width:min(780px,100%)}
.job-modal pre{padding:14px 16px;overflow:auto;max-height:520px;background:var(--surface-raised);margin:0}
.settings-modal{width:min(660px,100%)}
.settings-block{padding:14px 16px;border-bottom:1px solid var(--line);display:flex;flex-direction:column;gap:7px}
.settings-block>b{font-size:12.5px}
.settings-block p{font-size:11.5px;line-height:1.7;color:var(--ink-muted);padding:0}
.settings-toggle{display:flex;align-items:center;gap:8px;font-size:12px;color:var(--ink);cursor:pointer;user-select:none;padding:2px 0}
.settings-toggle input{width:15px;height:15px;accent-color:var(--accent);cursor:pointer}
.path-row{display:flex;gap:7px}
.path-row input{flex:1;height:30px;padding:0 8px;font-family:var(--mono);font-size:10.5px}
.settings-status{font-size:11px;color:var(--ok-ink);word-break:break-all}
.settings-status.bad{color:var(--danger-ink)}
.svn-candidates{margin-top:4px;border:1px solid var(--line);background:var(--raised);max-height:190px;overflow:auto}
.svn-cand-title{padding:7px 9px;font-size:10px;font-weight:700;color:var(--ink-muted);border-bottom:1px solid var(--line);background:var(--surface)}
.svn-cand{display:flex;align-items:center;gap:8px;padding:7px 9px;border-bottom:1px solid var(--line)}
.svn-cand:last-child{border-bottom:0}
.svn-cand.active{background:var(--accent-soft)}
.svn-cand-main{min-width:0;flex:1;display:flex;flex-direction:column;gap:3px}
.svn-cand-main b{font-size:10px;font-weight:600;color:var(--ink);word-break:break-all}
.svn-cand-main small{font-size:9.5px;color:var(--ink-muted)}
.settings-actions{display:flex;gap:8px}
.toast{position:fixed;right:20px;bottom:64px;z-index:200;background:var(--ink);color:var(--page);padding:9px 13px;font-size:12px;max-width:520px;box-shadow:0 8px 24px rgba(0,0,0,.25);border-left:3px solid var(--accent)}
.toast.ok{border-left-color:var(--ok)}
.toast.err{border-left-color:var(--danger)}

/* ===== Graphite & Cobalt redesign overrides ===== */
.app-shell{background:var(--bg-app);color:var(--ink)}
.topbar{height:52px;gap:16px;padding:0 16px;background:var(--surface);border-bottom:1px solid var(--line);box-shadow:none}
.brand{gap:9px}
.brand-mark{width:30px;height:30px;border-radius:8px}
.brand-mark img{width:30px;height:30px;border-radius:8px}
.brand b{font-family:var(--ui);font-size:17px;font-weight:750;letter-spacing:-.01em}
.brand-sub{font-size:9.5px;letter-spacing:.14em;color:var(--ink-faint);border-left-color:var(--line-strong);padding-left:9px}
.modes{gap:2px}
.mode{font-size:12.5px;color:var(--ink-muted);padding:0 10px}
.mode.active{color:var(--ink);border-bottom-color:var(--accent);font-weight:650}
.top-right{gap:6px}
.conn{border-right:0;background:var(--surface-raised);border:1px solid var(--line);border-radius:999px;padding:4px 10px;font-size:11.5px;margin-right:4px;gap:6px}
.conn i{width:7px;height:7px;box-shadow:0 0 0 3px color-mix(in srgb, var(--ok) 18%, transparent)}
.conn.off i{box-shadow:0 0 0 3px color-mix(in srgb, var(--danger) 18%, transparent)}
.lang-switch{border-radius:8px;height:28px;border-color:var(--line);overflow:hidden}
.lang-switch button{font-size:11px;padding:0 8px;color:var(--ink-muted)}
.lang-switch button.active{background:var(--accent-soft);color:var(--accent-ink)}
.top-action{display:inline-flex;align-items:center;gap:5px;height:30px;padding:0 11px;border:1px solid var(--line-strong);border-radius:8px;background:var(--surface-raised);color:var(--ink);font-size:11.5px;font-weight:650;cursor:pointer;white-space:nowrap;transition:border-color .14s ease,background .14s ease,color .14s ease}
.top-action:hover{border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink)}
.top-action:active{transform:translateY(.5px)}
.top-action .app-icon{flex:none;display:block}
.icon-btn{width:32px;height:32px;border-radius:8px;color:var(--ink-muted);font-size:15px}
.icon-btn:hover{background:var(--surface-sunken);color:var(--ink)}
.icon-btn-img{border-radius:4px}
.app-body{min-height:0}
.sidebar{width:264px;background:var(--sidebar);color:var(--sidebar-text);border-right:1px solid var(--line)}
.side-head{padding:16px 14px 8px}
.side-kicker{font-size:9.5px;letter-spacing:.16em;color:var(--ink-faint);font-weight:700}
.side-head h2{font-size:15px;margin-top:3px;display:flex;align-items:center;gap:4px;color:var(--ink)}
.side-head small{font-size:11.5px;color:var(--ink-faint)}
.side-add{width:30px;height:30px;border-radius:8px;background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-size:18px;font-weight:700}
.side-add:hover{background:var(--accent-hover)}
.open-btn{margin:0 12px 12px;border:1px solid var(--line);background:var(--surface-raised);border-radius:10px;padding:9px 11px;gap:2px;color:var(--ink);transition:border-color .14s ease,background .14s ease}
.open-btn:hover{background:var(--accent-soft);border-color:var(--accent-line)}
.open-btn span{font-size:12.5px;color:var(--ink);font-weight:650}
.open-btn small{font-size:11px;color:var(--ink-muted)}
.recent-list{padding:0 8px 8px}
.recent{padding:9px 10px;border-left:0;border-radius:9px;margin-bottom:3px;position:relative;transition:background .12s ease}
.recent:hover{background:var(--sidebar-hover)}
.recent.active{background:var(--accent-soft);box-shadow:inset 3px 0 0 var(--accent)}
.recent b{font-size:12.5px;color:var(--ink)}
.recent-x{color:var(--ink-faint);font-size:14px;border-radius:5px}
.recent-x:hover{color:var(--danger);background:var(--danger-bg)}
.recent-path{font-size:10.5px;color:var(--ink-faint);margin:3px 0 6px}
.recent-meta{font-size:11px;color:var(--ink-muted);gap:6px}
.recent-meta .bad{color:var(--danger-ink)}
.recent-meta .ok{color:var(--ok-ink)}
.side-empty{color:var(--ink-muted);font-size:11.5px;line-height:1.75}
.side-tools{border-top:1px solid var(--line);padding:12px 12px 14px;gap:8px}
.side-tool{color:var(--ink-soft);font-size:12px;padding:4px 2px}
.side-tool:hover{color:var(--accent-ink)}
.shell-card,.svn-card{border:1px solid var(--line);background:var(--surface-raised);border-radius:10px;padding:9px 10px}
.shell-head{font-size:11px;color:var(--ink-muted)}
.shell-head i{color:var(--ok-ink);font-weight:600}
.shell-card p{font-size:11px;line-height:1.55;color:var(--ink-muted)}
.side-btn{height:28px;border-radius:7px;font-size:11.5px;border-color:var(--accent);background:var(--accent);color:var(--on-accent)}
.side-btn.ghost{background:transparent;color:var(--ink-soft);border-color:var(--line-strong)}
.side-btn.ghost:hover{background:var(--surface-sunken);color:var(--ink)}
.svn-card span{color:var(--ink-muted);font-size:11px}
.svn-card code{color:var(--ink-soft);font-size:10.5px}
.svn-card.bad{border-color:var(--danger)}
.main{background:var(--bg-app)}
.main-inner{padding:0 22px;overflow:auto}
.command-bar{height:58px;margin-bottom:0;border-bottom:1px solid var(--line);gap:12px}
.crumb{gap:8px;font-size:12.5px}
.crumb .repo{font-size:13px;font-weight:700;color:var(--ink);background:var(--surface);border:1px solid var(--line);padding:3px 9px;border-radius:999px}
.crumb .sep{color:var(--ink-faint)}
.crumb .mono{font-size:11.5px;color:var(--ink-muted)}
.cmd{height:32px;padding:0 11px;border-radius:8px;border-color:var(--line);background:var(--surface);font-size:12.5px;font-weight:500;gap:6px;transition:all .14s ease}
.cmd:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.cmd.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.cmd.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.cmd.danger{background:var(--danger);border-color:var(--danger);color:#fff}
.banner{border-radius:9px;border-left:0;border:1px solid var(--danger);padding:9px 12px;margin-top:10px}
.link{color:var(--accent-ink);font-size:12px}
.page-head{padding:16px 0 8px;align-items:center}
.page-head h1{font-family:var(--ui);font-size:20px;font-weight:750;letter-spacing:-.01em;line-height:1.25}
.page-sub{margin-top:4px;font-size:12px;color:var(--ink-muted);gap:7px}
.page-sub .mono{font-size:11.5px}
.summary{gap:8px;align-items:center;padding:0}
.sum-item{flex-direction:row;align-items:baseline;gap:5px;padding:5px 11px;border:1px solid var(--line);border-radius:999px;background:var(--surface)}
.sum-item b{font-family:var(--ui);font-size:14px;line-height:1.2;font-weight:750}
.sum-item span{font-size:11px;color:var(--ink-muted)}
.sum-item.bad{border-color:var(--danger);background:var(--danger-bg)}
.sum-item.bad b{color:var(--danger-ink)}
.status-strip{padding:4px 0 10px;border-bottom:1px solid var(--line);display:grid;grid-template-columns:auto minmax(0,1fr) auto;gap:12px;align-items:center}
.strip-label{margin:0;font-size:11.5px;color:var(--ink-muted);white-space:nowrap}
.strip-bar{height:6px;border-radius:999px;overflow:hidden;gap:2px;background:var(--surface-sunken)}
.strip-bar i{height:100%;border-radius:999px}
.strip-legend{margin:0;text-align:right;font-size:11.5px;color:var(--ink-muted);white-space:nowrap}
.filter-row{padding:11px 0;border-bottom:0;gap:12px}
.tabs{gap:4px}
.tab{height:30px;border-radius:999px;padding:0 11px;font-size:12px;color:var(--ink-muted);gap:5px;border:1px solid transparent}
.tab b{font-family:var(--mono);font-size:10.5px;font-weight:600;opacity:.85}
.tab:hover{background:var(--surface);color:var(--ink);border-color:var(--line)}
.tab.active{background:var(--accent-soft);color:var(--accent-ink);border-color:var(--accent-line);font-weight:650}
.search{height:32px;width:250px;border-radius:8px;padding:0 10px;border-color:var(--line);background:var(--surface);gap:6px}
.search span{color:var(--ink-faint);font-size:14px}
.search input{font-size:12.5px;height:30px}
.content-grid{gap:16px;padding-top:4px;align-items:stretch;grid-template-columns:minmax(0,1fr) 410px}
.content-grid.no-inspector{grid-template-columns:minmax(0,1fr)}
.list-pane{border:1px solid var(--line);border-radius:12px;background:var(--surface);overflow:hidden;box-shadow:var(--shadow-sm)}
.list-wrap{min-height:320px;max-height:calc(100vh - 320px)}
.change-table{font-size:12.5px}
.change-table th{height:34px;padding:0 12px;font-size:11.5px;text-transform:none;letter-spacing:0;font-weight:600;color:var(--ink-muted);background:var(--surface-raised);border-bottom-color:var(--line)}
.change-table th:nth-child(1){width:98px}.change-table th:nth-child(4){width:62px}
.change-table td{padding:0 12px;height:37px;border-bottom-color:var(--line)}
.change-table tbody tr{cursor:pointer}
.change-table tbody tr:hover{background:var(--surface-raised)}
.change-table tbody tr.active{background:var(--accent-soft);box-shadow:inset 3px 0 0 var(--accent)}
.change-table tbody tr.conflict{background:color-mix(in srgb, var(--danger-bg) 60%, transparent)}
.change-table tbody tr.conflict.active{background:var(--danger-bg)}
.st{font-size:11.5px;font-weight:650;padding:2px 8px;border-radius:999px;background:var(--surface-sunken);gap:5px}
.st i{width:15px;height:15px;border-radius:4px;font-size:10px;background:color-mix(in srgb, currentColor 14%, transparent)}
.st.k-modified{color:var(--warning);background:var(--warning-bg)}
.st.k-added{color:var(--ok-ink);background:var(--ok-bg)}
.st.k-deleted{color:var(--danger-ink);background:var(--danger-bg)}
.st.k-conflicted{color:var(--danger-ink);background:var(--danger-bg)}
.st.k-unversioned{color:var(--info);background:var(--info-bg)}
.st.k-missing{color:var(--ink-muted);background:var(--surface-sunken)}
.st.k-ignored{color:var(--ink-faint);background:var(--surface-sunken)}
.fname{font-size:13px;font-weight:650;color:var(--ink)}
.dir{font-size:11.5px;color:var(--ink-muted)}
.rev{font-size:11.5px;color:var(--ink-muted)}
.list-foot{height:34px;padding:0 12px;font-size:11.5px;background:var(--surface-raised);color:var(--ink-muted)}
.list-foot .mono{font-size:10.5px}
.inspector{border:1px solid var(--line);border-radius:12px;background:var(--surface);overflow:auto;max-height:calc(100vh - 148px);box-shadow:var(--shadow-sm)}
.ins-head{height:34px;padding:0 12px 0 14px;font-size:11.5px;letter-spacing:0;text-transform:none;color:var(--ink-muted);background:var(--surface-raised);border-bottom-color:var(--line)}
.ins-file{padding:14px 14px 8px;gap:11px}
.file-tile{width:38px;height:38px;border-radius:10px;background:var(--accent-soft);border-color:var(--accent-line);color:var(--accent-ink);font-size:17px}
.file-meta h2{font-size:14.5px;font-weight:700}
.fpath{font-size:10.5px;color:var(--ink-muted)}
.st.small{font-size:11px;padding:2px 7px}
.ins-actions{padding:4px 14px 12px;gap:6px}
.btn-mini{height:29px;padding:0 9px;border-radius:7px;border-color:var(--line);background:var(--surface);font-size:11.5px;gap:5px;color:var(--ink-soft)}
.btn-mini:hover{border-color:var(--accent-line);color:var(--accent-ink);background:var(--accent-soft)}
.btn-mini.danger{background:var(--danger);border-color:var(--danger);color:#fff}
.meta-grid{padding:0 14px 12px;gap:6px;border-bottom-color:var(--line)}
.meta-grid div{grid-template-columns:58px minmax(0,1fr);font-size:11.5px;gap:8px}
.meta-grid span{color:var(--ink-muted)}
.meta-grid code{font-size:10.5px;color:var(--ink-soft)}
.meta-grid b{font-size:11.5px;color:var(--ink-soft);font-weight:600}
.ins-tabs{padding:0 10px;gap:4px;border-bottom-color:var(--line)}
.ins-tab{padding:9px 9px;font-size:12px;color:var(--ink-muted);border-bottom-width:2px}
.ins-tab.active{color:var(--accent-ink);font-weight:650;border-bottom-color:var(--accent)}
.diff-pane{min-height:220px;max-height:340px}
.diff-head{height:32px;padding:0 12px;font-size:11px;color:var(--ink-muted)}
.diff-head .mono{font-size:10.5px}
.diff-body{font-size:12px;line-height:1.65;background:var(--surface)}
.dline{grid-template-columns:34px 1fr;gap:6px;padding:0 10px 0 0}
.dline .no{font-size:10.5px;color:var(--ink-faint);padding-right:5px}
.dline code{font-size:12px}
.dline.add{background:var(--ok-bg)}
.dline.add code{color:var(--ok-ink)}
.dline.rem{background:var(--danger-bg)}
.dline.rem code{color:var(--danger-ink)}
.dline.hunk{background:var(--surface-raised);color:var(--ink-muted)}
.pane-state{font-size:12px;padding:28px 14px}
.detail-pane{padding:12px 14px}
.kv{gap:7px}
.kv dt{font-size:11px;letter-spacing:0;text-transform:none;color:var(--ink-muted)}
.kv dd{font-size:11px;color:var(--ink-soft);margin-bottom:4px}
.empty-state{padding:64px 24px;gap:10px}
.empty-mark{width:54px;height:54px;border-radius:15px;background:var(--accent-soft);border-color:var(--accent-line);color:var(--accent-ink);font-size:23px}
.empty-state h3{font-size:16px;font-weight:700}
.empty-state p{font-size:12.5px;color:var(--ink-muted);max-width:400px}
.empty-actions{gap:8px;margin-top:8px}
.welcome{min-height:calc(100vh - 130px);gap:12px;padding:36px}
.welcome-mark img{width:72px;height:72px;border-radius:16px;box-shadow:var(--shadow-pop)}
.welcome h1{font-family:var(--ui);font-size:28px;font-weight:750;letter-spacing:-.02em}
.welcome p{max-width:610px;font-size:13px;line-height:1.85;color:var(--ink-muted)}
.welcome-actions{gap:9px;margin:10px 0 22px}
.welcome-cards{gap:12px;max-width:820px;border-top:0}
.welcome-cards div{padding:16px;margin:0;border:1px solid var(--line);border-radius:12px;background:var(--surface);box-shadow:var(--shadow-sm);gap:6px}
.welcome-cards b{font-size:13px;color:var(--ink)}
.welcome-cards span{font-size:12px;line-height:1.65;color:var(--ink-muted)}
.jobbar{height:40px;padding:0 22px;border-top-color:var(--line);background:var(--surface);font-size:11.5px;color:var(--ink-muted);gap:8px}
.job-icon{width:20px;height:20px;border-radius:6px;background:var(--surface-sunken);border-color:var(--line);font-size:10px}
.job-icon.bad{color:var(--danger);background:var(--danger-bg);border-color:transparent}
.job-right{color:var(--accent-ink);font-weight:600}
.ctx-menu{min-width:200px;padding:6px;border-radius:10px;border-color:var(--line);background:var(--surface);box-shadow:var(--shadow-pop);gap:2px}
.ctx-menu button{padding:8px 10px;border-radius:7px;font-size:12.5px;color:var(--ink-soft);gap:8px}
.ctx-menu button:hover{background:var(--accent-soft);color:var(--accent-ink)}
.ctx-menu hr{margin:4px 2px;border-top-color:var(--line)}
.ctx-menu button:disabled{opacity:.45;cursor:not-allowed}
.ctx-menu button:disabled:hover{background:transparent;color:var(--ink-soft)}
.btn-mini.resolve-theirs{color:var(--accent-ink);border-color:var(--accent-line);background:var(--accent-soft)}
.btn-mini.resolve-mine{color:var(--ok-ink);border-color:color-mix(in srgb,var(--ok) 32%,var(--line));background:var(--ok-bg)}
.modal-mask{background:rgba(15,23,42,.45);backdrop-filter:blur(3px);padding:24px}
.simple-modal{border:1px solid var(--line);border-radius:14px;box-shadow:var(--shadow-pop);min-width:440px;overflow:hidden}
.simple-modal header{padding:15px 18px;border-bottom-color:var(--line);font-size:14px}
.simple-modal header b{font-size:14px;font-weight:700}
.simple-modal footer{padding:12px 18px;border-top-color:var(--line);background:var(--surface-raised);gap:8px}
.simple-modal p{padding:14px 18px;font-size:12.5px;line-height:1.75}
.modal-sub{padding:9px 18px;font-size:11px;border-bottom-color:var(--line);color:var(--ink-muted)}
.diff-modal-body{padding:12px 16px;background:var(--surface-raised)}
.diff-modal-body pre,.job-modal pre{font-size:11.5px;line-height:1.65}
.job-modal pre{padding:16px 18px;background:var(--surface-raised)}
.settings-modal{width:min(700px,100%)}
.settings-block{padding:14px 18px;gap:8px;border-bottom-color:var(--line)}
.settings-block>b{font-size:13px;font-weight:700}
.settings-block p{font-size:12px;color:var(--ink-muted);line-height:1.7}
.settings-toggle{font-size:12.5px;gap:9px}
.settings-toggle input{accent-color:var(--accent)}
.path-row{gap:8px}
.path-row input{height:32px;border-radius:8px;font-size:11px;padding:0 10px}
.tapd-select{flex:1.4;min-width:0;height:32px;padding:0 8px;font-size:11.5px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink)}
.tapd-hint{color:var(--ink-muted)}
.settings-status{font-size:11.5px;line-height:1.6}
.svn-candidates{border-radius:9px;border-color:var(--line);background:var(--surface)}
.svn-cand{padding:8px 10px;border-bottom-color:var(--line)}
.svn-cand-title{background:var(--surface-raised);font-size:11px;padding:8px 10px}
.svn-cand-main b{font-size:11px}
.svn-cand-main small{font-size:10.5px}
.settings-actions{gap:8px}
.log-style-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin-top:2px}
.log-style-card{display:flex;gap:10px;align-items:center;text-align:left;border:1px solid var(--line);background:var(--surface);border-radius:10px;padding:9px;cursor:pointer;transition:border-color .14s ease,box-shadow .14s ease,background .14s ease}
.log-style-card:hover{border-color:var(--accent-line);background:var(--surface-raised)}
.log-style-card.active{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);background:var(--accent-soft)}
.ls-preview{width:54px;height:40px;flex:none;border-radius:7px;border:1px solid var(--line);display:flex;gap:3px;padding:4px;background:var(--surface)}
.ls-preview i{display:block;border-radius:3px;background:var(--surface-sunken);flex:1}
.ls-preview i:nth-child(1){flex:1.1}
.ls-preview i:nth-child(2){flex:1.7}
.ls-preview i:nth-child(3){flex:1.3}
.style-a .ls-preview{background:#f5f7fa}.style-a .ls-preview i:nth-child(1){background:#dbeafe}.style-a .ls-preview i:nth-child(2){background:#2563eb}.style-a .ls-preview i:nth-child(3){background:#e2e8f0}
.style-b .ls-preview{background:#0b1016;border-color:#1e293b}.style-b .ls-preview i:nth-child(1){background:#17212c}.style-b .ls-preview i:nth-child(2){background:#a3e635}.style-b .ls-preview i:nth-child(3){background:#1e293b}
.style-c .ls-preview{background:#eef1f7}.style-c .ls-preview i:nth-child(1){background:#ede9fe}.style-c .ls-preview i:nth-child(2){background:#7c3aed}.style-c .ls-preview i:nth-child(3){background:#e0f2fe}
.style-d .ls-preview{background:#f1f8f7}.style-d .ls-preview i:nth-child(1){background:#d7e6e3}.style-d .ls-preview i:nth-child(2){background:#0f766e}.style-d .ls-preview i:nth-child(3){background:#e2e8f0}
.ls-body{min-width:0;display:flex;flex-direction:column;gap:1px}
.ls-body b{font-size:12px;font-weight:700;color:var(--ink)}
.ls-body em{font-style:normal;font-size:10px;color:var(--accent-ink);font-weight:600}
.ls-body small{font-size:10.5px;line-height:1.4;color:var(--ink-muted)}
.toast{top:64px;bottom:auto;right:20px;background:var(--surface);color:var(--ink);border:1px solid var(--line);border-left:0;border-radius:10px;padding:10px 14px;font-size:12.5px;max-width:420px;box-shadow:var(--shadow-pop)}
.toast.ok{border-color:var(--accent-line)}
.toast.err{border-color:var(--danger);color:var(--danger-ink)}
.op-ico{vertical-align:0}
.ai-update{color:#2563eb}.ai-commit{color:#16a34a}.ai-log{color:#7c3aed}.ai-diff{color:#0891b2}.ai-revert{color:#ea580c}.ai-resolve{color:#e11d48}.ai-add{color:#0d9488}.ai-checkout{color:#4f46e5}.ai-cleanup{color:#d97706}.ai-repobrowser{color:#c026d3}.ai-refresh{color:#65a30d}.ai-open{color:#db2777}.ai-settings{color:#64748b}.ai-switch{color:#0e7490}

/* ===== 已忽略项管理（新增忽略 / 取消忽略 / 手动规则） ===== */
.filter-right{display:flex;align-items:center;gap:8px;flex:none}
.ignore-add-btn{height:32px;border-radius:8px;gap:5px}
.ignore-pane{padding:10px 14px;overflow:auto;flex:1;display:flex;flex-direction:column;gap:8px}
.ignore-kv dt{font-size:11px}
.ignore-kv dd{font-family:var(--mono);font-size:11px;line-height:1.55}
.ignore-pat{font-family:var(--mono);font-size:11px;color:var(--accent-ink);background:var(--accent-soft);border-radius:5px;padding:1px 6px}
.ignore-rule-list{list-style:none;margin:0;padding:0;display:flex;flex-direction:column;gap:3px}
.ignore-rule-list li code{font-family:var(--mono);font-size:11px;color:var(--ink-soft)}
.ignore-rule-list li.hit code{color:var(--accent-ink);font-weight:700}
.simple-modal .ignore-tip{margin:0;padding:8px 10px;border-radius:8px;background:var(--surface-raised);border:1px solid var(--line);font-size:11.5px;line-height:1.7;color:var(--ink-muted)}
.ignore-modal{width:min(620px,100%)}
.ignore-form{display:flex;flex-direction:column;gap:10px;padding:14px 18px 4px}
.simple-modal .ignore-desc{margin:0;padding:0;font-size:12px;line-height:1.7;color:var(--ink-muted)}
.ignore-desc code,.simple-modal .ignore-hint code{font-family:var(--mono);font-size:11px;color:var(--ink-soft)}
.ignore-form label{display:flex;flex-direction:column;gap:6px;font-size:12px;font-weight:600;color:var(--ink-soft)}
.ignore-dir-row{display:flex;gap:7px}
.ignore-pick-row{display:flex;gap:8px;flex-wrap:wrap}
.ignore-pick-row .cmd{height:34px}
.ignore-dir-row input{flex:1;height:32px;border:1px solid var(--line-strong);border-radius:8px;background:var(--surface);padding:0 10px;font-size:11px;font-weight:400}
.ignore-form textarea{width:100%;border:1px solid var(--line-strong);border-radius:8px;background:var(--surface);padding:8px 10px;font-size:11.5px;line-height:1.6;resize:vertical;font-weight:400}
.simple-modal .ignore-hint{margin:0;padding:0;font-size:11.5px;line-height:1.7;color:var(--ink-muted)}
.simple-modal .ignore-form .banner{margin:0}
.ai-ignore{color:#64748b}.ai-unignore{color:#0d9488}
</style>