<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api, pickFolder } from "../api";
import { tr } from "../i18n";
import { LOG_STYLES, logStyle } from "../logStyles";
import {
  basename,
  type ChangedPath,
  type LogEntry,
  type LogEventPayload,
  type LogQuery,
  type MergeRevisionsResult,
  type RevisionPaths,
  type WorkingCopyInfo,
} from "../types";

const props = defineProps<{ target: string; standalone?: boolean }>();
const emit = defineEmits<{ (e: "close"): void }>();

/* ---------------- 三栏工作台：分隔条可拖动 + 布局保存 ---------------- */
const LOG_LAYOUT_KEY = "colasvn.logWorkbenchLayout.v1";
const logLayout = ref({ sideW: 216, revW: 400, msgH: 170 });
type LogDragKind = "side" | "rev" | "msg";
const logDrag = ref<{
  kind: LogDragKind;
  startX: number;
  startY: number;
  sideW: number;
  revW: number;
  msgH: number;
} | null>(null);
const logBodyRef = ref<HTMLElement | null>(null);

/* 表格列宽（三栏工作台内：修订列表列 + 变更路径列） */
const logCols = ref({
  revNo: 58,
  revAuthor: 96,
  revDate: 116,
  pathW: 170,
  pathAct: 78,
  pathCopy: 120,
});
type ColDragKind = "rev-no" | "rev-author" | "rev-date" | "path" | "path-act" | "path-copy";
const colDrag = ref<{ kind: ColDragKind; startX: number; startW: number; availW: number } | null>(null);

function clampNum(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v));
}

function loadLogLayout() {
  try {
    const raw = localStorage.getItem(LOG_LAYOUT_KEY);
    if (!raw) return;
    const obj = JSON.parse(raw);
    if (!obj || typeof obj !== "object") return;
    const sideW = Number(obj.sideW);
    const revW = Number(obj.revW);
    const msgH = Number(obj.msgH);
    if (Number.isFinite(sideW)) logLayout.value.sideW = clampNum(sideW, 160, 520);
    if (Number.isFinite(revW)) logLayout.value.revW = clampNum(revW, 240, 900);
    if (Number.isFinite(msgH)) logLayout.value.msgH = clampNum(msgH, 84, 420);
    const cols = obj.cols && typeof obj.cols === "object" ? obj.cols : null;
    if (cols) {
      const c = logCols.value;
      const num = (v: unknown, lo: number, hi: number, def: number) => {
        const n = Number(v);
        return Number.isFinite(n) ? clampNum(n, lo, hi) : def;
      };
      c.revNo = num(cols.revNo, 44, 200, c.revNo);
      c.revAuthor = num(cols.revAuthor, 48, 280, c.revAuthor);
      c.revDate = num(cols.revDate, 64, 340, c.revDate);
      c.pathW = num(cols.pathW, 100, 620, c.pathW);
      c.pathAct = num(cols.pathAct, 48, 220, c.pathAct);
      c.pathCopy = num(cols.pathCopy, 64, 420, c.pathCopy);
    }
  } catch {
    /* ignore */
  }
}

function saveLogLayout() {
  try {
    localStorage.setItem(
      LOG_LAYOUT_KEY,
      JSON.stringify({ ...logLayout.value, cols: logCols.value }),
    );
  } catch {
    /* ignore */
  }
}

/** 窗口/面板变窄时收窄列宽，保证右侧内容不被挤出可视区。 */
function clampLogCols() {
  const body = logBodyRef.value;
  if (!body || logStyle.value !== "d") return;
  const w = body.clientWidth;
  if (w <= 0) return;
  const c = logCols.value;
  let over = c.revNo + c.revAuthor + c.revDate + 120 - w;
  if (over > 0) {
    const d = Math.min(over, c.revDate - 64);
    c.revDate -= d;
    over -= d;
  }
  if (over > 0) {
    const d = Math.min(over, c.revAuthor - 48);
    c.revAuthor -= d;
    over -= d;
  }
  if (over > 0) {
    const d = Math.min(over, c.revNo - 44);
    c.revNo -= d;
  }
  let over2 = c.pathW + c.pathAct + c.pathCopy + 64 - w;
  if (over2 > 0) {
    const d = Math.min(over2, c.pathCopy - 64);
    c.pathCopy -= d;
    over2 -= d;
  }
  if (over2 > 0) {
    const d = Math.min(over2, c.pathW - 100);
    c.pathW -= d;
    over2 -= d;
  }
  if (over2 > 0) {
    const d = Math.min(over2, c.pathAct - 48);
    c.pathAct -= d;
  }
}

function colWidthOf(kind: ColDragKind) {
  const c = logCols.value;
  switch (kind) {
    case "rev-no":
      return c.revNo;
    case "rev-author":
      return c.revAuthor;
    case "rev-date":
      return c.revDate;
    case "path":
      return c.pathW;
    case "path-act":
      return c.pathAct;
    default:
      return c.pathCopy;
  }
}

