<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import { tr } from "../i18n";
import type {
  BlockResolutionInput,
  ConflictApplyResult,
  ConflictBlock,
  ConflictFileModel,
} from "../types";

const props = defineProps<{ path: string }>();

interface Decision {
  choice: "" | "mine" | "theirs" | "base" | "both" | "manual";
  manualText: string;
  bothOrder: "mine_first" | "theirs_first";
  editing: boolean;
  confirmed: boolean;
}

const loading = ref(true);
const errorText = ref("");
const model = ref<ConflictFileModel | null>(null);
const decisions = ref<Record<number, Decision>>({});
const currentBlock = ref(0);
const expandedContexts = ref<Set<number>>(new Set());

const saving = ref(false);
const saveError = ref("");
const result = ref<ConflictApplyResult | null>(null);
const binaryChoice = ref<"mine" | "theirs">("mine");

function newDecision(): Decision {
  return {
    choice: "",
    manualText: "",
    bothOrder: "mine_first",
    editing: false,
    confirmed: false,
  };
}

function dec(b: ConflictBlock): Decision {
  if (!decisions.value[b.id]) decisions.value[b.id] = newDecision();
  return decisions.value[b.id];
}

async function load() {
  loading.value = true;
  errorText.value = "";
  saveError.value = "";
  result.value = null;
  try {
    const m = await api.conflictModel(props.path);
    model.value = m;
    const map: Record<number, Decision> = {};
    for (const b of m.blocks) map[b.id] = newDecision();
    decisions.value = map;
    currentBlock.value = 0;
    expandedContexts.value = new Set();
  } catch (e) {
    errorText.value = String(e);
  } finally {
    loading.value = false;
  }
}

const blocks = computed(() => model.value?.blocks ?? []);
const resolvedCount = computed(() => blocks.value.filter((b) => isResolved(b)).length);
const remainingCount = computed(() => blocks.value.length - resolvedCount.value);
const hasManualMarkers = computed(() =>
  blocks.value.some((b) => {
    const d = dec(b);
    return d.choice === "manual" && /^(<<<<<<<|=======|>>>>>>>|\|\|\|\|\|\|\|)/m.test(d.manualText);
  }),
);
const canSave = computed(
  () =>
    !!model.value &&
    model.value.conflictType === "text" &&
    blocks.value.length > 0 &&
    remainingCount.value === 0 &&
    !hasManualMarkers.value &&
    !saving.value,
);
const dirty = computed(() =>
  blocks.value.some((b) => {
    const d = decisions.value[b.id];
    return d && d.choice !== "";
  }),
);

function conflictTypeLabel(t: string) {
  switch (t) {
    case "text":
      return tr("文本冲突", "Text conflict");
    case "binary":
      return tr("二进制冲突", "Binary conflict");
    case "property":
      return tr("属性冲突", "Property conflict");
    case "tree":
      return tr("树冲突", "Tree conflict");
    default:
      return tr("冲突", "Conflict");
  }
}

function isResolved(b: ConflictBlock) {
  const d = decisions.value[b.id];
  if (!d) return false;
  if (d.choice === "manual") return d.confirmed && !/^(<<<<<<<|=======|>>>>>>>|\|\|\|\|\|\|\|)/m.test(d.manualText);
  return ["mine", "theirs", "base", "both"].includes(d.choice);
}

function shortStatus(b: ConflictBlock) {
  const d = dec(b);
  switch (d.choice) {
    case "mine":
      return tr("用我的", "Mine");
    case "theirs":
      return tr("用 SVN 上的", "Theirs");
    case "base":
      return tr("用基准", "Base");
    case "both":
      return tr("都保留", "Both");
    case "manual":
      return d.confirmed ? tr("已手改", "Manual") : tr("编辑中", "Editing");
    default:
      return tr("未解决", "Unresolved");
  }
}

function blockStatusText(b: ConflictBlock) {
  const d = dec(b);
  switch (d.choice) {
    case "mine":
      return tr("已采用「用我的」", "Using Mine");
    case "theirs":
      return tr("已采用「用 SVN 上的」", "Using Theirs");
    case "base":
      return tr("已采用「用基准」", "Using Base");
    case "both":
      return tr("已采用「两者都保留」", "Keeping Both");
    case "manual":
      return d.confirmed ? tr("已手改", "Manually edited") : tr("手改中…", "Editing…");
    default:
      return tr("未解决", "Unresolved");
  }
}

function choose(b: ConflictBlock, choice: Decision["choice"]) {
  const d = dec(b);
  if (choice === "manual") {
    d.choice = "manual";
    if (!d.manualText) d.manualText = b.mine.join("\n");
    d.editing = true;
    d.confirmed = false;
  } else {
    d.choice = choice;
    d.editing = false;
    d.confirmed = true;
  }
  saveError.value = "";
}

function confirmManual(b: ConflictBlock) {
  const d = dec(b);
  d.editing = false;
  d.confirmed = true;
  saveError.value = "";
}

function cancelManual(b: ConflictBlock) {
  const d = dec(b);
  d.choice = "";
  d.manualText = "";
  d.editing = false;
  d.confirmed = false;
  saveError.value = "";
}

function swapBoth(b: ConflictBlock) {
  const d = dec(b);
  d.bothOrder = d.bothOrder === "mine_first" ? "theirs_first" : "mine_first";
}

