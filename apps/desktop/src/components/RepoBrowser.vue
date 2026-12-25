<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { api } from "../api";
import type { RepoEntry } from "../types";

interface TreeNode {
  name: string;
  url: string;
  expanded: boolean;
  loaded: boolean;
  loading: boolean;
  children: TreeNode[];
}

const props = defineProps<{
  startUrl: string;
  repoRoot: string;
  standalone?: boolean;
  /** 传入后底部显示确认按钮（例如“检出此路径…”），点击时把当前目录 URL 通过 pick 事件抛出。 */
  pickLabel?: string;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "pick", url: string): void;
}>();

const currentUrl = ref("");
const urlInput = ref("");
const entries = ref<RepoEntry[]>([]);
const loading = ref(false);
const error = ref("");
const selectedName = ref<string | null>(null);
const copied = ref(false);
const treeRoot = ref<TreeNode | null>(null);

function trimSlash(url: string) {
  return url.trim().replace(/\/+$/, "");
}

function decodeSeg(seg: string) {
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

function joinUrl(base: string, name: string) {
  return `${trimSlash(base)}/${encodeURIComponent(name)}`;
}

function parentUrl(url: string) {
  const clean = trimSlash(url);
  const idx = clean.lastIndexOf("/");
  if (idx <= 0) return clean;
  return clean.slice(0, idx);
}

function repoNameFromUrl(url: string) {
  const clean = trimSlash(url);
  const seg = clean.slice(clean.lastIndexOf("/") + 1);
  return decodeSeg(seg) || clean;
}

const rootUrl = computed(() => trimSlash(props.repoRoot || props.startUrl));

const canUp = computed(() => {
  const cur = trimSlash(currentUrl.value).toLowerCase();
  const root = rootUrl.value.toLowerCase();
  return Boolean(cur && cur !== root && (cur.startsWith(root + "/") || !root));
});

const breadcrumbs = computed(() => {
  const root = rootUrl.value;
  const cur = trimSlash(currentUrl.value);
  if (!root || !cur) return [];
  if (cur.toLowerCase() === root.toLowerCase()) {
    return [{ name: repoNameFromUrl(root), url: root }];
  }
  const lowerCur = cur.toLowerCase();
  const lowerRoot = root.toLowerCase();
  if (!lowerCur.startsWith(lowerRoot + "/")) {
    return [{ name: cur, url: cur }];
  }
  const rest = cur.slice(root.length).split("/").filter(Boolean);
  const crumbs: { name: string; url: string }[] = [{ name: repoNameFromUrl(root), url: root }];
  let acc = root;
  for (const seg of rest) {
    acc = `${acc}/${seg}`;
    crumbs.push({ name: decodeSeg(seg), url: acc });
  }
  return crumbs;
});

const selectedEntry = computed(
  () => entries.value.find((e) => e.name === selectedName.value) || null,
);

function flattenTree(node: TreeNode, depth = 0, out: { node: TreeNode; depth: number }[] = []) {
  out.push({ node, depth });
  if (node.expanded) {
    for (const child of node.children) flattenTree(child, depth + 1, out);
  }
  return out;
}

const visibleTree = computed(() => (treeRoot.value ? flattenTree(treeRoot.value) : []));

function formatDate(raw: string | null) {
  if (!raw) return "—";
  const d = new Date(raw);
  if (Number.isNaN(d.getTime())) return raw;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function formatSize(size: number | null) {
  if (size === null || size === undefined) return "—";
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`;
  return `${(size / 1024 / 1024).toFixed(2)} MB`;
}

async function loadDir(url: string, allowFileRedirect = true): Promise<void> {
  const target = trimSlash(url);
  if (!target) return;
  loading.value = true;
  error.value = "";
  selectedName.value = null;
  copied.value = false;
  try {
    const list = await api.repoList(target);
    // 如果传入的是文件 URL，svn list 只会返回它自己；自动回到所在目录。
    if (allowFileRedirect) {
      const lastSeg = decodeSeg(target.slice(target.lastIndexOf("/") + 1));
      if (
        list.length === 1 &&
        list[0].kind !== "dir" &&
        list[0].name.toLowerCase() === lastSeg.toLowerCase()
      ) {
        const parent = parentUrl(target);
        if (parent && parent.toLowerCase() !== target.toLowerCase()) {
          await loadDir(parent, false);
          return;
        }
      }
    }
    currentUrl.value = target;
    urlInput.value = target;
    entries.value = list;
    void expandTreeTo(target);
  } catch (e) {
    error.value = String(e);
    entries.value = [];
  } finally {
    loading.value = false;
  }
}

async function refresh() {
  await loadDir(currentUrl.value || props.startUrl);
}

function goRoot() {
  void loadDir(rootUrl.value);
}

function goUp() {
  if (!canUp.value) return;
  void loadDir(parentUrl(currentUrl.value));
}

async function enterEntry(entry: RepoEntry) {
  selectedName.value = entry.name;
  if (entry.kind === "dir") {
    await loadDir(joinUrl(currentUrl.value, entry.name));
  }
}

function makeNode(name: string, url: string): TreeNode {
  return { name, url, expanded: false, loaded: false, loading: false, children: [] };
}

async function ensureChildren(node: TreeNode) {
  if (node.loaded || node.loading) return;
  node.loading = true;
  try {
    const list = await api.repoList(node.url);
    node.children = list
      .filter((e) => e.kind === "dir")
      .map((e) => makeNode(e.name, joinUrl(node.url, e.name)));
    node.loaded = true;
  } catch {
    node.children = [];
  } finally {
    node.loading = false;
  }
}

async function toggleNode(node: TreeNode) {
  node.expanded = !node.expanded;
  if (node.expanded) await ensureChildren(node);
}

async function clickNode(node: TreeNode) {
  node.expanded = true;
  await ensureChildren(node);
  await loadDir(node.url);
}

async function expandTreeTo(url: string) {
  const root = treeRoot.value;
  if (!root) return;
  const target = trimSlash(url);
  const base = trimSlash(root.url);
  if (!target.toLowerCase().startsWith(base.toLowerCase())) return;
  const rest = target
    .slice(base.length)
    .split("/")
    .filter(Boolean)
    .map(decodeSeg);
  let node: TreeNode = root;
  node.expanded = true;
  await ensureChildren(node);
  for (const seg of rest) {
    const child = node.children.find((c) => c.name.toLowerCase() === seg.toLowerCase());
    if (!child) break;
    child.expanded = true;
    await ensureChildren(child);
    node = child;
  }
}

async function copySelectedUrl() {
  const entry = selectedEntry.value;
  if (!entry) return;
  const url = entry.kind === "dir" ? joinUrl(currentUrl.value, entry.name) : joinUrl(currentUrl.value, entry.name);
  try {
    await navigator.clipboard.writeText(url);
    copied.value = true;
    window.setTimeout(() => {
      copied.value = false;
    }, 1600);
  } catch {
    copied.value = false;
  }
}

onMounted(async () => {
  const root = makeNode(repoNameFromUrl(rootUrl.value), rootUrl.value);
  treeRoot.value = root;
  await loadDir(props.startUrl || rootUrl.value);
});
</script>

<template>
  <div class="modal-mask repo-mask" :class="{ standalone }" @mousedown.self="emit('close')">
    <section class="repo-modal">
      <header class="repo-head">
        <div>
          <span class="repo-kicker">REPOSITORY BROWSER</span>
          <h2>仓库浏览</h2>
        </div>
        <button class="icon-btn" title="关闭" @click="emit('close')">✕</button>
      </header>

      <div class="repo-toolbar">
        <div class="repo-nav">
          <button class="tool-btn" :disabled="!canUp" title="上一级" @click="goUp">↑</button>
          <button class="tool-btn" title="仓库根" @click="goRoot">⌂</button>
        </div>
        <input
          v-model="urlInput"
          class="repo-url mono"
          spellcheck="false"
          placeholder="仓库 URL"
          @keydown.enter="loadDir(urlInput)"
        />
        <button class="tool-btn" @click="loadDir(urlInput)">转到</button>
        <button class="tool-btn" :disabled="loading" @click="refresh">↻ 刷新</button>
      </div>

      <div class="repo-crumbs">
        <template v-for="(b, i) in breadcrumbs" :key="b.url">
          <span v-if="i" class="crumb-sep">/</span>
          <button class="crumb-btn" :class="{ current: i === breadcrumbs.length - 1 }" @click="loadDir(b.url)">
            {{ b.name }}
          </button>
        </template>
      </div>

      <div class="repo-body">
        <aside class="repo-tree">
          <div class="pane-label">目录</div>
          <div class="tree-scroll">
            <div
              v-for="item in visibleTree"
              :key="item.node.url"
              class="tree-row"
              :class="{ active: trimSlash(currentUrl).toLowerCase() === trimSlash(item.node.url).toLowerCase() }"
              :style="{ paddingLeft: `${10 + item.depth * 16}px` }"
              @click="clickNode(item.node)"
            >
              <button class="caret" @click.stop="toggleNode(item.node)">
                {{ item.node.loading ? "…" : item.node.expanded ? "▾" : "▸" }}
              </button>
              <span class="folder-ico">▣</span>
              <span class="node-name">{{ item.node.name }}</span>
            </div>
          </div>
        </aside>

        <section class="repo-list">
          <div class="list-head">
            <span>名称</span>
            <span>类型</span>
            <span>版本</span>
            <span>作者</span>
            <span>修改时间</span>
            <span class="num">大小</span>
          </div>

          <div v-if="loading" class="repo-state">正在读取仓库目录…</div>
          <div v-else-if="error" class="repo-state error">
            <span>{{ error }}</span>
            <button class="tool-btn" @click="refresh">重试</button>
          </div>
          <div v-else-if="!entries.length" class="repo-state">空目录</div>
          <div v-else class="repo-rows">
            <div
              v-for="e in entries"
              :key="`${e.kind}:${e.name}`"
              class="repo-row"
              :class="{ active: selectedName === e.name }"
              @click="selectedName = e.name"
              @dblclick="enterEntry(e)"
            >
              <span class="entry-name">
                <i class="entry-ico" :class="e.kind">{{ e.kind === "dir" ? "▣" : "▤" }}</i>
                <span class="entry-text">{{ e.name }}</span>
              </span>
              <span class="muted">{{ e.kind === "dir" ? "目录" : "文件" }}</span>
              <span class="mono">{{ e.revision ? `r${e.revision}` : "—" }}</span>
              <span class="ellipsis muted">{{ e.author || "—" }}</span>
              <span class="mono muted">{{ formatDate(e.date) }}</span>
              <span class="mono num muted">{{ e.kind === "dir" ? "—" : formatSize(e.size) }}</span>
            </div>
          </div>
        </section>
      </div>

      <footer class="repo-foot">
        <span class="mono ellipsis">{{ currentUrl }}</span>
        <span class="foot-right">
          <span>{{ entries.length }} 项</span>
          <button v-if="selectedEntry" class="link" @click="copySelectedUrl">
            {{ copied ? "已复制 URL" : "复制选中 URL" }}
          </button>
          <button v-if="pickLabel" class="pick-btn" :disabled="!currentUrl" @click="emit('pick', currentUrl)">
            {{ pickLabel }}
          </button>
        </span>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.modal-mask{position:fixed;inset:0;background:rgba(12,18,15,.55);display:grid;place-items:center;z-index:80;padding:22px}
.repo-mask{z-index:80}
.repo-modal{width:1160px;max-width:94vw;height:760px;max-height:92vh;display:flex;flex-direction:column;background:var(--surface);border:1px solid var(--line-strong);box-shadow:var(--shadow-pop)}
.modal-mask.standalone{position:static;inset:auto;background:transparent;padding:0;display:block;height:100vh}
.modal-mask.standalone .repo-modal{width:100%;max-width:none;height:100vh;max-height:none;border:0;box-shadow:none}
.repo-head{display:flex;align-items:flex-start;justify-content:space-between;padding:16px 20px 12px;border-bottom:1px solid var(--line)}
.repo-kicker{font-size:10px;letter-spacing:.15em;color:var(--accent-ink);font-weight:700}
.repo-head h2{font-family:var(--display);font-size:24px;letter-spacing:-.03em;margin-top:2px}
.repo-toolbar{display:flex;align-items:center;gap:8px;padding:10px 16px;border-bottom:1px solid var(--line);background:var(--surface-raised)}
.repo-nav{display:flex;gap:4px}
.tool-btn{height:28px;padding:0 10px;border:1px solid var(--line-strong);background:var(--surface);color:var(--ink-soft);font-size:11.5px;font-weight:600;cursor:pointer;white-space:nowrap}
.tool-btn:hover:not(:disabled){border-color:var(--accent-line);color:var(--accent-ink)}
.tool-btn:disabled{opacity:.45;cursor:default}
.repo-url{flex:1;min-width:120px;height:28px;border:1px solid var(--line-strong);background:var(--surface);padding:0 9px;font-size:11.5px;color:var(--ink);outline:none}
.repo-url:focus{border-color:var(--accent-line)}
.repo-crumbs{display:flex;align-items:center;gap:2px;padding:7px 18px;border-bottom:1px solid var(--line);font-size:11.5px;flex-wrap:wrap}
.crumb-sep{color:var(--ink-muted);padding:0 2px}
.crumb-btn{border:0;background:transparent;color:var(--ink-muted);padding:2px 5px;cursor:pointer;font-size:11.5px}
.crumb-btn:hover{color:var(--accent-ink)}
.crumb-btn.current{color:var(--ink);font-weight:700}
.repo-body{flex:1;min-height:0;display:grid;grid-template-columns:250px 1fr}
.repo-tree{border-right:1px solid var(--line);display:flex;flex-direction:column;min-height:0;background:var(--surface)}
.pane-label{padding:9px 12px;font-size:10px;letter-spacing:.12em;font-weight:700;color:var(--ink-muted);border-bottom:1px solid var(--line);text-transform:uppercase}
.tree-scroll{overflow:auto;padding:6px 0;flex:1}
.tree-row{display:flex;align-items:center;gap:5px;height:27px;padding-right:8px;font-size:11.5px;color:var(--ink-soft);cursor:pointer;white-space:nowrap}
.tree-row:hover{background:var(--surface-raised)}
.tree-row.active{background:var(--accent-soft);color:var(--accent-ink);font-weight:700}
.caret{width:16px;height:20px;border:0;background:transparent;color:var(--ink-muted);font-size:10px;cursor:pointer;flex:none;padding:0}
.folder-ico{color:var(--accent);font-size:11px;flex:none}
.node-name{overflow:hidden;text-overflow:ellipsis}
.repo-list{display:flex;flex-direction:column;min-width:0;min-height:0}
.list-head,.repo-row{display:grid;grid-template-columns:minmax(200px,2.4fr) 66px 74px minmax(80px,1fr) 132px 82px;gap:10px;align-items:center;padding:0 14px}
.list-head{height:32px;border-bottom:1px solid var(--line);font-size:10.5px;font-weight:700;color:var(--ink-muted);background:var(--surface-raised);flex:none}
.repo-rows{overflow:auto;flex:1}
.repo-row{height:31px;border-bottom:1px solid var(--line);font-size:11.5px;color:var(--ink-soft);cursor:default}
.repo-row:hover{background:var(--surface-raised)}
.repo-row.active{background:var(--accent-soft)}
.entry-name{display:flex;align-items:center;gap:7px;min-width:0}
.entry-ico{width:18px;height:18px;display:grid;place-items:center;font-style:normal;font-size:11px;border:1px solid var(--line-strong);background:var(--surface);flex:none}
.entry-ico.dir{color:var(--accent);border-color:var(--accent-line);background:var(--accent-soft)}
.entry-text{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--ink)}
.repo-state{flex:1;display:grid;place-items:center;gap:10px;color:var(--ink-muted);font-size:12px;padding:30px;text-align:center}
.repo-state.error{color:var(--danger)}
.muted{color:var(--ink-muted)}
.num{text-align:right}
.ellipsis{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.repo-foot{height:38px;flex:none;display:flex;align-items:center;justify-content:space-between;gap:14px;padding:0 16px;border-top:1px solid var(--line);background:var(--surface-raised);font-size:11px;color:var(--ink-muted)}
.foot-right{display:flex;align-items:center;gap:10px;white-space:nowrap}
.link{border:0;background:transparent;color:var(--accent-ink);font-size:11px;font-weight:600;cursor:pointer;padding:0}

/* Graphite & Cobalt modern repository browser */
.modal-mask{background:rgba(15,23,42,.45);backdrop-filter:blur(3px);padding:20px}
.repo-modal{border-radius:14px;border-color:var(--line);background:var(--surface);box-shadow:var(--shadow-pop);color:var(--ink)}
.repo-head{align-items:center;padding:16px 20px;border-bottom-color:var(--line)}
.repo-kicker{font-size:9.5px;letter-spacing:.14em;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:2px 7px;border-radius:999px;font-weight:750}
.repo-head h2{font-family:var(--ui);font-size:19px;font-weight:750;letter-spacing:-.01em;margin-top:6px}
.repo-head .icon-btn{width:32px;height:32px;border-radius:8px;border:0;background:transparent;color:var(--ink-muted);font-size:14px}
.repo-head .icon-btn:hover{background:var(--surface-sunken);color:var(--ink)}
.repo-toolbar{gap:8px;padding:10px 16px;background:var(--surface-raised);border-bottom-color:var(--line)}
.tool-btn{height:32px;padding:0 11px;border-radius:8px;border-color:var(--line);background:var(--surface);color:var(--ink-soft);font-size:12px;font-weight:500;transition:all .14s ease}
.tool-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface);color:var(--ink)}
.repo-url{height:32px;border-radius:8px;border-color:var(--line);background:var(--surface);padding:0 10px;font-size:12px;color:var(--ink)}
.repo-url:focus{border-color:var(--accent);box-shadow:var(--focus-ring)}
.repo-crumbs{padding:9px 18px;border-bottom-color:var(--line);font-size:12px;background:var(--surface)}
.crumb-btn{font-size:12px;color:var(--ink-muted);padding:3px 7px;border-radius:7px}
.crumb-btn:hover{background:var(--accent-soft);color:var(--accent-ink)}
.crumb-btn.current{color:var(--ink);font-weight:700}
.repo-body{grid-template-columns:240px 1fr}
.repo-tree{border-right-color:var(--line);background:var(--surface-raised)}
.pane-label{padding:10px 13px;font-size:10.5px;letter-spacing:.1em;color:var(--ink-muted);border-bottom-color:var(--line);background:var(--surface-raised)}
.tree-row{height:32px;border-radius:7px;margin:1px 6px;padding-right:8px;font-size:12px;gap:6px}
.tree-row:hover{background:var(--surface)}
.tree-row.active{background:var(--accent-soft);color:var(--accent-ink)}
.folder-ico{color:var(--accent);font-size:11px}
.repo-list{background:var(--surface)}
.list-head{height:36px;font-size:11.5px;font-weight:600;color:var(--ink-muted);background:var(--surface-raised);border-bottom-color:var(--line);grid-template-columns:minmax(200px,2.4fr) 66px 74px minmax(80px,1fr) 132px 82px;padding:0 16px}
.repo-row{height:36px;font-size:12.5px;border-bottom-color:var(--line);padding:0 16px}
.repo-row:hover{background:var(--surface-raised)}
.repo-row.active{background:var(--accent-soft)}
.entry-name{gap:9px}
.entry-ico{width:22px;height:22px;border-radius:6px;border-color:var(--line);background:var(--surface-raised);font-size:11px}
.entry-ico.dir{color:var(--accent-ink);border-color:var(--accent-line);background:var(--accent-soft)}
.entry-text{font-size:12.5px;color:var(--ink);font-weight:500}
.muted{color:var(--ink-muted)}
.repo-state{font-size:13px;color:var(--ink-muted);gap:12px}
.repo-foot{height:40px;padding:0 18px;background:var(--surface-raised);border-top-color:var(--line);font-size:11.5px;color:var(--ink-muted)}
.link{font-size:12px;color:var(--accent-ink)}
.pick-btn{height:28px;padding:0 12px;border:1px solid var(--accent);border-radius:8px;background:var(--accent);color:var(--on-accent);font-size:12px;font-weight:700;cursor:pointer;white-space:nowrap}
.pick-btn:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover)}
.pick-btn:disabled{opacity:.45;cursor:not-allowed}
</style>