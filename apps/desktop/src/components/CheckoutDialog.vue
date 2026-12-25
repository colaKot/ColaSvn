<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { api, pickFolder } from "../api";
import RepoBrowser from "./RepoBrowser.vue";
import AppIcon from "./AppIcon.vue";

const props = defineProps<{
  initialUrl?: string;
  /** 预填检出目录（例如资源管理器右键普通文件夹 → 检出 / 迁出…）。 */
  initialDest?: string;
  defaultRootUrl?: string | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "done", result: { url: string; dest: string; output: string }): void;
}>();

const HISTORY_KEY = "colasvn.checkoutHistory.v1";
const LAST_KEY = "colasvn.checkoutLast.v1";

const url = ref("");
const dest = ref("");
const depth = ref("infinity");
const revMode = ref<"head" | "number">("head");
const revText = ref("");
const ignoreExternals = ref(false);
const busy = ref(false);
const error = ref("");
const history = ref<{ url: string; dest: string }[]>([]);
const showBrowser = ref(false);
const browserStartUrl = ref("");
const browserRoot = ref("");
const picking = ref(false);

const DEPTH_OPTIONS = [
  { value: "infinity", label: "完整检出", hint: "检出所有子目录和文件（推荐）" },
  { value: "immediates", label: "仅本目录及直接子项", hint: "只检出当前目录及下一级，子目录内容为空" },
  { value: "empty", label: "仅空目录", hint: "只创建当前目录，不检出任何文件" },
] as const;

