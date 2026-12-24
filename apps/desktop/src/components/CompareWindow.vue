<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import { tr } from "../i18n";
import { kindLabel, type ChangeKind, type CompareResult, type DiffRow } from "../types";

const props = defineProps<{ path: string }>();

const loading = ref(true);
const error = ref("");
const data = ref<CompareResult | null>(null);

const onlyDiff = ref(false);
const ignoreWhitespace = ref(false);
const ignoreCase = ref(false);
const optionsOpen = ref(false);

const scrollEl = ref<HTMLElement | null>(null);
const hLeftBar = ref<HTMLElement | null>(null);
const hRightBar = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewportH = ref(640);
const currentHunk = ref(0);
const expandedFolds = ref<Set<number>>(new Set());
const hScrollLeft = ref(0);
const hScrollRight = ref(0);

const CODE_CHAR_W = 7.6;
const maxCodeChars = computed(() => {
  let left = 0;
  let right = 0;
  for (const row of data.value?.rows ?? []) {
    const l = row.leftText?.length ?? 0;
    const r = row.rightText?.length ?? 0;
    if (l > left) left = l;
    if (r > right) right = r;
  }
  return { left, right };
});
const hContentWidthLeft = computed(() =>
  Math.max(360, Math.ceil(92 + maxCodeChars.value.left * CODE_CHAR_W + 36)),
);
const hContentWidthRight = computed(() =>
  Math.max(360, Math.ceil(92 + maxCodeChars.value.right * CODE_CHAR_W + 36)),
);

function resetHScroll() {
  if (hLeftBar.value) hLeftBar.value.scrollLeft = 0;
  if (hRightBar.value) hRightBar.value.scrollLeft = 0;
  hScrollLeft.value = 0;
  hScrollRight.value = 0;
}

function onHBarScroll(side: "left" | "right", ev: Event) {
  const next = (ev.target as HTMLElement).scrollLeft;
  if (side === "left") hScrollLeft.value = next;
  else hScrollRight.value = next;
}

const ROW_H = 22;
const FOLD_H = 30;

type FoldItem = { type: "fold"; key: string; startRow: number; rows: DiffRow[] };
type RowItem = { type: "row"; key: string; rowIndex: number; row: DiffRow };
type DisplayItem = FoldItem | RowItem;

const hunkCount = computed(() => data.value?.hunks.length ?? 0);
const kindText = computed(() =>
  data.value ? kindLabel(data.value.statusKind as ChangeKind) : "",
);

function fileNameOf(path: string) {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] || path;
}