function mergedLines(b: ConflictBlock): string[] {
  const d = dec(b);
  switch (d.choice) {
    case "mine":
      return b.mine;
    case "theirs":
      return b.theirs;
    case "base":
      return b.base;
    case "both":
      return d.bothOrder === "mine_first" ? [...b.mine, ...b.theirs] : [...b.theirs, ...b.mine];
    case "manual":
      if (!d.manualText) return [];
      return d.manualText.replace(/\r\n/g, "\n").split("\n");
    default:
      return [];
  }
}

function sourceLines(lines: string[], base: string[]) {
  return lines.map((line, idx) => {
    const changed = base.length !== lines.length || line !== (base[idx] ?? "");
    return { line, changed };
  });
}

function manualHasMarkers(b: ConflictBlock) {
  const d = dec(b);
  return d.choice === "manual" && /^(<<<<<<<|=======|>>>>>>>|\|\|\|\|\|\|\|)/m.test(d.manualText);
}

function contextText(idx: number) {
  return model.value?.contexts?.[idx] ?? [];
}

function contextTitle(idx: number) {
  const n = model.value?.blocks.length ?? 0;
  const len = contextText(idx).length;
  if (idx === 0) return tr(`前面相同内容 ${len} 行`, `${len} unchanged lines before`);
  if (idx >= n) return tr(`后面相同内容 ${len} 行`, `${len} unchanged lines after`);
  return tr(`与下一处冲突之间有 ${len} 行相同内容`, `${len} unchanged lines before next conflict`);
}

function toggleContext(idx: number) {
  const next = new Set(expandedContexts.value);
  if (next.has(idx)) next.delete(idx);
  else next.add(idx);
  expandedContexts.value = next;
}

function goBlock(index: number) {
  const list = blocks.value;
  if (!list.length) return;
  const next = (index + list.length) % list.length;
  currentBlock.value = next;
  const el = document.getElementById(`merge-block-${list[next].id}`);
  el?.scrollIntoView({ behavior: "smooth", block: "start" });
}

function goNextUnresolved(step = 1) {
  const list = blocks.value;
  if (!list.length) return;
  for (let off = 1; off <= list.length; off++) {
    const idx = (currentBlock.value + step * off + list.length * 2) % list.length;
    if (!isResolved(list[idx])) {
      goBlock(idx);
      return;
    }
  }
  goBlock(currentBlock.value + step);
}

function buildResolutions(): BlockResolutionInput[] {
  return blocks.value.map((b) => {
    const d = dec(b);
    return {
      id: b.id,
      choice: d.choice || "unresolved",
      manualText: d.choice === "manual" ? d.manualText : null,
      bothOrder: d.choice === "both" ? d.bothOrder : null,
    };
  });
}

async function saveText() {
  if (!canSave.value) return;
  saving.value = true;
  saveError.value = "";
  try {
    const res = await api.conflictApply(props.path, buildResolutions(), true, null);
    result.value = res;
    await api.notifyWorkingCopyChanged(props.path).catch(() => undefined);
  } catch (e) {
    saveError.value = String(e);
  } finally {
    saving.value = false;
  }
}

async function saveBinary() {
  if (saving.value) return;
  saving.value = true;
  saveError.value = "";
  try {
    const res = await api.conflictApply(props.path, [], true, binaryChoice.value);
    result.value = res;
    await api.notifyWorkingCopyChanged(props.path).catch(() => undefined);
  } catch (e) {
    saveError.value = String(e);
  } finally {
    saving.value = false;
  }
}

async function markSimpleResolved() {
  if (saving.value) return;
  saving.value = true;
  saveError.value = "";
  try {
    const out = await api.resolve(props.path);
    result.value = {
      path: props.path,
      backupPath: null,
      resolved: true,
      output: out || tr("已标记为解决", "Marked as resolved"),
      resolveError: null,
    };
    await api.notifyWorkingCopyChanged(props.path).catch(() => undefined);
  } catch (e) {
    saveError.value = String(e);
  } finally {
    saving.value = false;
  }
}

async function retryResolve() {
  if (saving.value) return;
  saving.value = true;
  saveError.value = "";
  try {
    const out = await api.resolve(props.path);
    if (result.value) {
      result.value = {
        ...result.value,
        resolved: true,
        resolveError: null,
        output: out || tr("已标记为解决", "Marked as resolved"),
      };
    }
    await api.notifyWorkingCopyChanged(props.path).catch(() => undefined);
  } catch (e) {
    saveError.value = String(e);
  } finally {
    saving.value = false;
  }
}

function closeWindow() {
  void api.closeWindow();
}

function onKeydown(e: KeyboardEvent) {
  const target = e.target as HTMLElement | null;
  const inField = target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT");
  if (e.key === "Escape") {
    closeWindow();
    return;
  }
  if (e.key === "F7") {
    e.preventDefault();
    goNextUnresolved(e.shiftKey ? -1 : 1);
    return;
  }
  if (inField || !blocks.value.length) return;
  const cur = blocks.value[currentBlock.value];
  if (!cur) return;
  if (e.altKey && e.key === "ArrowLeft") {
    e.preventDefault();
    choose(cur, "mine");
  } else if (e.altKey && e.key === "ArrowRight") {
    e.preventDefault();
    choose(cur, "theirs");
  } else if (e.altKey && e.key === "3") {
    e.preventDefault();
    choose(cur, "both");
  }
}

