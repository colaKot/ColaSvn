import { ref } from "vue";

export type Lang = "zh" | "en";

const STORAGE_KEY = "colasvn.lang";

function readStoredLanguage(): Lang {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    return stored === "en" ? "en" : "zh";
  } catch {
    return "zh";
  }
}

export const locale = ref<Lang>(readStoredLanguage());

export function setLocale(next: Lang) {
  locale.value = next;
  document.documentElement.lang = next === "zh" ? "zh-CN" : "en";
  try {
    localStorage.setItem(STORAGE_KEY, next);
  } catch {
    /* ignore */
  }
}

export function tr(zh: string, en: string): string {
  return locale.value === "en" ? en : zh;
}

/**
 * 轻量中英翻译层：
 * 界面默认中文；切到英文时，把已渲染 UI 中的中文短语替换为英文。
 * 用户数据区域（提交说明、文件路径、Diff 内容等）通过 skip 选择器跳过，不做翻译。
 */
type Rule = [RegExp, string];

const rules: Rule[] = [
  // 产品名
  [/RustSVN/g, "ColaSvn"],

  // 已忽略项管理（放在通用短词规则之前，避免「取消」「加入版本控制」等先被替换）
  [/添加忽略规则…/g, "Add Ignore Rule…"],
  [/添加忽略规则/g, "Add Ignore Rule"],
  [/写入 svn:ignore/g, "Write svn:ignore"],
  [/写入中…/g, "Writing…"],
  [/取消忽略/g, "Remove Ignore"],
  [/强制加入版本控制/g, "Force Add to Version Control"],
  [/忽略（加入 svn:ignore）/g, "Ignore (add to svn:ignore)"],
  [/^忽略$/g, "Ignore"],
  [/正在分析忽略规则…/g, "Analyzing ignore rules…"],
  [/忽略来源/g, "Ignore source"],
  [/匹配规则/g, "Matched rule"],
  [/规则目录/g, "Rule directory"],
  [/该目录 svn:ignore/g, "Directory svn:ignore"],
  [/目录 svn:ignore/g, "Directory svn:ignore"],
  [/点「取消忽略」会从该目录的 svn:ignore 中移除命中的规则，之后它变为未受控；规则是目录的版本化属性，提交后对其他同事生效。/g, "Click Remove Ignore to remove the matching rule from this directory's svn:ignore; the item then becomes unversioned. The rule is a versioned directory property and takes effect for others after commit."],
  [/全局忽略无法在单个目录取消；可点「强制加入版本控制」把它纳入版本控制，或修改 SVN 配置文件的 global-ignores。/g, "Global ignores cannot be removed for a single directory. Use Force Add to Version Control to track it, or edit global-ignores in the SVN config file."],
  [/在指定目录的 svn:ignore 属性里追加规则；只匹配该目录的直接子项（文件名或通配符），可一次填多条，每行一条。/g, "Append rules to the directory's svn:ignore property. svn:ignore only matches direct children of that directory (file names or wildcards); multiple rules can be entered, one per line."],
  [/规则所在目录/g, "Rule directory"],
  [/要忽略的文件 \/ 文件夹名或通配符（每行一条）/g, "File / folder names or wildcards to ignore (one per line)"],
  [/选择文件夹…/g, "Choose Folder…"],
  [/例如：debug\.log、\*\.tmp、build（每行一条）/g, "e.g. debug.log, *.tmp, build (one per line)"],
  [/例如 G:\\gexuan\\p4\\client/g, "e.g. G:\\gexuan\\p4\\client"],
  [/例：temp\.log 只忽略该目录下的同名文件；\*\.log 忽略该目录下所有 \.log 文件；cache 忽略该目录下的 cache 文件夹及其全部内容。规则不能包含路径分隔符。/g, "Examples: temp.log ignores only that file in the directory; *.log ignores all .log files; cache ignores the cache folder and everything inside. Rules cannot contain path separators."],
  [/这个文件或目录被 svn:ignore \/ 全局忽略规则屏蔽，不参与加入版本控制或提交。/g, "This file or folder is excluded by svn:ignore / global ignore rules and does not take part in adding or committing."],

  // 动态状态与 Show Log
  [/当前版本 (r\d+) · (\d+) 项本地变更/g, "Current $1 · $2 local changes"],
  [/^10 条$/g, "10"],
  [/^30 条$/g, "30"],
  [/^50 条$/g, "50"],
  [/^100 条$/g, "100"],
  [/正在等待服务器返回… ([\d.]+)s/g, "Waiting for server… $1s"],
  [/正在拉取 · 已取回 (\d+) 条/g, "Fetching · $1 entries received"],
  [/已停止 · 保留 (\d+) 条/g, "Stopped · $1 entries kept"],
  [/已加载 1 条/g, "Loaded 1 entry"],
  [/Loaded 1 entries/g, "Loaded 1 entry"],
  [/已加载 (\d+) 条/g, "Loaded $1 entries"],
  [/ · 已到历史起点 r1/g, " · reached history start r1"],
  [/加载 r(\d+) 的变更路径/g, "Load changed paths for r$1"],
  [/正在读取 r(\d+) 的变更路径…/g, "Loading changed paths for r$1…"],
  [/这个修订有 (\d+) 条路径，默认按目录聚合，不建议逐条展开。/g, "This revision has $1 paths; directory aggregation is on and expanding individually is not recommended."],
  [/已取回 (\d+) 条/g, "$1 entries received"],
  [/继续拉取更早的 (\d+) 条/g, "Load $1 older entries"],
  [/本次要提交的 (\d+) 项/g, "Items to commit: $1"],
  [/有 (\d+) 个冲突未解决，提交已阻塞/g, "$1 conflicts unresolved — commit blocked"],
  [/提交到/g, "Commit to"],
  [/将丢弃 (.+?) 的本地修改，恢复到基准版本。此操作不可撤销。/g, "This discards local changes to $1 and restores the base revision. This cannot be undone."],
  [/将递归丢弃 (.+?) 及其子目录中的所有本地修改，恢复到基准版本。此操作不可撤销。/g, "This recursively discards all local changes under $1 and its subdirectories, restoring the base revision. This cannot be undone."],
  [/将丢弃 (.+?) 的本地修改并恢复到基准版本。/g, "This discards local changes to $1 and restores the base revision."],
  [/确认 (.+?) 的冲突已经处理完，并执行“标记为解决”。这会保留当前文件内容并清除冲突状态。/g, "Confirm the conflict in $1 has been handled and mark it resolved. This keeps the current file content and clears the conflict status."],
  [/确认 (.+?) 的冲突已经处理完，并执行“标记为解决”。/g, "Confirm the conflict in $1 has been handled and mark it resolved."],
  [/对 (.+?) 执行 svn cleanup。它不会删除或还原业务文件。/g, "Runs svn cleanup on $1. It does not delete or revert project files."],
  [/更新完成，但产生了 (\d+) 个冲突，请先处理再提交。/g, "Update complete, but $1 conflicts were created. Resolve them before committing."],
  [/已加载 1 条/g, "Loaded 1 entry"],
  [/Loaded 1 entries/g, "Loaded 1 entry"],
  [/已加载 (\d+) 条/g, "Loaded $1 entries"],

  // 长句（先于短语）
  [/选择已经检出的文件夹，或者从资源管理器里右键工作副本文件夹 → ColaSvn。ColaSvn 会直接调用真实/g, "Choose a checked-out folder, or right-click a working copy folder in Explorer → ColaSvn. ColaSvn invokes the real"],
  [/注册后在资源管理器右键文件夹或文件即可直接操作，无需先打开本窗口。/g, "Once registered, right-click a folder or file in Explorer to act directly without opening this window first."],
  [/右键工作副本文件夹 → ColaSvn → 更新 \/ 提交 \/ 还原 \/ 日志 \/ 清理 \/ 仓库浏览 \/ 主菜单 \/ 设置/g, "Right-click a working copy folder → ColaSvn → Update / Commit / Revert / Log / Cleanup / Repo-browser / Main / Settings"],
  [/右键工作副本文件夹 → ColaSvn → 更新 \/ 提交 \/ 日志/g, "Right-click a working copy folder → ColaSvn → Update / Commit / Log"],
  [/日志/g, "Log"],
  [/在文件夹右键 → ColaSvn → 更新，直接执行真实 svn update。/g, "Right-click a folder → ColaSvn → Update to run a real svn update."],
  [/列出真实 svn status，冲突时阻止提交，提交后得到真实 revision。/g, "Lists real svn status, blocks on conflicts, and reports the real revision after commit."],
  [/默认 --stop-on-copy -l 30，无返回可停止并保留已有结果。/g, "Defaults to --stop-on-copy -l 30; waiting can be stopped while keeping fetched results."],
  [/ColaSvn 通过 Subversion 命令行工具操作仓库。Windows 上会优先自动查找 PATH 与常见安装位置。/g, "ColaSvn uses the Subversion command-line client. On Windows it auto-detects PATH and common install locations first."],
  [/注册后可在资源管理器文件夹\/文件右键 → ColaSvn 直接更新、提交、日志、仓库浏览、还原等。/g, "After registering, right-click a folder/file in Explorer → ColaSvn to Update, Commit, Log, Repo-browser, Revert, etc."],
  [/本地没有未提交的修改。可以更新到最新版本，或查看历史。/g, "No uncommitted local changes. You can update to the latest revision or view history."],
  [/工作副本干净/g, "Working copy clean"],
  [/筛选文件名或目录/g, "Filter by file or folder"],
  [/没有匹配的文件/g, "No matching files"],
  [/换个筛选条件或清空搜索。/g, "Change the filter or clear the search."],
  [/还没有打开过工作副本。/g, "No working copies opened yet."],
  [/点击上方选择文件夹，或从资源管理器右键打开。/g, "Choose a folder above, or open one from Explorer's context menu."],
  [/当前工作副本没有需要提交的变更。/g, "There are no changes to commit in this working copy."],
  [/仓库 URL 和检出目录都必须填写。/g, "Repository URL and checkout directory are required."],
  [/默认走快路径；只有显式继续追溯拷贝祖先或开启合并历史时，才会进入更重的历史链。/g, "Uses the fast path by default; only explicit copy-history following or merged history enters the heavier chain."],
  [/正在等待服务器返回，首屏不阻塞；可随时停止并保留已有结果。/g, "Waiting for the server; the first screen is not blocked. Stop anytime to keep fetched results."],
  [/只取当前修订的明细；超过 50,000 条会进入 r1 保护并建议导出。/g, "Loads changed paths for this revision only; 50,000+ paths trigger r1 protection and export guidance."],
  [/这个修订有 /g, "This revision has "],
  [/ 条路径，默认按目录聚合，不建议逐条展开。/g, " paths; directory aggregation is on and expanding individually is not recommended."],
  [/ 复制而来。继续追溯可能进入 r1 巨型导入。/g, " — following may enter the huge r1 import."],
  [/ 由 /g, " copied from "],
  [/到达拷贝边界/g, "Copy boundary reached"],
  [/继续追溯拷贝祖先（可能到 r1）/g, "Follow copy history (may reach r1)"],
  [/继续追溯拷贝祖先/g, "Follow copy history"],
  [/只看这里/g, "Stay here"],
  [/已追加拷贝前历史/g, "Copy history appended"],
  [/正在追溯拷贝祖先/g, "Following copy history"],
  [/默认快路径 · 不带 -v/g, "Fast path · no -v"],
  [/正在等待服务器返回…/g, "Waiting for server…"],
  [/正在拉取 · 已取回/g, "Fetching ·"],
  [/已停止 · 保留/g, "Stopped ·"],
  [/没有历史记录/g, "No history"],
  [/查询失败/g, "Query failed"],
  [/准备查询/g, "Ready to query"],
  [/只取最近 10 条/g, "Only last 10"],
  [/已到达历史起点 r1/g, "Reached history start r1"],
  [/到这里是 /g, "History of "],
  [/ 在当前拷贝链里的历史/g, " in the current copy chain."],
  [/默认折叠，按需加载/g, "Collapsed by default; load on demand"],
  [/r1 保护已启用/g, "r1 protection enabled"],
  [/r1 保护/g, "r1 protected"],
  [/已导出：/g, "Exported: "],
  [/打开目录/g, "Open Folder"],
  [/选择左侧一条修订/g, "Select a revision"],
  [/查看完整提交说明、作者、时间与按需加载的 Changed Paths。/g, "View the full message, author, date, and lazily loaded Changed Paths."],
  [/包含合并修订/g, "Include merged revisions"],
  [/带路径明细 -v/g, "Include paths -v"],
  [/查询详情/g, "Query details"],
  [/尚未创建/g, "not created"],
  [/查看变更路径/g, "View Changed Paths"],
  [/导出 CSV/g, "Export CSV"],
  [/导出 TXT/g, "Export TXT"],
  [/目录聚合/g, "Directories"],
  [/平铺/g, "Flat"],
  [/作者 \/ 时间/g, "Author / Time"],
  [/修订/g, "Rev"],

  // 工作台 / 侧栏 / 顶部
  [/▣ 工作副本/g, "▣ Working Copy"],
  [/SVN CLI 已就绪/g, "SVN CLI ready"],
  [/未找到 svn.exe/g, "svn.exe not found"],
  [/缺少 svn\.exe/g, "svn.exe missing"],
  [/切换深色主题/g, "Switch to dark theme"],
  [/切换浅色主题/g, "Switch to light theme"],
  [/svn\.exe 路径/g, "svn.exe path"],
  [/打开工作副本…/g, "Open Working Copy…"],
  [/打开工作副本/g, "Open Working Copy"],
  [/打开一个 SVN 工作副本/g, "Open an SVN Working Copy"],
  [/选择已检出的文件夹/g, "Choose a checked-out folder"],
  [/移除记录/g, "Remove from recent"],
  [/检出新的工作副本…/g, "Checkout New Working Copy…"],
  [/检出新的工作副本/g, "Checkout New Working Copy"],
  [/资源管理器右键菜单/g, "Explorer Context Menu"],
  [/资源管理器右键/g, "Explorer Menu"],
  [/已注册/g, "Registered"],
  [/未注册/g, "Not registered"],
  [/注册右键菜单/g, "Register Context Menu"],
  [/移除右键菜单/g, "Remove Context Menu"],
  [/重新注册右键菜单/g, "Re-register context menu"],
  [/右键菜单/g, "Context Menu"],
  [/点击设置/g, "Click to configure"],
  [/去设置/g, "Configure"],
  [/更改/g, "Change"],
  [/保存/g, "Save"],
  [/完成/g, "Done"],
  [/取消/g, "Cancel"],
  [/关闭/g, "Close"],
  [/设置/g, "Settings"],
  [/检查修改/g, "Check Modifications"],
  [/与服务器比较/g, "Compared with server"],
  [/工作副本状态分布/g, "Working copy status distribution"],
  [/工作副本干净/g, "Working copy clean"],
  [/当前没有打开工作副本/g, "No working copy open"],
  [/没有打开工作副本/g, "No working copy open"],
  [/读取状态中…/g, "Reading status…"],
  [/刷新中…/g, "Refreshing…"],
  [/↻ 刷新/g, "↻ Refresh"],
  [/⇣ 更新/g, "⇣ Update"],
  [/正在更新…/g, "Updating…"],
  [/更新失败：/g, "Update failed: "],
  [/更新失败/g, "Update failed"],
  [/更新完成/g, "Update complete"],
  [/更新 · /g, "Update · "],
  [/提交完成/g, "Commit complete"],
  [/提交 · /g, "Commit · "],
  [/提交说明/g, "Message"],
  [/提交修改/g, "Commit Changes"],
  [/提交…/g, "Commit…"],
  [/正在提交…/g, "Committing…"],
  [/提交 /g, "Commit "],
  [/ 项…/g, " items…"],
  [/ 项不纳入/g, " excluded"],
  [/本次要提交的/g, "To commit:"],
  [/Commit 1 items…/g, "Commit 1 item…"],
  [/项变更/g, "changes"],
  [/项冲突/g, "conflicts"],
  [/ 变更/g, " changes"],
  [/无冲突/g, "no conflicts"],
  [/正在读取差异…/g, "Reading diff…"],
  [/查看差异/g, "View Diff"],
  [/正在更新/g, "Updating"],
  [/没有输出/g, "No output"],
  [/查看输出/g, "View Output"],
  [/点击查看最近任务输出/g, "Click to view recent task output"],
  [/还原本地修改？/g, "Revert local changes?"],
  [/还原…/g, "Revert…"],
  [/还原 · /g, "Revert · "],
  [/还原完成/g, "Revert complete"],
  [/已还原 /g, "Reverted "],
  [/标记为解决？/g, "Mark as resolved?"],
  [/已标记为解决：/g, "Marked resolved: "],
  [/已标记为解决/g, "Marked resolved"],
  [/标记为解决 · /g, "Mark Resolved · "],
  [/标记为解决/g, "Mark Resolved"],
  [/清理工作副本？/g, "Clean up working copy?"],
  [/将执行 svn cleanup 释放工作副本锁并清理中断的操作。它不会删除或还原任何业务文件。/g, "This runs svn cleanup to release working copy locks and finish interrupted operations. It does not delete or revert any project files."],
  [/清理工作副本完成/g, "Working copy cleanup complete"],
  [/清理工作副本/g, "Clean Up Working Copy"],
  [/清理完成/g, "Cleanup complete"],
  [/已加入版本控制：/g, "Added to version control: "],
  [/加入版本控制 · /g, "Add to Version Control · "],
  [/需先加入版本控制/g, "Add to version control first"],
  [/先还原或删除/g, "Revert or delete first"],
  [/不纳入提交/g, "Not included"],
  [/已加入版本控制/g, "Added to version control"],
  [/已加入/g, "Added"],
  [/加入版本控制/g, "Add to Version Control"],
  [/打开位置/g, "Open Location"],
  [/绝对路径/g, "Absolute Path"],
  [/路径/g, "Path"],
  [/工作副本根/g, "Working Copy Root"],
  [/仓库 URL/g, "Repository URL"],
  [/仓库 UUID/g, "Repository UUID"],
  [/属性修改/g, "Property changes"],
  [/属性变更/g, "property changes"],
  [/树冲突/g, "tree conflict"],
  [/基准版本/g, "Base revision"],
  [/所在目录/g, "Directory"],
  [/正在读取差异…/g, "Reading diff…"],
  [/打开目录/g, "Open Folder"],
  [/完整提交说明/g, "full commit message"],
  [/提交说明/g, "Message"],
  [/未受控/g, "Unversioned"],
  [/缺失/g, "Missing"],
  [/冲突/g, "Conflicts"],
  [/已修改/g, "Modified"],
  [/已新增/g, "Added"],
  [/已删除/g, "Deleted"],
  [/全部/g, "All"],
  [/状态/g, "Status"],
  [/名称/g, "Name"],
  [/版本/g, "Revision"],
  [/检查器/g, "Inspector"],
  [/收起 →/g, "Collapse →"],
  [/差异/g, "Diff"],
  [/详情/g, "Details"],
  [/设置/g, "Settings"],
  [/目标/g, "Target"],
  [/参数/g, "Parameters"],
  [/任务/g, "Task"],
  [/刷新/g, "Refresh"],
  [/停止/g, "Stop"],
  [/最近 /g, "Latest "],
  [/打开工作副本…/g, "Open Working Copy…"],
  [/仓库 URL/g, "Repository URL"],
  [/检出目录/g, "Checkout Directory"],
  [/检出中…/g, "Checking out…"],
  [/开始检出/g, "Start Checkout"],
  [/检出完成/g, "Checkout complete"],
  [/当前可用：/g, "Available: "],
  [/当前未找到可用的 svn.exe/g, "No usable svn.exe found"],
  [/已注册：/g, "Registered: "],
  [/尚未注册/g, "Not registered"],
  [/已注册资源管理器右键菜单：右键文件夹 → ColaSvn/g, "Registered Explorer context menu: right-click a folder → ColaSvn"],
  [/注册失败：/g, "Registration failed: "],
  [/已移除 ColaSvn 资源管理器右键菜单/g, "Removed ColaSvn Explorer context menu"],
  [/移除失败：/g, "Removal failed: "],
  [/已保存 svn.exe 路径/g, "svn.exe path saved"],
  [/没有需要提交的本地变更。/g, "There are no local changes to commit."],
  [/说明这次提交改了什么，以及为什么。/g, "Describe what changed and why."],
  [/历史消息/g, "History"],
  [/Ctrl \/ Cmd \+ Enter 提交/g, "Ctrl / Cmd + Enter to commit"],
  [/必填/g, "Required"],
  [/是/g, "Yes"],
  [/否/g, "No"],
  [/显示被忽略 \/ 屏蔽的项/g, "Show ignored / excluded items"],
  [/被忽略/g, "ignored"],
  [/已忽略/g, "Ignored"],
  [/仓库浏览/g, "Repo-browser"],
  [/正在读取仓库目录…/g, "Loading repository contents…"],
  [/空目录/g, "Empty folder"],
  [/复制选中 URL/g, "Copy selected URL"],
  [/已复制 URL/g, "URL copied"],
  [/修改时间/g, "Modified"],
  [/^目录$/g, "Folder"],
  [/工作副本/g, "Working Copies"],
  [/ 条/g, " entries"],
  [/右键更新/g, "Update from Context Menu"],
  [/右键提交/g, "Commit from Context Menu"],
  [/检出/g, "Checkout"],
  [/更新/g, "Update"],
  [/提交/g, "Commit"],
  [/还原/g, "Revert"],
  [/设置/g, "Settings"],
  [/项/g, "items"],
];