function startColDrag(kind: ColDragKind, ev: PointerEvent) {
  if (ev.button !== 0) return;
  ev.preventDefault();
  ev.stopPropagation();
  closeLogMenu();
  const body = logBodyRef.value;
  const availW = body?.clientWidth ?? 1200;
  colDrag.value = { kind, startX: ev.clientX, startW: colWidthOf(kind), availW };
  const onMove = (e: PointerEvent) => {
    const d = colDrag.value;
    if (!d) return;
    const dx = e.clientX - d.startX;
    const c = logCols.value;
    switch (d.kind) {
      case "rev-no":
        c.revNo = Math.round(clampNum(d.startW + dx, 44, Math.max(44, d.availW - c.revAuthor - c.revDate - 120)));
        break;
      case "rev-author":
        c.revAuthor = Math.round(clampNum(d.startW + dx, 48, Math.max(48, d.availW - c.revNo - c.revDate - 120)));
        break;
      case "rev-date":
        c.revDate = Math.round(clampNum(d.startW + dx, 64, Math.max(64, d.availW - c.revNo - c.revAuthor - 120)));
        break;
      case "path":
        c.pathW = Math.round(clampNum(d.startW + dx, 100, Math.max(100, d.availW - c.pathAct - c.pathCopy - 64)));
        break;
      case "path-act":
        c.pathAct = Math.round(clampNum(d.startW + dx, 48, Math.max(48, d.availW - c.pathW - c.pathCopy - 64)));
        break;
      case "path-copy":
        c.pathCopy = Math.round(clampNum(d.startW + dx, 64, Math.max(64, d.availW - c.pathW - c.pathAct - 64)));
        break;
    }
  };
  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    colDrag.value = null;
    clampLogCols();
    saveLogLayout();
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

function startLogDrag(kind: LogDragKind, ev: PointerEvent) {
  if (ev.button !== 0) return;
  ev.preventDefault();
  try {
    (ev.currentTarget as HTMLElement).setPointerCapture(ev.pointerId);
  } catch {
    /* ignore */
  }
  logDrag.value = {
    kind,
    startX: ev.clientX,
    startY: ev.clientY,
    sideW: logLayout.value.sideW,
    revW: logLayout.value.revW,
    msgH: logLayout.value.msgH,
  };
}

function onLogDrag(ev: PointerEvent) {
  const d = logDrag.value;
  if (!d) return;
  const body = logBodyRef.value;
  const totalW = body?.clientWidth ?? 1200;
  const totalH = body?.clientHeight ?? 600;
  if (d.kind === "side") {
    const max = Math.max(200, totalW - d.revW - 320);
    logLayout.value.sideW = Math.round(clampNum(d.sideW + (ev.clientX - d.startX), 160, max));
  } else if (d.kind === "rev") {
    const max = Math.max(260, totalW - d.sideW - 320);
    logLayout.value.revW = Math.round(clampNum(d.revW + (ev.clientX - d.startX), 260, max));
  } else {
    const max = Math.max(120, totalH - 140);
    logLayout.value.msgH = Math.round(clampNum(d.msgH + (ev.clientY - d.startY), 84, max));
  }
}

function endLogDrag(ev?: PointerEvent) {
  if (!logDrag.value) return;
  if (ev) {
    try {
      (ev.currentTarget as HTMLElement | null)?.releasePointerCapture?.(ev.pointerId);
    } catch {
      /* ignore */
    }
  }
  logDrag.value = null;
  saveLogLayout();
}

/** 窗口变小时把列宽/消息区高度收回到可用范围内，避免把右侧或列表挤没。 */
function onLogWindowResize() {
  const body = logBodyRef.value;
  if (!body || logStyle.value !== "d") return;
  const totalW = body.clientWidth;
  const totalH = body.clientHeight;
  if (totalW <= 0 || totalH <= 0) return;
  const maxSide = Math.max(160, totalW - logLayout.value.revW - 320);
  if (logLayout.value.sideW > maxSide) logLayout.value.sideW = maxSide;
  const maxRev = Math.max(260, totalW - logLayout.value.sideW - 320);
  if (logLayout.value.revW > maxRev) logLayout.value.revW = maxRev;
  const maxMsg = Math.max(120, totalH - 140);
  if (logLayout.value.msgH > maxMsg) logLayout.value.msgH = maxMsg;
  clampLogCols();
}

const logBodyStyle = computed(() =>
  logStyle.value === "d"
    ? {
        "--side-w": `${logLayout.value.sideW}px`,
        "--rev-w": `${logLayout.value.revW}px`,
        "--msg-h": `${logLayout.value.msgH}px`,
        "--rc-no": `${logCols.value.revNo}px`,
        "--rc-author": `${logCols.value.revAuthor}px`,
        "--rc-date": `${logCols.value.revDate}px`,
        "--pc-path": `${logCols.value.pathW}px`,
        "--pc-act": `${logCols.value.pathAct}px`,
        "--pc-copy": `${logCols.value.pathCopy}px`,
      }
    : undefined,
);
loadLogLayout();

const entries = ref<LogEntry[]>([]);
const selectedRev = ref<number | null>(null);
const selectedRevs = ref<Set<number>>(new Set());
const selectionAnchor = ref<number | null>(null);
const status = ref<"idle" | "waiting" | "loading" | "done" | "stopped" | "error">("idle");
const errorText = ref("");
const jobId = ref("");
const pendingAccept = ref(false);
const elapsed = ref(0);
const timer = ref<number | null>(null);

const stopOnCopy = ref(true);
const limit = ref(100);
const includeMerged = ref(false);
const includePaths = ref(false);
const queryText = ref("");
const fromDate = ref("");
const toDate = ref("");
const onlyAffected = ref(false);

const copyFromPath = ref<string | null>(null);
const copyFromRev = ref<number | null>(null);
const boundaryDismissed = ref(false);
const reachedRoot = ref(false);
const following = ref(false);
const currentTarget = ref(props.target);
const targetByRev = new Map<number, string>();

const pathsLoading = ref(false);
const pathsError = ref("");
const pathsData = ref<RevisionPaths | null>(null);
const exportedPath = ref("");
let pathsReqSeq = 0;
const pathCache = new Map<string, ChangedPath[]>();
const copyBusy = ref(false);
const copyNotice = ref("");
const copyNoticeBad = ref(false);
let copyNoticeTimer: number | null = null;

const logMenu = ref<{ x: number; y: number; entry: LogEntry } | null>(null);
const revertRevision = ref<LogEntry | null>(null);
const revertBusy = ref(false);
const revertError = ref("");
const revertNotice = ref<{
  revision: number;
  changed: boolean;
  conflicts: number;
  output: string;
} | null>(null);

/* ---------------- 合并修订到其他工作副本（svn merge -c） ---------------- */
const mergeList = ref<LogEntry[]>([]);
const mergeTarget = ref("");
const mergeIgnoreAncestry = ref(false);
const mergeIgnoreExternals = ref(false);
const mergeBusy = ref(false);
const mergeError = ref("");
const mergeNotice = ref<MergeRevisionsResult | null>(null);
const mergeSourceUrl = ref("");
const mergePicking = ref(false);
const mergeRecentTargets = ref<{ path: string; name: string }[]>([]);

let unlisten: (() => void) | null = null;
let pollTimer: number | null = null;

const targetName = computed(() => basename(props.target));
const styleName = computed(() => LOG_STYLES.find((s) => s.id === logStyle.value)?.name || "");
const isRemoteTarget = computed(
  () => /^[a-z][a-z0-9+.-]*:\/\//i.test(props.target) || props.target.startsWith("^/"),
);

/* ---------------- 单文件快速首屏 ---------------- */
const isFileTarget = ref(false);
const fileInfo = ref<WorkingCopyInfo | null>(null);
const localHintRev = ref<number | null>(null);

const MSG_CACHE_KEY = "colasvn.logMessages.v1";
interface CachedMessage {
  author: string | null;
  date: string | null;
  message: string;
  at: number;
}

const fileRelPath = computed(() => {
  const info = fileInfo.value;
  if (!info) return props.target;
  const root = info.root.replace(/\\/g, "/").replace(/\/+$/, "");
  const target = props.target.replace(/\\/g, "/");
  if (target.toLowerCase().startsWith(root.toLowerCase())) {
    return target.slice(root.length).replace(/^\/+/, "") || targetName.value;
  }
  return targetName.value;
});

function readMsgCache(): Record<string, CachedMessage> {
  try {
    const raw = localStorage.getItem(MSG_CACHE_KEY);
    const data = raw ? JSON.parse(raw) : {};
    return data && typeof data === "object" ? (data as Record<string, CachedMessage>) : {};
  } catch {
    return {};
  }
}

function msgCacheKey(info: WorkingCopyInfo, rev: number) {
  return `${info.repoUuid || info.repoRoot || props.target}:${rev}`;
}

function cachedMessage(info: WorkingCopyInfo, rev: number): CachedMessage | null {
  return readMsgCache()[msgCacheKey(info, rev)] || null;
}

function rememberMessages(list: LogEntry[]) {
  const info = fileInfo.value;
  if (!info || !list.length) return;
  const map = readMsgCache();
  let changed = false;
  for (const e of list) {
    if (!e.message) continue;
    map[msgCacheKey(info, e.revision)] = {
      author: e.author ?? null,
      date: e.date ?? null,
      message: e.message,
      at: Date.now(),
    };
    changed = true;
  }
  if (!changed) return;
  try {
    const trimmed = Object.fromEntries(
      Object.entries(map)
        .sort((a, b) => (b[1].at || 0) - (a[1].at || 0))
        .slice(0, 400),
    );
    localStorage.setItem(MSG_CACHE_KEY, JSON.stringify(trimmed));
  } catch {
    /* ignore quota errors */
  }
}

async function loadTargetInfo() {
  try {
    const found = await api.info(props.target);
    fileInfo.value = found;
    isFileTarget.value = found.nodeKind === "file";
  } catch {
    isFileTarget.value = false;
  }
}

function selectOnlyRev(rev: number) {
  selectedRev.value = rev;
  selectedRevs.value = new Set([rev]);
  selectionAnchor.value = rev;
}

function clearSelection() {
  selectedRev.value = null;
  selectedRevs.value = new Set();
  selectionAnchor.value = null;
}

function seedLocalHint() {
  const info = fileInfo.value;
  if (!info?.lastChangedRev) return;
  const cached = cachedMessage(info, info.lastChangedRev);
  const entry: LogEntry = {
    revision: info.lastChangedRev,
    author: info.lastChangedAuthor ?? cached?.author ?? null,
    date: info.lastChangedDate ?? cached?.date ?? null,
    message: cached?.message ?? "",
    paths: [],
    pathCount: null,
    copyFromPath: null,
    copyFromRev: null,
  };
  entries.value = [entry];
  targetByRev.set(entry.revision, props.target);
  selectOnlyRev(entry.revision);
  localHintRev.value = entry.revision;
}

function mergeEntries(incoming: LogEntry[]) {
  if (!incoming.length) return;
  const map = new Map(entries.value.map((e) => [e.revision, e]));
  for (const e of incoming) {
    targetByRev.set(e.revision, currentQueryTarget);
    const old = map.get(e.revision);
    if (old) {
      map.set(e.revision, {
        ...old,
        ...e,
        author: e.author ?? old.author,
        date: e.date ?? old.date,
        message: e.message || old.message,
        paths: e.paths.length ? e.paths : old.paths,
        pathCount: e.pathCount ?? old.pathCount,
        copyFromPath: e.copyFromPath ?? old.copyFromPath,
        copyFromRev: e.copyFromRev ?? old.copyFromRev,
      });
    } else {
      map.set(e.revision, e);
    }
  }
  entries.value = sortEntries([...map.values()]);
  rememberMessages(incoming);
  if (selectedRev.value === null && entries.value.length) selectOnlyRev(entries.value[0].revision);
}

const selectedEntry = computed(() => entries.value.find((e) => e.revision === selectedRev.value) || null);
const selectedEntries = computed(() => entries.value.filter((e) => selectedRevs.value.has(e.revision)));
const selectedCount = computed(() => selectedRevs.value.size);

function entryDateKey(iso: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function safeDecode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

function normRepoPath(p: string): string {
  return safeDecode(p).replace(/\\/g, "/").replace(/^\/+|\/+$/g, "").toLowerCase();
}

/** 当前查看目标在仓库中的相对路径（用于“仅显示受影响的路径”）。 */
function targetRelForEntry(rev: number | null): string | null {
  if (rev === null) return null;
  const info = fileInfo.value;
  const repoRoot = (info?.repoRoot || "").replace(/\/+$/g, "");
  const bound = targetByRev.get(rev) || currentTarget.value || props.target;
  const url = /^[a-z][a-z0-9+.-]*:\/\//i.test(bound) ? bound : info?.url || "";
  const cleanUrl = url.replace(/\/+$/g, "");
  if (!repoRoot || !cleanUrl) return null;
  if (!cleanUrl.toLowerCase().startsWith(repoRoot.toLowerCase())) return null;
  return normRepoPath(cleanUrl.slice(repoRoot.length));
}

const filteredEntries = computed(() => {
  const q = queryText.value.trim().toLowerCase();
  const qRev = q.replace(/^r/, "");
  const from = fromDate.value;
  const to = toDate.value;
  return entries.value.filter((e) => {
    if (from || to) {
      const dk = entryDateKey(e.date);
      if (!dk) return false;
      if (from && dk < from) return false;
      if (to && dk > to) return false;
    }
    if (!q) return true;
    const rev = String(e.revision);
    const hay = [rev, `r${rev}`, e.author || "", e.date || "", formatDate(e.date), e.message || ""]
      .join("\n")
      .toLowerCase();
    return hay.includes(q) || (qRev !== q && hay.includes(qRev));
  });
});

const hasActiveFilter = computed(
  () => Boolean(queryText.value.trim() || fromDate.value || toDate.value),
);

const displayedPaths = computed<ChangedPath[]>(() => {
  const data = pathsData.value;
  if (!data) return [];
  if (!onlyAffected.value) return data.paths;
  const rel = targetRelForEntry(selectedRev.value);
  if (!rel) return data.paths;
  return data.paths.filter((p) => {
    const pp = normRepoPath(p.path);
    return pp === rel || pp.startsWith(`${rel}/`);
  });
});

const visiblePaths = computed(() => displayedPaths.value.slice(0, 1500));

const summaryText = computed(() => {
  const total = entries.value.length;
  const shown = filteredEntries.value.length;
  if (!shown) {
    if (!total) return tr("没有日志记录", "No log entries");
    return tr(`已加载 ${total} 条，但没有符合筛选条件的修订`, `Loaded ${total} entries, none match the filter`);
  }
  const revs = filteredEntries.value.map((e) => e.revision);
  let minRev = revs[0];
  let maxRev = revs[0];
  for (const r of revs) {
    if (r < minRev) minRev = r;
    if (r > maxRev) maxRev = r;
  }
  const range = tr(`从版本 r${minRev} 到 r${maxRev}`, `from revision ${minRev} to ${maxRev}`);
  const head = hasActiveFilter.value
    ? tr(`显示 ${shown} / ${total} 条修订`, `Showing ${shown} of ${total} revisions`)
    : tr(`显示 ${total} 条修订`, `Showing ${total} revisions`);
  const parts = [head, range];
  if (selectedEntry.value) {
    const count = selectedCount.value;
    parts.push(count > 1 ? tr(`已选 ${count} 条`, `${count} revisions selected`) : tr("已选 1 条", "1 revision selected"));
    if (pathsData.value && !isFileTarget.value) {
      parts.push(tr(`当前修订共 ${displayedPaths.value.length} 条变更路径`, `${displayedPaths.value.length} changed paths in this revision`));
    }
  }
  return parts.join(" · ");
});
const busy = computed(() => status.value === "waiting" || status.value === "loading");
const oldestRev = computed(() => {
  if (!entries.value.length) return 0;
  return Math.min(...entries.value.map((e) => e.revision));
});
const showContinue = computed(
  () =>
    entries.value.length > 0 &&
    !busy.value &&
    !boundaryActive.value &&
    oldestRev.value > 1 &&
    !(isFileTarget.value && entries.value.length <= 1) &&
    (status.value === "done" || status.value === "stopped"),
);
const boundaryActive = computed(() => {
  if (boundaryDismissed.value) return false;
  return Boolean(copyFromPath.value && copyFromRev.value);
});
const statusText = computed(() => {
  switch (status.value) {
    case "waiting":
      if (entries.value.length > 1) {
        return `已显示最近 ${entries.value.length} 条 · 正在读取更早历史… ${elapsed.value.toFixed(1)}s（可点停止保留）`;
      }
      if (localHintRev.value) {
        const hint = entries.value.find((e) => e.revision === localHintRev.value);
        if (hint?.message) {
          return `已从缓存显示 r${localHintRev.value} · 后台检查更早历史… ${elapsed.value.toFixed(1)}s（可停止）`;
        }
        return `已从本机显示 r${localHintRev.value} · 正在读取提交说明… ${elapsed.value.toFixed(1)}s（可点停止保留）`;
      }
      return `正在等待服务器返回… ${elapsed.value.toFixed(1)}s`;
    case "loading":
      return `正在拉取 · 已取回 ${entries.value.length} 条`;
    case "stopped":
      return localHintRev.value ? `已停止 · 保留本机 r${localHintRev.value}` : `已停止 · 保留 ${entries.value.length} 条`;
    case "done":
      if (!entries.value.length) return "没有历史记录";
      if (isFileTarget.value && entries.value.length === 1) return `仅本文件 · r${entries.value[0].revision}`;
      return `已加载 ${entries.value.length} 条${reachedRoot.value ? " · 已到历史起点 r1" : ""}`;
    case "error":
      return errorText.value || "查询失败";
    default:
      return "准备查询";
  }
});

function startTimer() {
  stopTimer();
  elapsed.value = 0;
  timer.value = window.setInterval(() => {
    if (busy.value) elapsed.value += 0.1;
  }, 100);
}
function stopTimer() {
  if (timer.value !== null) {
    window.clearInterval(timer.value);
    timer.value = null;
  }
}

function sortEntries(list: LogEntry[]) {
  return [...list].sort((a, b) => b.revision - a.revision);
}

function baseQuery(overrides: Partial<LogQuery> = {}): LogQuery {
  return {
    target: currentTarget.value,
    pegRevision: null,
    startRevision: null,
    endRevision: null,
    limit: limit.value,
    stopOnCopy: stopOnCopy.value,
    includeMerged: includeMerged.value,
    includePaths: includePaths.value,
    ...overrides,
  };
}

async function startQuery(
  reset: boolean,
  opts: Partial<LogQuery> & { queryTarget?: string } = {},
) {
  if (busy.value && jobId.value) {
    await api.logCancel(jobId.value);
  }
  status.value = "waiting";
  if (reset) {
    entries.value = [];
    clearSelection();
    copyFromPath.value = null;
    copyFromRev.value = null;
    boundaryDismissed.value = false;
    reachedRoot.value = false;
    following.value = false;
    pathsLoading.value = false;
    pathsData.value = null;
    pathsError.value = "";
    exportedPath.value = "";
    pathsReqSeq++;
    targetByRev.clear();
    currentTarget.value = props.target;
    localHintRev.value = null;
    // 本地工作副本先用本机元数据秒出最新修订（作者/时间），再等服务器补全提交说明与更早历史。
    if (!opts.target && !opts.queryTarget && !opts.pegRevision && !opts.startRevision && !opts.endRevision) {
      seedLocalHint();
    }
  }
  errorText.value = "";
  pendingAccept.value = true;
  jobId.value = "";
  const queryTarget = opts.queryTarget || currentTarget.value;
  currentQueryTarget = queryTarget;
  startTimer();
  const query = baseQuery(opts);
  try {
    const id = await api.logStart(query);
    if (!jobId.value) jobId.value = id;
  } catch (e) {
    status.value = "error";
    errorText.value = String(e);
    pendingAccept.value = false;
    stopTimer();
  }
}

let currentQueryTarget = props.target;

function applyEvent(payload: LogEventPayload) {
  if (jobId.value && payload.jobId !== jobId.value) return;
  if (!jobId.value && !pendingAccept.value) return;
  jobId.value = payload.jobId;
  pendingAccept.value = false;

  if (payload.phase === "waiting" || payload.phase === "progress") {
    status.value = "waiting";
    return;
  }
  if (payload.phase === "batch") {
    status.value = payload.entries.length ? "loading" : status.value;
    mergeEntries(payload.entries);
    return;
  }
  stopTimer();
  if (payload.phase === "stopped") {
    status.value = "stopped";
    return;
  }
  if (payload.phase === "error") {
    status.value = "error";
    errorText.value = payload.error || "查询失败";
    return;
  }
  if (payload.phase === "done") {
    status.value = "done";
    mergeEntries(payload.entries);
    if (selectedRev.value === null && entries.value.length) selectOnlyRev(entries.value[0].revision);
    void detectBoundary();
    maybeAutoLoadPaths();
  }
}

/** 服务器日志返回后再自动加载选中修订的变更路径（已按当前目录范围裁剪，很快）。 */
function maybeAutoLoadPaths() {
  if (status.value !== "done") return;
  const entry = selectedEntry.value;
  if (!entry || isFileTarget.value) return;
  if (pathsData.value && pathsData.value.revision === entry.revision) return;
  void loadPathsFor(entry);
}

async function detectBoundary() {
  if (!entries.value.length) return;
  // 单文件只看本文件日志：不自动拉取整个修订（初始导入可能有上万条路径）。
  if (isFileTarget.value) return;
  const last = entries.value[entries.value.length - 1];
  if (last.revision <= 1) {
    reachedRoot.value = true;
    return;
  }
  // 只有少于 limit 条时才可能是 stop-on-copy 截断，避免每次分页都额外查询
  if (entries.value.length >= limit.value) return;
  const target = targetByRev.get(last.revision) || currentTarget.value;
  try {
    const data = await api.fetchRevisionPaths(target, last.revision);
    const copied = data.paths.find((p) => p.copyFromPath || p.copyFromRev);
    if (copied && copied.copyFromPath && copied.copyFromRev) {
      copyFromPath.value = copied.copyFromPath;
      copyFromRev.value = copied.copyFromRev;
    }
  } catch {
    // 边界探测失败不阻塞主列表
  }
}

async function followCopy() {
  if (!copyFromPath.value || !copyFromRev.value) return;
  const fromRev = copyFromRev.value;
  const fromPath = copyFromPath.value;
  try {
    const info = await api.info(props.target);
    const url = `${info.repoRoot.replace(/\/$/, "")}${fromPath}`;
    const oldTarget = currentTarget.value;
    following.value = true;
    currentTarget.value = url;
    // 先把当前 target 绑定到旧条目
    for (const e of entries.value) {
      if (!targetByRev.has(e.revision)) targetByRev.set(e.revision, oldTarget);
    }
    await startQuery(false, {
      target: url,
      queryTarget: url,
      pegRevision: fromRev,
      startRevision: fromRev,
      endRevision: 1,
      limit: limit.value,
      stopOnCopy: true,
      includeMerged: includeMerged.value,
      includePaths: includePaths.value,
    });
    copyFromPath.value = null;
    copyFromRev.value = null;
    boundaryDismissed.value = true;
  } catch (e) {
    status.value = "error";
    errorText.value = String(e);
    stopTimer();
  }
}

async function continueOlder() {
  if (oldestRev.value <= 1) return;
  await startQuery(false, {
    target: currentTarget.value,
    startRevision: oldestRev.value - 1,
    endRevision: 1,
    limit: limit.value,
    stopOnCopy: stopOnCopy.value,
    includeMerged: includeMerged.value,
    includePaths: includePaths.value,
  });
}

async function cancel() {
  if (jobId.value) {
    await api.logCancel(jobId.value);
  }
}

async function rerun() {
  following.value = false;
  await startQuery(true);
}

async function loadPathsFor(entry: LogEntry) {
  if (isFileTarget.value) return;
  const seq = ++pathsReqSeq;
  const rev = entry.revision;
  const target = targetByRev.get(rev) || currentTarget.value;
  pathsLoading.value = true;
  pathsError.value = "";
  exportedPath.value = "";
  try {
    const data = await api.fetchRevisionPaths(target, rev);
    pathCache.set(`${target}::${rev}`, data.paths);
    if (seq !== pathsReqSeq) return;
    pathsData.value = data;
  } catch (e) {
    if (seq !== pathsReqSeq) return;
    pathsError.value = String(e);
  } finally {
    if (seq === pathsReqSeq) pathsLoading.value = false;
  }
}

async function loadPaths() {
  if (isFileTarget.value || !selectedEntry.value) return;
  await loadPathsFor(selectedEntry.value);
}

function retryPaths() {
  if (selectedEntry.value) void loadPathsFor(selectedEntry.value);
}

async function exportPaths(format: "csv" | "txt") {
  if (!selectedEntry.value) return;
  const rev = selectedEntry.value.revision;
  const target = targetByRev.get(rev) || currentTarget.value;
  try {
    exportedPath.value = await api.exportRevisionPaths(target, rev, format);
  } catch (e) {
    pathsError.value = String(e);
  }
}

function selectEntry(entry: LogEntry, ev?: MouseEvent) {
  const rev = entry.revision;
  exportedPath.value = "";
  if (ev && ev.shiftKey && selectionAnchor.value !== null) {
    const list = filteredEntries.value;
    const anchorIdx = list.findIndex((e) => e.revision === selectionAnchor.value);
    const clickIdx = list.findIndex((e) => e.revision === rev);
    if (anchorIdx >= 0 && clickIdx >= 0) {
      const lo = Math.min(anchorIdx, clickIdx);
      const hi = Math.max(anchorIdx, clickIdx);
      const next = new Set<number>();
      for (let i = lo; i <= hi; i++) next.add(list[i].revision);
      selectedRevs.value = next;
      selectedRev.value = rev;
      return;
    }
  }
  if (ev && (ev.ctrlKey || ev.metaKey)) {
    const next = new Set(selectedRevs.value);
    if (next.has(rev)) {
      next.delete(rev);
      if (!next.size) next.add(rev);
      selectedRevs.value = next;
      if (!next.has(selectedRev.value ?? -1)) selectedRev.value = [...next][0];
    } else {
      next.add(rev);
      selectedRevs.value = next;
      selectedRev.value = rev;
    }
    selectionAnchor.value = rev;
    return;
  }
  selectOnlyRev(rev);
}

watch(selectedRev, (rev) => {
  pathsData.value = null;
  pathsError.value = "";
  pathsLoading.value = false;
  exportedPath.value = "";
  pathsReqSeq++;
  if (rev === null || isFileTarget.value) return;
  const entry = entries.value.find((e) => e.revision === rev);
  if (entry) void loadPathsFor(entry);
});

watch(filteredEntries, (list) => {
  if (!list.length) return;
  const visible = new Set(list.map((e) => e.revision));
  let changed = false;
  const next = new Set<number>();
  for (const rev of selectedRevs.value) {
    if (visible.has(rev)) next.add(rev);
    else changed = true;
  }
  if (!next.size) {
    selectOnlyRev(list[0].revision);
    return;
  }
  if (changed) selectedRevs.value = next;
  if (selectedRev.value === null || !next.has(selectedRev.value)) {
    selectedRev.value = [...next][0];
  }
  if (selectionAnchor.value === null || !next.has(selectionAnchor.value)) {
    selectionAnchor.value = selectedRev.value;
  }
});

/* ---------------- 复制日志 ---------------- */
function showCopyNotice(text: string, bad = false) {
  copyNotice.value = text;
  copyNoticeBad.value = bad;
  if (copyNoticeTimer !== null) window.clearTimeout(copyNoticeTimer);
  copyNoticeTimer = window.setTimeout(() => {
    copyNotice.value = "";
    copyNoticeBad.value = false;
    copyNoticeTimer = null;
  }, 2800);
}

async function writeClipboard(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.left = "-9999px";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    if (!ok) throw new Error("clipboard unavailable");
  }
}

function formatLogName(e: LogEntry): string {
  const msg = (e.message || "").trim();
  return msg ? `r${e.revision} ${msg}` : `r${e.revision}`;
}

function formatPathLine(p: ChangedPath): string {
  const copy = p.copyFromPath ? `（${tr("复制自", "copied from")} ${p.copyFromPath}@r${p.copyFromRev ?? ""}）` : "";
  return `${actionLabel(p.action)}\t${p.path}${copy}`;
}

function formatFullLog(e: LogEntry, paths: ChangedPath[]): string {
  const lines: string[] = [
    `${tr("修订号", "Revision")}: r${e.revision}`,
    `${tr("作者", "Author")}: ${e.author || "—"}`,
    `${tr("日期", "Date")}: ${formatDate(e.date)}`,
    `${tr("提交说明", "Message")}:`,
    (e.message || "").trim() || tr("（无提交说明）", "(no commit message)"),
    `${tr("变更路径", "Changed paths")}:`,
  ];
  if (!paths.length) lines.push(tr("（无）", "(none)"));
  else for (const p of paths) lines.push(formatPathLine(p));
  return lines.join("\n");
}

async function collectPathsForCopy(entry: LogEntry): Promise<ChangedPath[]> {
  if (isFileTarget.value) {
    return [{ action: "M", kind: null, path: displayPath(fileRelPath.value), copyFromPath: null, copyFromRev: null }];
  }
  if (entry.paths.length) return entry.paths;
  const target = targetByRev.get(entry.revision) || currentTarget.value;
  const key = `${target}::${entry.revision}`;
  if (pathsData.value && selectedRev.value === entry.revision && pathsData.value.revision === entry.revision) {
    pathCache.set(key, pathsData.value.paths);
    return pathsData.value.paths;
  }
  const cached = pathCache.get(key);
  if (cached) return cached;
  const data = await api.fetchRevisionPaths(target, entry.revision);
  pathCache.set(key, data.paths);
  return data.paths;
}

async function copySelectedNames() {
  const list = selectedEntries.value;
  if (!list.length) return;
  logMenu.value = null;
  try {
    await writeClipboard(list.map(formatLogName).join("\n"));
    showCopyNotice(list.length > 1 ? tr(`已复制 ${list.length} 条日志名`, `Copied ${list.length} log names`) : tr("已复制日志名", "Log name copied"));
  } catch (e) {
    showCopyNotice(tr(`复制失败：${e}`, `Copy failed: ${e}`), true);
  }
}

async function copySelectedFull() {
  const list = selectedEntries.value;
  if (!list.length || copyBusy.value) return;
  logMenu.value = null;
  copyBusy.value = true;
  try {
    const blocks: string[] = [];
    for (let i = 0; i < list.length; i++) {
      if (list.length > 1) {
        showCopyNotice(tr(`正在读取变更路径 ${i + 1}/${list.length}…`, `Loading changed paths ${i + 1}/${list.length}…`));
      }
      const paths = await collectPathsForCopy(list[i]);
      blocks.push(formatFullLog(list[i], paths));
    }
    await writeClipboard(blocks.join("\n\n"));
    showCopyNotice(
      list.length > 1
        ? tr(`已复制 ${list.length} 条完整日志`, `Copied ${list.length} full log entries`)
        : tr("已复制完整日志", "Full log copied"),
    );
  } catch (e) {
    showCopyNotice(tr(`复制失败：${e}`, `Copy failed: ${e}`), true);
  } finally {
    copyBusy.value = false;
  }
}

function onStopOrMergeChange() {
  if (!busy.value) void rerun();
}

function clearFilters() {
  queryText.value = "";
  fromDate.value = "";
  toDate.value = "";
}

function actionLabel(action: string): string {
  switch (action.trim().toUpperCase()) {
    case "A":
      return tr("新增", "Added");
    case "D":
      return tr("删除", "Deleted");
    case "M":
      return tr("修改", "Modified");
    case "R":
      return tr("替换", "Replaced");
    default:
      return action;
  }
}

function actionClass(action: string): string {
  switch (action.trim().toUpperCase()) {
    case "A":
      return "added";
    case "D":
      return "deleted";
    case "M":
      return "modified";
    case "R":
      return "replaced";
    default:
      return "other";
  }
}

function closeLogMenu() {
  logMenu.value = null;
}

function openLogMenu(ev: MouseEvent, entry: LogEntry) {
  ev.preventDefault();
  ev.stopPropagation();
  exportedPath.value = "";
  if (!selectedRevs.value.has(entry.revision)) {
    selectOnlyRev(entry.revision);
  } else if (selectedRev.value !== entry.revision) {
    selectedRev.value = entry.revision;
  }
  logMenu.value = {
    x: Math.max(8, Math.min(ev.clientX, window.innerWidth - 320)),
    y: Math.max(8, Math.min(ev.clientY, window.innerHeight - 280)),
    entry,
  };
}

function normMergePathKey(p: string) {
  return p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

const mergeSourceLocalKey = computed(() =>
  /^[a-z][a-z0-9+.-]*:\/\//i.test(props.target) ? "" : normMergePathKey(props.target),
);

const mergeTargetError = computed(() => {
  if (!mergeList.value.length) return "";
  const t = mergeTarget.value.trim();
  if (!t) return "";
  if (!/^([a-zA-Z]:[\\/]|\\\\)/.test(t)) return "合并目标必须是本机已检出的工作副本绝对路径。";
  if (mergeSourceLocalKey.value && normMergePathKey(t) === mergeSourceLocalKey.value) {
    return "目标就是当前日志所在的工作副本，请选择另一个工作副本作为目标。";
  }
  return "";
});

function loadMergeRecents() {
  try {
    const arr = JSON.parse(localStorage.getItem("colasvn.recents") || "[]");
    mergeRecentTargets.value = Array.isArray(arr)
      ? arr
          .filter((r) => r && typeof r.path === "string" && r.path.trim())
          .map((r) => ({ path: String(r.path), name: r.name || basename(String(r.path)) }))
          .filter((r) => !mergeSourceLocalKey.value || normMergePathKey(r.path) !== mergeSourceLocalKey.value)
          .slice(0, 6)
      : [];
  } catch {
    mergeRecentTargets.value = [];
  }
}

function askMergeTo(entry: LogEntry) {
  logMenu.value = null;
  if (mergeBusy.value) return;
  mergeList.value =
    selectedRevs.value.has(entry.revision) && selectedCount.value > 1
      ? entries.value
          .filter((e) => selectedRevs.value.has(e.revision))
          .sort((a, b) => a.revision - b.revision)
      : [entry];
  mergeError.value = "";
  mergeNotice.value = null;
  mergeIgnoreAncestry.value = false;
  mergeIgnoreExternals.value = false;
  mergePicking.value = false;
  const rawTarget = props.target.trim();
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(rawTarget)) {
    mergeSourceUrl.value = rawTarget.replace(/\/+$/, "");
  } else if (rawTarget.startsWith("^/")) {
    mergeSourceUrl.value = "";
  } else {
    mergeSourceUrl.value = (fileInfo.value?.url || "").replace(/\/+$/, "");
    if (!mergeSourceUrl.value) {
      api
        .info(props.target)
        .then((info) => {
          if (mergeList.value.length && !mergeSourceUrl.value) {
            mergeSourceUrl.value = (info.url || "").replace(/\/+$/, "");
          }
        })
        .catch(() => undefined);
    }
  }
  if (!mergeTarget.value || (mergeSourceLocalKey.value && normMergePathKey(mergeTarget.value) === mergeSourceLocalKey.value)) {
    mergeTarget.value = "";
  }
  loadMergeRecents();
}

function closeMergeDialog() {
  if (mergeBusy.value) return;
  mergeList.value = [];
  mergeError.value = "";
}

async function pickMergeTarget() {
  if (mergeBusy.value || mergePicking.value) return;
  mergePicking.value = true;
  mergeError.value = "";
  try {
    const folder = await pickFolder();
    if (folder) mergeTarget.value = folder;
  } catch (e) {
    mergeError.value = String(e);
  } finally {
    mergePicking.value = false;
  }
}

async function confirmMergeTo() {
  if (mergeBusy.value || !mergeList.value.length) return;
  const target = mergeTarget.value.trim();
  if (!target) {
    mergeError.value = "请填写或选择合并目标工作副本目录。";
    return;
  }
  if (mergeTargetError.value) {
    mergeError.value = mergeTargetError.value;
    return;
  }
  if (!/^([a-zA-Z]:[\\/]|\\\\)/.test(target)) {
    mergeError.value = "合并目标必须是本机已检出的工作副本绝对路径，例如 D:\\wc\\我的项目。";
    return;
  }
  const revisions = mergeList.value.map((e) => e.revision);
  mergeBusy.value = true;
  mergeError.value = "";
  mergeNotice.value = null;
  try {
    const result = await api.mergeRevisions(props.target, target, revisions, {
      ignoreAncestry: mergeIgnoreAncestry.value,
      ignoreExternals: mergeIgnoreExternals.value,
    });
    mergeNotice.value = result;
    mergeList.value = [];
    try {
      await api.notifyWorkingCopyChanged(target);
    } catch {
      /* 通知主界面刷新失败不影响合并结果 */
    }
  } catch (e) {
    mergeError.value = String(e);
  } finally {
    mergeBusy.value = false;
  }
}

function askRevertToRevision(entry: LogEntry) {
  logMenu.value = null;
  if (isRemoteTarget.value || revertBusy.value) return;
  revertError.value = "";
  revertNotice.value = null;
  revertRevision.value = entry;
}

function closeRevertConfirm() {
  if (revertBusy.value) return;
  revertRevision.value = null;
}

async function confirmRevertToRevision() {
  const entry = revertRevision.value;
  if (!entry || revertBusy.value) return;
  revertBusy.value = true;
  revertError.value = "";
  revertNotice.value = null;
  try {
    const result = await api.revertToRevision(props.target, entry.revision);
    revertNotice.value = result;
    revertRevision.value = null;
    try {
      await api.notifyWorkingCopyChanged(props.target);
    } catch {
      /* 通知主界面刷新失败不影响还原结果 */
    }
  } catch (e) {
    revertRevision.value = null;
    revertError.value = String(e);
  } finally {
    revertBusy.value = false;
  }
}

function handleDialogEscape() {
  if (mergeList.value.length) {
    closeMergeDialog();
    return;
  }
  if (revertRevision.value) {
    closeRevertConfirm();
    return;
  }
  if (logMenu.value) {
    closeLogMenu();
    return;
  }
  emit("close");
}

function onWindowKeydown(ev: KeyboardEvent) {
  if (ev.key !== "Escape") return;
  if (mergeList.value.length) {
    closeMergeDialog();
  } else if (revertRevision.value) {
    closeRevertConfirm();
  } else if (logMenu.value) {
    closeLogMenu();
  }
}

function formatDate(iso: string | null): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function firstLine(msg: string): string {
  return msg.split(/\r?\n/).find((l) => l.trim().length) || "";
}

function prettyPath(p: string): string {
  return p.replace(/^\/+/, "");
}

function displayPath(p: string): string {
  return p.startsWith("/") ? p : `/${p}`;
}

onMounted(async () => {
  unlisten = await api.onLogEvent(applyEvent);
  window.addEventListener("click", closeLogMenu);
  window.addEventListener("keydown", onWindowKeydown);
  window.addEventListener("resize", onLogWindowResize);
  onLogWindowResize();
  await loadTargetInfo();
  await startQuery(true);
  pollTimer = window.setInterval(() => {
    if ((status.value === "waiting" || status.value === "loading") && elapsed.value > 6 && !jobId.value) {
      // 极端情况下启动失败时不再空等
    }
  }, 1000);
});

onBeforeUnmount(() => {
  if (jobId.value) void api.logCancel(jobId.value);
  if (unlisten) unlisten();
  window.removeEventListener("click", closeLogMenu);
  window.removeEventListener("keydown", onWindowKeydown);
  window.removeEventListener("resize", onLogWindowResize);
  if (pollTimer !== null) window.clearInterval(pollTimer);
  if (copyNoticeTimer !== null) window.clearTimeout(copyNoticeTimer);
  stopTimer();
});
</script>

<template>
  <div class="modal-mask" :class="{ standalone }" @mousedown.self="emit('close')">
    <section class="log-dialog" :class="[`style-${logStyle}`, logStyle === 'b' ? 'mode-dark' : 'mode-light']" @keydown.esc="handleDialogEscape">
      <header class="log-top">
        <div class="log-title">
          <span class="log-brand">ColaSvn</span>
          <b>{{ tr("日志消息", "Log Messages") }}</b>
          <span class="target-chip" :title="target">{{ targetName }}</span>
          <span class="dir-chip" :title="target">{{ target }}</span>
          <span class="style-chip">{{ styleName }}</span>
          <span v-if="following" class="follow-tag">{{ tr("已追溯拷贝祖先", "Copy history followed") }}</span>
        </div>
        <button class="icon-btn" :title="tr('关闭', 'Close')" @click="emit('close')">✕</button>
      </header>

      <div class="filter-bar">
        <div class="search-wrap">
          <svg class="search-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <circle cx="11" cy="11" r="7" />
            <path d="M20 20l-3.5-3.5" />
          </svg>
          <input
            v-model="queryText"
            class="search-input"
            type="search"
            :placeholder="tr('搜索修订号、作者、提交说明、日期…', 'Search revisions, authors, messages, dates…')"
          />
        </div>
        <label class="date-field">
          <span>{{ tr("从", "From") }}</span>
          <input v-model="fromDate" type="date" />
        </label>
        <label class="date-field">
          <span>{{ tr("到", "To") }}</span>
          <input v-model="toDate" type="date" />
        </label>
        <button v-if="hasActiveFilter" type="button" class="link-btn" @click="clearFilters">{{ tr("清除筛选", "Clear filter") }}</button>
        <span v-if="busy" class="filter-busy"><span class="pulse"></span>{{ statusText }}</span>
      </div>

      <div v-if="revertError" class="revert-result bad">
        <div class="revert-result-text">
          <b>{{ tr("还原到此版本失败", "Revert to this revision failed") }}</b>
          <span>{{ revertError }}</span>
        </div>
        <button class="link-btn" @click="revertError = ''">{{ tr("关闭", "Close") }}</button>
      </div>
      <div
        v-if="revertNotice"
        class="revert-result"
        :class="{ conflict: revertNotice.conflicts > 0, noop: !revertNotice.changed }"
      >
        <div class="revert-result-text">
          <b v-if="!revertNotice.changed">{{ tr(`当前已是 r${revertNotice.revision}`, `Already at r${revertNotice.revision}`) }}</b>
          <b v-else-if="revertNotice.conflicts > 0">
            {{ tr(`已还原到 r${revertNotice.revision}，但有 ${revertNotice.conflicts} 个冲突`, `Reverted to r${revertNotice.revision}, but ${revertNotice.conflicts} conflicts occurred`) }}
          </b>
          <b v-else>{{ tr(`已将 ${targetName} 还原到 r${revertNotice.revision}`, `Reverted ${targetName} to r${revertNotice.revision}`) }}</b>
          <span v-if="!revertNotice.changed">{{ revertNotice.output }}</span>
          <span v-else-if="revertNotice.conflicts > 0">
            {{ tr("结果仅保存在本地；请先解决冲突文件再提交，仓库未被直接修改。", "The result is kept locally only; resolve conflicts before committing. The repository was not modified.") }}
          </span>
          <span v-else>
            {{ tr("还原结果已作为本地修改保存，请检查后自行提交；不会自动提交或直接改写仓库。", "The revert is saved as local changes; review and commit yourself. Nothing was committed automatically.") }}
          </span>
          <details v-if="revertNotice.changed && revertNotice.output" class="revert-output">
            <summary>{{ tr("查看 svn 输出", "Show svn output") }}</summary>
            <pre>{{ revertNotice.output }}</pre>
          </details>
        </div>
        <button class="link-btn" @click="revertNotice = null">{{ tr("知道了", "Dismiss") }}</button>
      </div>

      <div v-if="mergeError" class="revert-result bad">
        <div class="revert-result-text">
          <b>{{ tr("合并修订失败", "Merge revisions failed") }}</b>
          <span>{{ mergeError }}</span>
        </div>
        <button class="link-btn" @click="mergeError = ''">{{ tr("关闭", "Close") }}</button>
      </div>
      <div
        v-if="mergeNotice"
        class="revert-result"
        :class="{ conflict: mergeNotice.conflicts > 0 }"
      >
        <div class="revert-result-text">
          <b v-if="mergeNotice.conflicts > 0">
            {{ tr(`已合并 r${mergeNotice.revisions.map((r) => r).join(", r")}，但产生 ${mergeNotice.conflicts} 个冲突`, `Merged r${mergeNotice.revisions.join(", r")}, but ${mergeNotice.conflicts} conflicts occurred`) }}
          </b>
          <b v-else>{{ tr(`已将 r${mergeNotice.revisions.join(", r")} 合并到 ${basename(mergeNotice.target)}`, `Merged r${mergeNotice.revisions.join(", r")} into ${basename(mergeNotice.target)}`) }}</b>
          <span v-if="mergeNotice.conflicts > 0">
            {{ tr("合并结果只保存在目标工作副本本地，仓库未被直接修改；请到目标工作副本解决冲突文件后再提交。", "The merge is kept locally in the target working copy only; resolve conflicts there before committing.") }}
          </span>
          <span v-else>
            {{ tr("合并结果只保存在目标工作副本的本地修改中，不会自动提交；请到目标工作副本检查差异后自行提交。", "The merge is saved as local changes in the target working copy; review and commit there yourself. Nothing was committed automatically.") }}
          </span>
          <span class="merge-notice-target" data-no-i18n :title="mergeNotice.target">{{ mergeNotice.target }}</span>
          <details v-if="mergeNotice.output" class="revert-output">
            <summary>{{ tr("查看 svn 输出", "Show svn output") }}</summary>
            <pre>{{ mergeNotice.output }}</pre>
          </details>
        </div>
        <button class="link-btn" @click="mergeNotice = null">{{ tr("知道了", "Dismiss") }}</button>
      </div>

      <div ref="logBodyRef" class="log-body" :class="{ 'd-workbench': logStyle === 'd' }" :style="logBodyStyle">
        <aside v-if="logStyle === 'd'" class="d-side">
          <div class="d-side-block">
            <b>{{ tr("筛选修订", "Filter revisions") }}</b>
            <input v-model="queryText" class="d-side-input" type="search" :placeholder="tr('搜索修订号、作者、提交说明…', 'Search revisions, authors, messages…')" />
            <label class="d-side-field"><span>{{ tr("从日期", "From") }}</span><input v-model="fromDate" type="date" /></label>
            <label class="d-side-field"><span>{{ tr("到日期", "To") }}</span><input v-model="toDate" type="date" /></label>
            <button v-if="hasActiveFilter" type="button" class="link-btn" @click="clearFilters">{{ tr("清除筛选", "Clear filter") }}</button>
          </div>
          <div class="d-side-block">
            <b>{{ tr("显示选项", "Options") }}</b>
            <label class="chk"><input v-model="onlyAffected" type="checkbox" />{{ tr("仅显示受影响的路径", "Only affected paths") }}</label>
            <label class="chk"><input v-model="stopOnCopy" type="checkbox" :disabled="busy" @change="onStopOrMergeChange" />{{ tr("停止于复制/重命名", "Stop on copy") }}</label>
            <label class="chk"><input v-model="includeMerged" type="checkbox" :disabled="busy" @change="onStopOrMergeChange" />{{ tr("包含合并的修订", "Include merged") }}</label>
          </div>
          <div class="d-side-block d-side-meta">
            <b>{{ tr("当前目标", "Target") }}</b>
            <code :title="currentTarget" data-no-i18n>{{ currentTarget }}</code>
            <span v-if="busy" class="d-side-busy"><span class="pulse"></span>{{ statusText }}</span>
          </div>
        </aside>
        <div class="rev-pane">
          <div class="rev-head">
            <span>
              {{ tr("修订号", "Revision") }}
              <i
                v-if="logStyle === 'd'"
                class="col-resizer"
                :class="{ dragging: colDrag?.kind === 'rev-no' }"
                title="拖动调整「修订号」列宽"
                @pointerdown="startColDrag('rev-no', $event)"
              ></i>
            </span>
            <span>{{ tr("操作", "Actions") }}</span>
            <span>
              {{ tr("作者", "Author") }}
              <i
                v-if="logStyle === 'd'"
                class="col-resizer"
                :class="{ dragging: colDrag?.kind === 'rev-author' }"
                title="拖动调整「作者」列宽"
                @pointerdown="startColDrag('rev-author', $event)"
              ></i>
            </span>
            <span>
              {{ tr("日期", "Date") }}
              <i
                v-if="logStyle === 'd'"
                class="col-resizer"
                :class="{ dragging: colDrag?.kind === 'rev-date' }"
                title="拖动调整「日期」列宽"
                @pointerdown="startColDrag('rev-date', $event)"
              ></i>
            </span>
            <span>{{ tr("提交说明", "Message") }}</span>
          </div>
          <div class="rev-list">
            <div v-if="!entries.length && busy" class="empty-state">
              <span class="pulse"></span>{{ statusText }}
            </div>
            <div v-else-if="!filteredEntries.length" class="empty-state">
              {{ entries.length ? tr("没有符合筛选条件的修订", "No revisions match the filter") : tr("没有日志记录", "No log entries") }}
            </div>
            <template v-for="e in filteredEntries" :key="`${e.revision}-${e.copyFromRev ?? ''}`">
              <button
                class="rev-row"
                :class="{ active: selectedRev === e.revision, selected: selectedRevs.has(e.revision) }"
                :title="tr('单击选择 · Ctrl 单击多选 · Shift 单击连选 · 右键复制/还原/合并', 'Click to select · Ctrl+click to multi-select · Shift+click for a range · Right-click to copy/revert/merge')"
                @click="selectEntry(e, $event)"
                @contextmenu.prevent="openLogMenu($event, e)"
              >
                <span class="rev-no" data-no-i18n>r{{ e.revision }}</span>
                <span class="rev-act">
                  <span v-if="e.copyFromPath || e.copyFromRev" class="act-tag" :title="tr('复制/重命名', 'Copied / renamed')">{{ tr("复制", "Copy") }}</span>
                </span>
                <span class="rev-author" data-no-i18n :title="e.author || ''">{{ e.author || "—" }}</span>
                <span class="rev-date" data-no-i18n>{{ formatDate(e.date) }}</span>
                <span class="rev-msg" data-no-i18n :title="firstLine(e.message)">{{ firstLine(e.message) || (busy && !e.message && (isFileTarget || localHintRev === e.revision) ? "…" : tr("（无提交说明）", "(no commit message)")) }}</span>
              </button>
              <div v-if="logStyle === 'b' && selectedRev === e.revision" class="b-inline-detail">
                <div class="b-detail-msg" data-no-i18n>
                  <template v-if="e.message">{{ e.message }}</template>
                  <span v-else-if="busy && (isFileTarget || localHintRev === e.revision)" class="muted">{{ tr("正在读取提交说明…", "Loading commit message…") }}</span>
                  <span v-else class="muted">{{ tr("（无提交说明）", "(no commit message)") }}</span>
                </div>
                <div class="b-detail-paths">
                  <div class="b-detail-head">
                    <span>{{ tr("变更路径", "Changed paths") }}</span>
                    <span v-if="pathsLoading" class="muted">{{ tr("正在读取…", "Loading…") }}</span>
                    <span v-else-if="pathsData && !isFileTarget" class="muted">{{ displayedPaths.length }} / {{ pathsData.total }}</span>
                    <span class="b-detail-spacer"></span>
                    <button v-if="!isFileTarget" class="link-btn" @click="exportPaths('csv')">{{ tr("导出 CSV", "Export CSV") }}</button>
                    <button v-if="!isFileTarget" class="link-btn" @click="exportPaths('txt')">{{ tr("导出 TXT", "Export TXT") }}</button>
                  </div>
                  <div v-if="isFileTarget" class="b-detail-file" data-no-i18n>{{ displayPath(fileRelPath) }} <span class="path-act modified">{{ tr("修改", "Modified") }}</span></div>
                  <template v-else>
                    <div v-if="pathsError" class="paths-error">
                      <span>{{ pathsError }}</span>
                      <button class="link-btn" @click="retryPaths">{{ tr("重试", "Retry") }}</button>
                    </div>
                    <div v-else-if="pathsLoading && !pathsData" class="empty-state small">{{ tr("正在读取变更路径…", "Loading changed paths…") }}</div>
                    <template v-else-if="pathsData">
                      <div v-for="(p, i) in visiblePaths" :key="`${p.path}-${i}`" class="b-path-row">
                        <span class="path-act" :class="actionClass(p.action)">{{ actionLabel(p.action) }}</span>
                        <span class="b-path-name" data-no-i18n :title="displayPath(p.path)">{{ displayPath(p.path) }}</span>
                      </div>
                      <div v-if="!displayedPaths.length" class="empty-state small">{{ tr("此修订没有变更路径数据", "No changed paths data for this revision") }}</div>
                    </template>
                  </template>
                </div>
              </div>
            </template>
            <div v-if="boundaryActive && !following" class="rev-drop">
              <span>{{ tr("已到复制边界：本路径由", "Copy boundary reached: this path was copied from") }} <code>{{ copyFromPath }}@r{{ copyFromRev }}</code></span>
              <div class="rev-drop-actions">
                <button class="link-btn" @click="followCopy">{{ tr("追溯拷贝祖先", "Follow copy history") }}</button>
                <button class="link-btn" @click="boundaryDismissed = true">{{ tr("只看这里", "Stop here") }}</button>
              </div>
            </div>
            <div v-if="reachedRoot" class="rev-drop muted">
              <span>{{ tr("已到达历史起点 r1", "Reached the start of history (r1)") }}</span>
            </div>
          </div>
        </div>

        <div class="msg-pane" data-no-i18n>
          <template v-if="selectedEntry">
            <template v-if="selectedEntry.message">{{ selectedEntry.message }}</template>
            <span v-else-if="busy && (isFileTarget || localHintRev === selectedEntry.revision)" class="muted">{{ tr("正在读取提交说明…", "Loading commit message…") }}</span>
            <span v-else class="muted">{{ tr("（无提交说明）", "(no commit message)") }}</span>
          </template>
          <span v-else class="muted">—</span>
        </div>

        <div class="paths-pane">
          <div class="paths-title">
            <div class="paths-title-left">
              <b v-if="selectedEntry" data-no-i18n>r{{ selectedEntry.revision }}</b>
              <span>{{ tr("变更路径", "Changed paths") }}</span>
              <span v-if="pathsLoading" class="muted">{{ tr("正在读取…", "Loading…") }}</span>
              <span v-else-if="pathsData && !isFileTarget" class="muted">{{ displayedPaths.length }} / {{ pathsData.total }}</span>
            </div>
            <div v-if="selectedEntry && !isFileTarget" class="paths-tools">
              <button class="link-btn" @click="exportPaths('csv')">{{ tr("导出 CSV", "Export CSV") }}</button>
              <button class="link-btn" @click="exportPaths('txt')">{{ tr("导出 TXT", "Export TXT") }}</button>
            </div>
          </div>
          <div v-if="exportedPath" class="export-line">
            {{ tr("已导出", "Exported") }}：<code>{{ exportedPath }}</code>
            <button class="link-btn" @click="api.openPath(exportedPath)">{{ tr("打开目录", "Open folder") }}</button>
          </div>

          <div v-if="isFileTarget" class="paths-scroll">
            <div class="path-row file-only-row">
              <span class="path-cell" data-no-i18n :title="fileRelPath">{{ displayPath(fileRelPath) }}</span>
              <span class="path-act modified">{{ tr("修改", "Modified") }}</span>
              <span class="path-copy">—</span>
              <span class="path-rev" data-no-i18n>{{ selectedEntry?.revision ?? "" }}</span>
            </div>
            <div class="paths-hint">
              {{ tr("只显示当前文件的日志变化，不加载该修订下的其他文件。", "Only this file's log changes are shown; other files in the revision are not loaded.") }}
            </div>
          </div>
          <template v-else>
            <div class="path-head">
              <span>
                {{ tr("路径", "Path") }}
                <i
                  v-if="logStyle === 'd'"
                  class="col-resizer"
                  :class="{ dragging: colDrag?.kind === 'path' }"
                  title="拖动调整「路径」列宽"
                  @pointerdown="startColDrag('path', $event)"
                ></i>
              </span>
              <span>
                {{ tr("操作", "Action") }}
                <i
                  v-if="logStyle === 'd'"
                  class="col-resizer"
                  :class="{ dragging: colDrag?.kind === 'path-act' }"
                  title="拖动调整「操作」列宽"
                  @pointerdown="startColDrag('path-act', $event)"
                ></i>
              </span>
              <span>
                {{ tr("复制自路径", "Copy from path") }}
                <i
                  v-if="logStyle === 'd'"
                  class="col-resizer"
                  :class="{ dragging: colDrag?.kind === 'path-copy' }"
                  title="拖动调整「复制自路径」列宽"
                  @pointerdown="startColDrag('path-copy', $event)"
                ></i>
              </span>
              <span>{{ tr("修订号", "Revision") }}</span>
            </div>
            <div class="paths-scroll">
              <div v-if="!selectedEntry" class="empty-state small">{{ tr("请选择一条修订", "Select a revision") }}</div>
              <div v-else-if="pathsLoading && !pathsData" class="empty-state small">{{ tr("正在读取变更路径…", "Loading changed paths…") }}</div>
              <div v-else-if="pathsError" class="paths-error">
                <span>{{ pathsError }}</span>
                <button class="link-btn" @click="retryPaths">{{ tr("重试", "Retry") }}</button>
              </div>
              <template v-else-if="pathsData">
                <div v-if="pathsData.protected" class="protect-note">
                  {{ tr(`该修订共有 ${pathsData.total} 条路径，仅显示前 ${visiblePaths.length} 条。`, `This revision has ${pathsData.total} paths; showing the first ${visiblePaths.length}.`) }}
                </div>
                <div v-if="!displayedPaths.length" class="empty-state small">
                  {{ onlyAffected ? tr("此修订在当前目标范围内没有变更路径", "No changed paths under the current target") : tr("此修订没有变更路径数据", "No changed paths data for this revision") }}
                </div>
                <div v-for="(p, i) in visiblePaths" :key="`${p.path}-${i}`" class="path-row">
                  <span class="path-cell" data-no-i18n :title="displayPath(p.path)">{{ displayPath(p.path) }}</span>
                  <span class="path-act" :class="actionClass(p.action)">{{ actionLabel(p.action) }}</span>
                  <span class="path-copy" data-no-i18n :title="p.copyFromPath || ''">{{ p.copyFromPath || "—" }}</span>
                  <span class="path-rev" data-no-i18n>{{ p.copyFromRev ?? "" }}</span>
                </div>
                <div v-if="displayedPaths.length > visiblePaths.length" class="paths-hint">
                  {{ tr(`其余 ${displayedPaths.length - visiblePaths.length} 条未显示，可导出查看。`, `${displayedPaths.length - visiblePaths.length} more not shown; export to view all.`) }}
                </div>
              </template>
              <div v-else class="empty-state small paths-manual">
                <button class="btn" :disabled="pathsLoading" @click="loadPaths">
                  {{ tr(`加载 r${selectedEntry.revision} 的变更路径`, `Load changed paths for r${selectedEntry.revision}`) }}
                </button>
                <span>
                  {{ tr("该路径只有 1 条修订，按需加载变更路径，避免拉取整次大提交的全部路径。", "Only one revision in this path; load changed paths on demand to avoid fetching all paths of a huge commit.") }}
                </span>
              </div>
            </div>
          </template>
        </div>

        <template v-if="logStyle === 'd'">
          <div
            class="d-split v side"
            :class="{ dragging: logDrag?.kind === 'side' }"
            title="拖动调整左侧筛选区宽度"
            @pointerdown="startLogDrag('side', $event)"
            @pointermove="onLogDrag"
            @pointerup="endLogDrag"
            @pointercancel="endLogDrag"
          ></div>
          <div
            class="d-split v rev"
            :class="{ dragging: logDrag?.kind === 'rev' }"
            title="拖动调整修订列表宽度"
            @pointerdown="startLogDrag('rev', $event)"
            @pointermove="onLogDrag"
            @pointerup="endLogDrag"
            @pointercancel="endLogDrag"
          ></div>
          <div
            class="d-split h"
            :class="{ dragging: logDrag?.kind === 'msg' }"
            title="拖动调整提交说明区域高度"
            @pointerdown="startLogDrag('msg', $event)"
            @pointermove="onLogDrag"
            @pointerup="endLogDrag"
            @pointercancel="endLogDrag"
          ></div>
        </template>
      </div>

      <div class="status-line" :class="status">
        <span class="pulse" v-if="busy"></span>
        <span class="status-text" :title="status === 'error' ? errorText : summaryText">{{ status === "error" ? errorText : busy || status === "stopped" ? statusText : summaryText }}</span>
        <span v-if="copyNotice" class="copy-notice" :class="{ bad: copyNoticeBad }">{{ copyNotice }}</span>
        <span class="status-actions">
          <button v-if="busy" class="link-btn" @click="cancel">{{ tr("停止", "Stop") }}</button>
        </span>
      </div>

      <div class="options-line">
        <label class="chk"><input v-model="onlyAffected" type="checkbox" />{{ tr("仅显示受影响的路径", "Show only affected paths") }}</label>
        <label class="chk"><input v-model="stopOnCopy" type="checkbox" :disabled="busy" @change="onStopOrMergeChange" />{{ tr("停止于复制/重命名", "Stop on copy/rename") }}</label>
        <label class="chk"><input v-model="includeMerged" type="checkbox" :disabled="busy" @change="onStopOrMergeChange" />{{ tr("包含合并的修订", "Include merged revisions") }}</label>
        <span class="options-spacer"></span>
        <span class="range-hint" :title="currentTarget" data-no-i18n>{{ currentTarget }}</span>
      </div>

      <footer class="log-foot">
        <div class="foot-left">
          <button class="btn" :disabled="busy" @click="rerun">{{ tr("刷新", "Refresh") }}</button>
          <span class="load-group">
            <select
              v-model.number="limit"
              :disabled="busy"
              :title="tr('选择每次加载、再拉取的条数', 'Entries per load')"
              :aria-label="tr('每次加载条数', 'Entries per load')"
            >
              <option :value="100">100 {{ tr("条", "entries") }}</option>
              <option :value="200">200 {{ tr("条", "entries") }}</option>
              <option :value="500">500 {{ tr("条", "entries") }}</option>
            </select>
            <button class="btn" :disabled="busy || !showContinue" @click="continueOlder">
              {{ tr(`再拉取 ${limit} 条`, `Load ${limit} more`) }}
            </button>
          </span>
          <span v-if="status === 'done' && entries.length" class="loaded-hint">
            {{ reachedRoot ? tr("已到历史起点", "Reached start of history") : tr(`已加载 ${entries.length} 条`, `${entries.length} loaded`) }}
          </span>
        </div>
        <div class="foot-right">
          <button class="btn primary" @click="emit('close')">{{ tr("确定", "OK") }}</button>
        </div>
      </footer>

      <div
        v-if="logMenu"
        class="log-menu"
        :style="{ left: `${logMenu.x}px`, top: `${logMenu.y}px` }"
        @click.stop
        @contextmenu.prevent
      >
        <button class="log-menu-btn" :disabled="copyBusy" @click="copySelectedNames">
          <span>{{ tr("复制日志名", "Copy log name") }}</span>
          <em v-if="selectedCount > 1">{{ tr(`${selectedCount} 条`, `${selectedCount} entries`) }}</em>
          <em v-else data-no-i18n>r{{ logMenu.entry.revision }}</em>
        </button>
        <button class="log-menu-btn" :disabled="copyBusy" @click="copySelectedFull">
          <span>{{ copyBusy ? tr("正在复制…", "Copying…") : tr("复制全部", "Copy all") }}</span>
          <em v-if="selectedCount > 1">{{ tr(`${selectedCount} 条`, `${selectedCount} entries`) }}</em>
          <em v-else data-no-i18n>r{{ logMenu.entry.revision }}</em>
        </button>
        <div class="log-menu-sep"></div>
        <button
          class="log-menu-btn"
          :disabled="revertBusy || isRemoteTarget || selectedCount > 1"
          :title="isRemoteTarget ? tr('只能对本地工作副本执行还原到此版本', 'Revert to this revision is only available for local working copies') : selectedCount > 1 ? tr('多选时不能还原，请只选中一条修订', 'Revert is only available for a single selected revision') : ''"
          @click="askRevertToRevision(logMenu.entry)"
        >
          <span>↶ {{ tr("还原到此版本…", "Revert to this revision…") }}</span>
          <em data-no-i18n>r{{ logMenu.entry.revision }}</em>
        </button>
        <button
          class="log-menu-btn"
          :disabled="mergeBusy || revertBusy || copyBusy"
          :title="selectedCount > 1 ? tr('把选中的多个修订合并到另一个本地工作副本（svn merge -c）', 'Merge the selected revisions into another local working copy (svn merge -c)') : tr('把这个修订的变更合并到另一个本地工作副本（svn merge -c）', 'Merge this revision into another local working copy (svn merge -c)')"
          @click="askMergeTo(logMenu.entry)"
        >
          <span>⇄ {{ selectedCount > 1 ? tr("合并选中的修订到…", "Merge selected revisions to…") : tr("合并此修订到…", "Merge this revision to…") }}</span>
          <em v-if="selectedCount > 1">{{ tr(`${selectedCount} 条`, `${selectedCount} revs`) }}</em>
          <em v-else data-no-i18n>r{{ logMenu.entry.revision }}</em>
        </button>
        <div class="log-menu-tip">
          {{ selectedCount > 1
            ? tr(`已多选 ${selectedCount} 条：复制和合并会包含全部选中修订；还原只支持单选。`, `${selectedCount} selected: copy and merge include all selected revisions; revert supports a single selection only.`)
            : tr("复制日志名：修订号 + 提交说明；复制全部：修订号、作者、日期、提交说明与变更路径；合并此修订到…：把该提交的变更应用到另一个工作副本（cherry-pick）。", "Copy log name: revision + message. Copy all: revision, author, date, message and changed paths. Merge to…: apply this commit's changes to another working copy (cherry-pick).") }}
        </div>
      </div>

      <div v-if="mergeList.length" class="revert-mask" @mousedown.self="closeMergeDialog">
        <div class="revert-card merge-card">
          <div class="revert-head">
            <h3>{{ tr("合并修订到其他工作副本", "Merge revisions to another working copy") }}</h3>
            <span class="rev-pill" data-no-i18n>
              {{ mergeList.length > 1 ? `r${mergeList[0].revision} … r${mergeList[mergeList.length - 1].revision}` : `r${mergeList[0].revision}` }}
            </span>
          </div>
          <div class="merge-summary">
            <div>
              <span class="merge-k">{{ tr("来源 URL", "Source URL") }}</span>
              <code data-no-i18n :title="mergeSourceUrl || props.target">{{ mergeSourceUrl || props.target }}</code>
            </div>
            <div>
              <span class="merge-k">{{ tr("合并修订", "Revisions") }}</span>
              <span class="merge-revs">
                <b v-for="e in mergeList" :key="e.revision" data-no-i18n>r{{ e.revision }}</b>
              </span>
            </div>
            <div>
              <span class="merge-k">{{ tr("提交说明", "Message") }}</span>
              <em data-no-i18n :title="mergeList[0].message">{{ firstLine(mergeList[0].message) || tr("（无提交说明）", "(no commit message)") }}</em>
            </div>
          </div>
          <label class="merge-field">
            <span>{{ tr("目标工作副本目录", "Target working copy") }} <small>{{ tr("必填 · 本机已检出的绝对路径", "required · local absolute path") }}</small></span>
            <div class="merge-input-row">
              <input
                v-model="mergeTarget"
                class="mono"
                spellcheck="false"
                :disabled="mergeBusy"
                placeholder="例如 D:\gexuan\p4\release"
                @input="mergeError = ''"
                @keydown.enter.prevent="confirmMergeTo"
              />
              <button type="button" class="btn" :disabled="mergeBusy || mergePicking" @click="pickMergeTarget">
                {{ tr("选择目录…", "Choose folder…") }}
              </button>
            </div>
            <small v-if="mergeTargetError" class="merge-inline-err">{{ mergeTargetError }}</small>
            <small v-else-if="!isRemoteTarget" class="merge-target-hint">
              {{ tr("请选择与日志来源不同的另一个工作副本（例如目标分支的检出目录）。", "Choose a different working copy from the log source (e.g. the target branch checkout).") }}
            </small>
          </label>
          <div v-if="mergeRecentTargets.length" class="merge-recent">
            <span>{{ tr("最近工作副本", "Recent working copies") }}</span>
            <button
              v-for="r in mergeRecentTargets"
              :key="r.path"
              type="button"
              class="merge-chip"
              :class="{ active: mergeTarget.trim().toLowerCase() === r.path.trim().toLowerCase() }"
              :disabled="mergeBusy"
              :title="r.path"
              @click="mergeTarget = r.path"
            >
              {{ r.name }}
            </button>
          </div>
          <div class="merge-checks">
            <label class="chk">
              <input v-model="mergeIgnoreAncestry" type="checkbox" :disabled="mergeBusy" />
              {{ tr("忽略祖先关系", "Ignore ancestry") }}
            </label>
            <label class="chk">
              <input v-model="mergeIgnoreExternals" type="checkbox" :disabled="mergeBusy" />
              {{ tr("忽略外部引用", "Ignore externals") }}
            </label>
          </div>
          <p class="revert-warn">
            {{ tr("只会把选中修订的变更应用到目标工作副本的本地文件，不会自动提交或改写仓库；如果目标已有本地修改，可能产生冲突，需要先到目标工作副本解决冲突再提交。", "Only applies the selected revisions' changes to the target working copy as local modifications; nothing is committed. Conflicts may occur if the target has local changes.") }}
          </p>
          <div v-if="mergeError" class="merge-error">{{ mergeError }}</div>
          <div v-if="mergeBusy" class="revert-progress">{{ tr("正在执行 svn merge，请稍候…", "Running svn merge…") }}</div>
          <div class="revert-actions">
            <button class="btn" :disabled="mergeBusy" @click="closeMergeDialog">{{ tr("取消", "Cancel") }}</button>
            <button class="btn primary" :disabled="mergeBusy || !mergeTarget.trim() || Boolean(mergeTargetError)" @click="confirmMergeTo">
              {{ mergeBusy ? tr("合并中…", "Merging…") : tr("合并到目标工作副本", "Merge into target") }}
            </button>
          </div>
        </div>
      </div>

      <div v-if="revertRevision" class="revert-mask" @mousedown.self="closeRevertConfirm">
        <div class="revert-card">
          <div class="revert-head">
            <h3>{{ tr("还原到此版本？", "Revert to this revision?") }}</h3>
            <span class="rev-pill" data-no-i18n>r{{ revertRevision.revision }}</span>
          </div>
          <p>
            {{ tr(isFileTarget ? "将把文件" : "将把文件夹（含其下的子文件夹和文件）", isFileTarget ? "This will revert file" : "This will revert folder (including subfolders and files)") }}
            <code>{{ targetName }}</code>
            {{ tr("的工作副本内容还原到", "to") }} <b data-no-i18n>r{{ revertRevision.revision }}</b>。
          </p>
          <p class="revert-warn">
            {{ tr("结果只保存在本地工作副本，不会自动提交或直接改写仓库；如果与本地已有修改重叠，可能产生冲突，需要先解决冲突再提交。", "The result is kept as local working-copy changes only; nothing is committed. Conflicts may occur if local changes overlap.") }}
          </p>
          <div class="revert-path">{{ target }}</div>
          <div v-if="revertBusy" class="revert-progress">{{ tr("正在执行 svn merge，请稍候…", "Running svn merge…") }}</div>
          <div class="revert-actions">
            <button class="btn" :disabled="revertBusy" @click="closeRevertConfirm">{{ tr("取消", "Cancel") }}</button>
            <button class="btn primary" :disabled="revertBusy" @click="confirmRevertToRevision">
              {{ revertBusy ? tr("还原中…", "Reverting…") : tr(`确认还原到 r${revertRevision.revision}`, `Revert to r${revertRevision.revision}`) }}
            </button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.modal-mask{position:fixed;inset:0;background:rgba(12,18,15,.55);display:grid;place-items:center;z-index:80;padding:18px}
.log-dialog{width:min(1180px,100%);height:min(800px,100%);background:var(--surface);border:1px solid var(--line-strong);display:flex;flex-direction:column;box-shadow:0 30px 80px rgba(0,0,0,.35);color:var(--ink);overflow:hidden}
.modal-mask.standalone{position:static;inset:auto;background:transparent;padding:0;display:block;height:100vh}
.modal-mask.standalone .log-dialog{width:100%;height:100vh;max-height:none;border:0;box-shadow:none}
.modal-mask.standalone .log-top>.icon-btn{display:none}
.log-top{height:44px;background:var(--sidebar);color:var(--sidebar-text);display:flex;align-items:center;justify-content:space-between;padding:0 14px;flex:none}
.log-title{display:flex;align-items:center;gap:10px;min-width:0;font-size:13px}
.log-title b{font-size:14px;white-space:nowrap}
.log-brand{font-size:11px;letter-spacing:.12em;color:var(--accent);font-weight:700}
.target-chip{font-family:var(--mono);font-size:11.5px;background:rgba(255,255,255,.12);padding:3px 8px;border-radius:3px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:280px}
.dir-chip{font-family:var(--mono);font-size:10.5px;color:var(--sidebar-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.log-top .icon-btn{color:var(--sidebar-text);border:0;background:transparent;font-size:13px;padding:4px 6px}
.follow-tag{font-size:10px;border:1px solid var(--accent-line);color:var(--accent);padding:1px 5px;border-radius:2px;white-space:nowrap}
.filter-bar{flex:none;display:flex;align-items:center;gap:10px;padding:9px 14px;background:var(--surface-raised);border-bottom:1px solid var(--line);flex-wrap:wrap;font-size:12px}
.search-wrap{position:relative;flex:1;min-width:220px;max-width:420px}
.search-ico{position:absolute;left:8px;top:50%;width:15px;height:15px;transform:translateY(-50%);color:var(--ink-muted);pointer-events:none}
.search-input{width:100%;height:28px;padding:0 9px 0 28px;font-size:12px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink)}
.search-input::placeholder{color:var(--ink-muted)}
.date-field{display:inline-flex;align-items:center;gap:5px;color:var(--ink-soft);white-space:nowrap}
.date-field input{height:28px;padding:0 5px;font-size:11.5px;font-family:var(--mono);border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink);min-width:128px}
:global(body[data-theme="dark"]) .filter-bar input{color-scheme:dark}
.filter-busy{display:inline-flex;align-items:center;gap:6px;margin-left:auto;font-size:11px;color:var(--accent-ink);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:38%}
.link-btn{border:0;background:transparent;color:var(--accent-ink);font-size:11.5px;font-weight:600;padding:0;cursor:pointer;white-space:nowrap}
.link-btn:hover{text-decoration:underline}
.log-body{flex:1;min-height:0;display:flex;flex-direction:column}
.rev-pane{flex:1.45 1 0;min-height:96px;display:flex;flex-direction:column;border-bottom:1px solid var(--line-strong);background:var(--surface)}
.rev-head{flex:none;height:27px;display:grid;grid-template-columns:74px 58px 128px 148px minmax(0,1fr);gap:8px;align-items:center;padding:0 12px;background:var(--surface-sunken);border-bottom:1px solid var(--line);font-size:10.5px;font-weight:700;letter-spacing:.04em;color:var(--ink-muted)}
.rev-list{flex:1;min-height:0;overflow:auto;padding:2px 0}
.rev-row{width:100%;height:26px;border:0;background:transparent;display:grid;grid-template-columns:74px 58px 128px 148px minmax(0,1fr);gap:8px;align-items:center;text-align:left;padding:0 12px 0 9px;border-left:3px solid transparent;color:var(--ink);cursor:pointer;font-size:12px}
.rev-row:hover{background:var(--surface-raised)}
.rev-row.selected{background:var(--accent-soft)}
.rev-row.selected:hover{background:var(--accent-soft)}
.rev-row.active{background:var(--accent-soft);border-left-color:var(--accent);box-shadow:inset 0 0 0 1px var(--accent-line)}
.rev-row:focus-visible{outline:2px solid var(--accent);outline-offset:-2px}
.rev-no{font-family:var(--mono);font-weight:700;color:var(--accent-ink);font-size:12px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.rev-act{display:inline-flex;align-items:center;min-width:0}
.act-tag{font-size:10px;line-height:1.5;padding:0 4px;border:1px solid var(--line-strong);border-radius:2px;color:var(--ink-soft);background:var(--surface-raised);white-space:nowrap}
.rev-author,.rev-date,.rev-msg{min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.rev-author{color:var(--ink-soft)}
.rev-date{font-family:var(--mono);font-size:11px;color:var(--ink-muted)}
.rev-msg{color:var(--ink)}
.empty-state{display:flex;align-items:center;justify-content:center;gap:8px;padding:26px 16px;color:var(--ink-muted);font-size:12px;text-align:center;line-height:1.6}
.empty-state.small{padding:14px 12px;font-size:11.5px}
.paths-manual{flex-direction:column;gap:7px}
.paths-manual .btn{height:28px;padding:0 11px;font-size:12px}
.rev-drop{display:flex;align-items:center;justify-content:space-between;gap:12px;margin:6px 12px;padding:7px 9px;border:1px dashed var(--line-strong);font-size:11px;color:var(--ink-soft);background:var(--surface-raised);line-height:1.5}
.rev-drop code{font-family:var(--mono);font-size:10.5px;color:var(--ink)}
.rev-drop.muted{color:var(--ink-muted);font-family:var(--mono);font-size:10.5px}
.rev-drop-actions{display:flex;gap:10px;flex:none}
.msg-pane{flex:none;height:88px;overflow:auto;padding:8px 14px;border-bottom:1px solid var(--line-strong);background:var(--surface);font-size:12.5px;line-height:1.65;white-space:pre-wrap;word-break:break-word;color:var(--ink-soft)}
.msg-pane .muted{color:var(--ink-muted)}
.paths-pane{flex:1 1 0;min-height:88px;display:flex;flex-direction:column;background:var(--surface)}
.paths-title{flex:none;height:27px;display:flex;align-items:center;justify-content:space-between;gap:10px;padding:0 12px;background:var(--surface-raised);border-bottom:1px solid var(--line);font-size:11.5px;color:var(--ink-soft)}
.paths-title-left{display:flex;align-items:baseline;gap:8px;min-width:0}
.paths-title-left b{font-family:var(--mono);font-size:11.5px;color:var(--accent-ink)}
.paths-title-left .muted{color:var(--ink-muted);font-family:var(--mono);font-size:10.5px}
.paths-tools{display:flex;gap:12px;flex:none}
.export-line{flex:none;padding:5px 12px;font-size:10.5px;color:var(--ok-ink);background:var(--ok-bg);word-break:break-all;border-bottom:1px solid var(--line)}
.export-line code{font-family:var(--mono);font-size:10px}
.path-head{flex:none;height:24px;display:grid;grid-template-columns:minmax(0,1fr) 92px minmax(0,0.85fr) 72px;gap:8px;align-items:center;padding:0 12px;background:var(--surface-sunken);border-bottom:1px solid var(--line);font-size:10.5px;font-weight:700;letter-spacing:.04em;color:var(--ink-muted)}
.paths-scroll{flex:1;min-height:0;overflow:auto}
.path-row{display:grid;grid-template-columns:minmax(0,1fr) 92px minmax(0,0.85fr) 72px;gap:8px;align-items:center;min-height:24px;padding:2px 12px;border-bottom:1px solid var(--line);font-size:12px}
.path-row:last-child{border-bottom:0}
.path-row>span{min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.path-cell{font-family:var(--mono);font-size:11.5px;color:var(--ink)}
.path-act{font-size:11.5px;font-weight:600}
.path-act.modified{color:#1f6fa8}
.path-act.added{color:var(--ok)}
.path-act.deleted{color:var(--danger)}
.path-act.replaced{color:var(--warning)}
.path-act.other{color:var(--ink-soft)}
:global(body[data-theme="dark"]) .path-act.modified{color:#7cc4f2}
.path-copy{font-family:var(--mono);font-size:11px;color:var(--ink-muted)}
.path-rev{font-family:var(--mono);font-size:11px;color:var(--ink-soft)}
.paths-hint{padding:8px 12px;font-size:11px;line-height:1.6;color:var(--ink-muted)}
.protect-note{padding:6px 12px;font-size:11px;background:var(--warning-bg);color:var(--warning);border-bottom:1px solid var(--line)}
.paths-error{display:flex;align-items:flex-start;gap:10px;margin:8px 12px;padding:8px 10px;background:var(--danger-bg);color:var(--danger-ink);font-size:11.5px;white-space:pre-wrap;line-height:1.55}
.status-line{flex:none;min-height:28px;display:flex;align-items:center;gap:8px;padding:0 14px;font-size:11.5px;border-top:1px solid var(--line);background:var(--surface-raised);color:var(--ink-soft)}
.status-line.waiting,.status-line.loading{color:var(--accent-ink)}
.status-line.stopped{color:var(--warning)}
.status-line.error{color:var(--danger-ink);background:var(--danger-bg)}
.status-text{flex:1;min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.copy-notice{flex:none;max-width:42%;padding:1px 8px;border-radius:2px;font-size:11px;font-weight:600;color:var(--ok-ink);background:var(--ok-bg);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.copy-notice.bad{color:var(--danger-ink);background:var(--danger-bg)}
.status-actions{flex:none;display:flex;gap:10px}
.pulse{width:7px;height:7px;flex:none;background:var(--accent);border-radius:50%;animation:pulse 1.2s infinite}
@keyframes pulse{0%,100%{opacity:.3}50%{opacity:1}}
.options-line{flex:none;display:flex;align-items:center;gap:16px;padding:6px 14px;border-top:1px solid var(--line);background:var(--surface);color:var(--ink-soft);font-size:12px;flex-wrap:wrap}
.chk{display:inline-flex;align-items:center;gap:6px;white-space:nowrap;cursor:pointer}
.chk input[type="checkbox"]{width:14px;height:14px;accent-color:var(--accent);cursor:pointer;margin:0}
.chk input:disabled{cursor:not-allowed}
.options-spacer{flex:1;min-width:8px}
.range-hint{font-family:var(--mono);font-size:10.5px;color:var(--ink-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:46%}
.log-foot{flex:none;display:flex;align-items:center;justify-content:space-between;gap:10px;padding:10px 14px;border-top:1px solid var(--line);background:var(--surface-raised)}
.foot-left{display:flex;align-items:center;gap:10px;flex-wrap:wrap;min-width:0}
.foot-right{display:flex;align-items:center;gap:8px;flex:none}
.load-group{display:inline-flex;align-items:center;gap:6px}
.load-group select{height:30px;min-width:96px;padding:0 5px;font-size:12px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink)}
.loaded-hint{font-size:11px;color:var(--ink-muted);white-space:nowrap}
.btn{height:30px;padding:0 12px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:12.5px;white-space:nowrap;cursor:pointer}
.btn:hover{border-color:var(--ink-muted);color:var(--ink)}
.btn:disabled{opacity:.45;cursor:not-allowed}
.btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.btn.primary:hover{background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.revert-result{display:flex;align-items:flex-start;justify-content:space-between;gap:12px;padding:8px 14px;border-bottom:1px solid var(--line);background:var(--ok-bg);color:var(--ok-ink);flex:none}
.revert-result.bad{background:var(--danger-bg);color:var(--danger-ink);border-color:rgba(161,45,34,.25)}
.revert-result.conflict{background:var(--warning-bg);color:var(--warning);border-color:rgba(109,73,15,.25)}
.revert-result.noop{background:var(--surface-raised);color:var(--ink-soft)}
.revert-result-text{display:flex;flex-direction:column;gap:2px;min-width:0;font-size:11.5px;line-height:1.55}
.revert-result-text b{font-size:12px}
.revert-result-text span{word-break:break-word}
.revert-result>.link-btn{flex:none;align-self:flex-start;color:inherit}
.revert-output{margin-top:2px}
.revert-output summary{cursor:pointer;font-size:10.5px;opacity:.85}
.revert-output pre{margin:5px 0 0;max-height:90px;overflow:auto;white-space:pre-wrap;font-family:var(--mono);font-size:10.5px;background:var(--surface);color:var(--ink-soft);padding:6px 8px;border:1px solid var(--line)}
.log-menu{position:fixed;z-index:10000;min-width:260px;max-width:330px;background:var(--surface);border:1px solid var(--line-strong);box-shadow:0 12px 30px rgba(15,23,20,.22);padding:4px;display:flex;flex-direction:column;gap:2px}
.log-menu-sep{height:1px;background:var(--line);margin:3px 4px}
.log-menu-btn{display:flex;align-items:center;justify-content:space-between;gap:14px;width:100%;border:0;background:transparent;padding:7px 9px;font-size:12.5px;color:var(--ink);cursor:pointer;border-radius:3px;text-align:left}
.log-menu-btn:hover:not(:disabled){background:var(--accent-soft);color:var(--accent-ink)}
.log-menu-btn:disabled{opacity:.45;cursor:not-allowed}
.log-menu-btn em{font-style:normal;font-family:var(--mono);font-size:10.5px;color:var(--ink-muted)}
.log-menu-tip{padding:5px 9px 4px;border-top:1px solid var(--line);font-size:10px;line-height:1.5;color:var(--ink-muted)}
.revert-mask{position:fixed;inset:0;z-index:10001;background:rgba(12,18,15,.42);display:grid;place-items:center;padding:20px}
.revert-card{width:min(480px,100%);background:var(--surface);border:1px solid var(--line-strong);box-shadow:0 24px 60px rgba(0,0,0,.3);padding:18px 20px;color:var(--ink);display:flex;flex-direction:column;gap:10px;font-size:12.5px;line-height:1.65}
.revert-head{display:flex;align-items:center;justify-content:space-between;gap:10px}
.revert-head h3{font-size:16px;line-height:1.2}
.rev-pill{font-family:var(--mono);font-size:11px;font-weight:700;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:2px 7px;border-radius:3px}
.revert-card p{margin:0;color:var(--ink-soft)}
.revert-card code{font-family:var(--mono);font-size:11.5px;color:var(--ink);background:var(--surface-raised);padding:1px 4px}
.revert-warn{color:var(--warning);background:var(--warning-bg);border-left:3px solid var(--warning);padding:8px 10px;font-size:11.5px}
.revert-path{font-family:var(--mono);font-size:10.5px;color:var(--ink-muted);word-break:break-all;background:var(--surface-raised);padding:6px 8px;border:1px solid var(--line)}
.revert-progress{font-size:11.5px;color:var(--accent-ink)}
.revert-actions{display:flex;justify-content:flex-end;gap:8px;margin-top:4px}
.revert-actions .btn{height:32px;padding:0 14px;font-size:12.5px}
.merge-card{width:min(560px,100%)}
.merge-summary{display:flex;flex-direction:column;gap:5px;padding:9px 10px;border:1px solid var(--line);border-radius:8px;background:var(--surface-raised);font-size:11.5px}
.merge-summary>div{display:flex;align-items:baseline;gap:8px;min-width:0}
.merge-k{flex:none;width:72px;color:var(--ink-muted);font-size:11px}
.merge-summary code{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-family:var(--mono);font-size:11px;color:var(--ink-soft);background:transparent;padding:0}
.merge-summary em{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-style:normal;color:var(--ink-soft);font-size:11.5px}
.merge-revs{display:flex;flex-wrap:wrap;gap:4px}
.merge-revs b{font-family:var(--mono);font-size:10.5px;font-weight:700;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:1px 6px;border-radius:999px}
.merge-field{display:flex;flex-direction:column;gap:5px;font-size:12px;font-weight:650;color:var(--ink-soft)}
.merge-field small{font-weight:400;font-size:10.5px;color:var(--ink-faint);margin-left:4px}
.merge-input-row{display:flex;gap:7px}
.merge-input-row input{flex:1;min-width:0;height:32px;padding:0 9px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink);font-size:11.5px;outline:none}
.merge-input-row input:focus{border-color:var(--accent);box-shadow:var(--focus-ring)}
.merge-input-row .btn{flex:none;white-space:nowrap}
.merge-recent{display:flex;align-items:center;gap:6px;flex-wrap:wrap;font-size:11px;color:var(--ink-muted)}
.merge-chip{border:1px solid var(--line);background:var(--surface);color:var(--ink-soft);border-radius:999px;padding:2px 9px;font-size:11px;cursor:pointer;max-width:170px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.merge-chip:hover:not(:disabled){border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink)}
.merge-chip.active{border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink);font-weight:650}
.merge-checks{display:flex;align-items:center;gap:16px;flex-wrap:wrap}
.merge-checks .chk{display:inline-flex;align-items:center;gap:6px;font-size:12px;color:var(--ink-soft);cursor:pointer}
.merge-checks .chk input{accent-color:var(--accent);cursor:pointer}
.merge-error{padding:8px 10px;border:1px solid var(--danger);border-radius:8px;background:var(--danger-bg);color:var(--danger-ink);font-size:11.5px;line-height:1.55;white-space:pre-wrap;word-break:break-word;max-height:130px;overflow:auto}
.merge-notice-target{font-family:var(--mono);font-size:10.5px;opacity:.8;word-break:break-all}
.merge-inline-err{font-weight:400;color:var(--danger-ink);font-size:11px;line-height:1.5}
.merge-target-hint{font-weight:400;color:var(--ink-muted);font-size:11px;line-height:1.5}

/* ===== Graphite & Cobalt modern log window ===== */
.modal-mask{background:rgba(15,23,42,.45);backdrop-filter:blur(3px);padding:20px}
.log-dialog{width:min(1240px,100%);height:min(860px,100%);border-radius:14px;border:1px solid var(--line);box-shadow:var(--shadow-pop);background:var(--surface);color:var(--ink)}
.log-top{height:52px;background:var(--surface);color:var(--ink);border-bottom:1px solid var(--line);padding:0 16px 0 18px;gap:12px}
.log-title{gap:9px;font-size:13px}
.log-title b{font-size:14.5px;font-weight:700;color:var(--ink)}
.log-brand{font-size:10.5px;letter-spacing:.1em;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:3px 7px;border-radius:999px;font-weight:750}
.target-chip{font-family:var(--mono);font-size:11.5px;background:var(--surface-raised);border:1px solid var(--line);color:var(--ink);padding:4px 9px;border-radius:999px;max-width:260px}
.dir-chip{font-size:10.5px;color:var(--ink-faint);max-width:360px}
.style-chip{font-size:10.5px;font-weight:650;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:3px 8px;border-radius:999px;white-space:nowrap}
.log-top .icon-btn{width:32px;height:32px;border-radius:8px;color:var(--ink-muted);font-size:14px;background:transparent}
.log-top .icon-btn:hover{background:var(--surface-sunken);color:var(--ink)}
.follow-tag{font-size:10.5px;border:1px solid var(--accent-line);color:var(--accent-ink);background:var(--accent-soft);padding:2px 7px;border-radius:999px}
.filter-bar{padding:11px 18px;background:var(--surface-raised);border-bottom:1px solid var(--line);gap:10px;font-size:12.5px}
.search-wrap{max-width:460px}
.search-ico{left:11px;width:16px;height:16px;color:var(--ink-faint)}
.search-input{height:34px;padding:0 12px 0 33px;font-size:12.5px;border-radius:9px;border-color:var(--line);background:var(--surface);color:var(--ink);box-shadow:var(--shadow-sm)}
.search-input:focus{box-shadow:var(--focus-ring);border-color:var(--accent)}
.date-field{font-size:12px;color:var(--ink-muted);gap:6px}
.date-field input{height:34px;padding:0 8px;font-size:11.5px;border-radius:9px;border-color:var(--line);background:var(--surface);color:var(--ink);min-width:132px}
.link-btn{font-size:12px;color:var(--accent-ink)}
.filter-busy{font-size:12px;color:var(--accent-ink)}
.rev-head{height:36px;grid-template-columns:76px 60px 130px 148px minmax(0,1fr);gap:10px;padding:0 14px;background:var(--surface-raised);font-size:11.5px;font-weight:600;letter-spacing:0;color:var(--ink-muted);border-bottom-color:var(--line)}
.rev-row{height:38px;grid-template-columns:76px 60px 130px 148px minmax(0,1fr);gap:10px;padding:0 14px 0 11px;border-left:2px solid transparent;font-size:12.5px;transition:background .1s ease}
.rev-row:hover{background:var(--surface-raised)}
.rev-row.selected{background:var(--accent-soft)}
.rev-row.active{background:var(--accent-soft);border-left-color:var(--accent);box-shadow:none}
.rev-no{font-family:var(--mono);font-weight:700;color:var(--accent-ink);font-size:12px}
.act-tag{font-size:10px;line-height:1.55;padding:0 6px;border-radius:999px;border:1px solid var(--line);background:var(--surface-raised);color:var(--ink-muted)}
.rev-author{color:var(--ink-soft);font-size:12.5px}
.rev-date{font-family:var(--mono);font-size:11.5px;color:var(--ink-muted)}
.rev-msg{color:var(--ink);font-size:12.5px}
.msg-pane{padding:12px 18px;border-bottom:1px solid var(--line);background:var(--surface);font-size:13.5px;line-height:1.7;color:var(--ink-soft)}
.paths-title{height:34px;padding:0 14px;background:var(--surface-raised);border-bottom:1px solid var(--line);font-size:12px}
.paths-title-left b{font-family:var(--mono);font-size:12px;color:var(--accent-ink)}
.paths-tools{gap:14px}
.path-head{height:28px;padding:0 14px;gap:10px;background:var(--surface-sunken);font-size:11px;font-weight:600;letter-spacing:0;color:var(--ink-muted);border-bottom-color:var(--line)}
.path-row{min-height:30px;padding:3px 14px;gap:10px;font-size:12px;border-bottom-color:var(--line);grid-template-columns:minmax(0,1fr) 92px minmax(0,.85fr) 72px}
.path-cell{font-family:var(--mono);font-size:12px;color:var(--ink)}
.path-act{font-size:12px;font-weight:650}
.path-copy{font-size:11.5px}
.path-rev{font-size:11.5px}
.paths-hint{padding:10px 14px;font-size:11.5px}
.status-line{min-height:32px;padding:0 18px;font-size:12px;background:var(--surface-raised);border-top-color:var(--line);color:var(--ink-muted);gap:10px}
.copy-notice{padding:2px 9px;border-radius:999px;font-size:11px;border:1px solid transparent}
.options-line{padding:8px 18px;gap:16px;font-size:12px;border-top-color:var(--line);background:var(--surface);color:var(--ink-soft)}
.chk{gap:7px}
.chk input[type="checkbox"]{width:15px;height:15px;accent-color:var(--accent)}
.range-hint{font-size:11px;color:var(--ink-faint)}
.log-foot{padding:11px 18px;background:var(--surface-raised);border-top-color:var(--line);gap:12px}
.foot-left{gap:10px}
.load-group{gap:8px}
.load-group select{height:34px;min-width:106px;padding:0 8px;font-size:12.5px;border-radius:8px;border-color:var(--line);background:var(--surface);color:var(--ink)}
.loaded-hint{font-size:11.5px;color:var(--ink-muted)}
.btn{height:34px;padding:0 14px;border-radius:8px;border:1px solid var(--line);background:var(--surface);color:var(--ink-soft);font-size:12.5px;font-weight:500;display:inline-flex;align-items:center;justify-content:center;gap:6px;transition:all .14s ease}
.btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.btn.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.revert-result{padding:10px 18px;font-size:12px}
.revert-card{border-radius:14px;border:1px solid var(--line);box-shadow:var(--shadow-pop);padding:20px 22px;gap:12px;font-size:13px}
.revert-head h3{font-size:17px}
.rev-pill{border-radius:999px;padding:3px 9px}
.revert-warn{border-left:0;border:1px solid var(--warning);border-radius:9px;padding:9px 11px;font-size:12px}
.revert-path{border-radius:8px;border-color:var(--line);font-size:11px}
.revert-actions .btn{height:34px;padding:0 14px;font-size:12.5px}
.log-menu{border-radius:12px;border:1px solid var(--line);box-shadow:var(--shadow-pop);padding:6px;min-width:270px;background:var(--surface);gap:2px}
.log-menu-btn{padding:9px 10px;border-radius:8px;font-size:12.5px}
.log-menu-tip{padding:7px 10px 5px;font-size:10.5px;border-top-color:var(--line)}
.rev-drop{margin:8px 14px;padding:9px 11px;border-radius:9px;border:1px dashed var(--line-strong);background:var(--surface-raised);font-size:11.5px}
.empty-state{font-size:12.5px;color:var(--ink-muted)}
.paths-error{border-radius:9px;padding:9px 11px;font-size:12px}
.protect-note{padding:8px 14px;font-size:11.5px}
.export-line{padding:7px 14px;font-size:11.5px}

/* A · Cobalt Split (light master-detail) */
.log-dialog.style-a .log-body{display:grid;grid-template-columns:440px minmax(0,1fr);grid-template-rows:auto minmax(0,1fr);min-height:0;overflow:hidden}
.log-dialog.style-a .rev-pane{grid-column:1;grid-row:1 / 3;min-height:0;border-right:1px solid var(--line);border-bottom:0}
.log-dialog.style-a .rev-head{grid-template-columns:62px 102px 122px minmax(0,1fr);gap:8px;padding:0 12px}
.log-dialog.style-a .rev-head span:nth-child(2){display:none}
.log-dialog.style-a .rev-row{grid-template-columns:62px 102px 122px minmax(0,1fr);gap:8px;padding:0 12px 0 10px;height:44px}
.log-dialog.style-a .rev-row .rev-act{display:none}
.log-dialog.style-a .rev-no{font-size:12.5px;color:var(--accent-ink)}
.log-dialog.style-a .rev-msg{font-size:12.5px;font-weight:500}
.log-dialog.style-a .msg-pane{grid-column:2;grid-row:1;height:auto;min-height:128px;max-height:280px;padding:18px 20px;font-size:14px;line-height:1.75;border-bottom:1px solid var(--line)}
.log-dialog.style-a .paths-pane{grid-column:2;grid-row:2;min-height:0}
.log-dialog.style-a .paths-title{height:38px;padding:0 20px;background:var(--surface)}
.log-dialog.style-a .path-head{padding:0 20px;height:30px}
.log-dialog.style-a .path-row{padding:4px 20px;min-height:32px}
.log-dialog.style-a .b-inline-detail{display:none}

/* B · Terminal Glass (dark accordion) */
.log-dialog.style-b{
  --surface:#111821;--surface-raised:#17212c;--surface-sunken:#0e151d;
  --ink:#e6edf3;--ink-soft:#c2ccd6;--ink-muted:#8b98a9;--ink-faint:#64748b;
  --line:rgba(148,163,184,.14);--line-strong:rgba(148,163,184,.28);
  --accent:#a3e635;--accent-hover:#bef264;--accent-soft:rgba(163,230,53,.11);--accent-line:rgba(163,230,53,.4);--accent-ink:#bef264;--on-accent:#0b1016;
  --ok:#4ade80;--ok-ink:#86efac;--ok-bg:rgba(74,222,128,.12);--warning:#fbbf24;--warning-bg:rgba(251,191,36,.12);
  --danger:#f87171;--danger-ink:#fca5a5;--danger-bg:rgba(248,113,113,.12);--info:#38bdf8;
  background:#0b1016;border-color:#1e293b;color:#e6edf3;
}
.log-dialog.style-b .log-top{background:#0b1016;border-bottom-color:#1e293b;color:#e6edf3}
.log-dialog.style-b .log-title b{color:#e6edf3}
.log-dialog.style-b .log-brand{background:rgba(163,230,53,.1);border-color:rgba(163,230,53,.4);color:#a3e635}
.log-dialog.style-b .target-chip{background:#111821;border-color:#1e293b;color:#e6edf3}
.log-dialog.style-b .dir-chip{color:#64748b}
.log-dialog.style-b .style-chip{background:rgba(163,230,53,.1);border-color:rgba(163,230,53,.4);color:#a3e635}
.log-dialog.style-b .log-top .icon-btn{color:#8b98a9}
.log-dialog.style-b .log-top .icon-btn:hover{background:#17212c;color:#e6edf3}
.log-dialog.style-b .filter-bar{background:#0e151d;border-bottom-color:#1e293b}
.log-dialog.style-b .search-input,.log-dialog.style-b .date-field input{background:#111821;border-color:#1e293b;color:#e6edf3}
.log-dialog.style-b .filter-bar input{color-scheme:dark}
.log-dialog.style-b .rev-pane{flex:1;min-height:0;border-bottom:1px solid #1e293b;background:#0b1016}
.log-dialog.style-b .rev-head{display:none}
.log-dialog.style-b .rev-list{padding:8px 10px 10px}
.log-dialog.style-b .rev-row{height:42px;grid-template-columns:70px 26px 108px 128px minmax(0,1fr);gap:10px;padding:0 12px;border:1px solid transparent;border-left:2px solid transparent;border-radius:9px;margin-bottom:2px;background:transparent;font-family:var(--mono);font-size:12px;color:#c2ccd6}
.log-dialog.style-b .rev-row:hover{background:#111821;border-color:#1e293b}
.log-dialog.style-b .rev-row.selected{background:rgba(163,230,53,.07)}
.log-dialog.style-b .rev-row.active{background:rgba(163,230,53,.11);border-color:#1e293b;border-left-color:#a3e635;box-shadow:none}
.log-dialog.style-b .rev-no{color:#a3e635;font-weight:700;font-size:12px}
.log-dialog.style-b .act-tag{background:#111821;border-color:#334155;color:#8b98a9}
.log-dialog.style-b .rev-author{color:#c2ccd6;font-size:11.5px;font-family:var(--mono)}
.log-dialog.style-b .rev-date{color:#64748b;font-size:11px}
.log-dialog.style-b .rev-msg{color:#e6edf3;font-size:12px;font-family:var(--mono)}
.log-dialog.style-b .msg-pane,.log-dialog.style-b .paths-pane{display:none}
.log-dialog.style-b .b-inline-detail{display:block;margin:0 12px 10px 82px;padding:12px 14px;border:1px solid #1e293b;border-left:2px solid #a3e635;border-radius:9px;background:#111821;color:#c2ccd6}
.log-dialog.style-b .b-detail-msg{font-size:13px;line-height:1.7;white-space:pre-wrap;word-break:break-word;color:#e6edf3}
.log-dialog.style-b .b-detail-paths{margin-top:10px;padding-top:10px;border-top:1px solid #1e293b}
.log-dialog.style-b .b-detail-head{display:flex;align-items:center;gap:10px;font-size:11.5px;color:#8b98a9;margin-bottom:6px}
.log-dialog.style-b .b-detail-head b{color:#a3e635;font-family:var(--mono)}
.log-dialog.style-b .b-detail-spacer{flex:1}
.log-dialog.style-b .b-path-row{display:grid;grid-template-columns:50px minmax(0,1fr);gap:8px;align-items:baseline;padding:3px 0;font-size:12px}
.log-dialog.style-b .b-path-name{font-family:var(--mono);font-size:11.5px;color:#c2ccd6;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.log-dialog.style-b .b-detail-file{display:flex;justify-content:space-between;gap:10px;font-family:var(--mono);font-size:11.5px;color:#c2ccd6}
.log-dialog.style-b .status-line{background:#0e151d;border-top-color:#1e293b;color:#8b98a9}
.log-dialog.style-b .options-line{background:#0b1016;border-top-color:#1e293b;color:#8b98a9}
.log-dialog.style-b .log-foot{background:#0e151d;border-top-color:#1e293b}
.log-dialog.style-b .btn{background:#111821;border-color:#1e293b;color:#c2ccd6}
.log-dialog.style-b .btn:hover:not(:disabled){background:#17212c;border-color:#334155;color:#e6edf3}
.log-dialog.style-b .btn.primary{background:#a3e635;border-color:#a3e635;color:#0b1016;font-weight:700}
.log-dialog.style-b .btn.primary:hover:not(:disabled){background:#bef264;border-color:#bef264;color:#0b1016}
.log-dialog.style-b .load-group select{background:#111821;border-color:#1e293b;color:#e6edf3}
.log-dialog.style-b .rev-drop{background:#111821;border-color:#334155;color:#c2ccd6}
.log-dialog.style-b .rev-drop code{color:#a3e635}
.log-dialog.style-b .log-menu{background:#111821;border-color:#1e293b}
.log-dialog.style-b .log-menu-btn{color:#e6edf3}
.log-dialog.style-b .log-menu-btn:hover:not(:disabled){background:rgba(163,230,53,.1);color:#a3e635}

/* C · Soft Cards (light rounded card timeline) */
.log-dialog.style-c{
  --accent:#7c3aed;--accent-hover:#6d28d9;--accent-ink:#6d28d9;--accent-soft:rgba(124,58,237,.09);--accent-line:rgba(124,58,237,.32);--on-accent:#ffffff;
  background:#eef1f7;border-color:#e2e8f0;color:#1e1b2e;
}
.log-dialog.style-c .log-top{height:56px;background:#eef1f7;border-bottom:0;padding:0 22px;color:#1e1b2e}
.log-dialog.style-c .log-brand{display:none}
.log-dialog.style-c .log-title b{font-size:16.5px;color:#1e1b2e;letter-spacing:-.01em}
.log-dialog.style-c .target-chip{background:#ffffff;border-color:#e2e8f0;color:#1e1b2e}
.log-dialog.style-c .dir-chip{color:#64748b}
.log-dialog.style-c .style-chip{background:#ede9fe;border-color:#ddd6fe;color:#6d28d9}
.log-dialog.style-c .log-top .icon-btn{color:#64748b}
.log-dialog.style-c .log-top .icon-btn:hover{background:#e2e8f0;color:#1e1b2e}
.log-dialog.style-c .filter-bar{background:transparent;border-bottom:0;padding:0 22px 12px;gap:8px}
.log-dialog.style-c .search-wrap{max-width:none}
.log-dialog.style-c .search-input{height:38px;border-radius:999px;padding-left:35px;background:#ffffff;border-color:#e2e8f0;box-shadow:0 1px 2px rgba(15,23,42,.04)}
.log-dialog.style-c .search-ico{left:13px;width:16px;height:16px;color:#94a3b8}
.log-dialog.style-c .date-field{color:#64748b}
.log-dialog.style-c .date-field input{height:38px;border-radius:999px;background:#ffffff;border-color:#e2e8f0;padding:0 11px}
.log-dialog.style-c .log-body{display:flex;flex-direction:column;gap:12px;padding:0 22px 10px;overflow:hidden}
.log-dialog.style-c .rev-pane{flex:1.45;min-height:0;border:0;background:transparent;overflow:hidden}
.log-dialog.style-c .rev-head{display:none}
.log-dialog.style-c .rev-list{padding:4px 4px 4px 20px;display:flex;flex-direction:column;gap:8px;position:relative}
.log-dialog.style-c .rev-list::before{content:"";position:absolute;left:8px;top:18px;bottom:18px;width:2px;border-radius:2px;background:#d8dcea}
.log-dialog.style-c .rev-row{height:auto;min-height:54px;flex:none;grid-template-columns:62px 96px minmax(0,1fr);grid-template-areas:"no author msg";gap:8px;padding:10px 15px;border:1px solid #e5e9f2;border-left:1px solid #e5e9f2;border-radius:14px;background:#ffffff;box-shadow:0 1px 2px rgba(15,23,42,.04);position:relative;align-items:center}
.log-dialog.style-c .rev-row::before{content:"";position:absolute;left:-17px;top:50%;width:9px;height:9px;border-radius:50%;background:#c4b5fd;border:2px solid #eef1f7;transform:translateY(-50%)}
.log-dialog.style-c .rev-row:hover{background:#ffffff;border-color:#c4b5fd;box-shadow:0 4px 14px rgba(124,58,237,.08)}
.log-dialog.style-c .rev-row.selected{background:#faf5ff;border-color:#ddd6fe}
.log-dialog.style-c .rev-row.active{background:#ffffff;border-color:#a78bfa;box-shadow:0 0 0 2px #ede9fe,0 6px 18px rgba(124,58,237,.12)}
.log-dialog.style-c .rev-row.active::before{background:#7c3aed}
.log-dialog.style-c .rev-row .rev-act,.log-dialog.style-c .rev-row .rev-date{display:none}
.log-dialog.style-c .rev-no{grid-area:no;font-family:var(--mono);font-weight:700;font-size:11.5px;color:#6d28d9;background:#ede9fe;border-radius:999px;padding:2px 8px;text-align:center;justify-self:start}
.log-dialog.style-c .rev-author{grid-area:author;font-size:12px;font-weight:650;color:#334155;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.log-dialog.style-c .rev-msg{grid-area:msg;font-size:12.5px;color:#334155;line-height:1.5}
.log-dialog.style-c .rev-row.selected .rev-msg{white-space:normal;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical}
.log-dialog.style-c .msg-pane{flex:none;height:auto;min-height:82px;max-height:148px;margin:0 4px;border-radius:14px;border:1px solid #e5e9f2;background:#ffffff;padding:14px 17px;box-shadow:0 1px 2px rgba(15,23,42,.04);font-size:13px;color:#334155;line-height:1.7}
.log-dialog.style-c .paths-pane{flex:1;min-height:0;margin:0 4px;border-radius:14px;border:1px solid #e5e9f2;background:#ffffff;overflow:hidden;box-shadow:0 1px 2px rgba(15,23,42,.04)}
.log-dialog.style-c .paths-title{background:transparent;border-bottom:1px solid #eef2f7;height:40px;padding:0 15px;color:#334155}
.log-dialog.style-c .paths-title-left b{color:#6d28d9;background:#ede9fe;border-radius:999px;padding:2px 8px;font-size:11px}
.log-dialog.style-c .path-head{display:none}
.log-dialog.style-c .path-row{grid-template-columns:minmax(0,1fr) 84px minmax(0,.8fr) 64px;padding:6px 15px;min-height:32px;font-size:12px;border-bottom:1px solid #f1f5f9}
.log-dialog.style-c .path-cell{font-size:12px;color:#1e293b}
.log-dialog.style-c .status-line{margin:0 22px;border-radius:11px;border:1px solid #e5e9f2;background:#ffffff;min-height:32px;padding:0 13px;color:#64748b}
.log-dialog.style-c .options-line{background:transparent;border:0;padding:8px 22px 0;color:#475569}
.log-dialog.style-c .range-hint{color:#94a3b8}
.log-dialog.style-c .log-foot{margin:0 22px 16px;border:1px solid #e5e9f2;border-radius:14px;background:#ffffff;padding:10px 14px;box-shadow:0 1px 2px rgba(15,23,42,.04)}
.log-dialog.style-c .btn{border-radius:999px;border-color:#e2e8f0;background:#ffffff;color:#475569}
.log-dialog.style-c .btn:hover:not(:disabled){border-color:#c4b5fd;background:#faf5ff;color:#6d28d9}
.log-dialog.style-c .btn.primary{background:#7c3aed;border-color:#7c3aed;color:#ffffff}
.log-dialog.style-c .btn.primary:hover:not(:disabled){background:#6d28d9;border-color:#6d28d9;color:#ffffff}
.log-dialog.style-c .load-group select{border-radius:999px;border-color:#e2e8f0;background:#ffffff}
.log-dialog.style-c .rev-drop{margin:6px 4px;border-radius:12px;border:1px dashed #c4b5fd;background:#ffffff;color:#475569}
.log-dialog.style-c .revert-result{margin:0 22px 8px;border-radius:12px;border:1px solid transparent}
.log-dialog.style-c .b-inline-detail{display:none}

/* D · Workbench (light three-column) */
.log-dialog.style-d{
  --accent:#0f766e;--accent-hover:#0d9488;--accent-ink:#0f766e;--accent-soft:rgba(15,118,110,.09);--accent-line:rgba(15,118,110,.32);--on-accent:#ffffff;
}
.log-dialog.style-d .log-top{height:50px;background:var(--surface);border-bottom:1px solid var(--line);color:var(--ink)}
.log-dialog.style-d .log-brand{border-radius:8px;background:#f0fdfa;border-color:#99f6e4;color:#0f766e}
.log-dialog.style-d .style-chip{background:#f0fdfa;border-color:#99f6e4;color:#0f766e}
.log-dialog.style-d .target-chip{background:#f0fdfa;border-color:#99f6e4;color:#0f766e}
.log-dialog.style-d > .filter-bar{display:none}
.log-dialog.style-d .log-body{position:relative;display:grid;grid-template-columns:var(--side-w,216px) var(--rev-w,400px) minmax(0,1fr);grid-template-rows:var(--msg-h,170px) minmax(0,1fr);min-height:0;overflow:hidden}
.log-dialog.style-d .d-side{grid-column:1;grid-row:1 / 3;border-right:1px solid var(--line);background:var(--surface-raised);padding:14px 12px;display:flex;flex-direction:column;gap:16px;overflow:auto;min-height:0}
.d-side-block{display:flex;flex-direction:column;gap:8px;padding-bottom:14px;border-bottom:1px solid var(--line)}
.d-side-block:last-child{border-bottom:0;padding-bottom:0}
.d-side-block>b{font-size:11.5px;font-weight:700;color:var(--ink-muted);letter-spacing:.02em}
.d-side-input{width:100%;height:34px;border-radius:8px;padding:0 10px;border:1px solid var(--line);background:var(--surface);font-size:12px;color:var(--ink)}
.d-side-field{display:flex;flex-direction:column;gap:4px;font-size:11px;color:var(--ink-muted)}
.d-side-field input{width:100%;height:32px;border-radius:8px;padding:0 7px;border:1px solid var(--line);background:var(--surface);font-size:11px;color:var(--ink)}
.d-side-block .chk{font-size:12px;color:var(--ink-soft);gap:7px}
.d-side-meta{gap:7px}
.d-side-meta code{font-family:var(--mono);font-size:10px;line-height:1.5;color:var(--ink-muted);word-break:break-all;background:var(--surface);border:1px solid var(--line);border-radius:7px;padding:6px 7px}
.d-side-busy{display:inline-flex;align-items:center;gap:6px;font-size:11px;color:var(--accent-ink)}
.log-dialog.style-d .rev-pane{grid-column:2;grid-row:1 / 3;min-height:0;border-right:1px solid var(--line);border-bottom:0}
.log-dialog.style-d .rev-head{grid-template-columns:var(--rc-no,58px) var(--rc-author,96px) var(--rc-date,116px) minmax(0,1fr);gap:8px;padding:0 11px;height:36px}
.log-dialog.style-d .rev-head span:nth-child(2){display:none}
.log-dialog.style-d .rev-row{grid-template-columns:var(--rc-no,58px) var(--rc-author,96px) var(--rc-date,116px) minmax(0,1fr);gap:8px;padding:0 11px 0 9px;height:40px}
.log-dialog.style-d .rev-row .rev-act{display:none}
.log-dialog.style-d .rev-no{color:#0f766e}
.log-dialog.style-d .msg-pane{grid-column:3;grid-row:1;min-height:0;max-height:none;padding:16px 19px;font-size:13.5px;line-height:1.72;border-bottom:1px solid var(--line)}
.log-dialog.style-d .paths-pane{grid-column:3;grid-row:2;min-height:0}
.log-dialog.style-d .paths-title{height:36px;padding:0 17px;background:var(--surface-raised)}
.log-dialog.style-d .path-head{grid-template-columns:var(--pc-path,170px) var(--pc-act,78px) var(--pc-copy,120px) minmax(64px,1fr);padding:0 17px;height:29px}
.log-dialog.style-d .path-row{grid-template-columns:var(--pc-path,170px) var(--pc-act,78px) var(--pc-copy,120px) minmax(64px,1fr);padding:4px 17px;min-height:31px}
.log-dialog.style-d .options-line{display:none}
.log-dialog.style-d .b-inline-detail{display:none}
/* 三栏工作台拖动分隔条 */
.d-split{position:absolute;z-index:8;background:transparent;touch-action:none;user-select:none}
.d-split.v{width:9px;top:0;bottom:0;margin-left:-4px;cursor:col-resize}
.d-split.v.side{left:var(--side-w,216px)}
.d-split.v.rev{left:calc(var(--side-w,216px) + var(--rev-w,400px))}
.d-split.h{height:9px;margin-top:-4px;top:var(--msg-h,170px);left:calc(var(--side-w,216px) + var(--rev-w,400px));right:0;cursor:row-resize}
.d-split::after{content:"";position:absolute;border-radius:2px;background:transparent;transition:background .12s ease}
.d-split.v::after{left:3px;top:0;bottom:0;width:3px}
.d-split.h::after{top:3px;left:0;right:0;height:3px}
.d-split:hover::after,.d-split.dragging::after{background:var(--accent)}
.d-split:hover,.d-split.dragging{background:color-mix(in srgb,var(--accent) 10%,transparent)}
/* 表头列宽拖动把手 */
.log-dialog.style-d .rev-head span,.log-dialog.style-d .path-head span{position:relative}
.col-resizer{position:absolute;top:-4px;bottom:-4px;right:-7px;width:12px;cursor:col-resize;z-index:5;touch-action:none;display:block}
.col-resizer::after{content:"";position:absolute;left:5px;top:5px;bottom:5px;width:2px;border-radius:1px;background:transparent;transition:background .12s ease}
.col-resizer:hover::after,.col-resizer.dragging::after{background:var(--accent)}
</style>