function repoNameFromUrl(raw: string) {
  const clean = raw.trim().replace(/\/+$/, "");
  if (!clean) return "";
  const seg = clean.slice(clean.lastIndexOf("/") + 1);
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

const depthHint = computed(
  () => DEPTH_OPTIONS.find((o) => o.value === depth.value)?.hint || "",
);

const revisionError = computed(() => {
  if (revMode.value !== "number") return "";
  const t = revText.value.trim();
  if (!/^\d+$/.test(t)) return "指定版本必须是正整数修订号，例如 12345；想用最新版本请选择 HEAD。";
  return "";
});

const canSubmit = computed(
  () =>
    Boolean(url.value.trim() && dest.value.trim()) &&
    !busy.value &&
    !revisionError.value,
);

function loadSaved() {
  try {
    const savedHistory = JSON.parse(localStorage.getItem(HISTORY_KEY) || "[]");
    if (Array.isArray(savedHistory)) {
      history.value = savedHistory
        .filter((h) => h && typeof h.url === "string" && h.url.trim())
        .map((h) => ({ url: String(h.url), dest: typeof h.dest === "string" ? h.dest : "" }))
        .slice(0, 6);
    }
  } catch {
    history.value = [];
  }
  try {
    const last = JSON.parse(localStorage.getItem(LAST_KEY) || "null");
    if (!props.initialUrl && last && typeof last.url === "string") url.value = last.url;
    if (last && typeof last.depth === "string" && DEPTH_OPTIONS.some((o) => o.value === last.depth)) {
      depth.value = last.depth;
    }
    if (last && typeof last.ignoreExternals === "boolean") ignoreExternals.value = last.ignoreExternals;
  } catch {
    /* ignore */
  }
  if (props.initialUrl) url.value = props.initialUrl;
  if (props.initialDest) dest.value = props.initialDest;
}

function remember() {
  const entry = { url: url.value.trim(), dest: dest.value.trim() };
  history.value = [entry, ...history.value.filter((h) => h.url !== entry.url)].slice(0, 6);
  try {
    localStorage.setItem(HISTORY_KEY, JSON.stringify(history.value));
    localStorage.setItem(
      LAST_KEY,
      JSON.stringify({ url: entry.url, dest: entry.dest, depth: depth.value, ignoreExternals: ignoreExternals.value }),
    );
  } catch {
    /* ignore */
  }
}

function useHistoryItem(h: { url: string; dest?: string }) {
  if (busy.value) return;
  url.value = h.url;
  if (h.dest) dest.value = h.dest;
  error.value = "";
}

function suggestDest(folder: string, currentUrl: string) {
  const base = folder.replace(/[\\/]+$/, "");
  const name = repoNameFromUrl(currentUrl);
  if (!name) return base;
  const lastSeg = base.slice(Math.max(base.lastIndexOf("\\"), base.lastIndexOf("/")) + 1);
  if (lastSeg.toLowerCase() === name.toLowerCase()) return base;
  return `${base}\\${name}`;
}

async function pickDest() {
  if (busy.value || picking.value) return;
  picking.value = true;
  error.value = "";
  try {
    const folder = await pickFolder();
    if (folder) dest.value = suggestDest(folder, url.value);
  } catch (e) {
    error.value = String(e);
  } finally {
    picking.value = false;
  }
}

function openBrowser() {
  if (busy.value) return;
  const typed = url.value.trim();
  const fallback = (props.defaultRootUrl || "").trim();
  const start = typed || fallback;
  if (!start) {
    error.value = "请先填写仓库 URL，或先打开一个工作副本再浏览仓库。";
    return;
  }
  const m = start.match(/^([a-z+]+:\/\/[^/]+)/i);
  browserRoot.value = m ? m[1] : fallback;
  browserStartUrl.value = start;
  showBrowser.value = true;
  error.value = "";
}

function onRepoPick(picked: string) {
  const prevName = repoNameFromUrl(url.value);
  url.value = picked;
  showBrowser.value = false;
  error.value = "";
  // 如果检出目录末尾原本跟着旧仓库目录名，同步替换为新路径的最后一段。
  const d = dest.value.trim();
  if (d && prevName) {
    const sep = Math.max(d.lastIndexOf("\\"), d.lastIndexOf("/"));
    const lastSeg = d.slice(sep + 1);
    if (sep > 0 && lastSeg.toLowerCase() === prevName.toLowerCase()) {
      const nextName = repoNameFromUrl(picked);
      if (nextName) dest.value = `${d.slice(0, sep)}\\${nextName}`;
    }
  }
}

async function submit() {
  if (busy.value) return;
  error.value = "";
  const targetUrl = url.value.trim();
  const targetDest = dest.value.trim();
  if (!targetUrl) {
    error.value = "请填写仓库 URL。";
    return;
  }
  if (!/^(svn(?:\+ssh)?|https?|file):\/\//i.test(targetUrl)) {
    error.value = "仓库 URL 格式不正确，例如 svn://192.168.1.10/repo/trunk 或 https://host/svn/repo/trunk。";
    return;
  }
  if (!targetDest) {
    error.value = "请选择检出目录。";
    return;
  }
  if (!/^([a-zA-Z]:[\\/]|\\\\)/.test(targetDest)) {
    error.value = "检出目录必须是本机绝对路径，例如 D:\\wc\\我的项目。";
    return;
  }
  let revision: string | undefined;
  if (revMode.value === "number") {
    if (!/^\d+$/.test(revText.value.trim())) {
      error.value = "指定版本必须是正整数修订号，例如 12345；想用最新版本请看 HEAD。";
      return;
    }
    revision = revText.value.trim();
  }
  busy.value = true;
  try {
    const output = await api.checkout(targetUrl, targetDest, {
      revision,
      depth: depth.value,
      ignoreExternals: ignoreExternals.value,
    });
    remember();
    emit("done", { url: targetUrl, dest: targetDest, output: output || "检出完成" });
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

function onKeydown(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  if (showBrowser.value) {
    showBrowser.value = false;
    return;
  }
  if (!busy.value) emit("close");
}

onMounted(() => {
  loadSaved();
  window.addEventListener("keydown", onKeydown);
});
onBeforeUnmount(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <div class="modal-mask co-mask" @mousedown.self="!busy && emit('close')">
    <section class="co-dialog" @keydown.tab.prevent>
      <header class="co-head">
        <div class="co-head-main">
          <span class="co-kicker">CHECKOUT</span>
          <h2>检出工作副本</h2>
          <p>从 SVN 仓库拉取一份新的工作副本到本地目录。</p>
        </div>
        <button class="icon-btn" type="button" :disabled="busy" title="关闭" @click="emit('close')">✕</button>
      </header>

      <div class="co-body">
        <section class="co-card">
          <div class="co-card-title">仓库与目录</div>

          <label class="co-field">
            <span class="co-label">仓库 URL <small>必填</small></span>
            <div class="co-input-row">
              <input
                v-model="url"
                class="mono"
                spellcheck="false"
                :disabled="busy"
                placeholder="例如 svn://192.168.1.10/repo/trunk"
                @input="error = ''"
                @keydown.enter.prevent="submit"
              />
              <button type="button" class="co-side-btn" :disabled="busy" title="浏览仓库选择路径" @click="openBrowser">
                <AppIcon class="co-btn-ico" name="repobrowser" :size="14" />浏览仓库…
              </button>
            </div>
          </label>

          <div v-if="history.length" class="co-history">
            <span>最近检出</span>
            <button
              v-for="(h, i) in history"
              :key="i"
              type="button"
              class="co-history-chip"
              :disabled="busy"
              :title="h.url"
              @click="useHistoryItem(h)"
            >
              {{ repoNameFromUrl(h.url) || h.url }}
            </button>
          </div>

          <label class="co-field">
            <span class="co-label">检出目录 <small>必填 · 本机绝对路径</small></span>
            <div class="co-input-row">
              <input
                v-model="dest"
                class="mono"
                spellcheck="false"
                :disabled="busy"
                placeholder="例如 D:\wc\我的项目"
                @input="error = ''"
                @keydown.enter.prevent="submit"
              />
              <button type="button" class="co-side-btn" :disabled="busy || picking" @click="pickDest">
                <AppIcon class="co-btn-ico" name="open" :size="14" />选择目录…
              </button>
            </div>
            <span class="co-hint">建议选择空目录或不存在的路径；目录名称末尾会自动带上仓库目录名。</span>
          </label>
        </section>

        <section class="co-card">
          <div class="co-card-title">检出选项</div>
          <div class="co-grid">
            <label class="co-field">
              <span class="co-label">检出深度</span>
              <select v-model="depth" class="co-select" :disabled="busy">
                <option v-for="opt in DEPTH_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
              </select>
              <span class="co-hint">{{ depthHint }}</span>
            </label>

            <div class="co-field">
              <span class="co-label">版本</span>
              <div class="co-rev-line">
                <label class="co-radio" :class="{ active: revMode === 'head' }">
                  <input v-model="revMode" type="radio" value="head" :disabled="busy" />
                  <span>最新版本 (HEAD)</span>
                </label>
                <label class="co-radio" :class="{ active: revMode === 'number' }">
                  <input v-model="revMode" type="radio" value="number" :disabled="busy" />
                  <span>指定修订号</span>
                </label>
                <input
                  v-model="revText"
                  class="co-rev-input mono"
                  inputmode="numeric"
                  placeholder="r 例如 12345"
                  :disabled="busy || revMode !== 'number'"
                  @input="error = ''"
                  @focus="revMode = 'number'"
                />
              </div>
              <span class="co-hint">一般保持 HEAD 即可；需要检出历史版本时再填写修订号。</span>
            </div>
          </div>

          <label class="co-check">
            <input v-model="ignoreExternals" type="checkbox" :disabled="busy" />
            <span>
              忽略外部引用（svn:externals）
              <small>勾选后不检出仓库里引用的外部目录内容，可加快检出速度。</small>
            </span>
          </label>
        </section>

        <div v-if="error" class="co-error">{{ error }}</div>

        <div v-if="busy" class="co-busy">
          <span class="co-spinner" aria-hidden="true"></span>
          <span>正在检出工作副本，请稍候…检出过程中请不要关闭窗口。</span>
        </div>
      </div>

      <footer class="co-foot">
        <span class="co-foot-tip">检出完成后会自动打开该工作副本</span>
        <div class="co-foot-actions">
          <button type="button" class="co-btn" :disabled="busy" @click="emit('close')">取消</button>
          <button type="button" class="co-btn primary" :disabled="!canSubmit" @click="submit">
            {{ busy ? "检出中…" : "开始检出" }}
          </button>
        </div>
      </footer>

      <RepoBrowser
        v-if="showBrowser"
        style="z-index: 96"
        :start-url="browserStartUrl"
        :repo-root="browserRoot"
        pick-label="使用此路径检出"
        @close="showBrowser = false"
        @pick="onRepoPick"
      />
    </section>
  </div>
</template>

<style scoped>
.co-mask{position:fixed;inset:0;z-index:86;background:rgba(15,23,42,.45);backdrop-filter:blur(3px);display:grid;place-items:center;padding:20px}
.co-dialog{width:min(640px,100%);max-height:min(800px,96vh);display:flex;flex-direction:column;background:var(--surface);color:var(--ink);border:1px solid var(--line);border-radius:16px;box-shadow:var(--shadow-pop);overflow:hidden}
.co-head{display:flex;justify-content:space-between;align-items:flex-start;gap:12px;padding:20px 24px 14px;border-bottom:1px solid var(--line);flex:none}
.co-kicker{font-size:9.5px;letter-spacing:.14em;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:2px 7px;border-radius:999px;font-weight:750}
.co-head h2{font-family:var(--ui);font-size:22px;font-weight:750;margin-top:7px;letter-spacing:-.01em}
.co-head p{font-size:12px;color:var(--ink-muted);margin-top:4px}
.icon-btn{width:32px;height:32px;border-radius:8px;border:0;background:transparent;color:var(--ink-muted);font-size:14px;flex:none}
.icon-btn:hover:not(:disabled){background:var(--surface-sunken);color:var(--ink)}
.icon-btn:disabled{opacity:.4}
.co-body{padding:16px 24px 18px;display:flex;flex-direction:column;gap:12px;overflow:auto;min-height:0}
.co-card{border:1px solid var(--line);border-radius:12px;background:var(--surface);padding:13px 14px 14px;display:flex;flex-direction:column;gap:11px}
.co-card-title{font-size:11.5px;font-weight:700;color:var(--ink-soft);letter-spacing:.02em}
.co-field{display:flex;flex-direction:column;gap:5px;min-width:0}
.co-label{font-size:12px;font-weight:650;color:var(--ink-soft);display:flex;align-items:baseline;gap:6px}
.co-label small{font-weight:400;font-size:10.5px;color:var(--ink-faint)}
.co-input-row{display:flex;gap:7px;min-width:0}
.co-input-row input{flex:1;min-width:0;height:34px;padding:0 10px;font-size:12px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink);outline:none}
.co-input-row input:focus,.co-select:focus,.co-rev-input:focus{border-color:var(--accent);box-shadow:var(--focus-ring);outline:none}
.co-input-row input:disabled,.co-select:disabled,.co-rev-input:disabled{opacity:.55;background:var(--surface-sunken)}
.mono{font-family:var(--mono)}
.co-side-btn{flex:none;height:34px;padding:0 11px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink-soft);font-size:12px;font-weight:500;display:inline-flex;align-items:center;gap:5px;white-space:nowrap;cursor:pointer}
.co-side-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.co-side-btn:disabled{opacity:.45;cursor:not-allowed}
.co-btn-ico{opacity:.8}
.co-history{display:flex;align-items:center;gap:6px;flex-wrap:wrap;font-size:11px;color:var(--ink-muted)}
.co-history-chip{border:1px solid var(--line);background:var(--surface-raised);color:var(--ink-soft);border-radius:999px;padding:2px 9px;font-size:11px;cursor:pointer;max-width:180px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.co-history-chip:hover:not(:disabled){border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink)}
.co-hint{font-size:11px;line-height:1.5;color:var(--ink-muted)}
.co-grid{display:grid;grid-template-columns:1fr 1.2fr;gap:14px;align-items:start}
.co-select{height:34px;padding:0 9px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink);font-size:12px}
.co-rev-line{display:flex;align-items:center;gap:8px;flex-wrap:wrap;min-height:34px}
.co-radio{display:inline-flex;align-items:center;gap:5px;font-size:12px;color:var(--ink-soft);cursor:pointer;white-space:nowrap}
.co-radio input{accent-color:var(--accent);cursor:pointer}
.co-radio.active{color:var(--ink);font-weight:650}
.co-rev-input{width:112px;height:30px;padding:0 8px;font-size:11.5px;border:1px solid var(--line);border-radius:7px;background:var(--surface);color:var(--ink);outline:none}
.co-check{display:flex;align-items:flex-start;gap:8px;padding-top:10px;border-top:1px dashed var(--line);font-size:12px;color:var(--ink-soft);cursor:pointer}
.co-check input{margin-top:2px;accent-color:var(--accent);cursor:pointer}
.co-check span{display:flex;flex-direction:column;gap:2px}
.co-check small{font-size:11px;color:var(--ink-muted);line-height:1.5}
.co-error{padding:9px 12px;border:1px solid var(--danger);border-radius:9px;background:var(--danger-bg);color:var(--danger-ink);font-size:12px;line-height:1.55;white-space:pre-wrap;word-break:break-word;max-height:150px;overflow:auto}
.co-busy{display:flex;align-items:center;gap:8px;padding:9px 12px;border:1px solid var(--accent-line);border-radius:9px;background:var(--accent-soft);color:var(--accent-ink);font-size:12px}
.co-spinner{width:13px;height:13px;flex:none;border:2px solid currentColor;border-right-color:transparent;border-radius:50%;animation:co-spin .8s linear infinite}
@keyframes co-spin{to{transform:rotate(360deg)}}
.co-foot{display:flex;justify-content:space-between;align-items:center;gap:12px;padding:12px 24px;border-top:1px solid var(--line);background:var(--surface-raised);flex:none}
.co-foot-tip{font-size:11px;color:var(--ink-faint)}
.co-foot-actions{display:flex;gap:8px;flex:none}
.co-btn{height:34px;padding:0 15px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink-soft);font-size:12.5px;font-weight:500;cursor:pointer}
.co-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.co-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.co-btn.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.co-btn:disabled{opacity:.45;cursor:not-allowed}

@media (max-width: 620px) {
  .co-grid{grid-template-columns:1fr}
  .co-foot{flex-direction:column;align-items:stretch}
  .co-foot-actions{justify-content:flex-end}
}
</style>