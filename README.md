# ColaSvn

ColaSvn 是基于 Tauri 2 + Rust + Vue 3 的 Windows SVN 桌面客户端。它延续 TortoiseSVN 的“先选对象，再选动作”习惯，同时把等待、拷贝边界和危险动作讲清楚。

> 现在交付的是**真实可执行客户端**，不是浏览器 HTML 原型：右键工作副本文件夹 → **ColaSvn** → 更新 / 提交 / 还原 / 日志等，动作会直接调用本机 `svn.exe`。更新、提交、还原默认各自弹出独立操作窗口（不弹出主窗口），需要工作台式操作时选择「主菜单」。
>
> 设计说明与可点击原型仍保留在 [`design/`](./design/)，仅作设计参考。

---

## 直接使用

可执行文件：

```text
C:\gexuan\ColaSvn\bin\ColaSvn.exe
```

### 资源管理器右键菜单

在当前用户范围注册（不需要管理员权限）：

```powershell
C:\gexuan\ColaSvn\bin\ColaSvn.exe --install-shell-menu
```

也可以使用脚本：

```powershell
powershell -ExecutionPolicy Bypass -File C:\gexuan\ColaSvn\scripts\install-shell-menu.ps1 -ExePath C:\gexuan\ColaSvn\bin\ColaSvn.exe
```

卸载：

```powershell
C:\gexuan\ColaSvn\bin\ColaSvn.exe --uninstall-shell-menu
```

注册后的动作：

- **文件夹右键 → ColaSvn**
  - 更新
  - 提交…
  - 还原…
  - 日志
  - 清理工作副本…
  - 仓库浏览
  - 主菜单
  - 设置…
- **文件右键 → ColaSvn**
  - 更新
  - 提交…
  - 还原…
  - 日志
  - 仓库浏览
  - 与基准比较
  - 标记为解决
  - 主菜单
  - 设置…
- **文件夹空白处右键 → ColaSvn**
  - 更新
  - 提交…
  - 还原…
  - 日志
  - 清理工作副本…
  - 仓库浏览
  - 主菜单
  - 设置…

Windows 11 中第一版菜单位于“显示更多选项”里。所有注册项都只写入 `HKCU\Software\Classes`，不会修改 TortoiseSVN 的菜单。

### 语言

界面默认中文。窗口右上角有 **中文 / EN** 切换，语言选择会保存在本机。

也可以用命令行指定：

```powershell
C:\gexuan\ColaSvn\bin\ColaSvn.exe --lang en
C:\gexuan\ColaSvn\bin\ColaSvn.exe --lang zh
```

### 直接启动

```powershell
C:\gexuan\ColaSvn\bin\ColaSvn.exe
```

打开后点击“打开工作副本…”，或在 Open 对话框选择已检出的 SVN 目录。

也可以直接带动作启动 / 发给已运行实例：

```powershell
ColaSvn.exe --action update  --path "C:\wc\acrc-client\trunk"
ColaSvn.exe --action commit  --path "C:\wc\acrc-client\trunk\art\scene\RoleHeadItem.scene"
ColaSvn.exe --action revert  --path "C:\wc\acrc-client\trunk\README.txt"
ColaSvn.exe --action showlog --path "C:\wc\acrc-client\trunk\art\scene\RoleHeadItem.scene"
ColaSvn.exe --action diff    --path "C:\wc\acrc-client\trunk\README.txt"
ColaSvn.exe --action cleanup --path "C:\wc\acrc-client\trunk"
ColaSvn.exe --action main    --path "C:\wc\acrc-client\trunk"
```

其中 `update`、`commit`、`revert` 会打开对应的小操作窗口（不弹出主窗口）；`main` 显式打开主菜单窗口。

ColaSvn 是单实例应用：已运行时再次带动作启动，会把动作转交给现有实例；任务类动作会新开对应操作窗口，不会把主窗口顶到前面。

---

## svn.exe 来源

ColaSvn 通过 Subversion 命令行工具操作真实工作副本，不模拟数据。默认优先使用应用自带的私有 SVN CLI 运行时，不依赖任何其他项目目录：

```text
C:\gexuan\ColaSvn\vendor\svn\svn.exe
```

查找顺序：

1. 环境变量 `COLASVN_SVN` / 旧名 `RUSTSVN_SVN`
2. 应用内置运行时 `vendor\svn\svn.exe`
3. `PATH` 中的 `svn.exe`
4. 常见安装位置（TortoiseSVN / Subversion / SlikSvn / VisualSVN / Chocolatey / Scoop 等）
5. 最后兜底：有限时间扫描固定磁盘查找 `svn.exe`

