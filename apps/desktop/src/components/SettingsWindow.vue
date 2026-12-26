<script setup lang="ts">
import { onMounted, ref } from "vue";
import { api } from "../api";
import type { ShellMenuStatus, SvnCandidate, SvnDetection, TapdConfig, TapdProject } from "../types";
import { LOG_STYLES, logStyle, setLogStyle } from "../logStyles";

const emit = defineEmits<{
  (e: "close"): void;
}>();

const svnState = ref<SvnDetection>({ available: false, path: null });
const svnPathInput = ref("");
const svnSearching = ref(false);
const svnCandidates = ref<SvnCandidate[]>([]);
const shellState = ref<ShellMenuStatus>({ installed: false, exePath: null, currentExe: null });
const showIgnored = ref(false);
const toast = ref<{ kind: "ok" | "err" | "info"; text: string } | null>(null);
let toastTimer: number | null = null;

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

function notify(text: string, kind: "ok" | "err" | "info" = "info") {
  toast.value = { kind, text };
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = null;
  }, 4500);
}

async function refreshSvn() {
  try {
    svnState.value = await api.detectSvn();
    svnPathInput.value = svnState.value.path || "";
  } catch {
    svnState.value = { available: false, path: null };
  }
}

async function loadShellStatus() {
  try {
    shellState.value = await api.shellMenuStatus();
  } catch {
    shellState.value = { installed: false, exePath: null, currentExe: null };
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

function toggleShowIgnored(e: Event) {
  showIgnored.value = (e.target as HTMLInputElement).checked;
  try {
    localStorage.setItem("colasvn.showIgnored", showIgnored.value ? "1" : "0");
  } catch {
    /* ignore */
  }
  notify(showIgnored.value ? "已开启显示被忽略 / 屏蔽的项" : "已隐藏被忽略 / 屏蔽的项", "ok");
}

onMounted(async () => {
  showIgnored.value = localStorage.getItem("colasvn.showIgnored") === "1";
  await Promise.all([refreshSvn(), loadShellStatus(), loadTapd()]);
});
</script>

<template>
  <div class="settings-window">
    <header class="sw-head">
      <img class="sw-logo" src="/icons/logo-tile.png" alt="ColaSvn" />
      <div class="sw-title">
        <span class="sw-kicker">SETTINGS</span>
        <h1>设置</h1>
      </div>
      <button class="sw-close" title="关闭" @click="emit('close')">✕</button>
    </header>

    <div class="sw-body">
      <section class="settings-block">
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
      </section>
      <section class="settings-block">
        <b>svn.exe 路径</b>
        <p>ColaSvn 自带一份私有 SVN CLI 运行时，默认优先使用它；也可以在下面自动扫描系统查找本机 svn.exe，或手动填写路径。选择会保存到本机。</p>
        <div class="path-row">
          <input v-model="svnPathInput" placeholder="C:\Program Files\TortoiseSVN\bin\svn.exe" />
          <button class="cmd" @click="saveSvnPath">保存</button>
          <button class="cmd" :disabled="svnSearching" @click="autoFindSvn">{{ svnSearching ? "查找中…" : "自动查找" }}</button>
        </div>
        <div class="settings-status" :class="{ bad: !svnState.available }">
          {{ svnState.available ? `当前可用：${svnState.path}${svnState.version ? `（svn ${svnState.version}）` : ""}` : "当前未找到可用的 svn.exe" }}
          <button class="link" @click="resetSvnPath">恢复自动检测</button>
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
      </section>

      <section class="settings-block">
        <b>TAPD 集成</b>
        <p>
          在 TAPD 右上角「我的设置 → 个人访问令牌」创建令牌后粘贴到这里；令牌只保存在本机（%APPDATA%\ColaSvn\tapd.json），调用 api.tapd.cn。配置好后，提交窗口可点「TAPD 关联」选择需求 / 缺陷，自动把编号和名称写进提交说明。
        </p>
        <div class="path-row">
          <input v-model="tapdCfg.token" type="password" autocomplete="off" placeholder="粘贴 TAPD 个人访问令牌" />
          <button class="cmd primary" :disabled="tapdChecking" @click="saveAndCheckTapd">
            {{ tapdChecking ? "校验中…" : "保存并校验" }}
          </button>
        </div>
        <div v-if="tapdProjects.length" class="path-row">
          <select v-model="tapdCfg.workspace_id" @change="saveTapdSelection">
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
      </section>

      <section class="settings-block">
        <b>检查修改</b>
        <p>被 svn:ignore 或全局忽略规则屏蔽的项默认不显示。开启后会向 svn status 传入 --no-ignore，可查看被忽略的文件和目录（大目录扫描会稍慢）。</p>
        <label class="settings-toggle">
          <input type="checkbox" :checked="showIgnored" @change="toggleShowIgnored" />
          <span>显示被忽略 / 屏蔽的项</span>
        </label>
      </section>

      <section class="settings-block">
        <b>资源管理器右键菜单</b>
        <p>注册后可在资源管理器文件夹/文件右键 → ColaSvn 直接更新、提交、还原、日志、仓库浏览等。</p>
        <div class="settings-status" :class="{ bad: !shellState.installed }">
          {{ shellState.installed ? `已注册：${shellState.exePath || shellState.currentExe}` : "尚未注册" }}
        </div>
        <div class="settings-actions">
          <button v-if="!shellState.installed" class="cmd primary" @click="installShell">注册右键菜单</button>
          <button v-else class="cmd" @click="uninstallShell">移除右键菜单</button>
        </div>
      </section>
    </div>

    <footer class="sw-foot">
      <span>设置会保存在本机，下次启动继续生效。</span>
      <button class="cmd primary" @click="emit('close')">完成</button>
    </footer>

    <div v-if="toast" class="toast" :class="toast.kind">{{ toast.text }}</div>
  </div>
</template>

<style scoped>
.settings-window{height:100vh;display:flex;flex-direction:column;background:var(--page);color:var(--ink);position:relative}
.sw-head{flex:none;display:flex;align-items:center;gap:12px;padding:16px 20px;background:var(--surface);border-bottom:1px solid var(--line-strong)}
.sw-logo{width:36px;height:36px;border-radius:8px;object-fit:contain;box-shadow:0 2px 6px rgba(20,28,24,.16)}
.sw-title{min-width:0;flex:1}
.sw-kicker{font-size:10px;letter-spacing:.14em;color:var(--accent-ink);font-weight:700}
.sw-title h1{font-family:var(--display);font-size:21px;line-height:1.15;margin-top:2px}
.sw-close{border:0;background:transparent;color:var(--ink-muted);font-size:16px;width:30px;height:30px;cursor:pointer}
.sw-close:hover{color:var(--ink)}
.sw-body{flex:1;min-height:0;overflow:auto;background:var(--surface)}
.settings-block{padding:16px 20px;border-bottom:1px solid var(--line);display:flex;flex-direction:column;gap:8px}
.settings-block>b{font-size:13px}
.settings-block p{font-size:11.5px;line-height:1.75;color:var(--ink-muted);margin:0}
.settings-toggle{display:flex;align-items:center;gap:8px;font-size:12px;color:var(--ink);cursor:pointer;user-select:none;padding:2px 0}
.settings-toggle input{width:15px;height:15px;accent-color:var(--accent);cursor:pointer}
.path-row{display:flex;gap:7px}
.path-row input{flex:1;height:30px;padding:0 8px;font-family:var(--mono);font-size:10.5px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink)}
.path-row select{flex:1.4;min-width:0;height:34px;padding:0 8px;font-size:11.5px;border:1px solid var(--line);border-radius:8px;background:var(--surface);color:var(--ink)}
.tapd-hint{color:var(--ink-muted)}
.settings-status{font-size:11px;color:var(--ok-ink);word-break:break-all}
.settings-status.bad{color:var(--danger-ink)}
.link{border:0;background:transparent;color:var(--accent-ink);font-size:11.5px;padding:0 3px;font-weight:600;cursor:pointer;margin-left:6px}
.link:hover{text-decoration:underline}
.svn-candidates{margin-top:4px;border:1px solid var(--line);background:var(--surface-raised);max-height:190px;overflow:auto}
.svn-cand-title{padding:7px 9px;font-size:10px;font-weight:700;color:var(--ink-muted);border-bottom:1px solid var(--line);background:var(--surface)}
.svn-cand{display:flex;align-items:center;gap:8px;padding:7px 9px;border-bottom:1px solid var(--line)}
.svn-cand:last-child{border-bottom:0}
.svn-cand.active{background:var(--accent-soft)}
.svn-cand-main{min-width:0;flex:1;display:flex;flex-direction:column;gap:3px}
.svn-cand-main b{font-family:var(--mono);font-size:10px;font-weight:600;color:var(--ink);word-break:break-all}
.svn-cand-main small{font-size:9.5px;color:var(--ink-muted)}
.settings-actions{display:flex;gap:8px}
.cmd{height:30px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:11.5px;padding:0 10px;white-space:nowrap;display:inline-flex;align-items:center;gap:5px;cursor:pointer}
.cmd:hover{border-color:var(--ink-muted);color:var(--ink)}
.cmd:disabled{opacity:.5;cursor:default}
.cmd.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.sw-foot{flex:none;display:flex;align-items:center;justify-content:space-between;gap:12px;padding:11px 20px;background:var(--surface-raised);border-top:1px solid var(--line-strong);font-size:11px;color:var(--ink-muted)}
.toast{position:fixed;right:18px;bottom:66px;max-width:360px;padding:9px 12px;border:1px solid var(--line-strong);border-left:3px solid var(--ink-muted);background:var(--surface);color:var(--ink-soft);font-size:11.5px;box-shadow:var(--shadow-pop);z-index:20}
.toast.ok{border-left-color:var(--ok);color:var(--ok-ink)}
.toast.err{border-left-color:var(--danger);color:var(--danger-ink)}
.settings-window{background:var(--bg-app);color:var(--ink)}
.sw-head{padding:18px 22px;background:var(--surface);border-bottom:1px solid var(--line)}
.sw-logo{width:38px;height:38px;border-radius:10px;box-shadow:var(--shadow-sm)}
.sw-kicker{font-size:9.5px;letter-spacing:.14em;color:var(--ink-faint)}
.sw-title h1{font-family:var(--ui);font-size:21px;font-weight:750;letter-spacing:-.01em;margin-top:2px}
.sw-close{width:32px;height:32px;border-radius:8px;color:var(--ink-muted)}
.sw-close:hover{background:var(--surface-sunken);color:var(--ink)}
.sw-body{background:var(--bg-app);padding:14px 0 4px}
.settings-block{margin:0 16px 12px;padding:16px 18px;border:1px solid var(--line);border-radius:13px;background:var(--surface);box-shadow:var(--shadow-sm);gap:9px}
.settings-block>b{font-size:13.5px;font-weight:700}
.settings-block p{font-size:12px;line-height:1.7;color:var(--ink-muted)}
.settings-toggle{font-size:12.5px;gap:9px}
.path-row{gap:8px}
.path-row input{height:34px;border-radius:8px;padding:0 10px;font-size:11px;border-color:var(--line)}
.settings-status{font-size:11.5px;line-height:1.6}
.link{font-size:12px}
.svn-candidates{border-radius:9px;border-color:var(--line);background:var(--surface-raised)}
.svn-cand-title{padding:8px 10px;font-size:11px;background:var(--surface-raised)}
.svn-cand{padding:8px 10px}
.svn-cand-main b{font-size:11px}
.svn-cand-main small{font-size:10.5px}
.cmd{height:32px;border-radius:8px;border-color:var(--line);background:var(--surface);font-size:12.5px;padding:0 11px;font-weight:500}
.cmd:hover{border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.cmd.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.sw-foot{padding:12px 22px;background:var(--surface);border-top:1px solid var(--line);font-size:11.5px;color:var(--ink-muted)}
.log-style-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin-top:2px}
.log-style-card{display:flex;gap:10px;align-items:center;text-align:left;border:1px solid var(--line);background:var(--surface);border-radius:10px;padding:9px;cursor:pointer;transition:border-color .14s ease,box-shadow .14s ease,background .14s ease}
.log-style-card:hover{border-color:var(--accent-line);background:var(--surface-raised)}
.log-style-card.active{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);background:var(--accent-soft)}
.ls-preview{width:54px;height:40px;flex:none;border-radius:7px;border:1px solid var(--line);display:flex;gap:3px;padding:4px;background:var(--surface)}
.ls-preview i{display:block;border-radius:3px;background:var(--surface-sunken);flex:1}
.ls-preview i:nth-child(1){flex:1.1}.ls-preview i:nth-child(2){flex:1.7}.ls-preview i:nth-child(3){flex:1.3}
.style-a .ls-preview{background:#f5f7fa}.style-a .ls-preview i:nth-child(1){background:#dbeafe}.style-a .ls-preview i:nth-child(2){background:#2563eb}.style-a .ls-preview i:nth-child(2){background:#2563eb}.style-a .ls-preview i:nth-child(3){background:#e2e8f0}
.style-b .ls-preview{background:#0b1016;border-color:#1e293b}.style-b .ls-preview i:nth-child(1){background:#17212c}.style-b .ls-preview i:nth-child(2){background:#a3e635}.style-b .ls-preview i:nth-child(3){background:#1e293b}
.style-c .ls-preview{background:#eef1f7}.style-c .ls-preview i:nth-child(1){background:#ede9fe}.style-c .ls-preview i:nth-child(2){background:#7c3aed}.style-c .ls-preview i:nth-child(3){background:#e0f2fe}
.style-d .ls-preview{background:#f1f8f7}.style-d .ls-preview i:nth-child(1){background:#d7e6e3}.style-d .ls-preview i:nth-child(2){background:#0f766e}.style-d .ls-preview i:nth-child(3){background:#e2e8f0}
.ls-body{min-width:0;display:flex;flex-direction:column;gap:1px}
.ls-body b{font-size:12px;font-weight:700;color:var(--ink)}
.ls-body em{font-style:normal;font-size:10px;color:var(--accent-ink);font-weight:600}
.ls-body small{font-size:10.5px;line-height:1.4;color:var(--ink-muted)}
.toast{top:64px;bottom:auto;right:20px;border-radius:10px;border:1px solid var(--line);border-left:1px solid var(--line);padding:10px 14px;font-size:12.5px;box-shadow:var(--shadow-pop);background:var(--surface);color:var(--ink)}
.toast.ok{border-color:var(--accent-line);color:var(--ink)}
.toast.err{border-color:var(--danger);color:var(--danger-ink)}
</style>