function translateString(raw: string): string {
  let out = raw;
  for (const [re, replacement] of rules) {
    re.lastIndex = 0;
    if (re.test(out)) {
      re.lastIndex = 0;
      out = out.replace(re, replacement);
    }
  }
  return out;
}

const SKIP_SELECTOR = [
  "script",
  "style",
  "code",
  "pre",
  ".mono",
  ".commit-msg",
  ".rev-msg span",
  ".diff-body",
  ".path-list",
  ".dir-list",
  ".target-chip",
  ".dir-chip",
  ".recent-path",
  ".recent b",
  ".fpath",
  ".fname",
  ".file-row .path",
  ".file-meta h2",
  ".crumb",
  ".kv dd",
  ".file-meta .st",
  ".job-modal pre",
  ".diff-modal-body pre",
  "[data-no-i18n]",
].join(",");

const textOriginals = new WeakMap<Text, string>();
const trackedText = new Set<Text>();
const attrOriginals = new WeakMap<Element, Map<string, string>>();
const trackedAttrs = new Set<Element>();
const ATTRS = ["placeholder", "title", "aria-label"];

let observer: MutationObserver | null = null;
let processing = false;

function isSkipped(node: Node): boolean {
  const el = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement;
  if (!el) return true;
  if (el.closest(SKIP_SELECTOR)) return true;
  return false;
}

