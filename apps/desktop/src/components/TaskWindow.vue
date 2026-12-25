<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import { tr } from "../i18n";
import CommitDialog from "./CommitDialog.vue";
import CompareWindow from "./CompareWindow.vue";
import MergeWindow from "./MergeWindow.vue";
import LogDialog from "./LogDialog.vue";
import RepoBrowser from "./RepoBrowser.vue";
import SettingsWindow from "./SettingsWindow.vue";
import AppIcon from "./AppIcon.vue";
import {
  kindKey,
  kindLabel,
  type CommitResult,
  type StatusEntry,
  type UpdateResult,
  type WorkingCopyInfo,
} from "../types";

const params = new URLSearchParams(window.location.search);
const task = (params.get("task") || "").toLowerCase();
const targetPath = params.get("path") || "";

try {
  const savedTheme = localStorage.getItem("colasvn.theme") || localStorage.getItem("rustsvn.theme");
  if (savedTheme === "dark") document.body.dataset.theme = "dark";
} catch {
  /* ignore */
}

const errorText = ref("");
const info = ref<WorkingCopyInfo | null>(null);
const closeWindow = () => {
  void api.closeWindow();
};

/* ---------------- update ---------------- */
const updateBusy = ref(task === "update");
const updateResult = ref<UpdateResult | null>(null);
const updateError = ref("");
const updateNormalOpen = ref(false);
const updateConflictsOpen = ref(true);
const updateOtherOpen = ref(false);
const updateConflicts = ref<StatusEntry[]>([]);
const updateConflictsLoaded = ref(false);
const updateConflictNotice = ref("");
const updateConflictError = ref("");
const resolvingConflict = ref<string | null>(null);
let unlistenUpdateChanged: (() => void) | null = null;

interface ParsedUpdateRow {
  code: string;
  action: string;
  path: string;
  tone: "ok" | "bad";
}

function updateActionLabel(code: string): string {
  switch (code) {
    case "A":
      return tr("新增", "Added");
    case "U":
      return tr("已更新", "Updated");
    case "D":
      return tr("已删除", "Deleted");
    case "C":
      return tr("冲突", "Conflicted");
    case "G":
      return tr("已合并", "Merged");
    case "E":
      return tr("已存在", "Existed");
    case "R":
      return tr("已替换", "Replaced");
    case "B":
      return tr("受阻", "Blocked");
    default:
      return tr("更新", "Updated");
  }
}

