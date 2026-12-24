import { ref } from "vue";

export type LogStyleId = "a" | "b" | "c" | "d";

export interface LogStyleOption {
  id: LogStyleId;
  name: string;
  mode: "light" | "dark";
  modeLabel: string;
  desc: string;
}

export const LOG_STYLES: LogStyleOption[] = [
  { id: "a", name: "钴蓝分栏", mode: "light", modeLabel: "白天", desc: "左侧修订列表 + 右侧提交详情与变更路径" },
  { id: "b", name: "终端暗色", mode: "dark", modeLabel: "黑夜", desc: "深色单列列表，行内展开提交说明与路径" },
  { id: "c", name: "柔和卡片", mode: "light", modeLabel: "白天", desc: "圆角卡片时间线，头像 + 胶囊，阅读更轻松" },
  { id: "d", name: "三栏工作台", mode: "light", modeLabel: "白天", desc: "左侧筛选 + 中间列表 + 右侧详情，高效批量操作" },
];

export const LOG_STYLE_KEY = "colasvn.logStyle";
const CHANGE_EVENT = "colasvn-log-style-change";

function coerce(value: string | null | undefined): LogStyleId {
  return value === "b" || value === "c" || value === "d" ? value : "a";
}

export function readLogStyle(): LogStyleId {
  try {
    return coerce(localStorage.getItem(LOG_STYLE_KEY));
  } catch {
    return "a";
  }
}

/** 响应式全局当前日志风格，主窗口设置与独立日志窗口共享。 */
export const logStyle = ref<LogStyleId>(readLogStyle());

export function setLogStyle(next: LogStyleId) {
  const id = coerce(next);
  logStyle.value = id;
  try {
    localStorage.setItem(LOG_STYLE_KEY, id);
  } catch {
    /* ignore storage errors */
  }
  window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: id }));
}

export function initLogStyleSync() {
  logStyle.value = readLogStyle();
  window.addEventListener("storage", (ev) => {
    if (ev.key === LOG_STYLE_KEY) logStyle.value = coerce(ev.newValue);
  });
  window.addEventListener(CHANGE_EVENT, (ev) => {
    const detail = (ev as CustomEvent).detail as string | undefined;
    if (detail) logStyle.value = coerce(detail);
  });
}