也可以在应用 **设置 → svn.exe 路径** 中：

- 点击 **自动查找** 扫描系统并列出候选 `svn.exe`（显示来源与版本）；
- 手动输入路径并保存；
- 点击 **恢复自动检测** 回到默认选择。

手动选择会保存到 `%APPDATA%\ColaSvn\svn-path.txt`，下次启动继续使用。当前机器默认使用内置运行时：

```text
C:\gexuan\ColaSvn\vendor\svn\svn.exe  (svn 1.15.0)
```

---

## 已实现能力

### 真实 SVN 操作

- 工作副本识别：`svn info --xml`
- 状态读取：`svn status --xml`，识别已修改、已新增、已删除、冲突、未受控、缺失
- 更新：`svn update --non-interactive --accept postpone`
- 提交：`svn commit --non-interactive --encoding UTF-8 -F <message-file> -- <selected paths>`
- 差异：`svn diff`
- 加入版本控制：`svn add --parents`
- 还原（`svn revert --depth infinity`）
- 日志「还原到此版本」：`svn merge -r BASE:REV --accept postpone`（目录目标先 `svn update` 统一基线，再对“目标路径 目标路径”递归合并；只产生本地修改，不自动提交）
- 清理：`svn cleanup`
- 标记为解决：`svn resolve --accept working`
- 检出：`svn checkout`

同一工作副本的更新、提交、还原、解决冲突都在 Rust 命令里串行执行；任何失败都会在界面里显示具体错误。

### 独立动作窗口

- 资源管理器右键中的所有动作——**更新、提交…、还原…、日志、清理工作副本…、仓库浏览、与基准比较、标记为解决、设置…**——都各自打开独立窗口，**不会弹出主窗口**。
- 只有显式点击右键菜单的 **「主菜单」**、正常无参数启动或托盘「显示 ColaSvn」时才打开完整工作台。
- 更新、提交、还原、日志、仓库浏览、设置等窗口关闭后，若已无其他 ColaSvn 窗口，应用自动退出。
- 任务窗口之间通过单实例转发：已有窗口运行时再次右键动作，只会新开对应动作窗口，不会唤出主窗口。
- 更新窗口：自动执行更新，按“动作 / 路径”列出结果与目标版本；完成后确定关闭。
- 提交窗口：加载工作副本信息与变更列表，显示“提交到 <仓库 URL>”，复用完整提交说明与勾选逻辑。
- 还原窗口：列出可还原的本地修改（默认全选），确认后执行 `svn revert --depth infinity`，完成后显示结果。
- 任务窗口关闭后如果已无其他窗口，应用自动退出；「主菜单」用于显式打开完整工作台。

### 提交弹窗

- **提交前自动更新**：点击提交后先自动执行 `svn update`，把服务端的新变更合并到本地；更新无冲突再继续提交。
- **冲突保护**：如果自动更新产生冲突，会立即中止提交并刷新列表，顶部红色横幅列出冲突文件，同时提示先解决冲突并标记为已解决，不会产生提交。
- 顶部列出本次改动，主列表勾选范围只在这里决定。
- **提交列表右键屏蔽**：右键任意行可「屏蔽此文件/文件夹」或「屏蔽所在文件夹」；屏蔽文件夹后该目录及其下所有文件、子目录一起从提交列表消失。规则按工作副本保存在本机，重新打开仍生效；列表头部显示「已屏蔽 N 项」，可展开屏蔽清单逐条恢复。
- **未受控项自动加入版本控制**：未受控文件/目录可正常勾选（默认不勾），勾选后提交时依次执行：自动更新 → 无冲突 → `svn add` 自动加入版本控制（目录递归加入子文件）→ 提交；提交说明会包含自动加入与提交结果。
- **缺失项勾选删除**：磁盘上已不存在的受控文件/目录显示为「缺失」，可勾选（默认不勾）；行下按文件/文件夹分别提示删除范围。提交时先执行 `svn delete --force` 标记删除（必须在自动更新前执行，否则 `svn update` 会把缺失文件重新拉回来），再自动更新、提交；提交说明包含【标记删除】结果。
- **删除范围严格保护**：
  - 删除入口只接受位于当前工作副本内、状态精确为「缺失」的已勾选项；工作副本根目录、工作副本外路径、普通受控文件、未受控文件、已修改项一律拒绝，未做任何删除。
  - 选中父文件夹时其子项自动归并，由 SVN 递归删除该文件夹及其子文件夹/文件；只选中单个文件时只删除该文件，不影响同目录其他文件。
  - `svn commit` 对每个目标使用 `--depth empty`，并校验目标必须是当前 `svn status` 中的精确可提交条目；因此文件夹属性变更、任何目录提交都不会顺带提交未勾选的子文件；删除文件夹仍由 SVN 服务端整棵子树删除。
  - 提交列表顶部显示「删除范围保护」提示；自动更新只会恢复未勾选的缺失项，不会删除它们。