const updateParsed = computed(() => {
  const normal: ParsedUpdateRow[] = [];
  const other: string[] = [];
  const conflictLines: string[] = [];
  const raw = updateResult.value?.output || "";
  for (const lineRaw of raw.split(/\r?\n/)) {
    const trimmed = lineRaw.trim();
    if (!trimmed) continue;
    if (/^Updating '/i.test(trimmed)) continue;
    if (/^(Updated to|At) revision \d+/i.test(trimmed)) continue;
    if (/^Summary of conflicts/i.test(trimmed)) continue;
    const m = trimmed.match(/^([A-Z]{1,2})\s+(.+)$/);
    if (m && ["A", "U", "D", "C", "G", "E", "R", "B"].includes(m[1])) {
      if (m[1] === "C") {
        conflictLines.push(m[2]);
        continue;
      }
      normal.push({
        code: m[1],
        action: updateActionLabel(m[1]),
        path: m[2],
        tone: m[1] === "B" ? "bad" : "ok",
      });
      continue;
    }
    other.push(trimmed);
  }
  return { normal, other, conflictLines };
});

const updateNormalItems = computed(() => updateParsed.value.normal);
const updateNormalGroups = computed(() => {
  const order = ["U", "A", "D", "G", "R", "E", "B"];
  const map = new Map<string, { code: string; label: string; count: number; tone: "ok" | "bad" }>();
  for (const row of updateNormalItems.value) {
    const current = map.get(row.code);
    if (current) current.count += 1;
    else map.set(row.code, { code: row.code, label: row.action, count: 1, tone: row.tone });
  }
  return order.filter((code) => map.has(code)).map((code) => map.get(code)!);
});
const updateBreakdown = computed(() =>
  updateNormalGroups.value.map((g) => `${g.label} ${g.count}`).join(" · "),
);
const updateOtherLines = computed(() => updateParsed.value.other);

const updateConflictCount = computed(() => {
  if (updateConflictsLoaded.value) return updateConflicts.value.length;
  return Math.max(updateResult.value?.conflicts || 0, updateConflicts.value.length);
});

function fallbackConflictEntries(): StatusEntry[] {
  const root = (info.value?.root || targetPath || "").replace(/[\\/]+$/, "");
  return updateParsed.value.conflictLines.map((rawPath) => {
    const clean = rawPath.trim();
    const isAbsolute = /^[a-zA-Z]:[\\/]/.test(clean) || clean.startsWith("\\\\") || clean.startsWith("/");
    const full = isAbsolute ? clean : `${root}\\${clean.replace(/^[\\/]+/, "")}`;
    const relPath = clean.replace(/\\/g, "/");
    const name = relPath.split("/").filter(Boolean).pop() || relPath;
    const idx = relPath.lastIndexOf("/");
    return {
      path: full,
      relPath,
      name,
      dir: idx > 0 ? relPath.slice(0, idx) : "",
      kind: "conflicted",
      propsModified: false,
      conflicted: true,
      treeConflicted: false,
      revision: null,
    } as StatusEntry;
  });
}

async function refreshUpdateConflicts() {
  const root = info.value?.root || targetPath;
  try {
    const res = await api.status(root, targetPath, false);
    if (res.info) info.value = res.info;
    updateConflicts.value = res.entries.filter(
      (e) => e.conflicted || e.treeConflicted || kindKey(e.kind) === "conflicted",
    );
  } catch {
    if (!updateConflicts.value.length) updateConflicts.value = fallbackConflictEntries();
  } finally {
    updateConflictsLoaded.value = true;
    if (updateConflicts.value.length) updateConflictsOpen.value = true;
  }
}

/** 无冲突时自动展开“正常更新”，有冲突时只展开冲突、收起正常更新。 */
function syncUpdateAutoExpand() {
  const hasConflicts = updateConflicts.value.length > 0;
  if (hasConflicts) {
    updateConflictsOpen.value = true;
    updateNormalOpen.value = false;
  } else {
    updateNormalOpen.value = updateNormalItems.value.length > 0;
    updateConflictsOpen.value = false;
  }
}

const updateTitle = computed(() => {
  if (updateError.value) return tr("更新失败", "Update Failed");
  if (updateBusy.value) return tr("正在更新…", "Updating…");
  return tr("更新完成", "Update Finished!");
});

const updateSummary = computed(() => {
  if (updateBusy.value) return tr("正在更新…", "Updating…");
  if (updateError.value) return tr("更新失败", "Update failed");
  const res = updateResult.value;
  if (!res) return "";
  const parts: string[] = [];
  if (res.revision) parts.push(`r${res.revision}`);
  const normalCount = updateNormalItems.value.length;
  if (normalCount) parts.push(tr(`正常更新 ${normalCount} 项`, `${normalCount} items updated`));
  const conflictCount = updateConflictCount.value;
  if (conflictCount > 0) {
    parts.push(tr(`冲突 ${conflictCount} 项待处理`, `${conflictCount} conflicts pending`));
  } else if (res.conflicts > 0 && updateConflictsLoaded.value) {
    parts.push(tr("冲突已全部解决", "All conflicts resolved"));
  } else if (!normalCount) {
    parts.push(tr("工作副本已是最新", "Working copy is up to date"));
  } else {
    parts.push(tr("无冲突", "No conflicts"));
  }
  return parts.join(" · ");
});

async function runUpdate() {
  updateBusy.value = true;
  updateError.value = "";
  updateResult.value = null;
  updateConflicts.value = [];
  updateConflictsLoaded.value = false;
  updateConflictNotice.value = "";
  updateConflictError.value = "";
  resolvingConflict.value = null;
  updateNormalOpen.value = false;
  updateConflictsOpen.value = true;
  try {
    info.value = await api.info(targetPath).catch(() => null);
    const res = await api.update(targetPath);
    updateResult.value = res;
    info.value = await api.info(targetPath).catch(() => info.value);
    await refreshUpdateConflicts();
    syncUpdateAutoExpand();
    await api.notifyWorkingCopyChanged(targetPath);
  } catch (e) {
    updateError.value = String(e);
    updateConflictsLoaded.value = true;
  } finally {
    updateBusy.value = false;
  }
}

async function resolveUpdateConflict(entry: StatusEntry, choice: "mine-full" | "theirs-full") {
  if (updateBusy.value || resolvingConflict.value) return;
  resolvingConflict.value = entry.path;
  updateConflictError.value = "";
  updateConflictNotice.value = "";
  try {
    const res = await api.resolveConflict(entry.path, choice);
    await refreshUpdateConflicts();
    if (!updateConflicts.value.length) syncUpdateAutoExpand();
    const name = entry.relPath || entry.name || entry.path;
    const label = choice === "theirs-full" ? tr("SVN 上的版本", "SVN version") : tr("我的版本", "my version");
    const backup = res.backupPath ? tr("；原文件已备份", "; original file backed up") : "";
    updateConflictNotice.value = `${tr(`已用${label}解决冲突：${name}`, `Resolved with ${label}: ${name}`)}${backup}`;
    await api.notifyWorkingCopyChanged(targetPath);
  } catch (e) {
    updateConflictError.value = `${tr("解决冲突失败", "Failed to resolve conflict")}（${entry.relPath || entry.name || entry.path}）：${e}`;
    await refreshUpdateConflicts().catch(() => undefined);
  } finally {
    resolvingConflict.value = null;
  }
}

async function resolveAllUpdateConflicts(choice: "mine-full" | "theirs-full") {
  if (updateBusy.value || resolvingConflict.value) return;
  const targets = updateConflicts.value.slice();
  if (!targets.length) return;
  resolvingConflict.value = "__batch__";
  updateConflictError.value = "";
  updateConflictNotice.value = "";
  let ok = 0;
  const failed: string[] = [];
  for (const entry of targets) {
    try {
      await api.resolveConflict(entry.path, choice);
      ok += 1;
    } catch (e) {
      failed.push(`${entry.relPath || entry.name || entry.path}（${e}）`);
    }
  }
  await refreshUpdateConflicts().catch((e) => {
    updateConflictError.value = String(e);
  });
  if (!updateConflicts.value.length) syncUpdateAutoExpand();
  resolvingConflict.value = null;
  if (ok) {
    const label = choice === "theirs-full" ? tr("SVN 上的版本", "SVN version") : tr("我的版本", "my version");
    updateConflictNotice.value =
      tr(`已用${label}解决 ${ok} 个冲突`, `Resolved ${ok} conflicts with ${label}`) +
      (failed.length ? tr(`，${failed.length} 个失败`, `, ${failed.length} failed`) : "");
  }
  if (failed.length) {
    updateConflictError.value = `${tr("以下冲突解决失败：", "Failed to resolve:")}\n${failed.join("\n")}`;
  }
  await api.notifyWorkingCopyChanged(targetPath).catch(() => undefined);
}

function openUpdateMerge(entry: StatusEntry) {
  if (updateBusy.value || resolvingConflict.value) return;
  void api.openMergeWindow(entry.path);
}

/* ---------------- revert ---------------- */
const revertLoading = ref(task === "revert");
const revertBusy = ref(false);
const revertCandidates = ref<StatusEntry[]>([]);
const revertSelected = ref<Set<string>>(new Set());
const revertDone = ref(false);
const revertOutput = ref("");
const revertError = ref("");
const revertProcessed = ref(0);

function isRevertable(e: StatusEntry) {
  const k = kindKey(e.kind);
  return (
    ["modified", "added", "deleted", "replaced", "conflicted", "missing"].includes(k) ||
    e.conflicted ||
    e.treeConflicted ||
    e.propsModified
  );
}

const allRevertSelected = computed(
  () =>
    revertCandidates.value.length > 0 &&
    revertCandidates.value.every((e) => revertSelected.value.has(e.path)),
);
const revertSelectedEntries = computed(() =>
  revertCandidates.value.filter((e) => revertSelected.value.has(e.path)),
);

function toggleRevert(path: string, checked: boolean) {
  const next = new Set(revertSelected.value);
  if (checked) next.add(path);
  else next.delete(path);
  revertSelected.value = next;
}

function toggleAllRevert() {
  revertSelected.value = allRevertSelected.value
    ? new Set()
    : new Set(revertCandidates.value.map((e) => e.path));
}

function relToRoot(e: StatusEntry) {
  const root = info.value?.root || "";
  if (root && e.path.toLowerCase().startsWith(root.toLowerCase())) {
    return e.path.slice(root.length).replace(/^[\\/]+/, "") || e.name;
  }
  return e.relPath || e.path;
}

function fileExt(path: string) {
  const m = path.replace(/\\/g, "/").match(/\.([^./]+)$/);
  return m ? `.${m[1]}` : "—";
}

async function loadRevert() {
  revertLoading.value = true;
  revertError.value = "";
  try {
    info.value = await api.info(targetPath);
    const res = await api.status(info.value.root, targetPath, false);
    info.value = res.info;
    const list = res.entries.filter(isRevertable);
    revertCandidates.value = list;
    revertSelected.value = new Set(list.map((e) => e.path));
  } catch (e) {
    revertError.value = String(e);
  } finally {
    revertLoading.value = false;
  }
}

async function applyRevert() {
  if (!revertSelectedEntries.value.length || revertBusy.value) return;
  const paths = revertSelectedEntries.value.map((e) => e.path);
  revertBusy.value = true;
  revertError.value = "";
  try {
    const out = await api.revert(paths);
    revertOutput.value = out || tr("还原完成", "Revert complete");
    revertProcessed.value = paths.length;
    revertDone.value = true;
    await api.notifyWorkingCopyChanged(targetPath);
  } catch (e) {
    revertError.value = String(e);
  } finally {
    revertBusy.value = false;
  }
}

/* ---------------- commit ---------------- */
const commitLoading = ref(task === "commit");
const commitReady = ref(false);
const commitError = ref("");
const commitEntries = ref<StatusEntry[]>([]);
const commitInfo = ref<WorkingCopyInfo | null>(null);

async function loadCommit() {
  commitLoading.value = true;
  commitError.value = "";
  try {
    const found = await api.info(targetPath);
    commitInfo.value = found;
    info.value = found;
    const res = await api.status(found.root, targetPath, false);
    commitInfo.value = res.info;
    info.value = res.info;
    commitEntries.value = res.entries;
    commitReady.value = true;
  } catch (e) {
    commitError.value = String(e);
  } finally {
    commitLoading.value = false;
  }
}

function onCommitted(_res: CommitResult) {
  void api.notifyWorkingCopyChanged(targetPath);
}

/* ---------------- log / repo browser / diff / cleanup / resolve / settings ---------------- */
function fileName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).pop() || path;
}