function registerText(node: Text, forceOriginal = false) {
  if (isSkipped(node)) return;
  if (forceOriginal || !textOriginals.has(node)) {
    textOriginals.set(node, node.nodeValue || "");
  }
  trackedText.add(node);
  applyText(node);
}

function applyText(node: Text) {
  if (!node.isConnected) {
    trackedText.delete(node);
    return;
  }
  const original = textOriginals.get(node);
  if (original === undefined) return;
  if (locale.value === "en") {
    const translated = translateString(original);
    if (node.nodeValue !== translated) node.nodeValue = translated;
  } else if (node.nodeValue !== original) {
    node.nodeValue = original;
  }
}

function registerAttrs(el: Element, forceOriginal = false) {
  if (!(el instanceof HTMLElement || el instanceof SVGElement)) return;
  if (isSkipped(el)) return;
  let map = attrOriginals.get(el);
  if (!map) {
    map = new Map();
    attrOriginals.set(el, map);
  }
  let touched = false;
  for (const name of ATTRS) {
    if (!el.hasAttribute(name)) continue;
    if (forceOriginal || !map.has(name)) {
      map.set(name, el.getAttribute(name) || "");
    }
    touched = true;
  }
  if (touched) {
    trackedAttrs.add(el);
    applyAttrs(el);
  }
}