- 提交文件列表使用更大字号，每种状态都有独立图标与高对比配色（已修改蓝、已新增绿、已删除深红、已替换天蓝、冲突正红、未受控蓝灰等）。
- 存在冲突时直接阻塞提交，并列出冲突文件。
- 冲突文件不可勾选，解决后才能提交（可双击冲突行进入冲突合并窗口）。
- 提交说明必填，支持 Ctrl / Cmd + Enter 和历史消息。
- 提交说明上方提供【开发】【测试】【策划】【美术】分类 Tab：默认【开发】，自动写入提交说明开头为前缀，切换 Tab 会替换前缀；选择结果会记忆到下次打开。
- 提交成功后显示真实 revision，并刷新工作副本状态。

### Show Log

- 默认参数：`--stop-on-copy`、`-l 30`、不带 `-v`、不包含合并历史。
- 后台线程执行 `svn log --xml`，`quick-xml` 流式读取。
- 等待时显示“已等待 N 秒”，可以“只取最近 10 条”或“停止”。
- **停止**会终止 `svn` 子进程并保留已拉取条目；之后可以“继续拉取更早的 N 条”。
- 首次结果少于 limit 且最后一条不是 r1 时，自动检查最后一条的 Changed Paths 判断拷贝边界；发现 `copyfrom-path/copyfrom-rev` 后显示：
  - “到达拷贝边界：由 /trunk/...@r2 复制而来”
  - “继续追溯拷贝祖先” / “只看这里”
- 显式点击“继续追溯拷贝祖先”后，会使用仓库 URL + peg revision 从拷贝源版本继续取日志，并追加到当前列表。
- 选中某条修订后按需加载 Changed Paths：
  - 支持目录聚合 / 平铺视图
  - `r1` 或路径数 ≥ 50,000 时显示 r1 保护横幅
  - 支持导出 CSV / TXT，并显示导出路径
- 查询详情可核对实际参数、任务 ID 与当前阶段。
- 同一查询有内存分桶缓存，重复打开同一 Show Log 会直接回显。
- **单文件超快首屏**：先读本机 `svn info` 元数据（节点类型、最后修改修订 / 作者 / 时间），约 100–300ms 直接显示该文件的最新修订；提交说明在后台补全并按「仓库 UUID + 修订」缓存在本机，后续打开直接命中缓存。
- **单文件只看本文件**：不自动拉取整个修订的 Changed Paths（初始导入上万文件时也不会请求全量路径），详情区只显示当前文件；后台查询较慢时可随时点「停止」保留已显示的本机记录。
- **右键「还原到此版本…」**：在任意修订行右键即可打开该菜单项，将当前日志目标（单个文件，或目标文件夹及其子文件夹/文件）的工作副本内容还原到所选 revision。
  - 按 TortoiseSVN 语义执行反向/正向 merge，只生成待提交的本地修改；不会自动提交，也不会直接改写仓库。
  - 文件夹目标先更新到统一 HEAD 基线再递归合并，避免混合版本工作副本导致 `E195020`；更新产生冲突时立即中止并提示；合并与本地修改重叠时保留冲突并提示先解决再提交。
  - 操作前有确认框（列出目标与修订号），完成后显示成功/冲突横幅和 svn 输出；还原范围严格限制在当前日志目标，不触碰目标外文件。

### 文件比较与冲突合并

- **双击查看差异**：在提交窗口或主工作台双击文件行（复选框/菜单除外）打开独立窗口，不弹出主工作台；同一路径已打开比较窗口时聚焦已有窗口。
  - 已修改 / 已替换：左 `基准版本 BASE · r<rev>`，右 `工作副本`。
  - 已新增 / 未受控：左侧为空「无基准版本」，右侧为工作副本。
  - 已删除 / 缺失：左侧为 BASE，右侧为空占位。
  - 冲突：双击进入「解决冲突」合并窗口。