const repoLoading = ref(task === "repobrowser");
const repoError = ref("");
const repoInfo = ref<WorkingCopyInfo | null>(null);

async function loadRepoBrowser() {
  repoLoading.value = true;
  repoError.value = "";
  try {
    repoInfo.value = await api.info(targetPath);
  } catch (e) {
    repoError.value = String(e);
  } finally {
    repoLoading.value = false;
  }
}

const diffLoading = ref(task === "diff");
const diffError = ref("");
const diffText = ref("");
const diffLines = computed(() =>
  diffText.value.split(/\r?\n/).map((line) => {
    let cls = "";
    if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("Index:") || line.startsWith("===")) cls = "meta";
    else if (line.startsWith("@@")) cls = "hunk";
    else if (line.startsWith("+")) cls = "add";
    else if (line.startsWith("-")) cls = "rem";
    return { cls, line };
  }),
);

async function loadDiff() {
  diffLoading.value = true;
  diffError.value = "";
  try {
    const out = await api.diff(targetPath);
    diffText.value = out || tr("（没有文本差异，可能是属性或二进制文件。）", "(No text differences; it may be a property or binary file.)");
  } catch (e) {
    diffError.value = String(e);
  } finally {
    diffLoading.value = false;
  }
}

const cleanupBusy = ref(task === "cleanup");
const cleanupDone = ref(false);
const cleanupOutput = ref("");
const cleanupError = ref("");

async function runCleanup() {
  cleanupBusy.value = true;
  cleanupError.value = "";
  try {
    const out = await api.cleanup(targetPath);
    cleanupOutput.value = out || tr("清理完成", "Cleanup complete");
    cleanupDone.value = true;
    await api.notifyWorkingCopyChanged(targetPath);
  } catch (e) {
    cleanupError.value = String(e);
  } finally {
    cleanupBusy.value = false;
  }
}

const resolveBusy = ref(false);
const resolveDone = ref(false);
const resolveOutput = ref("");
const resolveError = ref("");

async function runResolve() {
  if (resolveBusy.value) return;
  resolveBusy.value = true;
  resolveError.value = "";
  try {
    const out = await api.resolve(targetPath);
    resolveOutput.value = out || tr("已标记为解决", "Marked as resolved");
    resolveDone.value = true;
    await api.notifyWorkingCopyChanged(targetPath);
  } catch (e) {
    resolveError.value = String(e);
  } finally {
    resolveBusy.value = false;
  }
}

onMounted(async () => {
  if (!targetPath && task !== "settings") {
    const msg = tr("未指定要操作的路径。", "No path was provided.");
    if (task === "update") updateError.value = msg;
    else if (task === "commit") commitError.value = msg;
    else if (task === "revert") revertError.value = msg;
    else errorText.value = msg;
    updateBusy.value = false;
    commitLoading.value = false;
    revertLoading.value = false;
    repoLoading.value = false;
    diffLoading.value = false;
    cleanupBusy.value = false;
    return;
  }
  if (task === "update") {
    unlistenUpdateChanged = await api.onWorkingCopyChanged(() => {
      if (!updateBusy.value && updateResult.value) void refreshUpdateConflicts();
    });
    await runUpdate();
  }
  else if (task === "revert") await loadRevert();
  else if (task === "commit") await loadCommit();
  else if (task === "repobrowser") await loadRepoBrowser();
  else if (task === "diff") await loadDiff();
  else if (task === "compare" || task === "merge") {
    // 比较窗口与冲突合并窗口自行加载数据。
  }
  else if (task === "cleanup") await runCleanup();
  else if (task === "log" || task === "resolve" || task === "settings") {
    // 日志 / 标记为解决 / 设置在各自窗口中加载或等待用户操作。
  } else {
    updateBusy.value = false;
    commitLoading.value = false;
    revertLoading.value = false;
    errorText.value = tr(`未知操作：${task}`, `Unknown task: ${task}`);
  }
});
onBeforeUnmount(() => {
  unlistenUpdateChanged?.();
});

</script>