function applyAttrs(el: Element) {
  if (!el.isConnected) {
    trackedAttrs.delete(el);
    return;
  }
  const map = attrOriginals.get(el);
  if (!map) return;
  for (const [name, original] of map) {
    if (!el.hasAttribute(name)) continue;
    if (locale.value === "en") {
      const translated = translateString(original);
      if (el.getAttribute(name) !== translated) el.setAttribute(name, translated);
    } else if (el.getAttribute(name) !== original) {
      el.setAttribute(name, original);
    }
  }
}

function scanSubtree(root: Node, forceOriginal = false) {
  if (root.nodeType === Node.TEXT_NODE) {
    registerText(root as Text, forceOriginal);
    return;
  }
  if (root.nodeType !== Node.ELEMENT_NODE && root.nodeType !== Node.DOCUMENT_FRAGMENT_NODE) return;
  const el = root as Element;
  if (root.nodeType === Node.ELEMENT_NODE) {
    registerAttrs(el, forceOriginal);
  }
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
  let cur = walker.nextNode();
  while (cur) {
    if (cur.nodeType === Node.TEXT_NODE) {
      registerText(cur as Text, forceOriginal);
    } else if (cur.nodeType === Node.ELEMENT_NODE) {
      registerAttrs(cur as Element, forceOriginal);
    }
    cur = walker.nextNode();
  }
}