- **双文件比较（只读）**：
  - Rust 侧 Myers 行级对齐 + 行内字符高亮，左右行按同一对齐行表渲染，插入/删除用占位行补齐。
  - 支持 `F7` 下一处 / `Shift+F7` 上一处、只看差异（折叠相同行并可展开）、忽略空白 / 忽略大小写、右侧差异总览 Minimap 点击跳转。
  - 大文件虚拟滚动；二进制文件显示大小/版本信息卡，不硬塞文本；普通比较不提供改工作副本动作，避免误覆盖。
- **冲突合并（逐块 3-Way）**：
  - 每个冲突块一张卡片，并排展示 `MINE 我的版本 / BASE 基准版本 / THEIRS 对方版本`，下方为 `MERGED 合并结果`。
  - 支持 `用我的 / 用对方 / 都保留（可切换顺序）/ 用基准 / 手改`；顶部 chips 显示每块状态，`F7` 跳下一处未解决，`Alt+←/→` 采纳我的/对方。
  - 未裁决或手改仍含冲突标记时禁止「保存并标记为解决」；保存前把原文件备份到 `%LOCALAPPDATA%\ColaSvn\backups\`（不污染工作副本），再原子写回并执行 `svn resolve --accept working`，通知主窗口/提交窗口刷新。
  - 二进制冲突提供「保留我的 / 采用对方」整项选择；属性/树冲突给出说明并可通过「标记为解决」收口。
- 相关 Rust API：`svn_compare_data`、`svn_conflict_model`、`svn_conflict_apply`、`open_compare_window`、`open_merge_window`。

### 品牌与图标

- 品牌 Logo 统一使用 `assets/brand/logo-tile.png` / `assets/brand/logo-transparent.png`，来源为 `E:\gexuan\company\cola.jpeg`（可通过 `scripts/generate-icons.py` 重新生成）。
- Windows 应用图标、窗口/任务栏图标：`apps/desktop/src-tauri/icons/icon.ico`、`icon.png`。
- 系统托盘：使用同一 Logo，托盘菜单提供「显示 ColaSvn」「设置…」「退出」；左键点击托盘图标恢复窗口。
- 资源管理器右键：父菜单使用 Logo，每项使用独立操作图标，位于 `bin/icons/*.ico`：
  - 更新 `update.ico`
  - 提交 `commit.ico`
  - 日志 `log.ico`
  - 清理 `cleanup.ico`
  - 仓库浏览 `repobrowser.ico`
  - 主菜单 `main.ico`
  - 设置 `settings.ico`
  - 与基准比较 `diff.ico`
  - 还原 `revert.ico`
  - 标记为解决 `resolve.ico`
- 界面按钮与右键菜单使用 `apps/desktop/public/icons/*.png` 中对应的操作图标。

### 界面

- 暖纸 / 深墨 / 锈橙的工程台账视觉；浅色与深色主题。
- 三区工作台：左侧工作副本与右键菜单状态；中间真实变更列表；右侧检查器显示真实 Diff 与详情。
- 原生提交弹窗、Show Log 窗口、差异窗口、任务输出窗口。
- 工作副本被误删/缺失、冲突、干净空态、无 svn.exe 等情况都有具体提示。
- 右键应用内文件行也有自己的动作菜单（Show Log / 提交 / 还原 / 解决冲突等）。

---

## 工程结构

```text
C:\gexuan\ColaSvn
├── Cargo.toml                         # Rust workspace
├── crates
│   ├── svn-core                       # 领域模型、错误类型
│   ├── svn-engine                     # svn.exe 调用、XML 解析、流式日志
│   ├── svn-cache                      # 日志查询分桶缓存
│   ├── svn-conflict                   # 2-Way 行级 Diff/行内高亮、3-Way 冲突块解析与合并组装
│   └── svn-app                        # ShellAction 参数解析
├── apps
│   └── desktop
│       ├── src                        # Vue 3 前端
│       └── src-tauri                  # Tauri 2 Rust 入口、命令、注册表
├── scripts
│   └── install-shell-menu.ps1         # HKCU 右键菜单注册/卸载脚本
├── bin
│   └── ColaSvn.exe                    # 构建好的可执行文件
├── design                             # 设计方案与 HTML 原型（仅设计参考）
└── ui-design-runs                     # 上一阶段设计过程记录
```

---

## 开发与构建

环境要求：

- Rust stable（MSVC 工具链）
- Node.js 20+
- Visual Studio Build Tools（MSVC C++ 生成工具 + Windows SDK）
- 可用的 `svn.exe`

```powershell
# 前端构建
cd C:\gexuan\ColaSvn\apps\desktop
npm install
npm run build
npx vue-tsc --noEmit

# 桌面端 release 构建
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
npx tauri build
# 产物：C:\gexuan\ColaSvn\target\release\ColaSvn.exe
# 复制到 bin：
Copy-Item C:\gexuan\ColaSvn\target\release\ColaSvn.exe C:\gexuan\ColaSvn\bin\ColaSvn.exe -Force

# Rust 引擎真实仓库集成测试
cd C:\gexuan\ColaSvn
cargo test -p svn-engine --test integration -- --nocapture
```

---

## 验证记录

已用本地真实 SVN 仓库（`svnadmin create` + `svn checkout file:///...`）验证：

- 修改文件后 `svn status --xml` 能识别为“已修改”，并显示真实 Diff；
- 提交产生真实 revision，提交后工作副本变干净；
- 还原能恢复修改；清理与更新可执行；
- 两个工作副本同时修改同一文件，更新会产生冲突，状态显示“冲突”；
- 存在冲突时提交被阻塞；`标记为解决` 后冲突状态消失；
- 真实仓库修改多 hunk 文本（含中文）后，提交窗口双击打开独立比较窗口：BASE 与工作副本左右对齐、行内高亮、差异计数与导航正常；
- 真实双工作副本制造 2 个冲突块，提交窗口双击冲突行打开合并窗口；实测「用我的 / 用对方 / 都保留 / 手改」逐块裁决后保存并标记解决：文件无冲突标记、`svn status` 为普通修改、备份位于 `%LOCALAPPDATA%\ColaSvn\backups` 且工作副本中不残留备份目录；
- 删除范围严格性实测：只勾选单个缺失文件提交时，仓库修订只含该文件的 `D`；只勾选缺失文件夹提交时，修订只含该文件夹的 `D`，其下子目录/文件随文件夹一起删除，同目录其他文件保留；同窗口未勾选的修改文件未被提交；根目录、工作副本外路径及非缺失项走删除/提交入口均被拒绝；提交目录属性时只提交目录本身，不带走未勾选的修改子文件；勾选未受控文件夹可正常自动加入并提交整棵新增子树；
- 日志「还原到此版本」实测：文件目标还原到旧修订只改该文件、同目录其他文件与仓库 HEAD 不变；目录目标在混合版本工作副本下只还原目标子树（目录内新增文件随反向合并删除，目标外文件保留）；工作副本落后或高于所选修订均按所选版本生成内容；本地修改与还原差异重叠时返回冲突数并在界面提示；界面实测右键菜单、确认框、成功横幅正常，`svn status` 出现对应本地修改而仓库修订未变；
- 拷贝历史场景：文件被 `svn copy` 到新目录后，Show Log 首屏在拷贝边界停住，并识别 `copyfrom-path/copyfrom-rev`；
- 显式追溯拷贝祖先命令返回 r2/r1；
- 原生桌面程序可启动、渲染真实状态列表，资源管理器右键菜单已注册到 HKCU；
- 通过 `--action update` / `--action showlog` / `--action commit` / `--action revert` 验证单实例动作转发与真实 `svn` 行为；
- 验证右键独立任务窗口：更新显示真实版本结果、提交实际生成 revision、还原实际恢复本地修改，且任务窗口关闭后进程退出；
- 验证右键菜单顺序为：更新 → 提交… → 还原… → 日志 → … → 主菜单 → 设置…，每项都有独立图标。

## 当前边界

- 第一版使用本机或配置的 `svn.exe`，未打包私有 SVN 运行时。
- Windows 11 顶层级联菜单需要 COM `IExplorerCommand` + MSIX/签名，当前用 HKCU 静态菜单，位于“显示更多选项”。
- 二进制/属性/树冲突已提供降级卡片，但不做逐行合并；外部 Diff / Merge 工具模板配置与调用仍为后续阶段。
- 日志缓存目前是进程内分桶缓存，SQLite 持久化按设计文档后续接入。
- 不自动解决冲突：更新使用 `--accept postpone`，冲突必须在界面里显式处理。
---

## License

本项目采用 [MIT License](./LICENSE) 开源协议。