onMounted(() => {
  void load();
  window.addEventListener("keydown", onKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <div class="merge-window">
    <header class="mw-head">
      <div class="mw-title">
        <img class="mw-icon" src="/icons/resolve.png" alt="" />
        <div class="mw-title-text">
          <h1>{{ tr("解决冲突", "Resolve Conflict") }}<span v-if="model"> · {{ model.fileName }}</span></h1>
          <div class="mw-path" :title="path">{{ model?.relPath || path }}</div>
        </div>
        <span v-if="model" class="mw-type">{{ conflictTypeLabel(model.conflictType) }}</span>
      </div>
      <div class="mw-head-actions">
        <button class="mw-btn" type="button" :disabled="saving" @click="closeWindow">{{ tr("取消", "Cancel") }}</button>
        <button
          v-if="model?.conflictType === 'text' && blocks.length"
          class="mw-btn primary"
          type="button"
          :disabled="!canSave"
          :title="remainingCount > 0 ? `还有 ${remainingCount} 处冲突未裁决` : ''"
          @click="saveText"
        >
          {{ saving ? tr("保存中…", "Saving…") : tr("保存并标记为解决", "Save & Mark Resolved") }}
        </button>
      </div>
    </header>

    <div v-if="loading" class="mw-state">
      <span class="mw-spinner"></span>{{ tr("正在读取冲突文件…", "Reading conflict file…") }}
    </div>
    <div v-else-if="errorText" class="mw-state bad">
      <b>{{ tr("读取冲突文件失败", "Failed to load conflict file") }}</b>
      <pre>{{ errorText }}</pre>
    </div>

    <template v-else-if="model">
      <div v-if="result" class="mw-result" :class="{ warn: !result.resolved }">
        <div class="mw-result-mark">{{ result.resolved ? "✓" : "!" }}</div>
        <h2>{{ result.resolved ? tr("冲突已解决", "Conflict resolved") : tr("已写入，但未清除冲突状态", "Written, but conflict state not cleared") }}</h2>
        <p v-if="result.resolved">{{ tr("合并结果已写回文件，并执行了 svn resolve --accept working。", "The merged result was written and svn resolve --accept working was executed.") }}</p>
        <pre v-if="result.output">{{ result.output }}</pre>
        <p v-if="result.backupPath" class="mw-backup">{{ tr("原文件备份", "Backup") }}：{{ result.backupPath }}</p>
        <div v-if="result.resolveError" class="mw-error">
          {{ tr("svn resolve 失败", "svn resolve failed") }}：{{ result.resolveError }}
        </div>
        <div v-if="saveError" class="mw-error">{{ saveError }}</div>
        <div class="mw-result-actions">
          <button v-if="!result.resolved" class="mw-btn" type="button" :disabled="saving" @click="retryResolve">
            {{ saving ? tr("处理中…", "Working…") : tr("重试 resolve", "Retry resolve") }}
          </button>
          <button class="mw-btn primary" type="button" @click="closeWindow">{{ tr("完成", "Done") }}</button>
        </div>
      </div>

      <!-- 二进制冲突 -->
      <div v-else-if="model.conflictType === 'binary'" class="mw-special">
        <div class="mw-special-mark">BIN</div>
        <h2>{{ tr("二进制冲突", "Binary conflict") }}</h2>
        <p>{{ model.binaryNote || tr("二进制文件不能逐行合并，请选择保留整份文件。", "Binary files cannot be merged line by line; choose one whole file.") }}</p>
        <div class="mw-binary-choices">
          <label :class="{ active: binaryChoice === 'mine' }">
            <input v-model="binaryChoice" type="radio" value="mine" />
            <b>{{ tr("用我的（本地版本）", "Keep mine") }}</b>
            <span>{{ tr("工作副本当前文件", "Current working copy file") }}</span>
          </label>
          <label :class="{ active: binaryChoice === 'theirs' }">
            <input v-model="binaryChoice" type="radio" value="theirs" />
            <b>{{ tr("用 SVN 上的（仓库版本）", "Use theirs") }}</b>
            <span>{{ tr("仓库传入的版本", "Incoming repository version") }}</span>
          </label>
        </div>
        <div v-if="saveError" class="mw-error">{{ saveError }}</div>
        <button class="mw-btn primary" type="button" :disabled="saving" @click="saveBinary">
          {{ saving ? tr("处理中…", "Working…") : tr("确认并标记为解决", "Confirm & Mark Resolved") }}
        </button>
      </div>

      <!-- 属性 / 树冲突 -->
      <div v-else-if="model.conflictType === 'property' || model.conflictType === 'tree'" class="mw-special">
        <div class="mw-special-mark">{{ model.conflictType === "property" ? "PROP" : "TREE" }}</div>
        <h2>{{ conflictTypeLabel(model.conflictType) }}</h2>
        <p v-if="model.conflictType === 'property'">
          {{ tr("该文件存在属性冲突（通常记录在 .prej 中），不能按正文逐行合并；请检查属性后再标记为解决。", "This file has a property conflict (usually in .prej) and cannot be merged as text; inspect properties before marking resolved.") }}
        </p>
        <p v-else>
          {{ tr("该文件存在树冲突（目录/文件在本地与仓库的结构变更不一致）；请确认磁盘内容后再标记为解决。", "This file has a tree conflict; verify the working copy content before marking resolved.") }}
        </p>
        <div v-if="saveError" class="mw-error">{{ saveError }}</div>
        <div class="mw-special-actions">
          <button class="mw-btn" type="button" @click="api.openPath(path)">{{ tr("打开位置", "Open location") }}</button>
          <button class="mw-btn primary" type="button" :disabled="saving" @click="markSimpleResolved">
            {{ saving ? tr("处理中…", "Working…") : tr("标记为解决", "Mark as Resolved") }}
          </button>
        </div>
      </div>

      <template v-else>
        <div v-if="blocks.length" class="mw-nav">
          <button class="mw-nav-btn" type="button" @click="goBlock(currentBlock - 1)">‹ {{ tr("上一处", "Prev") }}</button>
          <div class="mw-chips">
            <button
              v-for="(b, idx) in blocks"
              :key="b.id"
              type="button"
              class="mw-chip"
              :class="{ active: idx === currentBlock, resolved: isResolved(b) }"
              @click="goBlock(idx)"
            >
              <i></i>{{ tr("冲突", "Conflict") }} {{ idx + 1 }}/{{ blocks.length }} · {{ shortStatus(b) }}
            </button>
          </div>
          <button class="mw-nav-btn" type="button" @click="goNextUnresolved(1)">{{ tr("下一处未解决", "Next unresolved") }} ›</button>
        </div>

        <div class="mw-scroll">
          <div v-if="!blocks.length" class="mw-empty-box">
            <b>{{ tr("没有检测到标准的冲突标记", "No standard conflict markers found") }}</b>
            <p>{{ tr("文件可能已经被手动编辑过；可以检查内容后直接标记为解决。", "The file may already have been edited manually; inspect it and mark resolved.") }}</p>
            <button class="mw-btn primary" type="button" :disabled="saving" @click="markSimpleResolved">
              {{ tr("标记为解决", "Mark as Resolved") }}
            </button>
          </div>

          <template v-for="(b, idx) in blocks" :key="b.id">
            <div v-if="contextText(idx).length" class="mw-ctx">
              <button type="button" class="mw-ctx-bar" @click="toggleContext(idx)">
                <span>⋯ {{ contextTitle(idx) }}</span>
                <em>{{ expandedContexts.has(idx) ? tr("收起 ▴", "Collapse") : tr("展开 ▾", "Expand") }}</em>
              </button>
              <pre v-if="expandedContexts.has(idx)" class="mw-ctx-lines">{{ contextText(idx).join("\n") }}</pre>
            </div>

            <section
              :id="`merge-block-${b.id}`"
              class="mw-card"
              :class="{ active: idx === currentBlock, resolved: isResolved(b) }"
              @click="currentBlock = idx"
            >
              <header class="mw-card-head">
                <div class="mw-card-title">
                  <span class="mw-dot"></span>
                  <b>{{ tr("冲突", "Conflict") }} {{ idx + 1 }} / {{ blocks.length }}</b>
                  <span class="mw-status" :class="{ ok: isResolved(b) }">{{ blockStatusText(b) }}</span>
                </div>
                <div class="mw-card-actions" @click.stop>
                  <button type="button" class="mw-act" :class="{ active: dec(b).choice === 'mine' }" @click="choose(b, 'mine')">{{ tr("用我的", "Mine") }}</button>
                  <button type="button" class="mw-act" :class="{ active: dec(b).choice === 'theirs' }" @click="choose(b, 'theirs')">{{ tr("用 SVN 上的", "Theirs") }}</button>
                  <button type="button" class="mw-act" :class="{ active: dec(b).choice === 'both' }" @click="choose(b, 'both')">{{ tr("都保留", "Both") }}</button>
                  <button type="button" class="mw-act" :class="{ active: dec(b).choice === 'base' }" :disabled="!b.base.length" :title="!b.base.length ? tr('当前 SVN 未提供基准段', 'No base section available') : ''" @click="choose(b, 'base')">{{ tr("用基准", "Base") }}</button>
                  <button type="button" class="mw-act" :class="{ active: dec(b).choice === 'manual' }" @click="choose(b, 'manual')">{{ tr("手改", "Edit") }}</button>
                </div>
              </header>

              <div class="mw-sources">
                <div class="mw-source mine">
                  <div class="mw-source-title"><b>MINE</b><span>{{ tr("我的版本", "My version") }}</span></div>
                  <div class="mw-source-lines">
                    <div v-for="(item, li) in sourceLines(b.mine, b.base)" :key="li" class="mw-line" :class="{ chg: item.changed }">
                      <span class="mw-ln">{{ li + 1 }}</span><span class="mw-text">{{ item.line || " " }}</span>
                    </div>
                    <div v-if="!b.mine.length" class="mw-empty-line">{{ tr("（空）", "(empty)") }}</div>
                  </div>
                </div>
                <div class="mw-source base">
                  <div class="mw-source-title"><b>BASE</b><span>{{ tr("基准版本", "Common ancestor") }}</span></div>
                  <div class="mw-source-lines">
                    <div v-for="(line, li) in b.base" :key="li" class="mw-line">
                      <span class="mw-ln">{{ li + 1 }}</span><span class="mw-text">{{ line || " " }}</span>
                    </div>
                    <div v-if="!b.base.length" class="mw-empty-line">{{ tr("（空 / 未提供基准段）", "(empty / no base)") }}</div>
                  </div>
                </div>
                <div class="mw-source theirs">
                  <div class="mw-source-title"><b>THEIRS</b><span>{{ tr("对方版本", "Incoming version") }}</span></div>
                  <div class="mw-source-lines">
                    <div v-for="(item, li) in sourceLines(b.theirs, b.base)" :key="li" class="mw-line" :class="{ chg: item.changed }">
                      <span class="mw-ln">{{ li + 1 }}</span><span class="mw-text">{{ item.line || " " }}</span>
                    </div>
                    <div v-if="!b.theirs.length" class="mw-empty-line">{{ tr("（空）", "(empty)") }}</div>
                  </div>
                </div>
              </div>

              <div class="mw-merged">
                <div class="mw-merged-head">
                  <div><b>MERGED</b><span>{{ tr("合并结果", "Merged result") }}</span></div>
                  <button
                    v-if="dec(b).choice === 'both'"
                    type="button"
                    class="mw-link"
                    @click.stop="swapBoth(b)"
                  >
                    {{ tr("顺序", "Order") }}：{{ dec(b).bothOrder === "mine_first" ? tr("我的 → 对方", "Mine → Theirs") : tr("对方 → 我的", "Theirs → Mine") }} ⇄
                  </button>
                  <button v-if="dec(b).choice && dec(b).choice !== 'manual'" type="button" class="mw-link" @click.stop="cancelManual(b)">{{ tr("重新选择", "Reset") }}</button>
                </div>

                <template v-if="dec(b).choice === 'manual' && dec(b).editing">
                  <textarea
                    v-model="dec(b).manualText"
                    class="mw-textarea"
                    rows="6"
                    spellcheck="false"
                    :disabled="saving"
                    @click.stop
                  ></textarea>
                  <div class="mw-manual-bar">
                    <button type="button" class="mw-btn primary" @click.stop="confirmManual(b)">{{ tr("完成手改", "Finish edit") }}</button>
                    <button type="button" class="mw-btn" @click.stop="cancelManual(b)">{{ tr("取消手改", "Cancel edit") }}</button>
                    <span v-if="manualHasMarkers(b)" class="mw-warn">{{ tr("仍包含冲突标记", "Still contains conflict markers") }}</span>
                  </div>
                </template>
                <template v-else-if="dec(b).choice === 'manual'">
                  <div class="mw-merged-preview">
                    <div v-for="(line, li) in mergedLines(b)" :key="li" class="mw-line"><span class="mw-ln">{{ li + 1 }}</span><span class="mw-text">{{ line || " " }}</span></div>
                    <div v-if="!mergedLines(b).length" class="mw-empty-line">{{ tr("（该冲突块结果为空）", "(empty result)") }}</div>
                  </div>
                  <div class="mw-manual-bar"><button type="button" class="mw-btn" @click.stop="dec(b).editing = true">{{ tr("继续编辑", "Edit again") }}</button></div>
                </template>
                <template v-else-if="dec(b).choice">
                  <div class="mw-merged-preview">
                    <div v-for="(line, li) in mergedLines(b)" :key="li" class="mw-line"><span class="mw-ln">{{ li + 1 }}</span><span class="mw-text">{{ line || " " }}</span></div>
                    <div v-if="!mergedLines(b).length" class="mw-empty-line">{{ tr("（该冲突块结果为空）", "(empty result)") }}</div>
                  </div>
                </template>
                <div v-else class="mw-merged-placeholder">
                  {{ tr("选择上方按钮，或点「手改」直接编辑本块结果", "Choose an action above, or click Edit to edit this block result") }}
                </div>
              </div>
            </section>
          </template>

          <div v-if="blocks.length && contextText(blocks.length).length" class="mw-ctx">
            <button type="button" class="mw-ctx-bar" @click="toggleContext(blocks.length)">
              <span>⋯ {{ contextTitle(blocks.length) }}</span>
              <em>{{ expandedContexts.has(blocks.length) ? tr("收起 ▴", "Collapse") : tr("展开 ▾", "Expand") }}</em>
            </button>
            <pre v-if="expandedContexts.has(blocks.length)" class="mw-ctx-lines">{{ contextText(blocks.length).join("\n") }}</pre>
          </div>
        </div>

        <div v-if="saveError" class="mw-error mw-error-footer">{{ saveError }}</div>
        <footer class="mw-foot">
          <span>{{ tr("剩余未裁决", "Unresolved") }} <b>{{ remainingCount }}</b> {{ tr("处", "") }} · {{ tr("已解决", "Resolved") }} {{ resolvedCount }} / {{ blocks.length }}</span>
          <span v-if="hasManualMarkers" class="mw-warn">{{ tr("手改结果仍包含冲突标记，无法保存", "Manual result still contains conflict markers") }}</span>
          <span v-else-if="dirty" class="mw-unsaved">{{ tr("未保存", "Unsaved") }}</span>
          <span class="mw-spacer"></span>
          <span class="mw-hint">F7 {{ tr("下一处未解决", "next unresolved") }} · Alt+←/→ {{ tr("采纳", "take") }}</span>
        </footer>
      </template>
    </template>
  </div>
</template>

<style scoped>
.merge-window{height:100vh;display:flex;flex-direction:column;background:var(--surface);color:var(--ink);font-family:var(--sans, system-ui, "Segoe UI", "Microsoft YaHei", sans-serif);--mw-mine:#eaf2ff;--mw-theirs:#e8f7ee;--mw-base:#f4f1ea;--mw-merged:#f7f4ec}
:global(body[data-theme="dark"]) .merge-window{--mw-mine:#16263f;--mw-theirs:#102a1b;--mw-base:#242821;--mw-merged:#1d211c}
.mw-head{display:flex;align-items:center;justify-content:space-between;gap:14px;padding:12px 18px;border-bottom:1px solid var(--line-strong);background:var(--surface-raised);flex:none;flex-wrap:wrap}
.mw-title{display:flex;align-items:center;gap:10px;min-width:0}
.mw-icon{width:24px;height:24px;object-fit:contain;flex:none}
.mw-title-text{min-width:0}
.mw-title h1{font-size:20px;line-height:1.15;margin:0;font-family:var(--display, Georgia, serif)}
.mw-path{font-family:var(--mono);font-size:11.5px;color:var(--ink-muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:50vw}
.mw-type{font-size:11.5px;font-weight:700;padding:2px 8px;border:1px solid var(--danger);color:var(--danger-ink);border-radius:2px;white-space:nowrap}
.mw-head-actions{display:flex;align-items:center;gap:8px}
.mw-btn{height:30px;padding:0 11px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:12.5px;cursor:pointer;white-space:nowrap}
.mw-btn:hover:not(:disabled){border-color:var(--accent-line);color:var(--ink)}
.mw-btn:disabled{opacity:.45;cursor:not-allowed}
.mw-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.mw-state{flex:1;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;color:var(--ink-soft);padding:30px;font-size:14px}
.mw-state.bad{align-items:flex-start;color:var(--danger-ink)}
.mw-state pre{white-space:pre-wrap;font-family:var(--mono);font-size:12px;background:var(--danger-bg);padding:10px;margin:0;width:100%}
.mw-spinner{width:20px;height:20px;border:2px solid var(--line-strong);border-top-color:var(--accent);border-radius:50%;animation:mwspin .8s linear infinite}
@keyframes mwspin{to{transform:rotate(360deg)}}
.mw-nav{display:flex;align-items:center;gap:8px;padding:8px 16px;border-bottom:1px solid var(--line);background:var(--surface-sunken);flex:none;flex-wrap:wrap}
.mw-nav-btn{height:26px;padding:0 8px;border:1px solid var(--line-strong);background:var(--surface);color:var(--ink-soft);font-size:11.5px;border-radius:3px;cursor:pointer;white-space:nowrap}
.mw-nav-btn:hover{border-color:var(--accent-line);color:var(--ink)}
.mw-chips{display:flex;align-items:center;gap:5px;flex:1;min-width:0;overflow:auto;padding-bottom:1px}
.mw-chip{display:inline-flex;align-items:center;gap:5px;height:25px;padding:0 8px;border:1px solid var(--line-strong);background:var(--surface);color:var(--ink-soft);font-size:11.5px;border-radius:3px;cursor:pointer;white-space:nowrap}
.mw-chip i{width:7px;height:7px;border-radius:50%;background:var(--danger);display:inline-block}
.mw-chip.resolved i{background:#15803d}
.mw-chip.active{border-color:var(--accent);color:var(--accent-ink);box-shadow:inset 0 0 0 1px var(--accent)}
.mw-scroll{flex:1;overflow:auto;padding:14px 16px 24px;display:flex;flex-direction:column;gap:10px}
.mw-ctx{display:flex;flex-direction:column}
.mw-ctx-bar{display:flex;align-items:center;justify-content:space-between;gap:10px;border:1px dashed var(--line);background:var(--surface-sunken);color:var(--ink-muted);font-size:11.5px;padding:5px 10px;cursor:pointer;width:100%;text-align:left}
.mw-ctx-bar em{font-style:normal;color:var(--accent-ink);font-weight:600}
.mw-ctx-lines{margin:0;padding:8px 12px;background:var(--surface-sunken);border:1px solid var(--line);border-top:0;font-family:var(--mono);font-size:12px;line-height:1.55;color:var(--ink-soft);white-space:pre;overflow:auto;max-height:180px}
.mw-card{border:1px solid var(--line-strong);background:var(--surface);box-shadow:0 2px 8px rgba(0,0,0,.04);display:flex;flex-direction:column;scroll-margin-top:12px}
.mw-card.active{border-color:var(--accent)}
.mw-card-head{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:8px 12px;background:var(--surface-raised);border-bottom:1px solid var(--line);flex-wrap:wrap}
.mw-card-title{display:flex;align-items:center;gap:8px;font-size:13px;flex-wrap:wrap}
.mw-dot{width:9px;height:9px;border-radius:50%;background:var(--danger);display:inline-block;flex:none}
.mw-card.resolved .mw-dot{background:#15803d}
.mw-status{font-size:11.5px;color:var(--danger-ink);font-weight:600}
.mw-status.ok{color:#15803d}
.mw-card-actions{display:flex;align-items:center;gap:4px;flex-wrap:wrap}
.mw-act{height:26px;padding:0 9px;border:1px solid var(--line-strong);border-radius:3px;background:var(--surface);color:var(--ink-soft);font-size:12px;cursor:pointer;white-space:nowrap}
.mw-act:hover:not(:disabled){border-color:var(--accent-line);color:var(--ink)}
.mw-act.active{background:var(--accent-soft, #f3e7dd);border-color:var(--accent);color:var(--accent-ink);font-weight:700}
.mw-act:disabled{opacity:.4;cursor:not-allowed}
.mw-sources{display:grid;grid-template-columns:1fr 1fr 1fr;gap:0;border-bottom:1px solid var(--line)}
.mw-source{min-width:0;border-right:1px solid var(--line);display:flex;flex-direction:column}
.mw-source:last-child{border-right:0}
.mw-source-title{display:flex;align-items:baseline;gap:6px;padding:6px 10px;font-size:11px;border-bottom:1px solid var(--line)}
.mw-source-title b{font-family:var(--mono);letter-spacing:.04em;font-size:11px}
.mw-source-title span{color:var(--ink-muted);font-size:11px}
.mw-source.mine{background:var(--mw-mine)}.mw-source.base{background:var(--mw-base)}.mw-source.theirs{background:var(--mw-theirs)}
.mw-source-lines{padding:5px 0;font-family:var(--mono);font-size:12px;line-height:1.55;overflow:auto;max-height:220px;min-height:44px}
.mw-line{display:flex;align-items:baseline;gap:6px;padding:0 8px;min-width:0}
.mw-ln{width:24px;flex:none;text-align:right;color:var(--ink-muted);font-size:10.5px;user-select:none}
.mw-text{white-space:pre;overflow:hidden;text-overflow:ellipsis;min-width:0;flex:1}
.mw-source.mine .mw-line.chg,.mw-source.theirs .mw-line.chg{background:rgba(37,99,235,.09);font-weight:600}
.mw-empty-line{color:var(--ink-muted);font-style:italic;padding:2px 10px;font-size:11.5px;font-family:inherit}
.mw-merged{border-top:1px solid var(--line);background:var(--mw-merged);padding:8px 12px 10px;display:flex;flex-direction:column;gap:6px}
.mw-merged-head{display:flex;align-items:center;justify-content:space-between;gap:8px;font-size:11.5px}
.mw-merged-head b{font-family:var(--mono);letter-spacing:.04em;font-size:11px}
.mw-merged-head span{color:var(--ink-muted);margin-left:6px}
.mw-link{border:0;background:transparent;color:var(--accent-ink);font-size:11.5px;font-weight:600;cursor:pointer;padding:0}
.mw-link:hover{text-decoration:underline}
.mw-merged-preview{font-family:var(--mono);font-size:12px;line-height:1.6;background:var(--surface);border:1px solid var(--line);max-height:160px;overflow:auto;padding:4px 0}
.mw-merged-placeholder{border:1px dashed var(--line-strong);background:var(--surface);padding:12px 14px;color:var(--ink-muted);font-size:12.5px}
.mw-textarea{width:100%;min-height:88px;resize:vertical;border:1px solid var(--accent-line,var(--line-strong));background:var(--surface);color:var(--ink);font-family:var(--mono);font-size:12.5px;line-height:1.55;padding:7px 9px;outline:none}
.mw-textarea:focus{outline:2px solid var(--accent);outline-offset:1px}
.mw-manual-bar{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.mw-warn{color:#b45309;font-size:11.5px;font-weight:600}
.mw-unsaved{color:var(--accent-ink);font-size:11.5px}
.mw-foot{display:flex;align-items:center;gap:10px;padding:8px 16px;border-top:1px solid var(--line);background:var(--surface-raised);font-size:12px;color:var(--ink-soft);flex:none;flex-wrap:wrap}
.mw-foot b{color:var(--danger-ink)}
.mw-spacer{flex:1}
.mw-hint{color:var(--ink-muted);font-size:11.5px}
.mw-error{background:var(--danger-bg);color:var(--danger-ink);border-left:3px solid var(--danger);padding:8px 10px;font-size:12.5px;white-space:pre-wrap}
.mw-error-footer{margin:0 16px 6px;flex:none}
.mw-result{flex:1;display:flex;flex-direction:column;align-items:flex-start;gap:9px;padding:28px 32px;max-width:780px}
.mw-result.warn{color:var(--danger-ink)}
.mw-result-mark{width:38px;height:38px;border-radius:50%;display:grid;place-items:center;font-size:22px;font-weight:700;background:var(--ok-bg,#e8f7ee);color:var(--ok-ink,#166534);border:1px solid currentColor}
.mw-result.warn .mw-result-mark{background:var(--danger-bg);color:var(--danger-ink)}
.mw-result h2{margin:0;font-size:21px;font-family:var(--display,Georgia,serif)}
.mw-result p{margin:0;font-size:13px;color:var(--ink-soft);line-height:1.6}
.mw-result pre{margin:0;padding:10px;background:var(--surface-sunken);border:1px solid var(--line);font-family:var(--mono);font-size:12px;white-space:pre-wrap;max-width:100%;color:var(--ink-soft)}
.mw-backup{font-family:var(--mono);font-size:11.5px;word-break:break-all}
.mw-result-actions{display:flex;gap:8px;margin-top:6px}
.mw-special{flex:1;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;padding:30px;text-align:center}
.mw-special-mark{font-family:var(--mono);font-size:12px;letter-spacing:.18em;color:var(--accent-ink);border:1px solid var(--accent-line);padding:4px 10px;font-weight:700}
.mw-special h2{margin:0;font-size:20px;font-family:var(--display,Georgia,serif)}
.mw-special p{margin:0;color:var(--ink-soft);font-size:13px;max-width:680px;line-height:1.6}
.mw-binary-choices{display:grid;grid-template-columns:1fr 1fr;gap:10px;max-width:620px;width:100%;margin:8px 0}
.mw-binary-choices label{display:flex;flex-direction:column;align-items:flex-start;gap:4px;border:1px solid var(--line-strong);background:var(--surface);padding:11px 13px;text-align:left;cursor:pointer}
.mw-binary-choices label.active{border-color:var(--accent);background:var(--accent-soft,#f7ede4)}
.mw-binary-choices input{display:none}
.mw-binary-choices b{font-size:13px}.mw-binary-choices span{font-size:11.5px;color:var(--ink-muted)}
.mw-special-actions{display:flex;gap:8px;margin-top:8px}
.mw-empty-box{display:flex;flex-direction:column;align-items:center;gap:9px;padding:40px 20px;text-align:center}
.mw-empty-box b{font-size:16px}.mw-empty-box p{margin:0;color:var(--ink-soft);font-size:13px}

/* Graphite & Cobalt modern merge window */
.merge-window{background:var(--bg-app);color:var(--ink);font-family:var(--ui);--mw-mine:#eef5ff;--mw-theirs:#effaf3;--mw-base:#f3f5f8;--mw-merged:#f8fafc}
:global(body[data-theme="dark"]) .merge-window{--mw-mine:#16263f;--mw-theirs:#102a1b;--mw-base:#17212c;--mw-merged:#131c26}
.mw-head{padding:14px 20px;background:var(--surface);border-bottom-color:var(--line)}
.mw-title{gap:11px}
.mw-icon{width:22px;height:22px;border-radius:5px}
.mw-title h1{font-family:var(--ui);font-size:18px;font-weight:750;letter-spacing:-.01em}
.mw-path{font-size:11.5px;color:var(--ink-muted)}
.mw-type{font-size:11px;font-weight:650;padding:3px 9px;border-radius:999px;border-color:transparent;background:var(--danger-bg);color:var(--danger-ink)}
.mw-btn{height:32px;padding:0 12px;border-radius:8px;border-color:var(--line);background:var(--surface);font-size:12.5px;font-weight:500;color:var(--ink-soft)}
.mw-btn:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.mw-btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:700}
.mw-btn.primary:hover:not(:disabled){background:var(--accent-hover);border-color:var(--accent-hover);color:var(--on-accent)}
.mw-nav{padding:10px 20px;background:var(--surface-raised);border-bottom-color:var(--line);gap:8px}
.mw-nav-btn{height:30px;padding:0 10px;border-radius:8px;border-color:var(--line);font-size:12px;color:var(--ink-soft)}
.mw-nav-btn:hover{border-color:var(--line-strong);background:var(--surface);color:var(--ink)}
.mw-chips{gap:6px}
.mw-chip{height:29px;padding:0 10px;border-radius:999px;border-color:var(--line);font-size:11.5px;background:var(--surface);color:var(--ink-soft);gap:6px}
.mw-chip.active{border-color:var(--accent-line);background:var(--accent-soft);color:var(--accent-ink);box-shadow:none;font-weight:600}
.mw-scroll{padding:16px 20px 28px;gap:12px}
.mw-ctx-bar{border-radius:9px;border:1px solid var(--line);background:var(--surface-raised);padding:7px 11px;font-size:12px;color:var(--ink-muted)}
.mw-ctx-lines{border-radius:0 0 9px 9px;border-color:var(--line);background:var(--surface-raised);font-size:12px;padding:10px 13px}
.mw-card{border-radius:12px;border-color:var(--line);background:var(--surface);box-shadow:var(--shadow-sm);overflow:hidden}
.mw-card.active{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft)}
.mw-card-head{padding:10px 14px;background:var(--surface-raised);border-bottom-color:var(--line);gap:10px}
.mw-card-title{font-size:12.5px;gap:8px}
.mw-dot{width:8px;height:8px}
.mw-status{font-size:11.5px}
.mw-act{height:29px;padding:0 10px;border-radius:7px;border-color:var(--line);background:var(--surface);font-size:12px;color:var(--ink-soft)}
.mw-act:hover:not(:disabled){border-color:var(--line-strong);background:var(--surface-raised);color:var(--ink)}
.mw-act.active{background:var(--accent-soft);border-color:var(--accent);color:var(--accent-ink);font-weight:650}
.mw-source-title{padding:7px 12px;font-size:11.5px;border-bottom-color:var(--line);color:var(--ink-soft)}
.mw-source-title b{font-size:11px}
.mw-source-title span{font-size:10.5px;color:var(--ink-muted)}
.mw-source-lines{padding:6px 0;font-size:12px;line-height:1.6}
.mw-line{padding:0 10px;gap:8px}
.mw-ln{width:28px;font-size:10.5px;color:var(--ink-faint)}
.mw-merged{padding:9px 14px 12px;border-top-color:var(--line);gap:7px}
.mw-merged-head{font-size:12px}
.mw-merged-head b{font-size:11.5px}
.mw-merged-preview{border-radius:9px;border-color:var(--line);background:var(--surface);font-size:12px;padding:5px 0}
.mw-merged-placeholder{border-radius:9px;border-color:var(--line);padding:13px 15px;font-size:12.5px}
.mw-textarea{border-radius:9px;border-color:var(--line);font-size:12.5px;padding:9px 11px}
.mw-textarea:focus{outline:none;border-color:var(--accent);box-shadow:var(--focus-ring)}
.mw-link{font-size:12px;color:var(--accent-ink)}
.mw-foot{padding:10px 20px;background:var(--surface);border-top-color:var(--line);font-size:12px;color:var(--ink-muted)}
.mw-error{border-radius:9px;border-left:0;border:1px solid var(--danger);padding:10px 12px;font-size:12px}
.mw-error-footer{margin:0 20px 8px}
.mw-result{padding:32px 36px;gap:11px}
.mw-result-mark{width:42px;height:42px;font-size:23px}
.mw-result h2{font-family:var(--ui);font-size:20px;font-weight:750}
.mw-result p{font-size:13px;color:var(--ink-soft)}
.mw-result pre{border-radius:9px;border-color:var(--line);font-size:12px;padding:12px;background:var(--surface-raised)}
.mw-special-mark{border-radius:999px;padding:5px 12px;font-size:11px;background:var(--accent-soft)}
.mw-special h2{font-family:var(--ui);font-size:20px;font-weight:750}
.mw-binary-choices{gap:12px}
.mw-binary-choices label{border-radius:12px;border-color:var(--line);padding:14px 16px}
.mw-binary-choices label.active{border-color:var(--accent);background:var(--accent-soft)}
.mw-empty-box b{font-size:17px;font-weight:750}
.mw-state{font-size:13.5px;color:var(--ink-muted)}
.mw-state pre{border-radius:9px;padding:12px}
</style>