async function load() {
  loading.value = true;
  error.value = "";
  let loaded: CompareResult | null = null;
  try {
    const res = await api.compareData(
      props.path,
      null,
      ignoreWhitespace.value,
      ignoreCase.value,
    );
    data.value = res;
    loaded = res;
    currentHunk.value = 0;
    expandedFolds.value = new Set();
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
  // 必须先等 loading=false 把正文渲染出来，scrollEl 才存在，才能准确定位到第一处改动。
  await nextTick();
  resetHScroll();
  updateViewport();
  if (loaded && loaded.hunks.length) {
    scrollToRow(loaded.hunks[0].startRow, true);
    scrollEl.value?.focus({ preventScroll: true });
  } else if (scrollEl.value) {
    scrollEl.value.scrollTop = 0;
    scrollTop.value = 0;
  }
}

function buildDisplayItems(): DisplayItem[] {
  const d = data.value;
  if (!d) return [];
  const items: DisplayItem[] = [];
  let i = 0;
  while (i < d.rows.length) {
    const row = d.rows[i];
    if (onlyDiff.value && row.kind === "equal") {
      const start = i;
      const rows: DiffRow[] = [];
      while (i < d.rows.length && d.rows[i].kind === "equal") {
        rows.push(d.rows[i]);
        i += 1;
      }
      const key = `fold-${start}`;
      if (expandedFolds.value.has(start)) {
        rows.forEach((r, k) => {
          items.push({ type: "row", key: `row-${start + k}`, rowIndex: start + k, row: r });
        });
      } else {
        items.push({ type: "fold", key, startRow: start, rows });
      }
    } else {
      items.push({ type: "row", key: `row-${i}`, rowIndex: i, row });
      i += 1;
    }
  }
  return items;
}

const layout = computed(() => {
  const items = buildDisplayItems();
  let top = 0;
  const laidOut = items.map((item) => {
    const height = item.type === "fold" ? FOLD_H : ROW_H;
    const entry = {
      item,
      top,
      height,
      startRow:
        item.type === "fold"
          ? item.startRow
          : item.rowIndex,
    };
    top += height;
    return entry;
  });
  return { items: laidOut, totalHeight: Math.max(top, ROW_H) };
});

const visibleItems = computed(() => {
  const from = scrollTop.value - ROW_H * 6;
  const to = scrollTop.value + viewportH.value + ROW_H * 6;
  return layout.value.items.filter((x) => x.top + x.height >= from && x.top <= to);
});

function updateViewport() {
  if (scrollEl.value) viewportH.value = scrollEl.value.clientHeight || 640;
}

function onScroll() {
  if (!scrollEl.value) return;
  scrollTop.value = scrollEl.value.scrollTop;
  syncCurrentHunk();
}

function syncCurrentHunk() {
  const d = data.value;
  if (!d || !d.hunks.length) return;
  const top = scrollTop.value;
  const first = layout.value.items.find((x) => x.top + x.height > top + 2);
  if (!first) return;
  const ri = first.startRow;
  let idx = 0;
  for (let i = 0; i < d.hunks.length; i++) {
    if (d.hunks[i].startRow <= ri) idx = i;
  }
  currentHunk.value = idx;
}

function scrollToRow(rowIndex: number, center = false) {
  const el = scrollEl.value;
  if (!el) return;
  const found = layout.value.items.find((x) => x.startRow >= rowIndex) ?? layout.value.items[layout.value.items.length - 1];
  if (!found) return;
  const target = center ? found.top - el.clientHeight / 2 + found.height : found.top - 36;
  el.scrollTop = Math.max(0, target);
  scrollTop.value = el.scrollTop;
}

function jumpToHunk(index: number) {
  const d = data.value;
  if (!d || !d.hunks.length) return;
  const next = Math.max(0, Math.min(d.hunks.length - 1, index));
  currentHunk.value = next;
  scrollToRow(d.hunks[next].startRow, false);
}

function jumpHunk(delta: number) {
  const d = data.value;
  if (!d || !d.hunks.length) return;
  const next = (currentHunk.value + delta + d.hunks.length) % d.hunks.length;
  jumpToHunk(next);
}

function expandFold(startRow: number) {
  const next = new Set(expandedFolds.value);
  next.add(startRow);
  expandedFolds.value = next;
}

async function onOnlyDiffChange() {
  await nextTick();
  const d = data.value;
  if (!d) return;
  if (d.hunks.length) {
    scrollToRow(d.hunks[currentHunk.value]?.startRow ?? d.hunks[0].startRow, false);
  } else if (scrollEl.value) {
    scrollEl.value.scrollTop = 0;
    scrollTop.value = 0;
  }
}

async function reloadOptions() {
  optionsOpen.value = false;
  await load();
}

function tickStyle(h: { startRow: number; endRow: number }) {
  const total = Math.max(1, data.value?.rows.length ?? 1);
  const top = (h.startRow / total) * 100;
  const height = Math.max(1.2, ((h.endRow - h.startRow) / total) * 100);
  return { top: `${top}%`, height: `${height}%` };
}

function cellClass(row: DiffRow, side: "left" | "right") {
  const empty =
    side === "left" ? row.kind === "insert" : row.kind === "delete";
  return {
    empty,
    [`cell-${row.kind}`]: true,
  };
}

function markOf(row: DiffRow, side: "left" | "right") {
  if (row.kind === "replace") return "~";
  if (side === "left" && row.kind === "delete") return "−";
  if (side === "right" && row.kind === "insert") return "+";
  return "";
}

function formatSize(n: number | null) {
  if (n == null) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}

function openLocation() {
  void api.openPath(props.path).catch((e) => {
    error.value = String(e);
  });
}

function closeWindow() {
  void api.closeWindow();
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    if (optionsOpen.value) optionsOpen.value = false;
    else closeWindow();
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "w") {
    e.preventDefault();
    closeWindow();
    return;
  }
  if (e.key === "F7") {
    e.preventDefault();
    jumpHunk(e.shiftKey ? -1 : 1);
  }
}

