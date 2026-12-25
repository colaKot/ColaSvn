<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import RepoBrowser from "./RepoBrowser.vue";
import AppIcon from "./AppIcon.vue";
import type { WorkingCopyInfo } from "../types";

const props = defineProps<{
  root: string;
  /** 当前本地变更数量（未忽略），用于提示切换可能带来的冲突风险。 */
  dirtyCount?: number;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "done", result: { output: string; destinationUrl: string; previousUrl: string }): void;
}>();

const info = ref<WorkingCopyInfo | null>(null);
const infoLoading = ref(true);
const infoError = ref("");

const toPath = ref("");
const depth = ref("");
const revMode = ref<"head" | "number">("head");
const revText = ref("");
const ignoreExternals = ref(false);
const ignoreAncestry = ref(false);
const busy = ref(false);
const error = ref("");

const showBrowser = ref(false);
const browserStartUrl = ref("");
const browserRoot = ref("");

const DEPTH_OPTIONS = [
  { value: "", label: "保持当前工作副本深度（推荐）" },
  { value: "infinity", label: "完整递归" },
  { value: "immediates", label: "仅直接子项" },
  { value: "empty", label: "仅空目录" },
] as const;

function trimSlash(u: string) {
  return u.trim().replace(/\/+$/, "");
}

const sourceUrl = computed(() => trimSlash(info.value?.url || ""));
const repoRoot = computed(() => trimSlash(info.value?.repoRoot || ""));

const sourceRelPath = computed(() => {
  const src = sourceUrl.value;
  const root = repoRoot.value;
  if (!src) return "";
  if (root && src.toLowerCase().startsWith(root.toLowerCase())) {
    return src.slice(root.length) || "/";
  }
  return src;
});

