<p align="center">
  <img src="assets/brand/logo-tile.png" width="92" alt="ColaSvn" />
</p>

<h1 align="center">ColaSvn</h1>

<p align="center">
  <strong>面向 Windows 的现代 Subversion 桌面客户端</strong><br />
  <sub>A modern, native SVN desktop client for Windows — Tauri 2 · Rust · Vue 3</sub>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Platform-Windows-0f172a?style=flat-square" alt="Platform" />
  <img src="https://img.shields.io/badge/Tauri-2.x-24c8db?style=flat-square&logo=tauri&logoColor=white" alt="Tauri" />
  <img src="https://img.shields.io/badge/Rust-native-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Vue-3.x-42b883?style=flat-square&logo=vuedotjs&logoColor=white" alt="Vue" />
  <img src="https://img.shields.io/badge/License-MIT-22c55e?style=flat-square" alt="MIT License" />
</p>

<p align="center">
  <a href="#功能亮点">功能亮点</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#项目结构">项目结构</a> ·
  <a href="#license">License</a>
</p>

<p align="center">
  <img src="docs/screenshots/workspace.png" width="920" alt="ColaSvn 工作台" />
</p>

ColaSvn 把 Subversion 命令行能力收进一套干净、克制的桌面工作台：保留 TortoiseSVN 的「先选对象，再选动作」习惯，同时把提交风险、删除范围、冲突处理和巨型日志这些最容易出错的地方讲清楚。

> 这不是网页壳。所有操作直接调用真实 `svn.exe`，索引、状态和差异都来自真实工作副本。

---

## 功能亮点

| 能力 | 说明 |
| --- | --- |
| **现代工作台** | Graphite & Cobalt 视觉体系，工作副本列表、真实变更清单、检查器三区布局；支持状态筛选、搜索、深色 / 浅色主题与中英双语。 |
| **安全提交** | 提交前自动更新，发现冲突立即中止；严格限制删除范围；未受控项勾选后自动 `svn add`；支持提交分类前缀与历史消息。 |
| **日志查看器** | 支持 100 / 200 / 500 条分页与「再拉取」；多选日志后右键复制日志名或完整日志；巨型修订首屏快速预览，不阻塞小目录查看。 |
| **四套日志风格** | 设置中可切换 A 钴蓝分栏、B 终端暗色、C 柔和卡片、D 三栏工作台，适配不同使用习惯。 |
| **差异比较** | 行级对齐与行内高亮；打开时自动定位第一处改动并用橙色标注；左右独立横向滚动条；支持只看差异、忽略空白 / 大小写、小地图跳转。 |
| **冲突合并** | 逐块 3-Way 合并：用我的 / 用对方 / 都保留 / 用基准 / 手改；保存前自动备份并执行 `svn resolve`。 |
| **资源管理器右键** | 文件夹、文件、文件夹空白处右键集成 ColaSvn；除「主菜单」外所有动作使用独立窗口，不打断当前工作。 |
| **忽略项管理** | 自动读取 SVN 自身忽略规则；支持新增 / 删除文件或文件夹忽略项，也可在界面中取消忽略或删除磁盘项。 |
| **原生桌面体验** | 单实例转发、系统托盘、独立任务窗口、可配置或自动发现 `svn.exe`。 |
| **TAPD 关联** | 设置中配置 TAPD 个人访问令牌后，提交窗口可直接挑选「我的待办 / 需求 / 缺陷」并写入提交说明，也可按关键字搜索。 |
| **树冲突处理** | 对 SVN 树冲突按原因给出中文说明，支持「采用 SVN 版本」与「保留本地」两种处理方式，避免误用内容冲突的解决命令。 |
| **可调工作台** | 日志三栏工作台、变更路径表、修订列表、提交历史区均可拖动调整并自动记忆，窗口大小也会保存。 |

---

## 界面预览

<p align="center">
  <img src="docs/screenshots/log.png" width="820" alt="ColaSvn 日志查看器" />
</p>

---

## 快速开始

### 环境要求

- Windows 10 / 11 x64
- Rust stable（MSVC 工具链）
- Node.js 20+
- Visual Studio Build Tools（MSVC C++ 生成工具 + Windows SDK）
- 可用的 `svn.exe`（支持环境变量 `COLASVN_SVN`、内置运行时、`PATH` 与常见安装位置自动发现）

### 从源码运行

```powershell
git clone https://github.com/colaKot/ColaSvn.git
cd ColaSvn/apps/desktop

npm install
npm run tauri dev
```

### 构建发布版

```powershell
cd apps/desktop
npm run tauri build
```

构建产物位于仓库根目录的 `target/release/colasvn.exe`。复制为 `ColaSvn.exe` 后即可使用：

```powershell
copy ..\..\target\release\colasvn.exe ..\..\ColaSvn.exe
```

### 注册资源管理器右键菜单

在当前用户范围注册，不需要管理员权限：

```powershell
.\ColaSvn.exe --install-shell-menu
```

卸载：

```powershell
.\ColaSvn.exe --uninstall-shell-menu
```

也可以使用脚本：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/install-shell-menu.ps1 -ExePath .\ColaSvn.exe
```

---

## 命令行动作

ColaSvn 是单实例应用：已运行时再次带动作启动，会把动作转交给现有实例，并新开对应操作窗口。

```powershell
ColaSvn.exe --action update      --path "C:\wc\project\trunk"
ColaSvn.exe --action commit      --path "C:\wc\project\trunk\README.md"
ColaSvn.exe --action revert      --path "C:\wc\project\trunk\README.md"
ColaSvn.exe --action showlog     --path "C:\wc\project\trunk\README.md"
ColaSvn.exe --action diff        --path "C:\wc\project\trunk\README.md"
ColaSvn.exe --action cleanup     --path "C:\wc\project\trunk"
ColaSvn.exe --action main        --path "C:\wc\project\trunk"
```

其他入口：

- `--lang zh` / `--lang en`：指定界面语言
- 无参数启动：打开主工作台
- 系统托盘菜单：显示 ColaSvn / 设置… / 退出

---

## 项目结构

```text
ColaSvn
├── apps/desktop/                 # Tauri 2 + Vue 3 桌面应用
│   ├── src/                      # 前端界面与组件
│   └── src-tauri/                # Tauri 入口、Rust 命令、注册表集成
├── crates/
│   ├── svn-core/                 # 领域模型与错误类型
│   ├── svn-engine/               # svn.exe 调用、XML 解析、流式日志
│   ├── svn-cache/                # 日志查询分桶缓存
│   ├── svn-conflict/             # 2-Way 行级 Diff / 3-Way 冲突合并
│   └── svn-app/                  # ShellAction 参数解析
├── assets/brand/                 # 品牌 Logo 与图标
├── bin/icons/                    # 资源管理器右键菜单操作图标
├── design/                       # 设计系统与方案资料
├── docs/screenshots/             # README 截图
├── scripts/                      # 右键菜单注册等脚本
└── LICENSE                       # MIT
```

---

## 参与贡献

欢迎提交 Issue 和 Pull Request。提交前请确保：

1. 前端通过 `npx vue-tsc --noEmit` 与 `npm run build`
2. Rust 部分通过 `cargo check` / `cargo test`
3. 涉及 SVN 行为的改动请用真实工作副本验证

---

## License

本项目采用 [MIT License](./LICENSE) 开源协议。