function closeMenus() {
  optionsOpen.value = false;
}

onMounted(() => {
  void load();
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("click", closeMenus);
  window.addEventListener("resize", updateViewport);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("click", closeMenus);
  window.removeEventListener("resize", updateViewport);
});
</script>

<template>
  <div class="compare-window">
    <header class="cw-head">
      <div class="cw-title">
        <img class="cw-icon" src="/icons/diff.png" alt="" />
        <div class="cw-title-text">
          <h1>{{ data?.fileName || fileNameOf(path) }}</h1>
          <div class="cw-path" :title="path">{{ data?.relPath || path }}</div>
        </div>
        <span v-if="data" class="kind-badge" :class="data.statusKind">{{ kindText }}</span>
      </div>
      <div class="cw-actions">
        <button class="cw-btn" :disabled="!hunkCount" @click="jumpHunk(-1)">‹ 上一处</button>
        <span class="cw-count">{{ hunkCount ? `${currentHunk + 1} / ${hunkCount}` : "0 / 0" }}</span>
        <button class="cw-btn" :disabled="!hunkCount" @click="jumpHunk(1)">下一处 ›</button>
        <label class="cw-check">
          <input v-model="onlyDiff" type="checkbox" @change="onOnlyDiffChange" />
          只看差异
        </label>
        <div class="cw-options" @click.stop>
          <button class="cw-btn" type="button" @click="optionsOpen = !optionsOpen">比较选项 ▾</button>
          <div v-if="optionsOpen" class="cw-menu">
            <label><input v-model="ignoreWhitespace" type="checkbox" @change="reloadOptions" />忽略空白</label>
            <label><input v-model="ignoreCase" type="checkbox" @change="reloadOptions" />忽略大小写</label>
          </div>
        </div>
        <button class="cw-btn" type="button" @click="openLocation">打开位置</button>
        <button class="cw-btn primary" type="button" @click="closeWindow">关闭</button>
      </div>
    </header>

    <div v-if="loading" class="cw-state">
      <span class="cw-spinner"></span>正在比较基准版本与工作副本…
    </div>
    <div v-else-if="error" class="cw-state bad">
      <b>读取差异失败</b>
      <pre>{{ error }}</pre>
    </div>
    <template v-else-if="data && data.binary">
      <div class="cw-binary">
        <div class="cw-binary-mark">BIN</div>
        <h2>二进制文件</h2>
        <p>{{ data.binaryNote || "二进制文件无法按文本逐行比较。" }}</p>
        <div class="cw-binary-sides">
          <div>
            <b>{{ data.leftTitle }}</b>
            <span>{{ data.leftSubtitle }}</span>
            <em>{{ formatSize(data.leftSize) }}</em>
          </div>
          <div>
            <b>{{ data.rightTitle }}</b>
            <span>{{ data.rightSubtitle }}</span>
            <em>{{ formatSize(data.rightSize) }}</em>
          </div>
        </div>
        <div class="cw-binary-actions">
          <button class="cw-btn" type="button" @click="openLocation">打开位置</button>
          <button class="cw-btn primary" type="button" @click="closeWindow">关闭</button>
        </div>
      </div>
    </template>
    <template v-else-if="data">
      <div class="cw-pane-head">
        <div class="cw-pane-title">
          <b>{{ data.leftTitle }}</b>
          <span>{{ data.leftSubtitle }}</span>
        </div>
        <div class="cw-pane-title right">
          <b>{{ data.rightTitle }}</b>
          <span>{{ data.rightSubtitle }}</span>
        </div>
      </div>

      <div class="cw-main">
        <div ref="scrollEl" class="cw-scroll" tabindex="-1" @scroll.passive="onScroll">
          <div v-if="!data.rows.length" class="cw-empty">
            没有文本差异（可能只有属性修改或二进制变化）
          </div>
          <div v-else class="cw-canvas" :style="{ height: `${layout.totalHeight}px` }">
            <template v-for="entry in visibleItems" :key="entry.item.key">
              <div
                v-if="entry.item.type === 'fold'"
                class="cw-fold"
                :style="{ top: `${entry.top}px`, height: `${entry.height}px` }"
              >
                <span>⋯ 省略 {{ entry.item.rows.length }} 行相同内容</span>
                <button type="button" @click="expandFold(entry.item.startRow)">展开</button>
              </div>
              <div
                v-else
                class="cw-row"
                :class="`row-${entry.item.row.kind}`"
                :style="{ top: `${entry.top}px`, height: `${entry.height}px` }"
              >
                <div class="cw-cell left" :class="cellClass(entry.item.row, 'left')">
                  <span class="cw-ln">{{ entry.item.row.leftNo ?? "" }}</span>
                  <span class="cw-mark">{{ markOf(entry.item.row, "left") }}</span>
                  <span class="cw-code" :style="{ transform: `translateX(-${hScrollLeft}px)` }">
                    <template v-if="entry.item.row.leftSegments">
                      <span
                        v-for="(seg, si) in entry.item.row.leftSegments"
                        :key="si"
                        :class="{ chg: seg.changed }"
                      >{{ seg.text }}</span>
                    </template>
                    <template v-else>{{ entry.item.row.leftText }}</template>
                  </span>
                </div>
                <div class="cw-cell right" :class="cellClass(entry.item.row, 'right')">
                  <span class="cw-ln">{{ entry.item.row.rightNo ?? "" }}</span>
                  <span class="cw-mark">{{ markOf(entry.item.row, "right") }}</span>
                  <span class="cw-code" :style="{ transform: `translateX(-${hScrollRight}px)` }">
                    <template v-if="entry.item.row.rightSegments">
                      <span
                        v-for="(seg, si) in entry.item.row.rightSegments"
                        :key="si"
                        :class="{ chg: seg.changed }"
                      >{{ seg.text }}</span>
                    </template>
                    <template v-else>{{ entry.item.row.rightText }}</template>
                  </span>
                </div>
              </div>
            </template>
          </div>
        </div>
        <div v-if="data.hunks.length" class="cw-minimap" aria-label="差异总览">
          <button
            v-for="(h, i) in data.hunks"
            :key="h.id"
            type="button"
            class="cw-tick"
            :class="[h.kind, { active: i === currentHunk }]"
            :style="tickStyle(h)"
            :title="`差异 ${i + 1} / ${data.hunks.length}`"
            @click.stop="jumpToHunk(i)"
          ></button>
        </div>
      </div>

      <div class="cw-hbars" aria-label="左右独立横向滚动条">
        <div
          ref="hLeftBar"
          class="cw-hbar"
          title="左侧（基准版本）横向拖动"
          @scroll.passive="onHBarScroll('left', $event)"
        >
          <div class="cw-hbar-inner" :style="{ width: `${hContentWidthLeft}px` }"></div>
        </div>
        <div
          ref="hRightBar"
          class="cw-hbar"
          title="右侧（工作副本）横向拖动"
          @scroll.passive="onHBarScroll('right', $event)"
        >
          <div class="cw-hbar-inner" :style="{ width: `${hContentWidthRight}px` }"></div>
        </div>
      </div>

      <footer class="cw-foot">
        <span v-if="data.hunks.length">
          共 {{ data.stats.hunks }} 处差异 · 修改 {{ data.stats.modifies }} 新增 {{ data.stats.inserts }} 删除 {{ data.stats.deletes }}
        </span>
        <span v-else>没有文本差异</span>
        <span v-if="data.notice" class="cw-notice">{{ data.notice }}</span>
        <span class="cw-spacer"></span>
        <span>{{ data.encoding }} · {{ data.eol }}</span>
        <span class="cw-hint">F7 下一处 · Shift+F7 上一处</span>
      </footer>
    </template>
  </div>