/** 把用户输入解析成绝对目标 URL：支持完整 URL、^/branch/x、/branch/x、branch/x。 */
const destinationUrl = computed(() => {
  const raw = toPath.value.trim();
  if (!raw) return "";
  if (/^[a-z+]+:\/\//i.test(raw)) return trimSlash(raw);
  const root = repoRoot.value;
  if (!root) return "";
  let rel = raw;
  if (rel.startsWith("^/")) rel = rel.slice(1);
  else if (!rel.startsWith("/")) rel = `/${rel}`;
  return trimSlash(`${root}${rel}`);
});

const sameAsSource = computed(
  () =>
    Boolean(destinationUrl.value) &&
    destinationUrl.value.toLowerCase() === sourceUrl.value.toLowerCase(),
);

const destinationError = computed(() => {
  if (infoLoading.value || infoError.value) return "";
  const raw = toPath.value.trim();
  if (!raw) return "请填写要切换到的仓库路径或完整 URL。";
  const dest = destinationUrl.value;
  if (!dest) return "当前工作副本缺少仓库根地址，无法解析目标路径；请填写完整 URL。";
  if (!/^[a-z+]+:\/\//i.test(dest)) return "目标路径格式不正确。";
  const root = repoRoot.value;
  if (root && dest.toLowerCase() !== root.toLowerCase() && !dest.toLowerCase().startsWith(`${root.toLowerCase()}/`)) {
    return `目标 URL 不在当前仓库（${root}）下，SVN 无法跨仓库切换。`;
  }
  if (sameAsSource.value) return "";
  return "";
});

const revisionError = computed(() => {
  if (revMode.value !== "number") return "";
  const t = revText.value.trim();
  if (!/^\d+$/.test(t)) return "指定版本必须是正整数修订号，例如 12345。";
  return "";
});

const canSubmit = computed(
  () =>
    !busy.value &&
    !infoLoading.value &&
    !infoError.value &&
    !destinationError.value &&
    !sameAsSource.value &&
    !revisionError.value &&
    Boolean(destinationUrl.value),
);

function loadInfo() {
  infoLoading.value = true;
  infoError.value = "";
  api
    .info(props.root)
    .then((res) => {
      info.value = res;
      // 默认预填当前路径，方便用户在此基础上修改（与 TortoiseSVN 的 To path 一致）。
      if (!toPath.value) toPath.value = sourceRelPath.value;
    })
    .catch((e) => {
      infoError.value = String(e);
    })
    .finally(() => {
      infoLoading.value = false;
    });
}

function openBrowser() {
  if (busy.value) return;
  const start = sourceUrl.value || repoRoot.value;
  if (!start) {
    error.value = "还没有读取到当前工作副本的仓库地址。";
    return;
  }
  browserStartUrl.value = start;
  browserRoot.value = repoRoot.value || start;
  showBrowser.value = true;
  error.value = "";
}

function onRepoPick(picked: string) {
  toPath.value = picked;
  showBrowser.value = false;
  error.value = "";
}

async function submit() {
  if (busy.value || destinationError.value || revisionError.value) return;
  const dest = destinationUrl.value;
  if (!dest) return;
  const prev = sourceUrl.value;
  busy.value = true;
  error.value = "";
  try {
    const output = await api.switchTo(props.root, dest, {
      revision: revMode.value === "number" ? revText.value.trim() : undefined,
      depth: depth.value || undefined,
      ignoreExternals: ignoreExternals.value,
      ignoreAncestry: ignoreAncestry.value,
    });
    emit("done", { output: output || "切换完成", destinationUrl: dest, previousUrl: prev });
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
  loadInfo();
  window.addEventListener("keydown", onKeydown);
});
onBeforeUnmount(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <div class="modal-mask sw-mask" @mousedown.self="!busy && emit('close')">
    <section class="sw-dialog" @keydown.tab.prevent>
      <header class="sw-head">
        <div>
          <span class="sw-kicker">SWITCH</span>
          <h2>切换到分支 / 标签</h2>
          <p data-no-i18n :title="root">{{ root }}</p>
        </div>
        <button class="icon-btn" type="button" :disabled="busy" title="关闭" @click="emit('close')">✕</button>
      </header>

      <div class="sw-body">
        <div v-if="infoLoading" class="sw-loading">正在读取工作副本信息…</div>
        <div v-else-if="infoError" class="sw-error">读取工作副本信息失败：{{ infoError }}</div>
        <template v-else>
          <section class="sw-card url-card">
            <div class="sw-url-row">
              <span class="sw-url-tag">当前</span>
              <code data-no-i18n :title="sourceUrl">{{ sourceUrl || "—" }}</code>
            </div>
            <div class="sw-url-arrow" aria-hidden="true">↓</div>
            <div class="sw-url-row target">
              <span class="sw-url-tag">切换后</span>
              <code v-if="destinationUrl && !destinationError && !sameAsSource" data-no-i18n :title="destinationUrl">{{ destinationUrl }}</code>
              <span v-else-if="sameAsSource && !destinationError" class="sw-url-placeholder">与当前 URL 相同 —— 请修改目标路径后再切换</span>
              <span v-else class="sw-url-placeholder">{{ destinationError || "填写下方目标路径后显示" }}</span>
            </div>
          </section>

          <div v-if="dirtyCount && dirtyCount > 0" class="sw-warn">
            当前工作副本有 {{ dirtyCount }} 项本地变更：切换会尽量保留并合并这些修改，但可能产生冲突，建议先提交或还原不需要的改动。
          </div>

          <section class="sw-card">
            <div class="sw-card-title">切换目标</div>
            <label class="sw-field">
              <span class="sw-label">目标路径 <small>相对仓库根，或完整 URL</small></span>
              <div class="sw-input-row">
                <input
                  v-model="toPath"
                  class="mono"
                  spellcheck="false"
                  :disabled="busy"
                  placeholder="例如 /branch/B0.3.0 或 http://host/svn/repo/branch/B0.3.0"
                  @input="error = ''"
                  @keydown.enter.prevent="submit"
                />
                <button type="button" class="sw-side-btn" :disabled="busy" title="浏览仓库选择分支或标签" @click="openBrowser">
                  <AppIcon class="sw-btn-ico" name="repobrowser" :size="14" />浏览仓库…
                </button>
              </div>
              <span class="sw-hint">
                支持 <code>/branch/B0.3.0</code>、<code>^/branch/B0.3.0</code> 或完整 URL；当前路径 <code>{{ sourceRelPath }}</code>
              </span>
            </label>
          </section>

          <section class="sw-card">
            <div class="sw-card-title">切换选项</div>
            <div class="sw-grid">
              <div class="sw-field">
                <span class="sw-label">版本</span>
                <div class="sw-rev-line">
                  <label class="sw-radio" :class="{ active: revMode === 'head' }">
                    <input v-model="revMode" type="radio" value="head" :disabled="busy" />
                    <span>最新版本 (HEAD)</span>
                  </label>
                  <label class="sw-radio" :class="{ active: revMode === 'number' }">
                    <input v-model="revMode" type="radio" value="number" :disabled="busy" />
                    <span>指定修订号</span>
                  </label>
                  <input
                    v-model="revText"
                    class="sw-rev-input mono"
                    inputmode="numeric"
                    placeholder="r 例如 12345"
                    :disabled="busy || revMode !== 'number'"
                    @input="error = ''"
                    @focus="revMode = 'number'"
                  />
                </div>
                <span class="sw-hint">{{ revisionError || "一般保持 HEAD 即可；需要回到分支的某个历史版本时再填写修订号。" }}</span>
              </div>

              <label class="sw-field">
                <span class="sw-label">切换深度</span>
                <select v-model="depth" class="sw-select" :disabled="busy">
                  <option v-for="opt in DEPTH_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
                </select>
                <span class="sw-hint">默认沿用工作副本当前深度，不改变已有目录结构。</span>
              </label>
            </div>

            <div class="sw-checks">
              <label class="sw-check">
                <input v-model="ignoreExternals" type="checkbox" :disabled="busy" />
                <span>忽略外部引用<small>不处理 svn:externals 引用的外部内容</small></span>
              </label>
              <label class="sw-check">
                <input v-model="ignoreAncestry" type="checkbox" :disabled="busy" />
                <span>忽略祖先关系<small>允许切换到没有共同历史的路径；文件变更会按新增/删除处理，可能较慢</small></span>
              </label>
            </div>
          </section>

          <div v-if="error" class="sw-error">{{ error }}</div>

          <div v-if="busy" class="sw-busy">
            <span class="sw-spinner" aria-hidden="true"></span>
            <span>正在切换工作副本，请稍候…切换过程中请不要关闭窗口。</span>
          </div>
        </template>
      </div>

      <footer class="sw-foot">
        <span class="sw-foot-tip">切换会改写工作副本中的文件，但不会提交到仓库</span>
        <div class="sw-foot-actions">
          <button type="button" class="sw-btn" :disabled="busy" @click="emit('close')">取消</button>
          <button type="button" class="sw-btn primary" :disabled="!canSubmit" @click="submit">
            {{ busy ? "切换中…" : "开始切换" }}
          </button>
        </div>
      </footer>

      <RepoBrowser
        v-if="showBrowser"
        style="z-index: 96"
        :start-url="browserStartUrl"
        :repo-root="browserRoot"
        pick-label="切换到此路径"
        @close="showBrowser = false"
        @pick="onRepoPick"
      />
    </section>
  </div>
</template>

<style scoped>
.sw-mask{position:fixed;inset:0;z-index:86;background:rgba(15,23,42,.45);backdrop-filter:blur(3px);display:grid;place-items:center;padding:20px}
.sw-dialog{width:min(680px,100%);max-height:min(820px,96vh);display:flex;flex-direction:column;background:var(--surface);color:var(--ink);border:1px solid var(--line);border-radius:16px;box-shadow:var(--shadow-pop);overflow:hidden}
.sw-head{display:flex;justify-content:space-between;align-items:flex-start;gap:12px;padding:20px 24px 14px;border-bottom:1px solid var(--line);flex:none}
.sw-kicker{font-size:9.5px;letter-spacing:.14em;color:var(--accent-ink);background:var(--accent-soft);border:1px solid var(--accent-line);padding:2px 7px;border-radius:999px;font-weight:750}
.sw-head h2{font-family:var(--ui);font-size:22px;font-weight:750;margin-top:7px;letter-spacing:-.01em}
.sw-head p{font-size:11.5px;color:var(--ink-muted);margin-top:4px;font-family:var(--mono);word-break:break-all}
.icon-btn{width:32px;height:32px;border-radius:8px;border:0;background:transparent;color:var(--ink-muted);font-size:14px;flex:none}
.icon-btn:hover:not(:disabled){background:var(--surface-sunken);color:var(--ink)}
.icon-btn:disabled{opacity:.4}
.sw-body{padding:16px 24px 18px;display:flex;flex-direction:column;gap:12px;overflow:auto;min-height:0}
.sw-loading{padding:26px 8px;text-align:center;font-size:12.5px;color:var(--ink-muted)}
.sw-card{border:1px solid var(--line);border-radius:12px;background:var(--surface);padding:13px 14px 14px;display:flex;flex-direction:column;gap:11px}
.sw-card-title{font-size:11.5px;font-weight:700;color:var(--ink-soft);letter-spacing:.02em}
.url-card{gap:6px;background:var(--surface-raised)}
.sw-url-row{display:flex;align-items:baseline;gap:9px;min-width:0}
.sw-url-tag{flex:none;font-size:10.5px;font-weight:750;color:var(--ink-muted);border:1px solid var(--line);border-radius:999px;padding:1px 7px;background:var(--surface)}
.sw-url-row code{font-family:var(--mono);font-size:11.5px;color:var(--ink-soft);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0}
.sw-url-row.target code{color:var(--accent-ink);font-weight:650}
.sw-url-row.target .sw-url-tag{color:var(--accent-ink);border-color:var(--accent-line);background:var(--accent-soft)}
.sw-url-placeholder{font-size:11.5px;color:var(--ink-muted);line-height:1.5}
.sw-url-arrow{color:var(--ink-faint);font-size:12px;line-height:1;padding-left:44px}
.sw-warn{padding:9px 12px;border:1px solid color-mix(in srgb,var(--warn, #d97706) 45%,var(--line));border-radius:9px;background:color-mix(in srgb,var(--warn, #d97706) 10%,var(--surface));color:var(--ink-soft);font-size:12px;line-height:1.6}
.sw-field{display:flex;flex-direction:column;gap:5px;min-width:0}
.sw-label{font-size:12px;font-weight:650;color:var(--ink-soft);display:flex;align-items:baseline;gap:6px}
.sw-label small{font-weight:400;font-size:10.5px;color:var(--ink-faint)}
.sw-input-row{display:flex;gap:7px;min-width:0}
.sw-input-row input{flex:1;min-width:0;height:34px;padding:0 10px;font-size:12px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink);outline:none}
.sw-input-row input:focus,.sw-select:focus,.sw-rev-input:focus{border-color:var(--accent);box-shadow:var(--focus-ring);outline:none}
.sw-input-row input:disabled,.sw-select:disabled,.sw-rev-input:disabled{opacity:.55;background:var(--surface-sunken)}
.mono{font-family:var(--mono)}
.sw-side-btn{flex:none;height:34px;padding:0 11px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink-soft);font-size:12px;font-weight:500;display:inline-flex;align-items:center;gap:5px;white-space:nowrap;cursor:pointer}
.sw-side-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.sw-side-btn:disabled{opacity:.45;cursor:not-allowed}
.sw-hint{font-size:11px;line-height:1.55;color:var(--ink-muted)}
.sw-hint code{font-family:var(--mono);font-size:10.5px;color:var(--ink-soft);background:var(--surface-sunken);padding:1px 4px;border-radius:4px}
.sw-grid{display:grid;grid-template-columns:1.15fr 1fr;gap:14px;align-items:start}
.sw-select{height:34px;padding:0 9px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink);font-size:12px}
.sw-rev-line{display:flex;align-items:center;gap:8px;flex-wrap:wrap;min-height:34px}
.sw-radio{display:inline-flex;align-items:center;gap:5px;font-size:12px;color:var(--ink-soft);cursor:pointer;white-space:nowrap}
.sw-radio input{accent-color:var(--accent);cursor:pointer}
.sw-radio.active{color:var(--ink);font-weight:650}
.sw-rev-input{width:108px;height:30px;padding:0 8px;font-size:11.5px;border:1px solid var(--line);border-radius:7px;background:var(--surface);color:var(--ink);outline:none}
.sw-checks{display:grid;grid-template-columns:1fr 1fr;gap:10px;padding-top:10px;border-top:1px dashed var(--line)}
.sw-check{display:flex;align-items:flex-start;gap:8px;font-size:12px;color:var(--ink-soft);cursor:pointer}
.sw-check input{margin-top:2px;accent-color:var(--accent);cursor:pointer}
.sw-check span{display:flex;flex-direction:column;gap:2px}
.sw-check small{font-size:11px;color:var(--ink-muted);line-height:1.5}
.sw-error{padding:9px 12px;border:1px solid var(--danger);border-radius:9px;background:var(--danger-bg);color:var(--danger-ink);font-size:12px;line-height:1.55;white-space:pre-wrap;word-break:break-word;max-height:150px;overflow:auto}
.sw-busy{display:flex;align-items:center;gap:8px;padding:9px 12px;border:1px solid var(--accent-line);border-radius:9px;background:var(--accent-soft);color:var(--accent-ink);font-size:12px}
.sw-spinner{width:13px;height:13px;flex:none;border:2px solid currentColor;border-right-color:transparent;border-radius:50%;animation:sw-spin .8s linear infinite}
@keyframes sw-spin{to{transform:rotate(360deg)}}
.sw-foot{display:flex;justify-content:space-between;align-items:center;gap:12px;padding:12px 24px;border-top:1px solid var(--line);background:var(--surface-raised);flex:none}
.sw-foot-tip{font-size:11px;color:var(--ink-faint)}
.sw-foot-actions{display:flex;gap:8px;flex:none}
.sw-btn{height:34px;padding:0 15px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink-soft);font-size:12.5px;font-weight:500;cursor:pointer}
.sw-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.sw-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.sw-btn.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.sw-btn:disabled{opacity:.45;cursor:not-allowed}

@media (max-width: 640px) {
  .sw-grid,.sw-checks{grid-template-columns:1fr}
  .sw-foot{flex-direction:column;align-items:stretch}
  .sw-foot-actions{justify-content:flex-end}
}
</style>