<template>
  <div class="task-window" :class="`tw-${task}`">
    <!-- ===================== 双文件比较 ===================== -->
    <template v-if="task === 'compare'">
      <CompareWindow :path="targetPath" />
    </template>
    <!-- ===================== 冲突合并 ===================== -->
    <template v-else-if="task === 'merge'">
      <MergeWindow :path="targetPath" />
    </template>
    <!-- ===================== 更新 ===================== -->
    <template v-else-if="task === 'update'">
      <header class="tw-head">
        <AppIcon class="tw-icon ai-update" name="update" :size="24" />
        <div class="tw-head-text">
          <div class="tw-title-row">
            <h1>{{ updateTitle }}</h1>
            <span v-if="updateBusy" class="tw-spinner" aria-hidden="true"></span>
            <span v-if="updateResult?.revision && !updateError" class="upd-rev">r{{ updateResult.revision }}</span>
          </div>
          <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
          <div v-if="info?.url" class="tw-sub tw-url" data-no-i18n :title="info.url">{{ info.url }}</div>
        </div>
      </header>

      <div v-if="updateError" class="tw-alert bad">
        <b>{{ tr("更新失败", "Update failed") }}</b>
        <pre data-no-i18n>{{ updateError }}</pre>
      </div>
      <div v-else class="tw-panel upd-panel">
        <div v-if="updateBusy && !updateResult" class="tw-state">
          <span class="tw-spinner"></span>{{ tr("正在更新工作副本…", "Updating working copy…") }}
        </div>
        <div v-else class="upd-sections">
          <section class="upd-card" :class="{ expanded: updateNormalOpen }">
            <button type="button" class="upd-card-head" @click="updateNormalOpen = !updateNormalOpen">
              <span class="upd-chev" :class="{ open: updateNormalOpen }">▸</span>
              <span class="upd-card-title">{{ tr("正常更新", "Normal updates") }}</span>
              <span class="upd-badge">{{ updateNormalItems.length }} {{ tr("项", "items") }}</span>
              <span v-if="updateBreakdown" class="upd-breakdown">{{ updateBreakdown }}</span>
              <span v-else class="upd-muted">{{ updateConflictCount > 0 || (updateResult && updateResult.conflicts > 0) ? tr("无正常更新", "No normal updates") : tr("工作副本已是最新", "Working copy is up to date") }}</span>
            </button>
            <div v-if="updateNormalOpen && updateNormalItems.length" class="upd-card-body">
              <div v-for="(row, i) in updateNormalItems" :key="i" class="upd-row" :class="row.tone">
                <span class="upd-row-act">{{ row.action }}</span>
                <code :title="row.path">{{ row.path }}</code>
              </div>
            </div>
          </section>

          <section
            v-if="updateConflictCount > 0 || updateConflicts.length || (updateResult && updateResult.conflicts > 0)"
            class="upd-card conflict-card"
            :class="{ expanded: updateConflictsOpen, resolved: updateConflictsLoaded && updateConflicts.length === 0 }"
          >
            <div class="upd-conflict-head">
              <button type="button" class="upd-card-head upd-conflict-toggle" @click="updateConflictsOpen = !updateConflictsOpen">
                <span class="upd-chev" :class="{ open: updateConflictsOpen }">▸</span>
                <span class="upd-card-title">{{ tr("冲突", "Conflicts") }}</span>
                <span class="upd-badge danger">{{ updateConflictCount }} {{ tr("项", "items") }}</span>
                <span class="upd-conflict-hint">{{ tr("用它的 = SVN 上的版本；用我的 = 本地版本", "Theirs = SVN version; Mine = local version") }}</span>
              </button>
              <div v-if="updateConflicts.length" class="upd-batch">
                <button type="button" class="upd-mini-btn theirs" :disabled="updateBusy || Boolean(resolvingConflict)" @click="resolveAllUpdateConflicts('theirs-full')">{{ tr("全部用 SVN 上的", "Use SVN for all") }}</button>
                <button type="button" class="upd-mini-btn mine" :disabled="updateBusy || Boolean(resolvingConflict)" @click="resolveAllUpdateConflicts('mine-full')">{{ tr("全部用我的", "Use mine for all") }}</button>
              </div>
            </div>
            <div v-if="updateConflictsOpen" class="upd-card-body conflict-body">
              <div v-if="!updateConflictsLoaded && updateConflictCount > 0" class="upd-loading-line">
                <span class="tw-spinner small"></span>{{ tr("正在读取冲突文件…", "Loading conflicted files…") }}
              </div>
              <div v-if="updateConflictNotice" class="upd-notice">{{ updateConflictNotice }}</div>
              <div v-if="updateConflictError" class="upd-error">{{ updateConflictError }}</div>
              <div v-for="c in updateConflicts" :key="c.path" class="upd-conflict-row">
                <code :title="c.path">{{ c.relPath || c.name || c.path }}</code>
                <div class="upd-conflict-actions">
                  <button type="button" class="upd-mini-btn theirs" :disabled="updateBusy || Boolean(resolvingConflict)" @click="resolveUpdateConflict(c, 'theirs-full')">{{ resolvingConflict === c.path ? tr("处理中…", "Working…") : tr("用它的（SVN 上的）", "Use theirs (SVN)") }}</button>
                  <button type="button" class="upd-mini-btn mine" :disabled="updateBusy || Boolean(resolvingConflict)" @click="resolveUpdateConflict(c, 'mine-full')">{{ tr("用我的", "Use mine") }}</button>
                  <button type="button" class="upd-mini-btn merge" :disabled="updateBusy || Boolean(resolvingConflict)" @click="openUpdateMerge(c)">{{ tr("打开合并…", "Open merge…") }}</button>
                </div>
              </div>
              <div v-if="updateConflictsLoaded && updateConflicts.length === 0" class="upd-all-resolved">{{ tr("冲突已全部解决", "All conflicts resolved") }}</div>
            </div>
          </section>

          <section v-if="updateOtherLines.length" class="upd-card" :class="{ expanded: updateOtherOpen }">
            <button type="button" class="upd-card-head" @click="updateOtherOpen = !updateOtherOpen">
              <span class="upd-chev" :class="{ open: updateOtherOpen }">▸</span>
              <span class="upd-card-title">{{ tr("其他信息", "Other output") }}</span>
              <span class="upd-badge">{{ updateOtherLines.length }} {{ tr("项", "items") }}</span>
            </button>
            <div v-if="updateOtherOpen" class="upd-card-body">
              <div v-for="(line, i) in updateOtherLines" :key="i" class="upd-row muted">
                <code>{{ line }}</code>
              </div>
            </div>
          </section>

          <div v-if="updateResult && !updateNormalItems.length && updateConflictCount === 0" class="upd-empty-ok">
            <b>{{ tr("工作副本已是最新", "Working copy is up to date") }}</b>
            <span>{{ tr("没有文件需要更新，也没有冲突。", "No files needed updating and there are no conflicts.") }}</span>
          </div>
        </div>
      </div>

      <footer class="tw-foot">
        <div class="tw-summary" :class="{ bad: updateError || updateConflictCount > 0 }">
          <span v-if="updateBusy" class="tw-spinner small" aria-hidden="true"></span>
          {{ updateSummary }}
        </div>
        <div class="tw-actions">
          <button class="tw-btn primary" :disabled="updateBusy" @click="closeWindow">
            {{ updateBusy ? tr("更新中…", "Updating…") : tr("确定", "OK") }}
          </button>
        </div>
      </footer>
    </template>

    <!-- ===================== 还原 ===================== -->
    <template v-else-if="task === 'revert'">
      <header class="tw-head">
        <AppIcon class="tw-icon ai-revert" name="revert" :size="24" />
        <div class="tw-head-text">
          <h1>{{ revertDone ? tr("还原完成", "Revert Finished") : tr("还原本地修改", "Revert Local Changes") }}</h1>
          <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
          <div v-if="info?.url" class="tw-sub tw-url" data-no-i18n :title="info.url">{{ info.url }}</div>
        </div>
      </header>

      <div v-if="revertError" class="tw-alert bad">
        <b>{{ tr("还原失败", "Revert failed") }}</b>
        <pre data-no-i18n>{{ revertError }}</pre>
      </div>

      <div v-if="revertLoading" class="tw-state">
        <span class="tw-spinner"></span>{{ tr("正在检查本地修改…", "Checking local changes…") }}
      </div>

      <template v-else-if="revertDone">
        <div class="tw-done">
          <div class="tw-done-badge">✓</div>
          <div>
            <b>{{ tr(`已还原 ${revertProcessed} 项`, `Reverted ${revertProcessed} items`) }}</b>
            <p>{{ tr("已恢复到基准版本，本地修改已丢弃。", "Restored to the base revision; local changes were discarded.") }}</p>
          </div>
        </div>
        <div class="tw-panel">
          <pre class="tw-output" data-no-i18n>{{ revertOutput }}</pre>
        </div>
        <footer class="tw-foot">
          <div class="tw-summary"></div>
          <div class="tw-actions">
            <button class="tw-btn primary" @click="closeWindow">{{ tr("确定", "OK") }}</button>
          </div>
        </footer>
      </template>

      <template v-else>
        <div class="tw-panel">
          <div v-if="!revertCandidates.length" class="tw-empty">
            <b>{{ revertError ? tr("无法读取工作副本", "Cannot read working copy") : tr("没有需要还原的本地修改", "No local changes to revert") }}</b>
            <span v-if="revertError">{{ tr("请确认所选路径位于 SVN 工作副本内。", "Make sure the selected path is inside an SVN working copy.") }}</span>
            <span v-else>{{ tr("所选路径下没有已修改、新增、删除、冲突或缺失的受控文件。", "There are no modified, added, deleted, conflicted, or missing versioned files under the selected path.") }}</span>
          </div>
          <div v-else class="tw-table-wrap">
            <table class="tw-table revert-table">
              <thead>
                <tr>
                  <th class="c-chk"></th>
                  <th>{{ tr("路径", "Path") }}</th>
                  <th class="c-ext">{{ tr("扩展名", "Extension") }}</th>
                  <th class="c-status">{{ tr("状态", "Status") }}</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="e in revertCandidates"
                  :key="e.path"
                  :class="{ checked: revertSelected.has(e.path) }"
                  @click="toggleRevert(e.path, !revertSelected.has(e.path))"
                >
                  <td class="c-chk">
                    <input
                      type="checkbox"
                      :checked="revertSelected.has(e.path)"
                      :disabled="revertBusy"
                      @click.stop
                      @change="toggleRevert(e.path, ($event.target as HTMLInputElement).checked)"
                    />
                  </td>
                  <td class="path" data-no-i18n :title="e.path">{{ relToRoot(e) }}</td>
                  <td class="c-ext" data-no-i18n>{{ fileExt(e.path) }}</td>
                  <td class="c-status">{{ kindLabel(e.kind) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>

        <footer class="tw-foot revert-foot">
          <label class="tw-check" :class="{ disabled: !revertCandidates.length || revertBusy }">
            <input
              type="checkbox"
              :checked="allRevertSelected"
              :disabled="!revertCandidates.length || revertBusy"
              @change="toggleAllRevert"
            />
            {{ tr("全选 / 取消全选", "Select / deselect all") }}
          </label>
          <div class="tw-summary">
            {{ tr(`已选择 ${revertSelectedEntries.length} / ${revertCandidates.length} 项`, `${revertSelectedEntries.length} of ${revertCandidates.length} selected`) }}
          </div>
          <div class="tw-actions">
            <button class="tw-btn" :disabled="revertBusy" @click="closeWindow">{{ tr("取消", "Cancel") }}</button>
            <button
              class="tw-btn primary"
              :disabled="!revertSelectedEntries.length || revertBusy"
              @click="applyRevert"
            >
              {{ revertBusy ? tr("正在还原…", "Reverting…") : tr("确定", "OK") }}
            </button>
          </div>
        </footer>
      </template>
    </template>

    <!-- ===================== 日志 ===================== -->
    <template v-else-if="task === 'log'">
      <LogDialog v-if="targetPath" :target="targetPath" standalone @close="closeWindow" />
      <template v-else>
        <div class="tw-panel">
          <div class="tw-alert bad"><b>{{ tr("无法查看日志", "Cannot open log") }}</b><pre data-no-i18n>{{ errorText }}</pre></div>
        </div>
        <footer class="tw-foot">
          <div class="tw-summary"></div>
          <div class="tw-actions"><button class="tw-btn primary" @click="closeWindow">{{ tr("关闭", "Close") }}</button></div>
        </footer>
      </template>
    </template>

    <!-- ===================== 仓库浏览 ===================== -->
    <template v-else-if="task === 'repobrowser'">
      <div v-if="repoLoading" class="tw-state">
        <span class="tw-spinner"></span>{{ tr("正在读取仓库信息…", "Reading repository info…") }}
      </div>
      <template v-else-if="repoError">
        <div class="tw-panel">
          <div class="tw-alert bad"><b>{{ tr("无法打开仓库浏览", "Cannot open repository browser") }}</b><pre data-no-i18n>{{ repoError }}</pre></div>
        </div>
        <footer class="tw-foot">
          <div class="tw-summary"></div>
          <div class="tw-actions"><button class="tw-btn primary" @click="closeWindow">{{ tr("关闭", "Close") }}</button></div>
        </footer>
      </template>
      <RepoBrowser
        v-else-if="repoInfo"
        :start-url="repoInfo.url || repoInfo.repoRoot"
        :repo-root="repoInfo.repoRoot || repoInfo.url"
        standalone
        @close="closeWindow"
      />
    </template>

    <!-- ===================== 差异 ===================== -->
    <template v-else-if="task === 'diff'">
      <header class="tw-head">
        <AppIcon class="tw-icon ai-diff" name="diff" :size="24" />
        <div class="tw-head-text">
          <h1>{{ tr("差异", "Diff") }} · {{ fileName(targetPath) }}</h1>
          <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
        </div>
      </header>
      <div v-if="diffLoading" class="tw-state">
        <span class="tw-spinner"></span>{{ tr("正在读取差异…", "Loading diff…") }}
      </div>
      <div v-else-if="diffError" class="tw-panel">
        <div class="tw-alert bad"><b>{{ tr("读取差异失败", "Failed to load diff") }}</b><pre data-no-i18n>{{ diffError }}</pre></div>
      </div>
      <div v-else class="tw-panel">
        <pre class="diff-pre"><span v-for="(l, i) in diffLines" :key="i" class="ln" :class="l.cls">{{ l.line || " " }}</span></pre>
      </div>
      <footer class="tw-foot">
        <div class="tw-summary"></div>
        <div class="tw-actions"><button class="tw-btn primary" @click="closeWindow">{{ tr("关闭", "Close") }}</button></div>
      </footer>
    </template>

    <!-- ===================== 清理 ===================== -->
    <template v-else-if="task === 'cleanup'">
      <header class="tw-head">
        <AppIcon class="tw-icon ai-cleanup" name="cleanup" :size="24" />
        <div class="tw-head-text">
          <h1>{{ cleanupBusy ? tr("正在清理…", "Cleaning…") : cleanupError ? tr("清理失败", "Cleanup Failed") : tr("清理完成", "Cleanup Finished") }}</h1>
          <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
        </div>
      </header>
      <div v-if="cleanupBusy" class="tw-state">
        <span class="tw-spinner"></span>{{ tr("正在清理工作副本…", "Cleaning working copy…") }}
      </div>
      <div v-else-if="cleanupError" class="tw-panel">
        <div class="tw-alert bad"><b>{{ tr("清理失败", "Cleanup failed") }}</b><pre data-no-i18n>{{ cleanupError }}</pre></div>
      </div>
      <template v-else>
        <div class="tw-done">
          <div class="tw-done-badge">✓</div>
          <div>
            <b>{{ tr("清理完成", "Cleanup Finished") }}</b>
            <p>{{ tr("已释放工作副本锁并清理中断的操作。", "Released working copy locks and cleaned up interrupted operations.") }}</p>
          </div>
        </div>
        <div class="tw-panel">
          <pre class="tw-output" data-no-i18n>{{ cleanupOutput }}</pre>
        </div>
      </template>
      <footer class="tw-foot">
        <div class="tw-summary"></div>
        <div class="tw-actions">
          <button class="tw-btn primary" :disabled="cleanupBusy" @click="closeWindow">
            {{ cleanupBusy ? tr("清理中…", "Cleaning…") : tr("确定", "OK") }}
          </button>
        </div>
      </footer>
    </template>

    <!-- ===================== 标记为解决 ===================== -->
    <template v-else-if="task === 'resolve'">
      <header class="tw-head">
        <AppIcon class="tw-icon ai-resolve" name="resolve" :size="24" />
        <div class="tw-head-text">
          <h1>{{ resolveDone ? tr("已标记为解决", "Marked as Resolved") : tr("标记为解决", "Mark as Resolved") }}</h1>
          <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
        </div>
      </header>
      <div v-if="resolveError" class="tw-panel">
        <div class="tw-alert bad"><b>{{ tr("标记失败", "Resolve failed") }}</b><pre data-no-i18n>{{ resolveError }}</pre></div>
      </div>
      <template v-else-if="resolveDone">
        <div class="tw-done">
          <div class="tw-done-badge">✓</div>
          <div>
            <b>{{ tr("已标记为解决", "Marked as resolved") }}</b>
            <p>{{ tr("已保留当前文件内容并清除冲突状态。", "Kept the current file content and cleared the conflict state.") }}</p>
          </div>
        </div>
        <div class="tw-panel">
          <pre class="tw-output" data-no-i18n>{{ resolveOutput }}</pre>
        </div>
      </template>
      <div v-else class="tw-state">
        <b>{{ tr("标记为已解决？", "Mark as resolved?") }}</b>
        <span>{{ tr("确认冲突已经处理完，将保留当前文件内容并清除冲突状态。", "Confirm the conflict has been handled; the current file content will be kept and the conflict state cleared.") }}</span>
      </div>
      <footer class="tw-foot">
        <div class="tw-summary"></div>
        <div class="tw-actions">
          <template v-if="!resolveDone && !resolveError">
            <button class="tw-btn" :disabled="resolveBusy" @click="closeWindow">{{ tr("取消", "Cancel") }}</button>
            <button class="tw-btn primary" :disabled="resolveBusy" @click="runResolve">
              {{ resolveBusy ? tr("正在处理…", "Working…") : tr("标记为解决", "Mark as Resolved") }}
            </button>
          </template>
          <button v-else class="tw-btn primary" @click="closeWindow">{{ tr("确定", "OK") }}</button>
        </div>
      </footer>
    </template>

    <!-- ===================== 设置 ===================== -->
    <template v-else-if="task === 'settings'">
      <SettingsWindow @close="closeWindow" />
    </template>

    <!-- ===================== 提交 ===================== -->
    <template v-else-if="task === 'commit'">
      <template v-if="commitLoading || commitError || !commitInfo">
        <header class="tw-head">
          <AppIcon class="tw-icon ai-commit" name="commit" :size="24" />
          <div class="tw-head-text">
            <h1>{{ tr("提交修改", "Commit") }}</h1>
            <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
          </div>
        </header>
        <div v-if="commitError" class="tw-alert bad">
          <b>{{ tr("无法读取工作副本", "Cannot read working copy") }}</b>
          <pre data-no-i18n>{{ commitError }}</pre>
        </div>
        <div v-else class="tw-state">
          <span class="tw-spinner"></span>{{ tr("正在检查本地修改…", "Checking local changes…") }}
        </div>
        <footer class="tw-foot">
          <div class="tw-summary"></div>
          <div class="tw-actions">
            <button class="tw-btn primary" @click="closeWindow">
              {{ commitError ? tr("关闭", "Close") : tr("取消", "Cancel") }}
            </button>
          </div>
        </footer>
      </template>

      <template v-else-if="commitReady && !commitEntries.length">
        <header class="tw-head">
          <AppIcon class="tw-icon ai-commit" name="commit" :size="24" />
          <div class="tw-head-text">
            <h1>{{ tr("提交修改", "Commit") }}</h1>
            <div class="tw-sub" data-no-i18n :title="targetPath">{{ targetPath }}</div>
            <div v-if="commitInfo.url" class="tw-sub tw-url" data-no-i18n :title="commitInfo.url">{{ commitInfo.url }}</div>
          </div>
        </header>
        <div class="tw-state tw-empty">
          <b>{{ tr("没有需要提交的本地变更", "No local changes to commit") }}</b>
          <span>{{ tr("所选路径下没有已修改、新增或删除的受控文件。", "There are no modified, added, or deleted versioned files under the selected path.") }}</span>
        </div>
        <footer class="tw-foot">
          <div class="tw-summary"></div>
          <div class="tw-actions">
            <button class="tw-btn primary" @click="closeWindow">{{ tr("确定", "OK") }}</button>
          </div>
        </footer>
      </template>

      <CommitDialog
        v-else
        standalone
        :root="commitInfo.root"
        :scope="targetPath"
        :entries="commitEntries"
        :preselect="targetPath"
        :repo-url="commitInfo.url"
        @close="closeWindow"
        @committed="onCommitted"
      />
    </template>

    <!-- ===================== 未知任务 ===================== -->
    <template v-else>
      <div class="tw-state">{{ errorText || tr("未知操作", "Unknown task") }}</div>
      <footer class="tw-foot">
        <div class="tw-summary"></div>
        <div class="tw-actions">
          <button class="tw-btn primary" @click="closeWindow">{{ tr("关闭", "Close") }}</button>
        </div>
      </footer>
    </template>
  </div>
</template>

<style scoped>
.task-window {
  height: 100vh;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  color: var(--ink);
  overflow: hidden;
}
.task-window :deep(.modal-mask.standalone) {
  flex: 1;
  min-height: 0;
  height: auto;
}
.tw-head {
  flex: none;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 16px 20px 13px;
  background: var(--surface-raised);
  border-bottom: 1px solid var(--line-strong);
}
.tw-icon {
  width: 36px;
  height: 36px;
  flex: none;
  border-radius: 8px;
  object-fit: contain;
  box-shadow: 0 2px 6px rgba(20, 28, 24, 0.16);
}
.tw-head-text {
  min-width: 0;
  flex: 1;
}
.tw-title-row {
  display: flex;
  align-items: center;
  gap: 9px;
}
.tw-head h1 {
  font-family: var(--display);
  font-size: 20px;
  font-weight: 700;
  line-height: 1.2;
  letter-spacing: -0.01em;
}
.tw-sub {
  margin-top: 4px;
  font-family: var(--mono);
  font-size: 11px;
  color: var(--ink-soft);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tw-url {
  color: var(--accent-ink);
  font-weight: 600;
}
.tw-panel {
  flex: 1;
  min-height: 0;
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
}
.tw-table-wrap {
  flex: 1;
  min-height: 0;
  overflow: auto;
  border: 1px solid var(--line-strong);
  background: var(--surface);
}
.tw-table {
  width: 100%;
  border-collapse: collapse;
  table-layout: fixed;
}
.tw-table th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--surface-sunken);
  color: var(--ink-muted);
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.04em;
  text-align: left;
  padding: 7px 10px;
  border-bottom: 1px solid var(--line-strong);
  border-right: 1px solid var(--line);
}
.tw-table th:last-child {
  border-right: 0;
}
.tw-table td {
  padding: 6px 10px;
  font-size: 11.5px;
  border-bottom: 1px solid var(--line);
  vertical-align: middle;
}
.tw-table tbody tr:last-child td {
  border-bottom: 0;
}
.tw-table .path {
  font-family: var(--mono);
  font-size: 11px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.update-table .c-act {
  width: 104px;
  font-weight: 600;
  color: var(--ink-soft);
}
.update-table tr.tone-muted td {
  color: var(--ink-muted);
}
.update-table tr.tone-ok td:first-child {
  color: var(--ok-ink);
}
.update-table tr.tone-bad td {
  color: var(--danger-ink);
  background: var(--danger-bg);
}
.revert-table .c-chk {
  width: 34px;
  text-align: center;
}
.revert-table .c-ext {
  width: 88px;
  color: var(--ink-muted);
  font-family: var(--mono);
  font-size: 10.5px;
}
.revert-table .c-status {
  width: 92px;
  color: var(--ink-soft);
}
.revert-table tbody tr {
  cursor: pointer;
}
.revert-table tbody tr:hover td {
  background: var(--surface-raised);
}
.revert-table tbody tr.checked td {
  background: var(--accent-soft);
}
.revert-table tbody tr.checked td.path {
  color: var(--ink);
}
.tw-check {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 11.5px;
  color: var(--ink-soft);
  cursor: pointer;
  white-space: nowrap;
}
.tw-check.disabled {
  opacity: 0.5;
  cursor: default;
}
.tw-foot {
  flex: none;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 11px 16px;
  background: var(--surface-raised);
  border-top: 1px solid var(--line-strong);
}
.tw-summary {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 11.5px;
  color: var(--ink-soft);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tw-summary.bad {
  color: var(--danger-ink);
  font-weight: 600;
}
.revert-foot .tw-summary {
  flex: 0 1 auto;
  margin-left: auto;
  color: var(--ink-muted);
}
.tw-actions {
  display: flex;
  gap: 8px;
  flex: none;
}
.tw-btn {
  height: 30px;
  min-width: 84px;
  padding: 0 14px;
  border: 1px solid var(--line-strong);
  border-radius: 3px;
  background: var(--surface);
  color: var(--ink-soft);
  font-size: 12px;
  font-weight: 500;
}
.tw-btn:hover:not(:disabled) {
  border-color: var(--ink-muted);
  color: var(--ink);
}
.tw-btn:disabled {
  opacity: 0.45;
}
.tw-btn.primary {
  background: var(--accent);
  border-color: var(--accent);
  color: var(--on-accent);
  font-weight: 700;
}
.tw-btn.primary:hover:not(:disabled) {
  background: var(--accent-hover);
  border-color: var(--accent-hover);
  color: var(--on-accent);
}
.tw-state {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 24px;
  color: var(--ink-muted);
  font-size: 12.5px;
  text-align: center;
}
.tw-state b {
  color: var(--ink);
  font-size: 14px;
  font-family: var(--display);
}
.tw-empty b {
  color: var(--ink);
  font-size: 14px;
  font-family: var(--display);
}
.tw-empty span {
  max-width: 430px;
  color: var(--ink-muted);
  line-height: 1.65;
}
.tw-alert {
  margin: 14px 16px 0;
  padding: 11px 13px;
  border-left: 3px solid var(--danger);
  background: var(--danger-bg);
  color: var(--danger-ink);
  font-size: 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.tw-alert pre {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-family: var(--mono);
  font-size: 11px;
  color: var(--ink-soft);
}
.tw-done {
  flex: none;
  display: flex;
  align-items: center;
  gap: 12px;
  margin: 16px 16px 0;
  padding: 13px 15px;
  border-left: 3px solid var(--ok);
  background: var(--ok-bg);
  color: var(--ok-ink);
}
.tw-done-badge {
  width: 30px;
  height: 30px;
  flex: none;
  display: grid;
  place-items: center;
  border-radius: 50%;
  background: var(--ok);
  color: var(--surface);
  font-size: 16px;
  font-weight: 800;
}
.tw-done b {
  font-size: 13px;
}
.tw-done p {
  margin-top: 2px;
  font-size: 11.5px;
  opacity: 0.85;
}
.tw-output {
  flex: 1;
  min-height: 0;
  margin: 0;
  padding: 12px 14px;
  overflow: auto;
  border: 1px solid var(--line-strong);
  background: var(--surface);
  color: var(--ink-soft);
  font-family: var(--mono);
  font-size: 11px;
  line-height: 1.65;
  white-space: pre-wrap;
  word-break: break-word;
}
.tw-spinner {
  width: 16px;
  height: 16px;
  flex: none;
  border-radius: 50%;
  border: 2px solid var(--line-strong);
  border-top-color: var(--accent);
  animation: tw-spin 0.75s linear infinite;
}
.tw-spinner.small {
  width: 12px;
  height: 12px;
  border-width: 2px;
}
@keyframes tw-spin {
  to {
    transform: rotate(360deg);
  }
}
.diff-pre {
  flex: 1;
  min-height: 0;
  overflow: auto;
  margin: 0;
  padding: 12px 14px;
  border: 1px solid var(--line-strong);
  background: var(--surface);
  font-family: var(--mono);
  font-size: 11px;
  line-height: 1.55;
  white-space: pre-wrap;
  word-break: break-word;
  color: var(--ink-soft);
}
.diff-pre .ln {
  display: block;
}
.diff-pre .ln.add {
  color: var(--ok-ink);
  background: var(--ok-bg);
}
.diff-pre .ln.rem {
  color: var(--danger-ink);
  background: var(--danger-bg);
}
.diff-pre .ln.hunk {
  color: var(--accent-ink);
  font-weight: 700;
}
.diff-pre .ln.meta {
  color: var(--ink-muted);
}

/* Graphite & Cobalt modern task windows */
.task-window{background:var(--bg-app);color:var(--ink);font-family:var(--ui)}
.tw-head{padding:18px 22px 15px;gap:13px;background:var(--surface);border-bottom:1px solid var(--line)}
.tw-icon{width:38px;height:38px;border-radius:11px;padding:8px;display:grid;place-items:center;background:var(--accent-soft);box-shadow:none;flex:none}
.ai-update{color:#2563eb;background:rgba(37,99,235,.09)}.ai-commit{color:#16a34a;background:rgba(22,163,74,.1)}.ai-revert{color:#ea580c;background:rgba(234,88,12,.1)}.ai-diff{color:#0891b2;background:rgba(8,145,178,.1)}.ai-cleanup{color:#d97706;background:rgba(217,119,6,.1)}.ai-resolve{color:#e11d48;background:rgba(225,29,72,.1)}
.tw-head h1{font-family:var(--ui);font-size:20px;font-weight:750;letter-spacing:-.01em;color:var(--ink)}
.tw-sub{margin-top:5px;font-size:11.5px;color:var(--ink-muted)}
.tw-url{color:var(--accent-ink);font-weight:500}
.tw-panel{padding:16px 20px}
.tw-table-wrap{border-radius:12px;border-color:var(--line);background:var(--surface);box-shadow:var(--shadow-sm)}
.tw-table th{background:var(--surface-raised);color:var(--ink-muted);font-size:11.5px;font-weight:600;letter-spacing:0;padding:9px 12px;border-bottom-color:var(--line);border-right-color:var(--line)}
.tw-table td{padding:8px 12px;font-size:12.5px;border-bottom-color:var(--line)}
.tw-table .path{font-size:12px;color:var(--ink)}
.tw-table tbody tr:hover td{background:var(--surface-raised)}
.update-table .c-act{font-weight:650;color:var(--ink-soft);font-size:12px}
.tw-alert{margin:14px 20px;padding:14px 16px;border-radius:11px;border-left:0;border:1px solid var(--danger);background:var(--danger-bg);font-size:12.5px;color:var(--danger-ink)}
.tw-alert pre{margin:7px 0 0;white-space:pre-wrap;font-family:var(--mono);font-size:11.5px;line-height:1.6}
.tw-state{padding:40px 20px;color:var(--ink-muted);font-size:13px;display:flex;align-items:center;justify-content:center;gap:10px}
.tw-empty{padding:40px 20px;gap:8px;color:var(--ink-muted);text-align:center}
.tw-empty b{font-size:14px;color:var(--ink-soft)}
.tw-empty span{font-size:12px;line-height:1.7}
.tw-done{margin:16px 20px 0;padding:14px 16px;border:1px solid var(--ok);border-radius:12px;background:var(--ok-bg);display:flex;align-items:center;gap:12px;color:var(--ok-ink)}
.tw-done-badge{width:34px;height:34px;border-radius:50%;background:var(--ok);color:#fff;font-weight:750;font-size:16px}
.tw-done b{font-size:13.5px}
.tw-done p{margin:2px 0 0;font-size:12px;color:var(--ink-soft)}
.tw-output{margin:0;padding:14px 16px;border-radius:11px;border:1px solid var(--line);background:var(--surface-raised);font-family:var(--mono);font-size:11.5px;line-height:1.65;color:var(--ink-soft);flex:1;min-height:0;overflow:auto;white-space:pre-wrap}
.tw-foot{padding:12px 20px;background:var(--surface);border-top:1px solid var(--line);gap:12px}
.tw-summary{font-size:12px;color:var(--ink-muted)}
.tw-btn{height:34px;padding:0 15px;border-radius:8px;border-color:var(--line);background:var(--surface);font-size:12.5px;font-weight:500;color:var(--ink-soft);display:inline-flex;align-items:center;justify-content:center;gap:6px}
.tw-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.tw-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.tw-btn.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.tw-check{accent-color:var(--accent)}
.tw-table tbody tr.checked td{background:var(--accent-soft)}
.tw-spinner{border-color:var(--line-strong);border-top-color:var(--accent)}
.diff-pre{font-size:12px;line-height:1.6}

/* Update result collapsible sections */
.upd-panel{padding:16px 20px;display:flex;flex-direction:column;min-height:0}
.upd-sections{flex:1;min-height:0;overflow:auto;display:flex;flex-direction:column;gap:10px;padding-right:2px}
.upd-card{border:1px solid var(--line);border-radius:12px;background:var(--surface);box-shadow:var(--shadow-sm);overflow:hidden;flex:none}
.upd-card-head{width:100%;border:0;background:transparent;display:flex;align-items:center;gap:8px;padding:11px 14px;text-align:left;cursor:pointer;color:var(--ink);font-size:12.5px}
.upd-card-head:hover{background:var(--surface-raised)}
.upd-chev{display:inline-block;transition:transform .15s;color:var(--ink-muted);font-size:11px}
.upd-chev.open{transform:rotate(90deg)}
.upd-card-title{font-weight:700;color:var(--ink)}
.upd-badge{font-size:11px;font-weight:700;padding:2px 8px;border-radius:999px;background:var(--surface-sunken);color:var(--ink-soft);border:1px solid var(--line);white-space:nowrap}
.upd-badge.danger{background:var(--danger-bg);border-color:var(--danger);color:var(--danger-ink)}
.upd-breakdown{font-size:11.5px;color:var(--ink-muted);margin-left:2px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.upd-muted{font-size:11.5px;color:var(--ink-faint)}
.upd-card-body{border-top:1px solid var(--line);background:var(--surface);padding:4px 0;max-height:230px;overflow:auto}
.upd-row{display:flex;align-items:center;gap:10px;padding:6px 14px;font-size:12px;border-bottom:1px solid var(--line)}
.upd-row:last-child{border-bottom:0}
.upd-row:hover{background:var(--surface-raised)}
.upd-row-act{width:72px;flex:none;font-weight:650;font-size:11.5px;color:var(--ok-ink)}
.upd-row.bad .upd-row-act{color:var(--danger-ink)}
.upd-row code{font-family:var(--mono);font-size:11.5px;color:var(--ink);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.upd-row.muted code{color:var(--ink-muted)}
.upd-card.conflict-card{border-color:color-mix(in srgb,var(--danger) 40%,var(--line))}
.upd-card.conflict-card.resolved{border-color:color-mix(in srgb,var(--ok) 45%,var(--line))}
.upd-card.conflict-card.resolved .upd-badge.danger{background:var(--ok-bg);border-color:var(--ok);color:var(--ok-ink)}
.upd-conflict-head{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;padding-right:12px}
.upd-conflict-toggle{flex:1;min-width:0;width:auto}
.upd-conflict-hint{font-size:11.5px;color:var(--ink-muted);margin-left:2px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.upd-batch{display:flex;gap:6px;flex:none;flex-wrap:wrap;padding:6px 0}
.upd-mini-btn{height:26px;padding:0 9px;border:1px solid var(--line-strong);border-radius:7px;background:var(--surface);color:var(--ink-soft);font-size:11.5px;font-weight:600;cursor:pointer;white-space:nowrap}
.upd-mini-btn:hover:not(:disabled){border-color:var(--accent);color:var(--accent-ink)}
.upd-mini-btn:disabled{opacity:.45;cursor:not-allowed}
.upd-mini-btn.theirs{border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink)}
.upd-mini-btn.mine{border-color:color-mix(in srgb,var(--ok) 32%,var(--line));background:var(--ok-bg);color:var(--ok-ink)}
.upd-mini-btn.merge{background:var(--surface-raised)}
.upd-card-body.conflict-body{padding:8px 12px;max-height:245px}
.upd-conflict-row{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:7px 8px;border:1px solid color-mix(in srgb,var(--danger) 22%,var(--line));border-radius:8px;background:var(--surface-raised);margin-bottom:6px}
.upd-conflict-row:last-child{margin-bottom:0}
.upd-conflict-row code{font-family:var(--mono);font-size:11.5px;color:var(--ink);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0}
.upd-conflict-actions{display:flex;gap:5px;flex:none;flex-wrap:wrap;justify-content:flex-end}
.upd-notice{padding:8px 10px;border:1px solid var(--ok);background:var(--ok-bg);color:var(--ok-ink);border-radius:8px;font-size:12px;margin-bottom:8px;line-height:1.5}
.upd-error{padding:8px 10px;border:1px solid var(--danger);background:var(--danger-bg);color:var(--danger-ink);border-radius:8px;font-size:12px;white-space:pre-wrap;margin-bottom:8px;line-height:1.5}
.upd-all-resolved{padding:10px;border:1px solid var(--ok);background:var(--ok-bg);color:var(--ok-ink);border-radius:8px;font-size:12px;font-weight:600;text-align:center}
.upd-loading-line{display:flex;align-items:center;gap:7px;padding:8px 4px;font-size:12px;color:var(--ink-muted)}
.upd-empty-ok{display:flex;flex-direction:column;align-items:center;gap:4px;padding:28px 16px;border:1px dashed var(--line-strong);border-radius:12px;color:var(--ink-muted);font-size:12px}
.upd-empty-ok b{color:var(--ink-soft);font-size:13px}
.upd-rev{margin-left:4px;font-family:var(--mono);font-size:11.5px;font-weight:600;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);border-radius:999px;padding:2px 8px}
</style>