</template>

<style scoped>
.compare-window{
  height:100vh;display:flex;flex-direction:column;background:var(--surface);color:var(--ink);
  font-family:var(--sans, system-ui, "Segoe UI", "Microsoft YaHei", sans-serif);
  --cw-mod:#eaf2ff;--cw-mod-token:#bfdbfe;
  --cw-add:#e8f7ee;--cw-add-token:#bbf7d0;
  --cw-del:#feecec;--cw-del-token:#fecaca;
  --cw-empty:repeating-linear-gradient(45deg,#f5f4ef,#f5f4ef 4px,#ecebe4 4px,#ecebe4 8px);
  --cw-mod-ink:#1d4ed8;--cw-del-ink:#991b1b;
}
:global(body[data-theme="dark"]) .compare-window{
  --cw-mod:#16263f;--cw-mod-token:#1e3a8a;
  --cw-add:#102a1b;--cw-add-token:#166534;
  --cw-del:#331417;--cw-del-token:#7f1d1d;
  --cw-empty:repeating-linear-gradient(45deg,#1c211d,#1c211d 4px,#232a25 4px,#232a25 8px);
  --cw-mod-ink:#93c5fd;--cw-del-ink:#fca5a5;
}
.cw-head{display:flex;align-items:center;justify-content:space-between;gap:14px;padding:12px 18px;border-bottom:1px solid var(--line-strong);background:var(--surface-raised);flex:none;flex-wrap:wrap}
.cw-title{display:flex;align-items:center;gap:10px;min-width:0}
.cw-icon{width:24px;height:24px;object-fit:contain;flex:none}
.cw-title-text{min-width:0}
.cw-title h1{font-size:20px;line-height:1.15;margin:0;font-family:var(--display, Georgia, serif)}
.cw-path{font-family:var(--mono);font-size:11.5px;color:var(--ink-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:48vw}
.kind-badge{font-size:11.5px;font-weight:700;padding:2px 8px;border:1px solid currentColor;border-radius:2px;white-space:nowrap}
.kind-badge.modified{color:#2563eb}.kind-badge.added{color:#15803d}.kind-badge.deleted{color:#991b1b}.kind-badge.missing{color:#9f1239}.kind-badge.replaced{color:#0ea5e9}.kind-badge.unversioned{color:#475569}
.cw-actions{display:flex;align-items:center;gap:6px;flex-wrap:wrap}
.cw-btn{height:28px;padding:0 9px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:12px;cursor:pointer;white-space:nowrap}
.cw-btn:hover:not(:disabled){border-color:var(--accent-line);color:var(--ink)}
.cw-btn:disabled{opacity:.4;cursor:not-allowed}
.cw-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.cw-count{font-family:var(--mono);font-size:12px;color:var(--ink-soft);min-width:44px;text-align:center}
.cw-check{display:flex;align-items:center;gap:5px;font-size:12px;color:var(--ink-soft);cursor:pointer;white-space:nowrap}
.cw-check input{accent-color:var(--accent);width:14px;height:14px}
.cw-options{position:relative}
.cw-menu{position:absolute;right:0;top:32px;z-index:30;min-width:136px;background:var(--surface);border:1px solid var(--line-strong);box-shadow:0 10px 26px rgba(0,0,0,.16);padding:6px;display:flex;flex-direction:column;gap:5px}
.cw-menu label{display:flex;align-items:center;gap:6px;font-size:12px;color:var(--ink);cursor:pointer;white-space:nowrap}
.cw-state{flex:1;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;color:var(--ink-soft);font-size:14px;padding:30px}
.cw-state.bad{align-items:flex-start;color:var(--danger-ink)}
.cw-state pre{white-space:pre-wrap;font-family:var(--mono);font-size:12px;margin:0;background:var(--danger-bg);padding:10px;width:100%}
.cw-spinner{width:20px;height:20px;border:2px solid var(--line-strong);border-top-color:var(--accent);border-radius:50%;animation:cwspin .8s linear infinite}
@keyframes cwspin{to{transform:rotate(360deg)}}
.cw-pane-head{display:grid;grid-template-columns:1fr 1fr;border-bottom:1px solid var(--line);background:var(--surface-sunken);flex:none}
.cw-pane-title{display:flex;align-items:baseline;gap:8px;padding:7px 16px;font-size:12.5px;border-right:1px solid var(--line);min-width:0}
.cw-pane-title.right{border-right:0}
.cw-pane-title b{color:var(--ink);font-weight:700}
.cw-pane-title span{color:var(--ink-muted);font-family:var(--mono);font-size:11.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.cw-main{flex:1;display:flex;min-height:0}
.cw-scroll{flex:1;overflow:auto;min-width:0;position:relative;background:var(--surface)}
.cw-canvas{position:relative;min-width:100%}
.cw-empty{padding:40px 20px;color:var(--ink-muted);font-size:13px;text-align:center}
.cw-row{position:absolute;left:0;right:0;display:grid;grid-template-columns:1fr 1fr;font-family:var(--mono);font-size:12.5px;line-height:22px}
.cw-cell{display:flex;align-items:center;min-width:0;padding-right:10px;border-right:1px solid var(--line)}
.cw-cell.right{border-right:0;padding-left:2px}
.cw-ln{width:46px;flex:none;text-align:right;padding-right:8px;color:var(--ink-muted);font-size:11px;user-select:none}
.cw-mark{width:18px;flex:none;text-align:center;font-weight:700;color:var(--ink-muted)}
.cw-code{flex:1;min-width:0;white-space:pre;overflow:hidden;text-overflow:ellipsis}
.cw-code .chg{border-radius:2px;padding:1px 0}
.cw-cell.empty{background:var(--cw-empty)}
.cw-cell.empty .cw-ln{visibility:hidden}
.cw-cell.cell-replace{background:var(--cw-mod)}
.cw-cell.cell-replace .cw-mark{color:var(--cw-mod-ink)}
.cw-cell.cell-replace .chg{background:var(--cw-mod-token)}
.cw-cell.cell-insert{background:var(--cw-add)}
.cw-cell.cell-insert .cw-mark{color:#15803d}
.cw-cell.cell-delete{background:var(--cw-del)}
.cw-cell.cell-delete .cw-mark{color:var(--cw-del-ink)}
.cw-fold{position:absolute;left:0;right:0;display:flex;align-items:center;justify-content:center;gap:10px;background:var(--surface-sunken);border-top:1px dashed var(--line);border-bottom:1px dashed var(--line);font-size:11.5px;color:var(--ink-muted)}
.cw-fold button{border:0;background:transparent;color:var(--accent-ink);font-size:11.5px;font-weight:600;cursor:pointer;padding:0}
.cw-fold button:hover{text-decoration:underline}
.cw-minimap{width:18px;flex:none;position:relative;background:var(--surface-sunken);border-left:1px solid var(--line);margin:4px 4px 4px 0;border-radius:2px;overflow:hidden}
.cw-tick{position:absolute;left:3px;right:3px;border:0;padding:0;min-height:3px;cursor:pointer;border-radius:1px;background:#2563eb;opacity:.75}
.cw-tick.insert{background:#15803d}.cw-tick.delete{background:#991b1b}.cw-tick.mixed{background:#b45309}
.cw-tick.active{outline:2px solid var(--accent);outline-offset:0;opacity:1;left:2px;right:2px}
.cw-foot{display:flex;align-items:center;gap:10px;padding:7px 16px;border-top:1px solid var(--line);background:var(--surface-raised);font-size:11.5px;color:var(--ink-soft);flex:none;min-height:32px;flex-wrap:wrap}
.cw-notice{color:#b45309;max-width:44vw;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.cw-spacer{flex:1}
.cw-hint{color:var(--ink-muted)}
.cw-binary{flex:1;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;padding:30px;text-align:center}
.cw-binary-mark{font-family:var(--mono);font-size:12px;letter-spacing:.18em;color:var(--accent-ink);border:1px solid var(--accent-line);padding:4px 10px;font-weight:700}
.cw-binary h2{font-size:20px;margin:0;font-family:var(--display,Georgia,serif)}
.cw-binary p{color:var(--ink-soft);font-size:13px;margin:0}
.cw-binary-sides{display:grid;grid-template-columns:1fr 1fr;gap:1px;border:1px solid var(--line);background:var(--line);max-width:620px;width:100%;margin-top:8px}
.cw-binary-sides>div{background:var(--surface);display:flex;flex-direction:column;gap:4px;padding:12px 16px;text-align:left}
.cw-binary-sides b{font-size:13px}.cw-binary-sides span{font-size:11.5px;color:var(--ink-muted)}.cw-binary-sides em{font-style:normal;font-family:var(--mono);font-size:12px;color:var(--ink-soft)}
.cw-binary-actions{display:flex;gap:8px;margin-top:10px}

/* Graphite & Cobalt modern diff window */
.compare-window{background:var(--bg-app);color:var(--ink);font-family:var(--ui);--cw-empty:repeating-linear-gradient(45deg,var(--surface-sunken),var(--surface-sunken) 4px,var(--surface-raised) 4px,var(--surface-raised) 8px);--cw-mod:#eaf2ff;--cw-add:#e8f7ee;--cw-del:#feecec;--cw-mod-token:#bfdbfe;--cw-add-token:#bbf7d0;--cw-del-token:#fecaca;--cw-mod-ink:#1d4ed8;--cw-del-ink:#991b1b}
:global(body[data-theme="dark"]) .compare-window{--cw-mod:#16263f;--cw-add:#102a1b;--cw-del:#331417;--cw-mod-token:#1e3a8a;--cw-add-token:#166534;--cw-del-token:#7f1d1d;--cw-mod-ink:#93c5fd;--cw-del-ink:#fca5a5;--cw-empty:repeating-linear-gradient(45deg,#111821,#111821 4px,#17212c 4px,#17212c 8px)}
.cw-head{padding:14px 20px;gap:12px;background:var(--surface);border-bottom:1px solid var(--line)}
.cw-title{gap:11px}
.cw-icon{width:22px;height:22px;border-radius:5px}
.cw-title h1{font-family:var(--ui);font-size:18px;font-weight:750;letter-spacing:-.01em;color:var(--ink)}
.cw-path{font-size:11.5px;color:var(--ink-muted);max-width:42vw}
.kind-badge{font-size:11px;font-weight:650;padding:3px 9px;border-radius:999px;border-color:transparent;background:var(--surface-sunken)}
.kind-badge.modified{color:#1d4ed8;background:#dbeafe}.kind-badge.added{color:#15803d;background:#dcfce7}.kind-badge.deleted{color:#b91c1c;background:#fee2e2}.kind-badge.missing{color:#9f1239;background:#ffe4e6}.kind-badge.replaced{color:#0369a1;background:#e0f2fe}.kind-badge.unversioned{color:#475569;background:#f1f5f9}
.cw-actions{gap:7px}
.cw-btn{height:32px;padding:0 11px;border-radius:8px;border-color:var(--line);background:var(--surface);font-size:12.5px;font-weight:500;color:var(--ink-soft)}
.cw-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.cw-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.cw-btn.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.cw-count{font-size:12px;min-width:48px;color:var(--ink-muted)}
.cw-check{font-size:12.5px;gap:6px;color:var(--ink-soft)}
.cw-menu{top:37px;border-radius:10px;border-color:var(--line);box-shadow:var(--shadow-pop);padding:8px;min-width:150px}
.cw-menu label{font-size:12.5px;gap:8px;padding:3px 2px}
.cw-pane-head{background:var(--surface-raised);border-bottom-color:var(--line)}
.cw-pane-title{padding:9px 18px;font-size:12.5px;border-right-color:var(--line)}
.cw-pane-title b{font-weight:650}
.cw-pane-title span{font-size:11px;color:var(--ink-muted)}
.cw-main{background:var(--surface)}
.cw-scroll{background:var(--surface)}
.cw-row{font-size:12.5px;line-height:23px}
.cw-ln{width:50px;font-size:11px;padding-right:10px;color:var(--ink-faint)}
.cw-mark{width:20px}
.cw-cell{padding-right:12px;border-right-color:var(--line)}
.cw-minimap{border-radius:4px;margin:8px 8px 8px 0;border-left-color:var(--line);width:16px}
.cw-tick{border-radius:2px}
.cw-foot{padding:9px 18px;min-height:36px;background:var(--surface-raised);border-top-color:var(--line);font-size:11.5px;color:var(--ink-muted);gap:12px}
.cw-hint{color:var(--ink-faint)}
.cw-state{font-size:13px;color:var(--ink-muted)}
.cw-state pre{border-radius:9px;padding:12px}
.cw-fold{font-size:12px;color:var(--ink-muted);background:var(--surface-sunken);border-color:var(--line)}
.cw-binary-mark{border-radius:999px;padding:5px 12px;font-size:11px;background:var(--accent-soft)}
.cw-binary h2{font-family:var(--ui);font-size:21px;font-weight:750}
.cw-binary-sides{border-radius:12px;overflow:hidden;border-color:var(--line)}
.cw-binary-sides>div{padding:14px 18px;gap:5px}
.cw-binary-sides b{font-size:13px}
.cw-binary-actions .cw-btn{height:34px}

/* 改动区域统一橙色标注 */
.compare-window{
  --cw-mod:#fff3e6;--cw-add:#ffedd5;--cw-del:#ffe4d1;
  --cw-mod-token:#fdba74;--cw-add-token:#fdba74;--cw-del-token:#fb923c;
  --cw-mod-ink:#c2410c;--cw-del-ink:#9a3412;
}
:global(body[data-theme="dark"]) .compare-window{
  --cw-mod:#3a2412;--cw-add:#33200f;--cw-del:#3d1f14;
  --cw-mod-token:#9a3412;--cw-add-token:#c2410c;--cw-del-token:#ea580c;
  --cw-mod-ink:#fdba74;--cw-del-ink:#fdba74;
}
.cw-cell.cell-replace,.cw-cell.cell-insert,.cw-cell.cell-delete{background:var(--cw-mod)}
.cw-cell.cell-insert{background:var(--cw-add)}
.cw-cell.cell-delete{background:var(--cw-del)}
.cw-cell.cell-replace .cw-mark,.cw-cell.cell-insert .cw-mark,.cw-cell.cell-delete .cw-mark{color:#c2410c;font-weight:750}
.cw-cell.cell-insert .cw-mark{color:#9a3412}
.cw-cell.cell-delete .cw-mark{color:#9a3412}
.cw-code .chg{background:var(--cw-mod-token);color:#7c2d12;border-radius:2px;padding:1px 0}
:global(body[data-theme="dark"]) .cw-code .chg{color:#ffedd5}
.cw-tick{background:#f97316}
.cw-tick.insert{background:#fb923c}
.cw-tick.delete{background:#ea580c}
.cw-tick.mixed{background:#d97706}
.cw-tick.active{outline-color:#f97316}

/* 左右两侧独立横向滚动条；代码区按各自 scrollLeft 平移 */
.cw-cell{overflow:hidden}
.cw-code{flex:1;min-width:0;overflow:visible;text-overflow:clip;white-space:pre;will-change:transform}
.cw-scroll:focus{outline:none}
.cw-hbars{
  display:grid;grid-template-columns:1fr 1fr;flex:none;
  padding-right:26px;background:var(--surface-raised);
  border-top:1px solid var(--line);
}
.cw-hbar{
  height:16px;overflow-x:scroll;overflow-y:hidden;white-space:nowrap;
  scrollbar-width:auto;
}
.cw-hbar + .cw-hbar{border-left:1px solid var(--line)}
.cw-hbar-inner{height:1px}
.cw-hbar::-webkit-scrollbar{height:12px}
.cw-hbar::-webkit-scrollbar-track{background:var(--surface-sunken)}
.cw-hbar::-webkit-scrollbar-thumb{background:#f97316;border-radius:999px;border:3px solid var(--surface-sunken);min-width:24px}
.cw-hbar::-webkit-scrollbar-thumb:hover{background:#ea580c}
</style>