function applyAll() {
  for (const node of [...trackedText]) {
    if (!node.isConnected) {
      trackedText.delete(node);
      continue;
    }
    applyText(node);
  }
  for (const el of [...trackedAttrs]) {
    if (!el.isConnected) {
      trackedAttrs.delete(el);
      continue;
    }
    applyAttrs(el);
  }
  observer?.takeRecords();
}

function onMutations(records: MutationRecord[]) {
  if (processing) return;
  processing = true;
  try {
    for (const rec of records) {
      if (rec.type === "childList") {
        rec.addedNodes.forEach((n) => scanSubtree(n, true));
      } else if (rec.type === "characterData" && rec.target.nodeType === Node.TEXT_NODE) {
        registerText(rec.target as Text, true);
      } else if (rec.type === "attributes" && rec.target.nodeType === Node.ELEMENT_NODE) {
        registerAttrs(rec.target as Element, true);
      }
    }
    observer?.takeRecords();
  } finally {
    processing = false;
  }
}

export function initDomI18n() {
  document.documentElement.lang = locale.value === "zh" ? "zh-CN" : "en";
  scanSubtree(document.body, true);
  if (locale.value === "en") applyAll();
  if (!observer) {
    observer = new MutationObserver(onMutations);
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ATTRS,
    });
  }
  observer.takeRecords();
}

export function switchLanguage(next: Lang) {
  setLocale(next);
  if (!observer) return;
  processing = true;
  try {
    applyAll();
    if (next === "en") {
      scanSubtree(document.body, false);
      applyAll();
    }
    observer.takeRecords();
  } finally {
    processing = false;
  }
}

export async function initI18n() {
  let cliLang: string | null = null;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    cliLang = await invoke<string | null>("get_initial_language");
  } catch {
    cliLang = null;
  }
  if (cliLang === "en" || cliLang === "zh") {
    setLocale(cliLang);
  } else {
    setLocale(readStoredLanguage());
  }
}