use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use svn_core::{
    ChangeKind, ChangedPath, CommitResult, DirAggregate, LogEntry, LogQuery, LogStreamEvent,
    MergeRevisionsResult, RepoEntry, RevertRevisionResult, RevisionPaths, StatusEntry, SvnError,
    SvnResult, UpdateResult, WorkingCopyInfo, R1_PATH_PROTECTION_THRESHOLD,
};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareResult {
    pub path: String,
    pub file_name: String,
    pub rel_path: String,
    pub status_kind: String,
    pub left_title: String,
    pub left_subtitle: String,
    pub right_title: String,
    pub right_subtitle: String,
    pub rows: Vec<svn_conflict::DiffRow>,
    pub hunks: Vec<svn_conflict::HunkRange>,
    pub stats: svn_conflict::DiffStats,
    pub encoding: String,
    pub eol: String,
    pub binary: bool,
    pub binary_note: Option<String>,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFileModel {
    pub path: String,
    pub file_name: String,
    pub rel_path: String,
    pub conflict_type: String,
    pub encoding: String,
    pub eol: String,
    pub total_lines: usize,
    pub blocks: Vec<svn_conflict::ConflictBlock>,
    /// 冲突块之间的上下文文本；长度 = blocks.len() + 1（首尾也包含）。
    pub contexts: Vec<Vec<String>>,
    pub binary_note: Option<String>,
    pub mine_size: Option<u64>,
    pub theirs_size: Option<u64>,
    pub has_conflict_markers: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictApplyResult {
    pub path: String,
    pub backup_path: Option<String>,
    pub resolved: bool,
    pub output: String,
    pub resolve_error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictResolveResult {
    pub path: String,
    pub choice: String,
    pub backup_path: Option<String>,
    pub output: String,
}

/// 树冲突（目录/文件增删层面的冲突）详情，来自 `svn info --xml` 的 `<tree-conflict>`。
/// 树冲突不能用 `svn resolve --accept mine-full/theirs-full` 解决，界面需按这里的描述给出专属操作。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeConflictInfo {
    pub path: String,
    /// svn 原始 reason，如 unversioned / edited / deleted / missing / obstructed
    pub reason: String,
    /// svn 原始 action，如 add / delete / replace / modified
    pub action: String,
    /// svn 原始 operation，如 update / switch / merge
    pub operation: String,
    /// 服务端 incoming 版本号（如果有）
    pub incoming_revision: Option<u64>,
    /// 本地现状的中文说明
    pub local_summary: String,
    /// 服务端变更的中文说明
    pub incoming_summary: String,
    /// 一句话完整描述
    pub description: String,
    /// 「保留本地」的结果说明
    pub keep_local_note: String,
    /// 「采用 SVN 版本」的结果说明
    pub accept_incoming_note: String,
    pub local_file_exists: bool,
    pub local_file_size: Option<u64>,
}

/// 某个路径被忽略的原因说明（只读查询，不修改任何东西）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreInfo {
    /// 被检查的路径（绝对路径）
    pub path: String,
    /// svn:ignore 所在目录（被检查路径的父目录）
    pub parent: String,
    /// 子项名称
    pub name: String,
    /// 父目录当前 svn:ignore 全量规则
    pub svn_ignore_patterns: Vec<String>,
    /// 父目录 svn:ignore 中匹配到该子项的规则
    pub svn_ignore_pattern: Option<String>,
    /// 全局忽略（global-ignores）中匹配到该子项的规则
    pub global_ignore_pattern: Option<String>,
    /// 全局忽略规则的来源说明（SVN 默认规则 / 配置文件路径）
    pub global_ignore_source: Option<String>,
}

/// 新增 / 取消忽略后的结果。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreEdit {
    /// 规则所在目录（写入 svn:ignore 的目录）
    pub parent: String,
    /// 目标子项名称（手动添加规则时为空串）
    pub name: String,
    /// 修改后的 svn:ignore 全量规则
    pub patterns: Vec<String>,
    /// 本次新增的规则
    pub added: Vec<String>,
    /// 本次移除的规则
    pub removed: Vec<String>,
    /// svn propset / propdel 的输出
    pub output: String,
}

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct SvnCliEngine {
    svn_path: PathBuf,
}

impl SvnCliEngine {
    pub fn new(svn_path: impl Into<PathBuf>) -> Self {
        Self {
            svn_path: svn_path.into(),
        }
    }

    /// 通过环境变量、PATH 与常见安装位置定位 svn.exe。
    pub fn discover() -> SvnResult<Self> {
        resolve_svn_path()
            .map(Self::new)
            .ok_or(SvnError::SvnNotFound)
    }

    pub fn svn_path(&self) -> &Path {
        &self.svn_path
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.svn_path);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }

    fn run(&self, args: &[OsString]) -> SvnResult<String> {
        let output = self
            .command()
            .args(args)
            .output()
            .map_err(|e| SvnError::Other(format!("启动 svn.exe 失败：{e}")))?;
        let stdout = decode_svn_output(&output.stdout);
        let stderr = decode_svn_output(&output.stderr);
        if !output.status.success() {
            let msg = format!("{}\n{}", stdout.trim(), stderr.trim())
                .trim()
                .to_string();
            return Err(SvnError::CommandFailed(if msg.is_empty() {
                format!("svn 退出码：{}", output.status)
            } else {
                msg
            }));
        }
        Ok(stdout)
    }

    fn run_bytes(&self, args: &[OsString]) -> SvnResult<Vec<u8>> {
        let output = self
            .command()
            .args(args)
            .output()
            .map_err(|e| SvnError::Other(format!("启动 svn.exe 失败：{e}")))?;
        if !output.status.success() {
            let stdout = decode_svn_output(&output.stdout);
            let stderr = decode_svn_output(&output.stderr);
            let msg = format!("{}\n{}", stdout.trim(), stderr.trim())
                .trim()
                .to_string();
            return Err(SvnError::CommandFailed(if msg.is_empty() {
                format!("svn 退出码：{}", output.status)
            } else {
                msg
            }));
        }
        Ok(output.stdout)
    }

    pub fn info(&self, path: &str) -> SvnResult<WorkingCopyInfo> {
        let p = absolute_path(path);
        let out = self.run(&[
            OsString::from("info"),
            OsString::from("--xml"),
            OsString::from("--non-interactive"),
            OsString::from("--"),
            p.into_os_string(),
        ])?;
        parse_info(&out).map_err(|e| SvnError::NotWorkingCopy(format!("{e}（{path}）")))
    }

    pub fn status(&self, root: &str) -> SvnResult<Vec<StatusEntry>> {
        self.status_with_ignored(root, false)
    }

    pub fn status_with_ignored(&self, root: &str, include_ignored: bool) -> SvnResult<Vec<StatusEntry>> {
        let p = absolute_path(root);
        let mut args: Vec<OsString> = vec![
            OsString::from("status"),
            OsString::from("--xml"),
            OsString::from("--non-interactive"),
            // 避免 external 目录被递归扫描拖慢整棵工作副本。
            OsString::from("--ignore-externals"),
        ];
        if include_ignored {
            // --no-ignore 让被 svn:ignore / global-ignores 屏蔽的项也出现在结果里。
            args.push(OsString::from("--no-ignore"));
        }
        args.push(OsString::from("--"));
        args.push(p.into_os_string());
        let out = self.run(&args)?;
        let info = self.info(root).ok();
        parse_status(&out, info.as_ref(), include_ignored)
    }

    /// 列出仓库 URL 下一级目录与文件（用于 Repo-browser）。
    pub fn list_repo(&self, url: &str) -> SvnResult<Vec<RepoEntry>> {
        let target = url.trim().trim_end_matches('/');
        if target.is_empty() {
            return Err(SvnError::Other("仓库 URL 不能为空".into()));
        }
        let out = self.run(&[
            OsString::from("list"),
            OsString::from("--xml"),
            OsString::from("--non-interactive"),
            OsString::from("--"),
            OsString::from(target),
        ])?;
        parse_repo_list(&out)
    }

    pub fn update(&self, path: &str) -> SvnResult<UpdateResult> {
        let p = absolute_path(path);
        let out = self.run(&[
            OsString::from("update"),
            OsString::from("--non-interactive"),
            OsString::from("--accept"),
            OsString::from("postpone"),
            OsString::from("--"),
            p.clone().into_os_string(),
        ])?;
        let info = self.info(path).ok();
        let conflicts = self
            .status(path)
            .ok()
            .map(|entries| entries.iter().filter(|e| e.conflicted).count())
            .unwrap_or(0);
        Ok(UpdateResult {
            revision: info.map(|i| i.revision),
            output: out.trim().to_string(),
            conflicts,
        })
    }

    pub fn status_for_commit(
        &self,
        root: &str,
        scan_path: Option<&str>,
        include_ignored: bool,
    ) -> SvnResult<(WorkingCopyInfo, Vec<StatusEntry>)> {
        let info = self.info(root)?;
        // 打开的是大工作副本里的子目录时，只扫描该子目录；否则扫描整个 WC 会非常慢。
        let target = scan_path.unwrap_or(&info.root);
        let entries = self.status_with_ignored(target, include_ignored)?;
        Ok((info, entries))
    }

    pub fn commit(
        &self,
        root: &str,
        paths: &[String],
        message: &str,
        scan_path: Option<&str>,
    ) -> SvnResult<CommitResult> {
        if message.trim().is_empty() {
            return Err(SvnError::Other("提交说明不能为空".into()));
        }
        if paths.is_empty() {
            return Err(SvnError::Other("没有选中要提交的文件".into()));
        }
        let (info, entries) = self.status_for_commit(root, scan_path, false)?;
        let conflicts: Vec<&StatusEntry> = entries.iter().filter(|e| e.conflicted).collect();
        if !conflicts.is_empty() {
            let names = conflicts
                .iter()
                .take(5)
                .map(|e| e.rel_path.clone())
                .collect::<Vec<_>>()
                .join("、");
            return Err(SvnError::ConflictsBlockCommit(format!(
                "{} 个冲突尚未解决：{}",
                conflicts.len(),
                names
            )));
        }
        let wc_root = PathBuf::from(&info.root);
        let root_key = path_key(&wc_root);
        let by_key: HashMap<String, &StatusEntry> = entries
            .iter()
            .map(|e| (path_key(Path::new(&e.path)), e))
            .collect();
        let mut seen = HashSet::new();
        let mut validated: Vec<(String, PathBuf, bool)> = Vec::new();
        for raw in paths {
            if raw.trim().is_empty() {
                return Err(SvnError::Other("拒绝提交：目标路径为空".into()));
            }
            let abs = normalized_abs(&absolute_path(raw));
            let key = path_key(&abs);
            if !is_strictly_within(&key, &root_key) {
                return Err(SvnError::Other(format!(
                    "拒绝提交：目标必须位于当前工作副本内，且不能是工作副本根目录（{raw}）"
                )));
            }
            let Some(entry) = by_key.get(&key) else {
                return Err(SvnError::Other(format!(
                    "拒绝提交：目标不在当前 SVN 状态列表中，未提交任何内容（{raw}）"
                )));
            };
            if entry.conflicted {
                return Err(SvnError::Other(format!(
                    "拒绝提交：目标仍有冲突，未提交任何内容（{raw}）"
                )));
            }
            let is_deleted = match entry.kind {
                ChangeKind::Modified | ChangeKind::Added | ChangeKind::Replaced => false,
                // 纯属性修改（例如文件夹属性变更）在 svn status 中 item 为 normal、props 为 modified。
                ChangeKind::Normal if entry.props_modified => false,
                ChangeKind::Deleted => true,
                ChangeKind::Unversioned => {
                    return Err(SvnError::Other(format!(
                        "拒绝提交：目标还未加入版本控制，未提交任何内容（{raw}）"
                    )));
                }
                ChangeKind::Missing => {
                    return Err(SvnError::Other(format!(
                        "拒绝提交：目标仍处于缺失状态，请先标记为删除，未提交任何内容（{raw}）"
                    )));
                }
                _ => {
                    return Err(SvnError::Other(format!(
                        "拒绝提交：目标当前状态不可提交，未提交任何内容（{raw}）"
                    )));
                }
            };
            if seen.insert(key.clone()) {
                validated.push((key, abs, is_deleted));
            }
        }
        // 删除文件夹时 SVN 会在服务端整棵子树删除；若用户同时勾了父文件夹和子项，只保留父文件夹这一条提交目标，避免重复或越界路径。
        let deleted_keys: Vec<String> = validated
            .iter()
            .filter(|(_, _, deleted)| *deleted)
            .map(|(key, _, _)| key.clone())
            .collect();
        let targets: Vec<PathBuf> = validated
            .into_iter()
            .filter(|(key, _, _)| {
                !deleted_keys
                    .iter()
                    .any(|deleted| deleted != key && is_strictly_within(key, deleted))
            })
            .map(|(_, path, _)| path)
            .collect();
        if targets.is_empty() {
            return Err(SvnError::Other("没有选中要提交的文件".into()));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let msg_file = std::env::temp_dir().join(format!(
            "rustsvn-commit-{}-{}.txt",
            std::process::id(),
            stamp
        ));
        fs::write(&msg_file, message.as_bytes())
            .map_err(|e| SvnError::Other(format!("写入提交说明失败：{e}")))?;

        let mut args: Vec<OsString> = vec![
            "commit".into(),
            "--non-interactive".into(),
            // 关键保护：每个目标只提交至自身，绝不把未勾选的子文件/子目录顺带提交。
            "--depth".into(),
            "empty".into(),
            "--encoding".into(),
            "UTF-8".into(),
            "-F".into(),
            msg_file.clone().into_os_string(),
            "--".into(),
        ];
        for p in targets {
            args.push(p.into_os_string());
        }
        let result = self.run(&args);
        let _ = fs::remove_file(&msg_file);
        let out = result?;
        let revision = parse_committed_revision(&out).or_else(|| self.info(root).ok().map(|i| i.revision));
        Ok(CommitResult {
            revision,
            output: out.trim().to_string(),
        })
    }

    pub fn diff(&self, path: &str) -> SvnResult<String> {
        let p = absolute_path(path);
        self.run(&[
            OsString::from("diff"),
            OsString::from("--non-interactive"),
            OsString::from("--"),
            p.into_os_string(),
        ])
    }

    /// 批量路径命令（revert / add / delete 等）分块执行：
    /// Windows 一次命令行上限约 32767 个字符，一次传上千个路径会报 os error 206（文件名或扩展名太长）。
    /// 按路径长度把路径分块，多次执行同一条 svn 命令并合并输出。
    fn run_paths_chunked(&self, head_args: &[&str], paths: &[PathBuf]) -> SvnResult<String> {
        if paths.is_empty() {
            return Ok(String::new());
        }
        let head_len = head_args.iter().map(|s| s.len()).sum::<usize>() + 16;
        let chunks = split_paths_for_cmdline(head_len, paths, MAX_CMDLINE_CHARS);
        let mut outputs: Vec<String> = Vec::new();
        for chunk in chunks {
            let mut args: Vec<OsString> = head_args.iter().map(OsString::from).collect();
            args.push(OsString::from("--"));
            for idx in chunk {
                args.push(paths[idx].as_os_str().to_os_string());
            }
            let out = self.run(&args)?;
            let trimmed = out.trim();
            if !trimmed.is_empty() {
                outputs.push(trimmed.to_string());
            }
        }
        Ok(outputs.join("\n"))
    }

    pub fn add(&self, paths: &[String]) -> SvnResult<String> {
        let abs: Vec<PathBuf> = paths.iter().map(|p| absolute_path(p)).collect();
        self.run_paths_chunked(&["add", "--parents", "--non-interactive"], &abs)
    }

    /// `svn add --force --parents`：把被忽略规则屏蔽的文件/文件夹强制加入版本控制。
    pub fn add_force(&self, paths: &[String]) -> SvnResult<String> {
        if paths.is_empty() {
            return Err(SvnError::Other("没有选中要加入版本控制的项".into()));
        }
        let abs: Vec<PathBuf> = paths.iter().map(|p| absolute_path(p)).collect();
        self.run_paths_chunked(&["add", "--force", "--parents", "--non-interactive"], &abs)
    }

    // ------------------------- svn:ignore / 全局忽略 -------------------------

    /// 读取目录当前的 `svn:ignore` 规则（按行拆分；未设置时返回空列表）。
    pub fn get_ignore_patterns(&self, dir: &str) -> SvnResult<Vec<String>> {
        let d = normalized_abs(&absolute_path(dir));
        let output = self
            .command()
            .args([
                OsString::from("propget"),
                OsString::from("svn:ignore"),
                OsString::from("--xml"),
                OsString::from("--non-interactive"),
                OsString::from("--"),
                d.into_os_string(),
            ])
            .output()
            .map_err(|e| SvnError::Other(format!("启动 svn.exe 失败：{e}")))?;
        let stdout = decode_svn_output(&output.stdout);
        let stderr = decode_svn_output(&output.stderr);
        // 属性不存在时 svn 退出码为 1，但 --xml 仍会输出空的 <properties>；把它当作空规则列表。
        if output.status.success() || stderr.contains("W200017") {
            let value = parse_svn_ignore_property_xml(&stdout)?;
            return Ok(split_ignore_lines(value.as_deref().unwrap_or("")));
        }
        let msg = format!("{}\n{}", stdout.trim(), stderr.trim())
            .trim()
            .to_string();
        Err(SvnError::CommandFailed(if msg.is_empty() {
            format!("svn 退出码：{}", output.status)
        } else {
            msg
        }))
    }

    /// 用 `svn propset svn:ignore -F <临时文件>` 整体写入规则；`patterns` 为空时执行 `svn propdel svn:ignore`。
    pub fn set_ignore_patterns(&self, dir: &str, patterns: &[String]) -> SvnResult<String> {
        let d = normalized_abs(&absolute_path(dir));
        let cleaned: Vec<String> = patterns
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if cleaned.is_empty() {
            let out = self.command()
                .args([
                    OsString::from("propdel"),
                    OsString::from("svn:ignore"),
                    OsString::from("--non-interactive"),
                    OsString::from("--"),
                    d.into_os_string(),
                ])
                .output()
                .map_err(|e| SvnError::Other(format!("启动 svn.exe 失败：{e}")))?;
            if out.status.success() {
                return Ok(decode_svn_output(&out.stdout).trim().to_string());
            }
            let stdout = decode_svn_output(&out.stdout);
            let stderr = decode_svn_output(&out.stderr);
            return Err(SvnError::CommandFailed(
                format!("{}\n{}", stdout.trim(), stderr.trim())
                    .trim()
                    .to_string(),
            ));
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = std::env::temp_dir().join(format!(
            "colasvn-ignore-{}-{nanos}.txt",
            std::process::id()
        ));
        fs::write(&tmp, cleaned.join("\n").as_bytes())
            .map_err(|e| SvnError::Other(format!("写入临时规则文件失败：{e}")))?;
        let result = self.run(&[
            OsString::from("propset"),
            OsString::from("svn:ignore"),
            OsString::from("-F"),
            tmp.clone().into_os_string(),
            OsString::from("--non-interactive"),
            OsString::from("--"),
            d.into_os_string(),
        ]);
        let _ = fs::remove_file(&tmp);
        result.map(|s| s.trim().to_string())
    }

    /// 查询某个路径为什么被忽略：父目录 svn:ignore 命中哪条规则，或全局 global-ignores 命中哪条规则。
    pub fn explain_ignore(&self, path: &str) -> SvnResult<IgnoreInfo> {
        let target = normalized_abs(&absolute_path(path));
        let (parent, name) = split_parent_and_name(&target)?;
        let parent_str = parent.to_string_lossy().to_string();
        let patterns = self.get_ignore_patterns(&parent_str).unwrap_or_default();
        let svn_match = patterns
            .iter()
            .find(|p| glob_match_ci(p, &name))
            .cloned();
        let (global_pattern, global_source) = if svn_match.is_none() {
            let (gpats, gsrc) = global_ignore_patterns();
            let hit = gpats.iter().find(|p| glob_match_ci(p, &name)).cloned();
            (hit, Some(gsrc))
        } else {
            (None, None)
        };
        Ok(IgnoreInfo {
            path: target.to_string_lossy().to_string(),
            parent: parent_str,
            name,
            svn_ignore_patterns: patterns,
            svn_ignore_pattern: svn_match,
            global_ignore_pattern: global_pattern,
            global_ignore_source: global_source,
        })
    }

    /// 把某个未受控文件/文件夹加入忽略：把它自己的名字追加到父目录的 svn:ignore。
    pub fn ignore_path(&self, path: &str) -> SvnResult<IgnoreEdit> {
        let target = normalized_abs(&absolute_path(path));
        let (parent, name) = split_parent_and_name(&target)?;
        let parent_str = parent.to_string_lossy().to_string();
        ensure_versioned_dir(self, &parent, &parent_str)?;
        let patterns = self.get_ignore_patterns(&parent_str)?;
        if let Some(existing) = patterns
            .iter()
            .find(|p| glob_match_ci(p, &name))
            .cloned()
        {
            return Ok(IgnoreEdit {
                parent: parent_str,
                name: name.clone(),
                patterns,
                added: Vec::new(),
                removed: Vec::new(),
                output: format!("已存在匹配「{name}」的规则「{existing}」，无需重复添加"),
            });
        }
        let mut next = patterns.clone();
        next.push(name.clone());
        let output = self.set_ignore_patterns(&parent_str, &next)?;
        Ok(IgnoreEdit {
            parent: parent_str,
            name: name.clone(),
            patterns: next,
            added: vec![name],
            removed: Vec::new(),
            output,
        })
    }

    /// 把一个被忽略的文件/文件夹从父目录的 svn:ignore 中移出：
    /// 删除所有能匹配它名字的规则（精确名字规则，或 `*.log` 这类通配符规则），保存后该子项不再被目录规则屏蔽。
    /// 若只被全局 global-ignores 屏蔽，则返回明确错误（SVN 无法在单目录取消全局忽略）。
    pub fn unignore_path(&self, path: &str) -> SvnResult<IgnoreEdit> {
        let target = normalized_abs(&absolute_path(path));
        let (parent, name) = split_parent_and_name(&target)?;
        let parent_str = parent.to_string_lossy().to_string();
        ensure_versioned_dir(self, &parent, &parent_str)?;
        let patterns = self.get_ignore_patterns(&parent_str)?;
        let matched: Vec<String> = patterns
            .iter()
            .filter(|p| glob_match_ci(p, &name))
            .cloned()
            .collect();
        if matched.is_empty() {
            let (gpats, gsrc) = global_ignore_patterns();
            if let Some(g) = gpats.iter().find(|p| glob_match_ci(p, &name)) {
                return Err(SvnError::Other(format!(
                    "「{name}」由全局忽略规则「{g}」屏蔽（{gsrc}），不在目录的 svn:ignore 中；SVN 无法在单个目录里取消全局忽略。\n可以改用「强制加入版本控制」，或修改 SVN 配置文件的 global-ignores。"
                )));
            }
            let hint = if patterns.is_empty() {
                "该目录没有 svn:ignore 规则".to_string()
            } else {
                format!("该目录现有规则：{}", patterns.join("、"))
            };
            return Err(SvnError::Other(format!(
                "在 {parent_str} 的 svn:ignore 中找不到能匹配「{name}」的规则（{hint}），无法从目录规则中取消忽略。"
            )));
        }
        let remaining: Vec<String> = patterns
            .iter()
            .filter(|p| !matched.iter().any(|m| m == *p))
            .cloned()
            .collect();
        let output = self.set_ignore_patterns(&parent_str, &remaining)?;
        Ok(IgnoreEdit {
            parent: parent_str,
            name,
            patterns: remaining,
            added: Vec::new(),
            removed: matched,
            output,
        })
    }

    /// 手动给某个目录追加 svn:ignore 规则（例如 `*.log`、`temp`）。只匹配该目录的直接子项。
    pub fn add_ignore_patterns(&self, dir: &str, patterns: &[String]) -> SvnResult<IgnoreEdit> {
        let d = normalized_abs(&absolute_path(dir));
        let d_str = d.to_string_lossy().to_string();
        ensure_versioned_dir(self, &d, &d_str)?;
        let existing = self.get_ignore_patterns(&d_str)?;
        let mut next = existing.clone();
        let mut added: Vec<String> = Vec::new();
        for raw in patterns {
            let pat = raw.trim().to_string();
            if pat.is_empty() {
                continue;
            }
            if pat.contains('/') || pat.contains('\\') {
                return Err(SvnError::Other(format!(
                    "规则「{pat}」不能包含路径分隔符：svn:ignore 只写在当前目录上，只匹配该目录的直接子项。"
                )));
            }
            if pat == "." || pat == ".." {
                return Err(SvnError::Other(format!("规则「{pat}」无效。")));
            }
            if next.iter().any(|p| p == &pat) {
                continue;
            }
            next.push(pat.clone());
            added.push(pat);
        }
        if added.is_empty() {
            return Ok(IgnoreEdit {
                parent: d_str,
                name: String::new(),
                patterns: existing,
                added: Vec::new(),
                removed: Vec::new(),
                output: "没有新增规则（均为空或已存在）".to_string(),
            });
        }
        let output = self.set_ignore_patterns(&d_str, &next)?;
        Ok(IgnoreEdit {
            parent: d_str,
            name: String::new(),
            patterns: next,
            added,
            removed: Vec::new(),
            output,
        })
    }

    /// 只允许把「当前状态确实是缺失（missing）」且位于工作副本内的已勾选项标记为删除。
    /// 删除文件夹时由 SVN 递归处理该文件夹及其子文件夹/文件；单个文件只影响该文件；绝不接受根目录、其他路径或非缺失项。
    pub fn delete(&self, root: &str, paths: &[String], scan_path: Option<&str>) -> SvnResult<String> {
        if paths.is_empty() {
            return Err(SvnError::Other("没有选中要删除的缺失项".into()));
        }
        let (info, entries) = self.status_for_commit(root, scan_path, false)?;
        let wc_root = PathBuf::from(&info.root);
        let root_key = path_key(&wc_root);
        let by_key: HashMap<String, &StatusEntry> = entries
            .iter()
            .map(|e| (path_key(Path::new(&e.path)), e))
            .collect();
        let mut seen = HashSet::new();
        let mut validated: Vec<(String, PathBuf)> = Vec::new();
        for raw in paths {
            if raw.trim().is_empty() {
                return Err(SvnError::Other("拒绝删除：目标路径为空".into()));
            }
            let abs = normalized_abs(&absolute_path(raw));
            let key = path_key(&abs);
            if !is_strictly_within(&key, &root_key) {
                return Err(SvnError::Other(format!(
                    "拒绝删除：目标必须位于当前工作副本内，且不能是工作副本根目录（{raw}）"
                )));
            }
            let Some(entry) = by_key.get(&key) else {
                return Err(SvnError::Other(format!(
                    "拒绝删除：目标不在当前 SVN 状态列表中，未做任何删除（{raw}）"
                )));
            };
            if entry.kind != ChangeKind::Missing {
                return Err(SvnError::Other(format!(
                    "拒绝删除：只能处理已勾选且状态为缺失的项，未做任何删除（{raw}）"
                )));
            }
            if entry.conflicted || entry.tree_conflicted {
                return Err(SvnError::Other(format!(
                    "拒绝删除：目标仍有冲突，未做任何删除（{raw}）"
                )));
            }
            if seen.insert(key.clone()) {
                validated.push((key, abs));
            }
        }
        // 按路径长度从短到长排序，若已选中的父文件夹也在删除集合中，则其下子项不再重复传给 svn delete。
        validated.sort_by_key(|(key, _)| key.len());
        let mut kept: Vec<(String, PathBuf)> = Vec::new();
        for (key, abs) in validated {
            if kept.iter().any(|(parent, _)| parent != &key && is_strictly_within(&key, parent)) {
                continue;
            }
            kept.push((key, abs));
        }
        let kept_paths: Vec<PathBuf> = kept.into_iter().map(|(_, path)| path).collect();
        self.run_paths_chunked(&["delete", "--force", "--non-interactive"], &kept_paths)
    }

    pub fn revert(&self, paths: &[String]) -> SvnResult<String> {
        let abs: Vec<PathBuf> = paths.iter().map(|p| absolute_path(p)).collect();
        self.run_paths_chunked(
            &["revert", "--non-interactive", "--depth", "infinity"],
            &abs,
        )
    }

    /// 把目标工作副本项还原到指定修订（TortoiseSVN 的「还原到此版本」语义）。
    ///
    /// 用 `svn merge -r BASE:REV` 把差异反向/正向应用到当前工作副本，只产生本地修改，
    /// 不会提交或改写仓库；目标有本地修改且与差异重叠时由 `--accept postpone` 留下冲突。
    pub fn revert_to_revision(&self, path: &str, revision: u64) -> SvnResult<RevertRevisionResult> {
        if revision == 0 {
            return Err(SvnError::Other("修订号无效：0".into()));
        }
        let p = absolute_path(path);
        let ptext = p.to_string_lossy().to_string();
        if !p.exists() {
            return Err(SvnError::NotWorkingCopy(format!(
                "只能对本地工作副本执行还原到此版本：{path}"
            )));
        }
        let info = self.info(&ptext).map_err(|_| {
            SvnError::NotWorkingCopy(format!("只能对本地工作副本执行还原到此版本：{path}"))
        })?;
        if info.root.trim().is_empty() {
            return Err(SvnError::NotWorkingCopy(format!(
                "只能对本地工作副本执行还原到此版本：{path}"
            )));
        }
        let pkey = path_key(&p);
        let rootkey = path_key(Path::new(&info.root));
        if pkey != rootkey && !is_strictly_within(&pkey, &rootkey) {
            return Err(SvnError::NotWorkingCopy(format!(
                "目标不在当前工作副本内：{path}"
            )));
        }
        let is_file = info.node_kind.as_deref() == Some("file") || p.is_file();
        // 单文件的 BASE revision 精确可信；目录在工作副本刚提交过时可能处于混合版本，
        // 目录元数据的 revision 不代表子文件内容，因此目录不在这里提前判定 no-op。
        if is_file && info.revision == revision {
            return Ok(RevertRevisionResult {
                revision,
                changed: false,
                conflicts: 0,
                output: format!(
                    "当前工作副本已经是该版本（BASE r{}），无需还原；本地未提交修改保持不变。",
                    info.revision
                ),
            });
        }
        let mut update_output = String::new();
        if !is_file {
            // 目录一次提交后目录元数据常留在旧版本（混合版本工作副本），svn merge 会直接拒绝；
            // 先把目标子树更新到统一的 HEAD 基线，再按 BASE:REV 合并，最终内容仍严格等于 REV。
            let update_args: Vec<OsString> = vec![
                "update".into(),
                "--non-interactive".into(),
                "--accept".into(),
                "postpone".into(),
                "--ignore-externals".into(),
                "--".into(),
                p.clone().into_os_string(),
            ];
            update_output = self.run(&update_args)?;
            let update_conflicts = self
                .status(&ptext)
                .map(|entries| {
                    entries
                        .iter()
                        .filter(|e| e.conflicted || e.tree_conflicted)
                        .count()
                })
                .unwrap_or(0);
            if update_conflicts > 0 {
                return Err(SvnError::Other(format!(
                    "目标目录在更新到最新基线时产生了 {update_conflicts} 个冲突，已中止还原到此版本；请先解决更新冲突后再试。"
                )));
            }
        }
        let mut args: Vec<OsString> = vec![
            "merge".into(),
            "--non-interactive".into(),
            "--accept".into(),
            "postpone".into(),
            "-r".into(),
            format!("BASE:{revision}").into(),
            "--".into(),
        ];
        args.push(p.clone().into_os_string());
        if !is_file {
            // svn merge 的 SOURCE 为单个目录路径时目标默认为当前目录；
            // 目录必须显式再传一次作为 TARGET_WCPATH，才能只作用于目标目录。
            args.push(p.clone().into_os_string());
        }
        let output = self.run(&args)?;
        let combined_output = if update_output.trim().is_empty() {
            output.trim().to_string()
        } else {
            format!("{}\n{}", update_output.trim(), output.trim())
        };
        let conflicts = self
            .status(&ptext)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|e| e.conflicted || e.tree_conflicted)
                    .count()
            })
            .unwrap_or(0);
        Ok(RevertRevisionResult {
            revision,
            changed: true,
            conflicts,
            output: combined_output,
        })
    }

    /// 把日志中选中的修订（变更集）合并到另一个本地工作副本（TortoiseSVN 的「Merge revision(s) to…」语义）。
    ///
    /// 等价于 `svn merge -c r1,r2,... SOURCE_URL TARGET_WC`：只修改目标工作副本的本地内容，
    /// 不会自动提交；目标有本地修改且与合并内容重叠时由 `--accept postpone` 留下冲突。
    pub fn merge_revisions(
        &self,
        source: &str,
        target: &str,
        revisions: &[u64],
        ignore_ancestry: bool,
        ignore_externals: bool,
    ) -> SvnResult<MergeRevisionsResult> {
        let mut revs: Vec<u64> = revisions.iter().copied().filter(|r| *r > 0).collect();
        revs.sort_unstable();
        revs.dedup();
        if revs.is_empty() {
            return Err(SvnError::Other("没有可合并的有效修订号".into()));
        }
        let src = source.trim();
        if src.is_empty() {
            return Err(SvnError::Other("合并来源不能为空".into()));
        }
        let source_url = if src.contains("://") {
            src.trim_end_matches('/').to_string()
        } else {
            // 本地路径 / ^/ 形式：解析成该工作副本或仓库路径对应的 URL。
            let info = self.info(src).map_err(|e| {
                SvnError::Other(format!("无法解析合并来源 {src} 的仓库 URL：{e}"))
            })?;
            info.url.trim_end_matches('/').to_string()
        };
        if source_url.is_empty() {
            return Err(SvnError::Other("无法确定合并来源 URL".into()));
        }

        let t = absolute_path(target);
        let ttext = t.to_string_lossy().to_string();
        if !t.exists() {
            return Err(SvnError::NotWorkingCopy(format!(
                "合并目标必须是本地已检出的工作副本：{target}"
            )));
        }
        let tinfo = self.info(&ttext).map_err(|_| {
            SvnError::NotWorkingCopy(format!("合并目标不是工作副本：{target}"))
        })?;
        if tinfo.root.trim().is_empty() {
            return Err(SvnError::NotWorkingCopy(format!(
                "合并目标不是工作副本：{target}"
            )));
        }

        let rev_list = revs
            .iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut args: Vec<OsString> = vec![
            OsString::from("merge"),
            OsString::from("--non-interactive"),
            OsString::from("--accept"),
            OsString::from("postpone"),
        ];
        if ignore_ancestry {
            args.push(OsString::from("--ignore-ancestry"));
        }
        if ignore_externals {
            args.push(OsString::from("--ignore-externals"));
        }
        args.push(OsString::from("-c"));
        args.push(OsString::from(rev_list));
        args.push(OsString::from("--"));
        args.push(OsString::from(source_url.clone()));
        args.push(t.clone().into_os_string());
        let output = self.run(&args)?;
        let conflicts = self
            .status(&ttext)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|e| e.conflicted || e.tree_conflicted)
                    .count()
            })
            .unwrap_or(0);
        Ok(MergeRevisionsResult {
            revisions: revs,
            source_url,
            target: ttext,
            conflicts,
            output: output.trim().to_string(),
        })
    }

    pub fn cleanup(&self, root: &str) -> SvnResult<String> {
        let p = absolute_path(root);
        self.run(&[
            OsString::from("cleanup"),
            OsString::from("--non-interactive"),
            OsString::from("--"),
            p.into_os_string(),
        ])
        .map(|s| s.trim().to_string())
    }

    pub fn resolve(&self, path: &str) -> SvnResult<String> {
        let p = absolute_path(path);
        self.run(&[
            OsString::from("resolve"),
            OsString::from("--non-interactive"),
            OsString::from("--accept"),
            OsString::from("working"),
            OsString::from("--"),
            p.into_os_string(),
        ])
        .map(|s| s.trim().to_string())
    }

    /// 冲突快捷解决：
    /// - `mine-full`：保留本地版本（我的）
    /// - `theirs-full`：采用 SVN 上的版本（对方 / 仓库版本）
    /// 执行前备份当前工作文件，避免覆盖后无法找回。
    pub fn resolve_conflict(&self, path: &str, choice: &str) -> SvnResult<ConflictResolveResult> {
        let normalized = choice.trim().to_ascii_lowercase();
        let accept = match normalized.as_str() {
            "mine" | "mine-full" | "working" => "mine-full",
            "theirs" | "theirs-full" => "theirs-full",
            _ => {
                return Err(SvnError::Other(format!(
                    "不支持的冲突解决方式：{choice}（仅支持 mine-full / theirs-full）"
                )))
            }
        };
        let p = absolute_path(path);
        let backup_path = if p.is_file() {
            let bytes = fs::read(&p).map_err(|e| SvnError::Other(format!("读取冲突文件失败：{e}")))?;
            let file_name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".into());
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let backup_root = std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("APPDATA"))
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("ColaSvn")
                .join("backups");
            fs::create_dir_all(&backup_root)
                .map_err(|e| SvnError::Other(format!("创建备份目录失败：{e}")))?;
            let backup = backup_root.join(format!("{stamp}-resolve-{accept}-{file_name}.bak"));
            fs::write(&backup, &bytes)
                .map_err(|e| SvnError::Other(format!("写入冲突备份失败：{e}")))?;
            Some(backup.to_string_lossy().to_string())
        } else {
            None
        };

        let pstr = p.to_string_lossy().to_string();
        let out = self.resolve_with_accept(&pstr, accept)?;
        let output = out.trim().to_string();
        Ok(ConflictResolveResult {
            path: pstr,
            choice: accept.to_string(),
            backup_path,
            output: if output.is_empty() {
                if accept == "theirs-full" {
                    "已用 SVN 上的版本解决冲突".to_string()
                } else {
                    "已用我的版本解决冲突".to_string()
                }
            } else {
                output
            },
        })
    }

    /// 读取树冲突详情（只读，不修改工作副本）。
    pub fn tree_conflict_info(&self, path: &str) -> SvnResult<TreeConflictInfo> {
        let p = absolute_path(path);
        let out = self.run(&[
            OsString::from("info"),
            OsString::from("--xml"),
            OsString::from("--non-interactive"),
            OsString::from("--"),
            p.clone().into_os_string(),
        ])?;
        let raw = parse_tree_conflict(&out)
            .ok_or_else(|| SvnError::Other(format!("该路径没有树冲突：{path}")))?;
        let local_summary = tree_conflict_reason_cn(&raw.reason).to_string();
        let incoming_summary = match raw.incoming_revision {
            Some(rev) => format!("{}（r{rev}）", tree_conflict_action_cn(&raw.action)),
            None => tree_conflict_action_cn(&raw.action).to_string(),
        };
        let description = format!("{local_summary}；{incoming_summary}");
        let accept_incoming_note = if raw.action == "delete" {
            "备份本地文件后按服务端删除处理：还原并更新，本地文件会被移除。".to_string()
        } else {
            format!("备份本地文件后还原并更新为服务端版本：{incoming_summary}。")
        };
        let keep_local_note = "保留本地当前状态（含本地修改/删除），仅清除冲突标记；提交时以本地状态为准。".to_string();
        let local_file_exists = p.exists();
        let local_file_size = if p.is_file() {
            fs::metadata(&p).ok().map(|m| m.len())
        } else {
            None
        };
        Ok(TreeConflictInfo {
            path: p.to_string_lossy().to_string(),
            reason: raw.reason,
            action: raw.action,
            operation: raw.operation,
            incoming_revision: raw.incoming_revision,
            local_summary,
            incoming_summary,
            description,
            keep_local_note,
            accept_incoming_note,
            local_file_exists,
            local_file_size,
        })
    }

    /// 解决树冲突（不能用 `--accept mine-full/theirs-full`）：
    /// - `working`（保留本地）：`svn resolve --accept working` 只清除冲突标记，保留当前工作副本状态。
    /// - `theirs`（采用 SVN 版本）：备份并移走本地同名文件/目录 → `svn revert` → `svn update`。
    pub fn resolve_tree_conflict(&self, path: &str, choice: &str) -> SvnResult<ConflictResolveResult> {
        let p = absolute_path(path);
        let pstr = p.to_string_lossy().to_string();
        let normalized = choice.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "working" | "mine" | "mine-full" | "local" | "keep-local") {
            let out = self.resolve_with_accept(&pstr, "working")?;
            let output = out.trim().to_string();
            return Ok(ConflictResolveResult {
                path: pstr,
                choice: "working".into(),
                backup_path: None,
                output: if output.is_empty() {
                    "已保留本地状态并清除树冲突".into()
                } else {
                    output
                },
            });
        }
        if !matches!(
            normalized.as_str(),
            "theirs" | "theirs-full" | "incoming" | "accept-incoming"
        ) {
            return Err(SvnError::Other(format!(
                "不支持的树冲突解决方式：{choice}（仅支持 theirs / working）"
            )));
        }

        // 1) 备份并移走本地同名文件/目录，避免阻塞后续 revert/update
        let backup_path = backup_and_remove_local_path(&p)?;

        // 2) 还原本地改动（清除树冲突和本地待删/新增状态）；个别场景 revert 会提示未受控，继续尝试 update
        let revert_attempt = self.run(&[
            OsString::from("revert"),
            OsString::from("--non-interactive"),
            OsString::from("--depth"),
            OsString::from("empty"),
            OsString::from("--"),
            p.clone().into_os_string(),
        ]);
        let revert_out = match &revert_attempt {
            Ok(s) => s.trim().to_string(),
            Err(_) => String::new(),
        };

        // 3) 更新拉取服务端版本（新增会拉下来，删除会移除，修改会更新为最新）
        let update_out = self
            .run(&[
                OsString::from("update"),
                OsString::from("--non-interactive"),
                OsString::from("--accept"),
                OsString::from("postpone"),
                OsString::from("--"),
                p.clone().into_os_string(),
            ])?
            .trim()
            .to_string();

        let still_conflicted = self
            .status(&pstr)
            .map(|entries| {
                entries
                    .iter()
                    .any(|e| same_file_path(&e.path, &p) && (e.conflicted || e.tree_conflicted))
            })
            .unwrap_or(false);
        if still_conflicted {
            let revert_err = revert_attempt
                .err()
                .map(|e| format!("（revert：{e}）"))
                .unwrap_or_default();
            return Err(SvnError::Other(format!(
                "采用服务端版本后仍存在冲突：{pstr}{revert_err}"
            )));
        }

        let mut parts: Vec<String> = Vec::new();
        if !revert_out.is_empty() {
            parts.push(revert_out);
        }
        if !update_out.is_empty() {
            parts.push(update_out);
        }
        parts.push("已采用服务端版本解决树冲突".into());
        Ok(ConflictResolveResult {
            path: pstr,
            choice: "theirs".into(),
            backup_path: backup_path.map(|b| b.to_string_lossy().to_string()),
            output: parts.join("\n"),
        })
    }

    fn nearest_info(&self, p: &Path) -> Option<WorkingCopyInfo> {
        if let Ok(info) = self.info(&p.to_string_lossy()) {
            return Some(info);
        }
        let mut cur = p.parent();
        while let Some(dir) = cur {
            if let Ok(info) = self.info(&dir.to_string_lossy()) {
                return Some(info);
            }
            cur = dir.parent();
        }
        None
    }

    pub fn compare(
        &self,
        path: &str,
        status_kind: Option<&str>,
        opts: &svn_conflict::CompareOptions,
    ) -> SvnResult<CompareResult> {
        let p = absolute_path(path);
        let pstr = p.to_string_lossy().to_string();
        let info = self.nearest_info(&p);
        let mut kind = status_kind.unwrap_or("").trim().to_ascii_lowercase();
        if kind.is_empty() {
            if let Ok(entries) = self.status_with_ignored(&pstr, false) {
                if let Some(entry) = entries.iter().find(|e| same_file_path(&e.path, &p)) {
                    kind = change_kind_str(&entry.kind);
                }
            }
        }
        if kind.is_empty() {
            kind = "modified".into();
        }

        let no_base = matches!(kind.as_str(), "added" | "unversioned");
        let no_work = matches!(kind.as_str(), "deleted" | "missing");

        let base_bytes: Option<Vec<u8>> = if no_base {
            None
        } else {
            self.run_bytes(&[
                OsString::from("cat"),
                OsString::from("-r"),
                OsString::from("BASE"),
                OsString::from("--non-interactive"),
                OsString::from("--"),
                p.clone().into_os_string(),
            ])
            .ok()
        };
        let work_bytes: Option<Vec<u8>> = if no_work {
            None
        } else {
            fs::read(&p).ok()
        };

        let binary = looks_binary_path(&pstr, base_bytes.as_deref())
            || looks_binary_path(&pstr, work_bytes.as_deref());
        let rel_path = info
            .as_ref()
            .map(|i| relative_to_root(&p, Path::new(&i.root)))
            .unwrap_or_else(|| p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        let file_name = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());
        let base_rev = info.as_ref().map(|i| i.revision);
        let left_title = if no_base {
            "无基准版本".to_string()
        } else {
            "基准版本 BASE".to_string()
        };
        let left_subtitle = if no_base {
            "该文件尚未受版本控制或为新增文件".to_string()
        } else {
            format!("r{}", base_rev.unwrap_or(0))
        };
        let right_title = "工作副本".to_string();
        let right_subtitle = if no_work {
            if kind == "missing" {
                "文件已不在磁盘（缺失）".to_string()
            } else {
                "文件已标记为删除".to_string()
            }
        } else {
            "本地修改".to_string()
        };

        if binary {
            let left_size = base_bytes.as_ref().map(|b| b.len() as u64);
            let right_size = work_bytes.as_ref().map(|b| b.len() as u64);
            return Ok(CompareResult {
                path: pstr,
                file_name,
                rel_path,
                status_kind: kind,
                left_title,
                left_subtitle,
                right_title,
                right_subtitle,
                rows: Vec::new(),
                hunks: Vec::new(),
                stats: svn_conflict::DiffStats::default(),
                encoding: "binary".into(),
                eol: "—".into(),
                binary: true,
                binary_note: Some("二进制文件无法按文本逐行比较；请使用外部比较工具。".into()),
                left_size,
                right_size,
                notice: None,
            });
        }

        let (left_text, left_encoding, left_note) = match &base_bytes {
            Some(b) => decode_text_bytes(b),
            None => (String::new(), "—".to_string(), None),
        };
        let (right_text, right_encoding, right_note) = match &work_bytes {
            Some(b) => decode_text_bytes(b),
            None => (String::new(), "—".to_string(), None),
        };
        let encoding = if no_base {
            right_encoding.clone()
        } else if no_work {
            left_encoding.clone()
        } else if left_encoding == right_encoding {
            left_encoding.clone()
        } else {
            format!("{left_encoding} / {right_encoding}")
        };
        let eol = if left_text.contains("\r\n") || right_text.contains("\r\n") {
            "CRLF".to_string()
        } else if left_text.contains('\n') || right_text.contains('\n') {
            "LF".to_string()
        } else {
            "—".to_string()
        };
        let diff = svn_conflict::compare_text(&left_text, &right_text, opts);
        let mut notice = right_note.or(left_note);
        if diff.fast_fallback {
            notice = Some("文件较大，已使用快速对齐（部分修改可能按整段替换显示）。".into());
        }
        Ok(CompareResult {
            path: pstr,
            file_name,
            rel_path,
            status_kind: kind,
            left_title,
            left_subtitle,
            right_title,
            right_subtitle,
            rows: diff.rows,
            hunks: diff.hunks,
            stats: diff.stats,
            encoding,
            eol,
            binary: false,
            binary_note: None,
            left_size: base_bytes.as_ref().map(|b| b.len() as u64),
            right_size: work_bytes.as_ref().map(|b| b.len() as u64),
            notice,
        })
    }

    pub fn conflict_model(&self, path: &str) -> SvnResult<ConflictFileModel> {
        let p = absolute_path(path);
        let pstr = p.to_string_lossy().to_string();
        let info = self.nearest_info(&p);
        let entries = self.status_with_ignored(&pstr, false).unwrap_or_default();
        let entry = entries
            .iter()
            .find(|e| same_file_path(&e.path, &p))
            .or_else(|| entries.first());
        let tree_conflict = entry.map(|e| e.tree_conflicted).unwrap_or(false);
        let props_conflict = entry.map(|e| e.props_modified).unwrap_or(false);
        let prej = PathBuf::from(format!("{}.prej", pstr));
        let has_prej = prej.is_file();
        let bytes = fs::read(&p).unwrap_or_default();
        let binary = looks_binary_path(&pstr, if bytes.is_empty() { None } else { Some(&bytes) });
        let rel_path = info
            .as_ref()
            .map(|i| relative_to_root(&p, Path::new(&i.root)))
            .unwrap_or_else(|| p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        let file_name = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());

        if binary {
            let mine_artifact = PathBuf::from(format!("{}.mine", pstr));
            return Ok(ConflictFileModel {
                path: pstr,
                file_name,
                rel_path,
                conflict_type: "binary".into(),
                encoding: "binary".into(),
                eol: "—".into(),
                total_lines: 0,
                blocks: Vec::new(),
                contexts: vec![Vec::new()],
                binary_note: Some(
                    "二进制文件发生冲突，不能逐行合并；请选择保留我的版本或采用对方版本。"
                        .into(),
                ),
                mine_size: fs::metadata(&mine_artifact)
                    .ok()
                    .map(|m| m.len())
                    .or_else(|| fs::metadata(&p).ok().map(|m| m.len())),
                theirs_size: fs::metadata(&p).ok().map(|m| m.len()),
                has_conflict_markers: false,
            });
        }

        let (text, encoding, _note) = decode_text_bytes(&bytes);
        let parsed = svn_conflict::parse_conflict_file(&text);
        let conflict_type = if tree_conflict {
            "tree"
        } else if !parsed.blocks.is_empty() {
            "text"
        } else if props_conflict || has_prej {
            "property"
        } else {
            "text"
        };
        let has_markers = !parsed.blocks.is_empty();
        let mut contexts: Vec<Vec<String>> = vec![Vec::new()];
        for part in &parsed.parts {
            match part {
                svn_conflict::ConflictPart::Text(lines) => {
                    contexts.last_mut().unwrap().extend(lines.iter().cloned());
                }
                svn_conflict::ConflictPart::Block(_) => contexts.push(Vec::new()),
            }
        }
        Ok(ConflictFileModel {
            path: pstr,
            file_name,
            rel_path,
            conflict_type: conflict_type.into(),
            encoding,
            eol: parsed.eol.clone(),
            total_lines: parsed.total_lines,
            blocks: parsed.blocks,
            contexts,
            binary_note: None,
            mine_size: None,
            theirs_size: None,
            has_conflict_markers: has_markers,
        })
    }

    pub fn apply_conflict(
        &self,
        path: &str,
        resolutions: &[svn_conflict::BlockResolutionInput],
        mark_resolved: bool,
        binary_choice: Option<&str>,
    ) -> SvnResult<ConflictApplyResult> {
        let p = absolute_path(path);
        let pstr = p.to_string_lossy().to_string();
        let bytes = fs::read(&p).map_err(|e| SvnError::Other(format!("读取文件失败：{e}")))?;
        let binary = looks_binary_path(&pstr, Some(&bytes));

        if binary {
            let choice = binary_choice.unwrap_or("mine").trim().to_ascii_lowercase();
            let accept = if choice == "theirs" || choice == "theirs-full" {
                "theirs-full"
            } else {
                "mine-full"
            };
            let out = self.resolve_with_accept(&pstr, accept)?;
            return Ok(ConflictApplyResult {
                path: pstr,
                backup_path: None,
                resolved: true,
                output: out.trim().to_string(),
                resolve_error: None,
            });
        }

        let has_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
        let body_bytes = if has_bom { &bytes[3..] } else { &bytes[..] };
        let text = match std::str::from_utf8(body_bytes) {
            Ok(s) => s.to_string(),
            Err(_) => {
                return Err(SvnError::Other(
                    "文件不是 UTF-8 编码，无法安全地逐块合并写回；请使用外部合并工具。".into(),
                ))
            }
        };
        let merged = svn_conflict::assemble_merged(&text, resolutions).map_err(SvnError::Other)?;
        if mark_resolved && svn_conflict::contains_conflict_markers(&merged) {
            return Err(SvnError::Other(
                "合并结果仍包含冲突标记（<<<<<<< / ======= / >>>>>>>），不能标记为解决。".into(),
            ));
        }

        let parent = p
            .parent()
            .ok_or_else(|| SvnError::Other("无法确定文件所在目录".into()))?;
        let file_name = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let backup_root = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("ColaSvn")
            .join("backups");
        fs::create_dir_all(&backup_root)
            .map_err(|e| SvnError::Other(format!("创建备份目录失败：{e}")))?;
        let backup_path = backup_root.join(format!("{stamp}-{file_name}.bak"));
        fs::write(&backup_path, &bytes)
            .map_err(|e| SvnError::Other(format!("写入备份失败：{e}")))?;

        let mut out_bytes = Vec::with_capacity(merged.len() + 3);
        if has_bom {
            out_bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out_bytes.extend_from_slice(merged.as_bytes());
        let tmp_path = parent.join(format!(".{file_name}.colasvn-tmp-{stamp}"));
        fs::write(&tmp_path, &out_bytes)
            .map_err(|e| SvnError::Other(format!("写入临时文件失败：{e}")))?;
        if fs::rename(&tmp_path, &p).is_err() {
            fs::write(&p, &out_bytes).map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                SvnError::Other(format!("写回合并结果失败：{e}"))
            })?;
            let _ = fs::remove_file(&tmp_path);
        }

        let mut resolved = false;
        let mut output = "已保存合并结果（尚未标记为解决）".to_string();
        let mut resolve_error = None;
        if mark_resolved {
            match self.resolve(&pstr) {
                Ok(out) => {
                    resolved = true;
                    output = out.trim().to_string();
                    if output.is_empty() {
                        output = "已标记为解决".to_string();
                    }
                }
                Err(e) => {
                    resolve_error = Some(e.to_string());
                    output = "合并结果已写入文件，但 svn resolve 失败。".to_string();
                }
            }
        }
        Ok(ConflictApplyResult {
            path: pstr,
            backup_path: Some(backup_path.to_string_lossy().to_string()),
            resolved,
            output,
            resolve_error,
        })
    }

    fn resolve_with_accept(&self, path: &str, accept: &str) -> SvnResult<String> {
        let p = absolute_path(path);
        self.run(&[
            OsString::from("resolve"),
            OsString::from("--non-interactive"),
            OsString::from("--accept"),
            OsString::from(accept),
            OsString::from("--"),
            p.into_os_string(),
        ])
    }

    pub fn checkout(
        &self,
        url: &str,
        dest: &str,
        revision: Option<&str>,
        depth: Option<&str>,
        ignore_externals: bool,
    ) -> SvnResult<String> {
        let p = absolute_path(dest);
        let mut args: Vec<OsString> = vec![
            OsString::from("checkout"),
            OsString::from("--non-interactive"),
        ];
        if let Some(rev) = revision.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(OsString::from("-r"));
            args.push(OsString::from(rev));
        }
        if let Some(d) = depth.map(str::trim).filter(|s| !s.is_empty()) {
            if matches!(d, "empty" | "files" | "immediates" | "infinity") {
                args.push(OsString::from("--depth"));
                args.push(OsString::from(d));
            }
        }
        if ignore_externals {
            args.push(OsString::from("--ignore-externals"));
        }
        args.push(OsString::from(url));
        args.push(p.into_os_string());
        self.run(&args).map(|s| s.trim().to_string())
    }

    /// 把工作副本切换到另一个分支/标签/路径（svn switch）。
    pub fn switch(
        &self,
        path: &str,
        url: &str,
        revision: Option<&str>,
        depth: Option<&str>,
        ignore_externals: bool,
        ignore_ancestry: bool,
    ) -> SvnResult<String> {
        let p = absolute_path(path);
        let mut args: Vec<OsString> = vec![
            OsString::from("switch"),
            OsString::from("--non-interactive"),
            OsString::from("--accept"),
            OsString::from("postpone"),
        ];
        if let Some(rev) = revision.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(OsString::from("-r"));
            args.push(OsString::from(rev));
        }
        if let Some(d) = depth.map(str::trim).filter(|s| !s.is_empty()) {
            if matches!(d, "empty" | "files" | "immediates" | "infinity") {
                args.push(OsString::from("--depth"));
                args.push(OsString::from(d));
            }
        }
        if ignore_externals {
            args.push(OsString::from("--ignore-externals"));
        }
        if ignore_ancestry {
            args.push(OsString::from("--ignore-ancestry"));
        }
        args.push(OsString::from(url.trim()));
        args.push(p.into_os_string());
        self.run(&args).map(|s| s.trim().to_string())
    }

    pub fn build_log_args(&self, query: &LogQuery) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["log".into(), "--xml".into(), "--non-interactive".into()];
        if query.stop_on_copy {
            args.push("--stop-on-copy".into());
        }
        if query.include_merged {
            args.push("--use-merge-history".into());
        }
        if query.include_paths {
            args.push("-v".into());
        }
        if query.limit > 0 {
            args.push("-l".into());
            args.push(query.limit.to_string().into());
        }
        match (query.start_revision, query.end_revision) {
            (Some(a), Some(b)) => {
                args.push("-r".into());
                args.push(format!("{a}:{b}").into());
            }
            (Some(a), None) => {
                args.push("-r".into());
                args.push(a.to_string().into());
            }
            (None, Some(b)) => {
                args.push("-r".into());
                args.push(b.to_string().into());
            }
            (None, None) => {}
        }
        args.push("--".into());
        let mut target = query.target.clone();
        if let Some(peg) = query.peg_revision {
            if !target.contains('@') {
                target = format!("{target}@{peg}");
            }
        }
        args.push(target.into());
        args
    }

    /// 流式读取 svn log --xml。每解析完一批修订就回调一次。
    pub fn stream_log<F>(
        &self,
        query: &LogQuery,
        cancel: Arc<AtomicBool>,
        mut on_event: F,
    ) -> SvnResult<()>
    where
        F: FnMut(LogStreamEvent),
    {
        let args = self.build_log_args(query);
        let mut child = self
            .command()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SvnError::Other(format!("启动 svn log 失败：{e}")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| SvnError::Other("无法读取 svn log stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| SvnError::Other("无法读取 svn log stderr".into()))?;

        let child = Arc::new(Mutex::new(child));
        let done = Arc::new(AtomicBool::new(false));
        let killer = {
            let child = child.clone();
            let cancel = cancel.clone();
            let done = done.clone();
            thread::spawn(move || loop {
                if done.load(Ordering::SeqCst) {
                    break;
                }
                if cancel.load(Ordering::SeqCst) {
                    if let Ok(mut c) = child.lock() {
                        let _ = c.kill();
                    }
                    break;
                }
                thread::sleep(Duration::from_millis(40));
            })
        };
        let stderr_handle = thread::spawn(move || {
            let mut buf = String::new();
            let mut reader = BufReader::new(stderr);
            let _ = reader.read_to_string(&mut buf);
            buf
        });

        let reader = BufReader::new(stdout);
        let mut batch: Vec<LogEntry> = Vec::new();
        let mut last_had_copy = false;
        let mut parse_error: Option<String> = None;
        let mut cancelled = false;

        let parse_result = read_log_entries(reader, &cancel, |entry| {
            last_had_copy = entry.has_copy_boundary();
            batch.push(entry);
            if batch.len() >= 8 {
                let entries = std::mem::take(&mut batch);
                let hit = last_had_copy || entries.last().map(|e| e.has_copy_boundary()).unwrap_or(false);
                on_event(LogStreamEvent {
                    entries,
                    hit_copy_boundary: hit,
                    done: false,
                    stopped: false,
                    error: None,
                });
            }
        });
        if let Err(err) = parse_result {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
            } else {
                parse_error = Some(err.to_string());
            }
        }
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
        }

        done.store(true, Ordering::SeqCst);
        let _ = killer.join();
        let status = child.lock().ok().and_then(|mut c| c.wait().ok());
        let stderr_text = stderr_handle.join().unwrap_or_default();

        if !batch.is_empty() {
            on_event(LogStreamEvent {
                entries: batch,
                hit_copy_boundary: last_had_copy,
                done: false,
                stopped: false,
                error: None,
            });
        }

        if cancelled {
            on_event(LogStreamEvent {
                entries: Vec::new(),
                hit_copy_boundary: last_had_copy,
                done: true,
                stopped: true,
                error: None,
            });
            return Ok(());
        }

        if let Some(err) = parse_error {
            on_event(LogStreamEvent {
                entries: Vec::new(),
                hit_copy_boundary: last_had_copy,
                done: true,
                stopped: false,
                error: Some(format!("解析 svn log 输出失败：{err}")),
            });
            return Err(SvnError::Parse(err));
        }
        let success = status.map(|s| s.success()).unwrap_or(false);
        if !success {
            let msg = stderr_text.trim().to_string();
            on_event(LogStreamEvent {
                entries: Vec::new(),
                hit_copy_boundary: last_had_copy,
                done: true,
                stopped: false,
                error: Some(if msg.is_empty() {
                    "svn log 执行失败".into()
                } else {
                    msg.clone()
                }),
            });
            return Err(SvnError::CommandFailed(msg));
        }
        on_event(LogStreamEvent {
            entries: Vec::new(),
            hit_copy_boundary: last_had_copy,
            done: true,
            stopped: false,
            error: None,
        });
        Ok(())
    }

    fn info_any(&self, target: &str) -> SvnResult<WorkingCopyInfo> {
        if target.contains("://") {
            let out = self.run(&[
                OsString::from("info"),
                OsString::from("--xml"),
                OsString::from("--non-interactive"),
                OsString::from("--"),
                OsString::from(target),
            ])?;
            parse_info(&out)
        } else {
            self.info(target)
        }
    }

    /// 只取「当前目标子树内」在该修订里的变更路径。
    /// 使用 `svn diff --summarize -c <rev> <target-url>@<rev>`：
    /// 比起 `svn log -v -r <rev> target`（返回整次提交的全仓库路径，巨型提交可能 9MB+/几十秒），
    /// 它只计算目标范围内的差异，通常 0.2 秒内返回。
    pub fn fetch_revision_paths(&self, target: &str, revision: u64) -> SvnResult<RevisionPaths> {
        let info = self.info_any(target)?;
        let repo_root = info.repo_root.trim_end_matches('/').to_string();
        let base_url = info.url.trim_end_matches('/').to_string();
        let diff_target = format!("{base_url}@{revision}");
        let args = vec![
            OsString::from("diff"),
            OsString::from("--summarize"),
            OsString::from("--non-interactive"),
            OsString::from("-c"),
            OsString::from(revision.to_string()),
            OsString::from("--"),
            OsString::from(diff_target),
        ];
        let out = self.run(&args)?;
        let mut paths: Vec<ChangedPath> = Vec::new();
        for line in out.lines() {
            let trimmed = line.trim_start();
            let mut chars = trimmed.chars();
            let Some(action_ch) = chars.next() else { continue };
            if !action_ch.is_ascii_alphabetic() {
                continue;
            }
            let raw_path = trimmed[action_ch.len_utf8()..].trim();
            if raw_path.is_empty() {
                continue;
            }
            let rel = match raw_path.get(..repo_root.len()) {
                Some(prefix) if prefix.eq_ignore_ascii_case(&repo_root) => &raw_path[repo_root.len()..],
                _ => raw_path,
            };
            let path = if rel.starts_with('/') {
                rel.to_string()
            } else {
                format!("/{rel}")
            };
            paths.push(ChangedPath {
                action: action_ch.to_string(),
                kind: None,
                path,
                copy_from_path: None,
                copy_from_rev: None,
            });
        }
        let mut dir_counts: HashMap<String, usize> = HashMap::new();
        for p in &paths {
            let dir = p
                .path
                .rsplit_once('/')
                .map(|(d, _)| if d.is_empty() { "/" } else { d })
                .unwrap_or("/")
                .to_string();
            *dir_counts.entry(dir).or_default() += 1;
        }
        let mut directories: Vec<DirAggregate> = dir_counts
            .into_iter()
            .map(|(dir, count)| DirAggregate { dir, count })
            .collect();
        directories.sort_by(|a, b| b.count.cmp(&a.count).then(a.dir.cmp(&b.dir)));
        let total = paths.len();
        Ok(RevisionPaths {
            revision,
            total,
            protected: revision == 1 || total >= R1_PATH_PROTECTION_THRESHOLD,
            directories,
            paths,
        })
    }
}

#[derive(Debug, Clone)]
pub struct SvnCandidateInfo {
    pub path: PathBuf,
    pub version: Option<String>,
    pub source: String,
}

pub fn probe_svn_version(path: &Path) -> Option<String> {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .arg("--version")
        .arg("--quiet")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = decode_svn_output(&out.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text.lines().next().unwrap_or("").trim().to_string())
    }
}

/// 单次 svn 命令行允许的路径参数总长度预算（Windows CreateProcess 上限约 32767 字符，留足余量）。
const MAX_CMDLINE_CHARS: usize = 12000;

/// 按命令行长度预算把路径列表切成多块，返回每块在 `paths` 中的下标。
fn split_paths_for_cmdline(head_len: usize, paths: &[PathBuf], max_chars: usize) -> Vec<Vec<usize>> {
    let mut chunks: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut cur_len = head_len;
    for (idx, p) in paths.iter().enumerate() {
        // 引号、空格占位：按字符数保守估算
        let plen = p.as_os_str().len() + 3;
        if !cur.is_empty() && cur_len + plen > max_chars {
            chunks.push(std::mem::take(&mut cur));
            cur_len = head_len;
        }
        cur.push(idx);
        cur_len += plen;
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

/// `svn.exe` 的纯文本输出（update / commit / revert 等）在中文 Windows 上按本地代码页（GBK/CP936）编码，
/// 不是 UTF-8；直接 `from_utf8_lossy` 会把中文路径和提示变成 ``。
/// 先按 UTF-8 严格解码，失败再按 GB18030（兼容 GBK）解码。
fn decode_svn_output(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GB18030.decode(bytes);
            cow.into_owned()
        }
    }
}

fn svn_exe_name() -> &'static str {
    if cfg!(windows) {
        "svn.exe"
    } else {
        "svn"
    }
}

/// ColaSvn 自带的私有 SVN CLI 运行时：优先从 exe 所在目录的上级找 vendor/svn。
fn bundled_svn_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            bases.push(anc.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors() {
            bases.push(anc.to_path_buf());
        }
    }
    for base in bases {
        let candidate = base.join("vendor").join("svn").join(svn_exe_name());
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

fn common_svn_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut push = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };
    let exe = svn_exe_name();
    if cfg!(windows) {
        let bases: Vec<PathBuf> = [
            std::env::var_os("ProgramFiles"),
            std::env::var_os("ProgramFiles(x86)"),
            std::env::var_os("ProgramW6432"),
        ]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .collect();
        for base in bases {
            push(base.join("TortoiseSVN").join("bin").join(exe));
            push(base.join("Subversion").join("bin").join(exe));
            push(base.join("SlikSvn").join("bin").join(exe));
            push(base.join("VisualSVN Server").join("bin").join(exe));
            push(base.join("CollabNet Subversion Edge").join("bin").join(exe));
            push(base.join("WANdisco Subversion").join("bin").join(exe));
            push(base.join("Apache Subversion").join("bin").join(exe));
            push(base.join("svn").join("bin").join(exe));
        }
        if let Some(program_data) = std::env::var_os("ProgramData") {
            push(PathBuf::from(program_data).join("chocolatey").join("bin").join(exe));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            push(local.join("Programs").join("TortoiseSVN").join("bin").join(exe));
            push(local.join("Programs").join("Subversion").join("bin").join(exe));
            push(local.join("Microsoft").join("WinGet").join("Links").join(exe));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let profile = PathBuf::from(profile);
            push(profile.join("scoop").join("shims").join(exe));
            push(profile.join("scoop").join("apps").join("subversion").join("current").join("bin").join(exe));
        }
    } else {
        for dir in ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin", "/opt/local/bin"] {
            push(PathBuf::from(dir).join(exe));
        }
    }
    out
}

fn is_skipped_scan_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "windows"
            | "winxsxs"
            | "winsxs"
            | "$recycle.bin"
            | "system volume information"
            | "recovery"
            | "perflogs"
            | "documents and settings"
            | "node_modules"
            | ".git"
            | ".svn"
            | ".hg"
            | "target"
            | "__pycache__"
            | "temp"
            | "tmp"
            | "cache"
            | "caches"
            | "gpucache"
            | "code cache"
            | "service worker"
            | "library"
            | "package cache"
            | "installer"
            | "crashdumps"
            | "appdata"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "users"
            | "onedrivetemp"
    )
}

#[cfg(windows)]
fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    if meta.file_type().is_symlink() {
        return true;
    }
    // FILE_ATTRIBUTE_REPARSE_POINT = 0x400
    meta.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

fn windows_drive_roots() -> Vec<PathBuf> {
    let mut non_system = Vec::new();
    let mut system = Vec::new();
    if cfg!(windows) {
        for letter in b'C'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if root.is_dir() {
                // 先扫数据盘/项目盘，最后再扫系统盘，避免超时前没扫到项目目录。
                if letter == b'C' {
                    system.push(root);
                } else {
                    non_system.push(root);
                }
            }
        }
    }
    non_system.extend(system);
    non_system
}

/// 自动扫描固定磁盘中的 svn.exe，带深度、数量和超时保护。
fn scan_svn_candidates(budget: Duration) -> Vec<PathBuf> {
    let exe_name = svn_exe_name().to_string();
    let deadline = Instant::now() + budget;
    let roots = windows_drive_roots();
    if roots.is_empty() {
        return Vec::new();
    }
    let collected: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for root in roots {
        let collected = collected.clone();
        let exe_name = exe_name.clone();
        let handle = thread::spawn(move || {
            let mut found: Vec<PathBuf> = Vec::new();
            let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
            queue.push_back((root, 0));
            let mut visited_dirs: usize = 0;
            const MAX_DEPTH: usize = 6;
            const MAX_VISITED: usize = 60_000;
            while let Some((dir, depth)) = queue.pop_front() {
                if Instant::now() >= deadline || visited_dirs >= MAX_VISITED {
                    break;
                }
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                visited_dirs += 1;
                for entry in entries.flatten() {
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if meta.is_file() {
                        if name.eq_ignore_ascii_case(&exe_name) {
                            found.push(path);
                        }
                    } else if meta.is_dir() && depth < MAX_DEPTH {
                        if is_skipped_scan_dir(&name) || is_reparse_or_symlink(&meta) {
                            continue;
                        }
                        queue.push_back((path, depth + 1));
                    }
                }
            }
            if let Ok(mut guard) = collected.lock() {
                guard.extend(found);
            }
        });
        handles.push(handle);
    }
    for handle in handles {
        let _ = handle.join();
    }
    let mut found = collected.lock().map(|g| g.clone()).unwrap_or_default();
    let mut seen = HashSet::new();
    found.retain(|p| seen.insert(p.to_string_lossy().to_lowercase()));
    found
}

/// 返回所有候选（可能包含完整扫描结果）。不保证已排序。
pub fn discover_svn_candidates(deep_scan: bool, budget_secs: u64) -> Vec<SvnCandidateInfo> {
    let mut out: Vec<SvnCandidateInfo> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |path: PathBuf, source: &str, out: &mut Vec<SvnCandidateInfo>| {
        if !path.is_file() {
            return;
        }
        let key = path.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            return;
        }
        let version = probe_svn_version(&path);
        out.push(SvnCandidateInfo {
            path,
            version,
            source: source.to_string(),
        });
    };

    for var in ["COLASVN_SVN", "RUSTSVN_SVN"] {
        if let Ok(p) = std::env::var(var) {
            if !p.trim().is_empty() {
                add(PathBuf::from(p.trim()), "环境变量", &mut out);
            }
        }
    }
    for p in bundled_svn_candidates() {
        add(p, "ColaSvn 内置运行时", &mut out);
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            add(dir.join(svn_exe_name()), "PATH", &mut out);
        }
    }
    for p in common_svn_paths() {
        add(p, "常见安装位置", &mut out);
    }
    if deep_scan {
        for p in scan_svn_candidates(Duration::from_secs(budget_secs.max(1))) {
            add(p, "磁盘扫描", &mut out);
        }
    }
    out
}

pub fn resolve_svn_path() -> Option<PathBuf> {
    for var in ["COLASVN_SVN", "RUSTSVN_SVN"] {
        if let Ok(p) = std::env::var(var) {
            let pb = PathBuf::from(p.trim());
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    for p in bundled_svn_candidates() {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(svn_exe_name());
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for p in common_svn_paths() {
        if p.is_file() {
            return Some(p);
        }
    }
    // 最后兜底：有限时间扫描磁盘，避免写死任何项目目录。
    scan_svn_candidates(Duration::from_secs(5))
        .into_iter()
        .find(|p| p.is_file())
}

fn same_file_path(a: &str, b: &Path) -> bool {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_ascii_lowercase();
    norm(a) == norm(&b.to_string_lossy())
}

fn change_kind_str(kind: &ChangeKind) -> String {
    match kind {
        ChangeKind::Modified => "modified".into(),
        ChangeKind::Added => "added".into(),
        ChangeKind::Deleted => "deleted".into(),
        ChangeKind::Conflicted => "conflicted".into(),
        ChangeKind::Unversioned => "unversioned".into(),
        ChangeKind::Missing => "missing".into(),
        ChangeKind::Replaced => "replaced".into(),
        ChangeKind::Ignored => "ignored".into(),
        ChangeKind::External => "external".into(),
        ChangeKind::Normal => "normal".into(),
        ChangeKind::Other(s) => s.clone(),
    }
}

fn looks_binary_path(path: &str, bytes: Option<&[u8]>) -> bool {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    const BINARY_EXTS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tif", "tiff", "psd",
        "zip", "7z", "rar", "gz", "tgz", "tar", "jar", "class", "wasm",
        "exe", "dll", "so", "dylib", "bin", "obj", "lib", "pdb",
        "pdf", "mp3", "mp4", "wav", "ogg", "flac", "mov", "avi", "mkv",
        "ttf", "otf", "woff", "woff2", "eot", "fbx", "unity3d", "assetbundle",
    ];
    if BINARY_EXTS.contains(&ext.as_str()) {
        return true;
    }
    if let Some(b) = bytes {
        if b.iter().take(8192).any(|x| *x == 0) {
            return true;
        }
    }
    false
}

fn decode_text_bytes(bytes: &[u8]) -> (String, String, Option<String>) {
    let (body, enc) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        (&bytes[3..], "UTF-8 BOM")
    } else {
        (bytes, "UTF-8")
    };
    match std::str::from_utf8(body) {
        Ok(s) => (s.to_string(), enc.to_string(), None),
        Err(_) => (
            String::from_utf8_lossy(body).to_string(),
            "非 UTF-8（替换显示）".to_string(),
            Some("文件不是 UTF-8 编码，已按替换字符显示；建议使用外部比较工具。".into()),
        ),
    }
}

fn absolute_path(path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&p))
            .unwrap_or(p)
    }
}

/// 纯词法规范化路径（不访问磁盘，兼容已从磁盘删除的路径），消除 `.` / `..` 与重复分隔符。
fn normalized_abs(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn path_key(path: &Path) -> String {
    normalized_abs(path)
        .to_string_lossy()
        .replace(['\\', '/'], "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn is_strictly_within(path_key: &str, root_key: &str) -> bool {
    let root = root_key.trim_end_matches('/');
    let prefix = format!("{root}/");
    path_key.len() > prefix.len() && path_key.starts_with(&prefix)
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_ascii_lowercase()
}

fn attrs_map(e: &BytesStart<'_>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for attr in e.attributes().with_checks(false).flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_lowercase();
        let val = attr
            .unescape_value()
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| String::from_utf8_lossy(&attr.value).into_owned());
        map.insert(key, val);
    }
    map
}

fn text_of(e: &quick_xml::events::BytesText<'_>) -> String {
    e.unescape()
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| String::from_utf8_lossy(e.as_ref()).into_owned())
}

fn parse_info(xml: &str) -> SvnResult<WorkingCopyInfo> {
    let mut reader = Reader::from_str(xml);
    reader.trim_text(true);
    let mut path = String::new();
    let root = String::new();
    let mut url = String::new();
    let mut repo_root = String::new();
    let mut repo_uuid = String::new();
    let mut revision = 0u64;
    let mut wcroot = String::new();
    let mut field = String::new();
    let mut node_kind: Option<String> = None;
    let mut last_changed_rev: Option<u64> = None;
    let mut last_changed_author = String::new();
    let mut last_changed_date = String::new();
    let mut in_commit = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "entry" => {
                        let a = attrs_map(&e);
                        path = a.get("path").cloned().unwrap_or_default();
                        revision = a
                            .get("revision")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        node_kind = a.get("kind").cloned();
                    }
                    "commit" => {
                        let a = attrs_map(&e);
                        in_commit = true;
                        last_changed_rev = a.get("revision").and_then(|v| v.parse().ok());
                    }
                    "author" | "date" if in_commit => field = name,
                    "url" | "root" | "uuid" | "wcroot-abspath" => field = name,
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if local_name(e.name().as_ref()) == "entry" {
                    let a = attrs_map(&e);
                    path = a.get("path").cloned().unwrap_or_default();
                    revision = a
                        .get("revision")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    node_kind = a.get("kind").cloned();
                }
            }
            Ok(Event::Text(t)) => {
                let txt = text_of(&t);
                match field.as_str() {
                    "url" => url.push_str(&txt),
                    "root" => repo_root.push_str(&txt),
                    "uuid" => repo_uuid.push_str(&txt),
                    "wcroot-abspath" => wcroot.push_str(&txt),
                    "author" if in_commit => last_changed_author.push_str(&txt),
                    "date" if in_commit => last_changed_date.push_str(&txt),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "commit" {
                    in_commit = false;
                }
                if name == field {
                    field.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::Parse(e.to_string())),
            _ => {}
        }
    }
    if path.is_empty() && wcroot.is_empty() {
        return Err(SvnError::Parse("没有找到 info entry".into()));
    }
    let root_value = if wcroot.is_empty() { root } else { wcroot };
    Ok(WorkingCopyInfo {
        path,
        root: root_value,
        url,
        repo_root,
        repo_uuid,
        revision,
        node_kind,
        last_changed_rev,
        last_changed_author: if last_changed_author.is_empty() {
            None
        } else {
            Some(last_changed_author)
        },
        last_changed_date: if last_changed_date.is_empty() {
            None
        } else {
            Some(last_changed_date)
        },
    })
}

struct ParsedTreeConflict {
    reason: String,
    action: String,
    operation: String,
    incoming_revision: Option<u64>,
}

/// 从 `svn info --xml` 里解析 `<tree-conflict>`（取第一个）以及 incoming 版本号（side="source-right"）。
fn parse_tree_conflict(xml: &str) -> Option<ParsedTreeConflict> {
    let mut reader = Reader::from_str(xml);
    reader.trim_text(true);
    let mut result: Option<ParsedTreeConflict> = None;
    let mut in_tc = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "tree-conflict" {
                    let a = attrs_map(&e);
                    result = Some(ParsedTreeConflict {
                        reason: a.get("reason").cloned().unwrap_or_default(),
                        action: a.get("action").cloned().unwrap_or_default(),
                        operation: a.get("operation").cloned().unwrap_or_default(),
                        incoming_revision: None,
                    });
                    in_tc = true;
                } else if name == "version" && in_tc {
                    let a = attrs_map(&e);
                    if a.get("side").map(|s| s == "source-right").unwrap_or(false) {
                        if let Some(rev) = a.get("revision").and_then(|v| v.parse::<u64>().ok()) {
                            if let Some(tc) = result.as_mut() {
                                tc.incoming_revision = Some(rev);
                            }
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                if local_name(e.name().as_ref()) == "tree-conflict" {
                    in_tc = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    result
}

fn tree_conflict_reason_cn(reason: &str) -> &'static str {
    match reason {
        "unversioned" => "本地存在同名未受控文件/目录",
        "edited" => "本地已修改该文件",
        "deleted" | "delete" => "本地已删除或标记删除了该文件",
        "missing" => "本地文件缺失",
        "added" => "本地新增了同名文件/目录",
        "replaced" => "本地替换了该文件",
        "obstructed" => "本地路径被其他文件/目录占用",
        "tree-moved-away" | "moved-away" | "moved-away-edit" => "本地移走了该文件/目录",
        "moved-here" => "本地移入了同名文件/目录",
        _ => "本地状态与服务端变更冲突",
    }
}

fn tree_conflict_action_cn(action: &str) -> &'static str {
    match action {
        "add" => "服务端新增了该文件",
        "delete" => "服务端删除了该文件",
        "replace" => "服务端替换了该文件",
        "modified" | "edit" | "edited" => "服务端修改了该文件",
        "moved-away" => "服务端移走了该文件",
        "moved-here" => "服务端移入了该文件",
        _ => "服务端变更了该文件",
    }
}

fn backup_root_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ColaSvn")
        .join("backups")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> SvnResult<()> {
    fs::create_dir_all(dst).map_err(|e| SvnError::Other(format!("创建备份目录失败：{e}")))?;
    let entries =
        fs::read_dir(src).map_err(|e| SvnError::Other(format!("读取目录失败（{}）：{e}", src.display())))?;
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| SvnError::Other(format!("备份文件失败：{e}")))?;
        }
    }
    Ok(())
}

/// 「采用 SVN 版本」解决树冲突前，把本地同名文件/目录备份到 `%LOCALAPPDATA%\ColaSvn\backups`
/// 并从工作区移走（否则 revert/update 会被本地未受控文件挡住）。
fn backup_and_remove_local_path(p: &Path) -> SvnResult<Option<PathBuf>> {
    if !p.exists() && !p.is_symlink() {
        return Ok(None);
    }
    let backup_root = backup_root_dir();
    fs::create_dir_all(&backup_root)
        .map_err(|e| SvnError::Other(format!("创建备份目录失败：{e}")))?;
    let file_name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".into());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let backup = backup_root.join(format!("{stamp}-treeconflict-{file_name}.bak"));
    if p.is_dir() {
        copy_dir_recursive(p, &backup)?;
        fs::remove_dir_all(p)
            .map_err(|e| SvnError::Other(format!("移走本地目录失败：{e}")))?;
    } else {
        fs::copy(p, &backup).map_err(|e| SvnError::Other(format!("备份本地文件失败：{e}")))?;
        fs::remove_file(p).map_err(|e| SvnError::Other(format!("移走本地文件失败：{e}")))?;
    }
    Ok(Some(backup))
}

fn apply_status_tag(
    e: &BytesStart<'_>,
    is_empty: bool,
    current_path: &mut String,
    current: &mut Option<StatusEntry>,
    root_path: &Path,
) -> Option<StatusEntry> {
    let name = local_name(e.name().as_ref());
    match name.as_str() {
        "entry" => {
            let a = attrs_map(e);
            *current_path = a.get("path").cloned().unwrap_or_default();
            let p = absolute_from_root(current_path, root_path);
            let rel = relative_to_root(&p, root_path);
            let (name, dir) = split_rel(&rel, &p);
            *current = Some(StatusEntry {
                path: p.to_string_lossy().to_string(),
                rel_path: rel,
                name,
                dir,
                kind: ChangeKind::Normal,
                props_modified: false,
                conflicted: false,
                tree_conflicted: false,
                revision: None,
            });
            if is_empty {
                return current.take();
            }
        }
        "wc-status" => {
            let a = attrs_map(e);
            if let Some(entry) = current.as_mut() {
                if let Some(item) = a.get("item") {
                    entry.kind = ChangeKind::from_svn_item(item);
                }
                entry.props_modified = a
                    .get("props")
                    .map(|v| v != "none" && v != "normal")
                    .unwrap_or(false);
                entry.conflicted = entry.conflicted || entry.kind == ChangeKind::Conflicted;
                entry.tree_conflicted = a
                    .get("tree-conflicted")
                    .map(|v| v == "true" || v == "1")
                    .unwrap_or(false);
                entry.conflicted = entry.conflicted || entry.tree_conflicted;
                entry.revision = a.get("revision").and_then(|v| v.parse().ok());
            }
        }
        _ => {}
    }
    None
}

fn parse_status(
    xml: &str,
    info: Option<&WorkingCopyInfo>,
    include_ignored: bool,
) -> SvnResult<Vec<StatusEntry>> {
    let mut reader = Reader::from_str(xml);
    reader.trim_text(true);
    let mut result: Vec<StatusEntry> = Vec::new();
    let mut current_path = String::new();
    let mut current: Option<StatusEntry> = None;
    let root = info.map(|i| i.root.clone()).unwrap_or_default();
    let root_path = PathBuf::from(&root);

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if let Some(entry) =
                    apply_status_tag(&e, false, &mut current_path, &mut current, &root_path)
                {
                    if keep_status_entry(&entry, include_ignored) {
                        result.push(entry);
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                if let Some(entry) =
                    apply_status_tag(&e, true, &mut current_path, &mut current, &root_path)
                {
                    if keep_status_entry(&entry, include_ignored) {
                        result.push(entry);
                    }
                }
            }
            Ok(Event::End(e)) => {
                if local_name(e.name().as_ref()) == "entry" {
                    if let Some(mut entry) = current.take() {
                        if entry.conflicted {
                            entry.kind = ChangeKind::Conflicted;
                        }
                        if keep_status_entry(&entry, include_ignored) {
                            result.push(entry);
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::Parse(e.to_string())),
            _ => {}
        }
    }
    result.sort_by(|a, b| a.rel_path.to_lowercase().cmp(&b.rel_path.to_lowercase()));
    Ok(result)
}

fn keep_status_entry(entry: &StatusEntry, include_ignored: bool) -> bool {
    entry.kind.is_change()
        || entry.props_modified
        || entry.tree_conflicted
        || (include_ignored && matches!(entry.kind, ChangeKind::Ignored))
}

// ------------------------- svn:ignore / 全局忽略 辅助 -------------------------

/// SVN 1.15 配置文件模板里的默认全局忽略列表（global-ignores 未配置时生效）。
const DEFAULT_GLOBAL_IGNORES: &str = "*.o *.lo *.la *.al .libs *.so *.so.[0-9]* *.a *.pyc *.pyo __pycache__ *.rej *~ #*# .#* .*.swp .DS_Store [Tt]humbs.db";

/// 把绝对路径拆成（父目录, 子项名称）；根目录 / 盘符无法忽略，直接报错。
fn split_parent_and_name(abs: &Path) -> SvnResult<(PathBuf, String)> {
    let name = abs
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return Err(SvnError::Other(format!(
            "无法确定文件名（不能对根目录操作 svn:ignore）：{}",
            abs.display()
        )));
    }
    let Some(parent) = abs.parent().map(|p| p.to_path_buf()) else {
        return Err(SvnError::Other(format!(
            "无法确定父目录：{}",
            abs.display()
        )));
    };
    if parent.as_os_str().is_empty() || parent.parent().is_none() {
        return Err(SvnError::Other(format!(
            "不能在工作副本根目录 / 盘符上写入 svn:ignore：{}",
            abs.display()
        )));
    }
    Ok((parent, name))
}

fn ensure_versioned_dir(engine: &SvnCliEngine, dir: &Path, dir_str: &str) -> SvnResult<()> {
    let _ = dir;
    let info = engine.info(dir_str).map_err(|_| {
        SvnError::Other(format!(
            "目录不在 SVN 版本控制中，无法读写 svn:ignore：{dir_str}"
        ))
    })?;
    if info.node_kind.as_deref() == Some("file") {
        return Err(SvnError::Other(format!(
            "目标不是目录，无法读写 svn:ignore：{dir_str}"
        )));
    }
    Ok(())
}

/// 把 svn:ignore 属性值按行拆成规则列表（去掉空行与 CR）。
fn split_ignore_lines(value: &str) -> Vec<String> {
    value
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .filter(|l| !l.trim().is_empty())
        .collect()
}

/// 解析 `svn propget svn:ignore --xml` 的输出：返回 svn:ignore 的原始文本值（属性不存在时返回 None）。
fn parse_svn_ignore_property_xml(xml: &str) -> SvnResult<Option<String>> {
    let mut reader = Reader::from_str(xml);
    reader.trim_text(false);
    let mut in_prop = false;
    let mut found = false;
    let mut value = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if local_name(e.name().as_ref()) == "property" {
                    let a = attrs_map(&e);
                    if a.get("name").map(|n| n == "svn:ignore").unwrap_or(false) {
                        in_prop = true;
                        found = true;
                        value.clear();
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                if local_name(e.name().as_ref()) == "property" {
                    let a = attrs_map(&e);
                    if a.get("name").map(|n| n == "svn:ignore").unwrap_or(false) {
                        found = true;
                        value.clear();
                    }
                }
            }
            Ok(Event::Text(t)) if in_prop => value.push_str(&text_of(&t)),
            Ok(Event::CData(c)) if in_prop => {
                value.push_str(&String::from_utf8_lossy(c.as_ref()));
            }
            Ok(Event::End(e)) => {
                if in_prop && local_name(e.name().as_ref()) == "property" {
                    in_prop = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::Parse(e.to_string())),
            _ => {}
        }
    }
    Ok(if found { Some(value) } else { None })
}

/// SVN 忽略规则使用 shell 风格通配符（`*`、`?`、`[...]`、`[!...]`），Windows 下大小写不敏感。
fn glob_match_ci(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let s: Vec<char> = name.to_lowercase().chars().collect();
    glob_match_rec(&p, 0, &s, 0)
}

fn glob_match_rec(p: &[char], mut pi: usize, s: &[char], si: usize) -> bool {
    while pi < p.len() {
        match p[pi] {
            '*' => {
                while pi < p.len() && p[pi] == '*' {
                    pi += 1;
                }
                if pi == p.len() {
                    return true;
                }
                for k in si..=s.len() {
                    if glob_match_rec(p, pi, s, k) {
                        return true;
                    }
                }
                return false;
            }
            '?' => {
                if si >= s.len() {
                    return false;
                }
                return glob_match_rec(p, pi + 1, s, si + 1);
            }
            '[' => {
                if si >= s.len() {
                    return false;
                }
                if let Some((matched, next_pi)) = match_char_class(p, pi, s[si]) {
                    if !matched {
                        return false;
                    }
                    return glob_match_rec(p, next_pi, s, si + 1);
                }
                // 没有闭合的 `]`：按字面 `[` 处理
                if s[si] != '[' {
                    return false;
                }
                return glob_match_rec(p, pi + 1, s, si + 1);
            }
            '\\' => {
                if pi + 1 >= p.len() {
                    return si < s.len() && s[si] == '\\';
                }
                if si >= s.len() || s[si] != p[pi + 1] {
                    return false;
                }
                return glob_match_rec(p, pi + 2, s, si + 1);
            }
            c => {
                if si >= s.len() || s[si] != c {
                    return false;
                }
                return glob_match_rec(p, pi + 1, s, si + 1);
            }
        }
    }
    si == s.len()
}

/// 匹配 `[...]` 字符类：返回 (是否命中, `]` 之后的下标)；未闭合时返回 None。
fn match_char_class(p: &[char], open: usize, ch: char) -> Option<(bool, usize)> {
    let mut i = open + 1;
    let mut negate = false;
    if i < p.len() && (p[i] == '!' || p[i] == '^') {
        negate = true;
        i += 1;
    }
    let mut matched = false;
    let mut first = true;
    while i < p.len() {
        if p[i] == ']' && !first {
            return Some((matched != negate, i + 1));
        }
        first = false;
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            if ch >= p[i] && ch <= p[i + 2] {
                matched = true;
            }
            i += 3;
        } else {
            if ch == p[i] {
                matched = true;
            }
            i += 1;
        }
    }
    None
}

fn svn_config_file() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let p = PathBuf::from(appdata).join("Subversion").join("config");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let p = PathBuf::from(home).join(".subversion").join("config");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 返回 (全局忽略规则列表, 来源说明)。优先读取 `%APPDATA%\Subversion\config` 的 `[miscellany] global-ignores`，未配置时用 SVN 默认规则。
fn global_ignore_patterns() -> (Vec<String>, String) {
    let default_pats = || {
        (
            DEFAULT_GLOBAL_IGNORES
                .split_whitespace()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
            "SVN 默认全局忽略规则".to_string(),
        )
    };
    let Some(cfg) = svn_config_file() else {
        return default_pats();
    };
    let Ok(text) = fs::read_to_string(&cfg) else {
        return default_pats();
    };
    let mut in_misc = false;
    let mut collecting = false;
    let mut pats: Vec<String> = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if collecting {
            let is_cont = raw.starts_with([' ', '\t'])
                && !trimmed.is_empty()
                && !trimmed.starts_with('#')
                && !trimmed.contains('=');
            if is_cont {
                let trailing = trimmed.ends_with('\\');
                let body = trimmed.trim_end_matches('\\');
                pats.extend(body.split_whitespace().map(|s| s.to_string()));
                if !trailing {
                    return (pats, format!("配置文件 {}", cfg.display()));
                }
                continue;
            }
            return (pats, format!("配置文件 {}", cfg.display()));
        }
        if trimmed.starts_with('[') {
            in_misc = trimmed.eq_ignore_ascii_case("[miscellany]");
            continue;
        }
        if !in_misc || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim().eq_ignore_ascii_case("global-ignores") {
                let v = v.trim();
                let trailing = v.ends_with('\\');
                let body = v.trim_end_matches('\\');
                pats = body.split_whitespace().map(|s| s.to_string()).collect();
                if trailing {
                    collecting = true;
                    continue;
                }
                return (pats, format!("配置文件 {}", cfg.display()));
            }
        }
    }
    if collecting || !pats.is_empty() {
        return (pats, format!("配置文件 {}", cfg.display()));
    }
    default_pats()
}

fn parse_repo_list(xml: &str) -> SvnResult<Vec<RepoEntry>> {
    let mut reader = Reader::from_str(xml);
    reader.trim_text(true);
    let mut entries: Vec<RepoEntry> = Vec::new();
    let mut current: Option<RepoEntry> = None;
    let mut field = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "entry" => {
                        let a = attrs_map(&e);
                        current = Some(RepoEntry {
                            name: String::new(),
                            kind: a
                                .get("kind")
                                .cloned()
                                .unwrap_or_else(|| "file".to_string()),
                            size: None,
                            revision: None,
                            author: None,
                            date: None,
                        });
                        field.clear();
                    }
                    "name" | "size" | "author" | "date" => field = name,
                    "commit" => {
                        if let Some(entry) = current.as_mut() {
                            entry.revision = attrs_map(&e)
                                .get("revision")
                                .and_then(|v| v.parse().ok());
                        }
                        field.clear();
                    }
                    _ => field.clear(),
                }
            }
            Ok(Event::Empty(e)) => {
                if local_name(e.name().as_ref()) == "entry" {
                    let a = attrs_map(&e);
                    entries.push(RepoEntry {
                        name: String::new(),
                        kind: a
                            .get("kind")
                            .cloned()
                            .unwrap_or_else(|| "file".to_string()),
                        size: None,
                        revision: None,
                        author: None,
                        date: None,
                    });
                }
            }
            Ok(Event::Text(t)) => {
                let txt = text_of(&t);
                if let Some(entry) = current.as_mut() {
                    match field.as_str() {
                        "name" => entry.name.push_str(&txt),
                        "size" => entry.size = txt.trim().parse().ok(),
                        "author" => {
                            let a = entry.author.get_or_insert_with(String::new);
                            a.push_str(&txt);
                        }
                        "date" => {
                            let d = entry.date.get_or_insert_with(String::new);
                            d.push_str(&txt);
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "entry" {
                    if let Some(entry) = current.take() {
                        if !entry.name.is_empty() {
                            entries.push(entry);
                        }
                    }
                    field.clear();
                } else if matches!(name.as_str(), "name" | "size" | "author" | "date" | "commit") {
                    field.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::Parse(e.to_string())),
            _ => {}
        }
    }
    entries.sort_by(|a, b| {
        let a_dir = a.kind == "dir";
        let b_dir = b.kind == "dir";
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

fn absolute_from_root(raw: &str, root: &Path) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        root.join(p)
    }
}

fn relative_to_root(abs: &Path, root: &Path) -> String {
    let rel = abs.strip_prefix(root).unwrap_or(abs);
    rel.to_string_lossy().replace('\\', "/")
}

fn split_rel(rel: &str, abs: &Path) -> (String, String) {
    if let Some((dir, name)) = rel.rsplit_once('/') {
        (name.to_string(), dir.to_string())
    } else {
        let name = abs
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| rel.to_string());
        (name, String::from("."))
    }
}

fn parse_committed_revision(output: &str) -> Option<u64> {
    for line in output.lines() {
        let lower = line.to_lowercase();
        for marker in ["committed revision ", "提交后的修订版 "] {
            if let Some(pos) = lower.find(marker) {
                let rest = &line[pos + marker.len()..];
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(v) = digits.parse::<u64>() {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn read_log_entries<R, F>(reader: R, cancel: &AtomicBool, mut on_entry: F) -> SvnResult<()>
where
    R: BufRead,
    F: FnMut(LogEntry),
{
    let mut xml = Reader::from_reader(reader);
    xml.trim_text(false);
    let mut buf = Vec::new();
    let mut in_entry = false;
    let mut revision = 0u64;
    let mut author = String::new();
    let mut date = String::new();
    let mut message = String::new();
    let mut paths: Vec<ChangedPath> = Vec::new();
    let mut path_text = String::new();
    let mut capture: Option<&'static str> = None;

    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(SvnError::Cancelled);
        }
        buf.clear();
        match xml.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "logentry" => {
                        in_entry = true;
                        let a = attrs_map(&e);
                        revision = a
                            .get("revision")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        author.clear();
                        date.clear();
                        message.clear();
                        paths.clear();
                        path_text.clear();
                    }
                    "author" => capture = Some("author"),
                    "date" => capture = Some("date"),
                    "msg" => capture = Some("msg"),
                    "path" if in_entry => {
                        let a = attrs_map(&e);
                        paths.push(ChangedPath {
                            action: a.get("action").cloned().unwrap_or_default(),
                            kind: a.get("kind").cloned(),
                            path: String::new(),
                            copy_from_path: a.get("copyfrom-path").cloned(),
                            copy_from_rev: a.get("copyfrom-rev").and_then(|v| v.parse().ok()),
                        });
                        path_text.clear();
                        capture = Some("path");
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(field) = capture {
                    let txt = text_of(&t);
                    match field {
                        "author" => author.push_str(&txt),
                        "date" => date.push_str(&txt),
                        "msg" => message.push_str(&txt),
                        "path" => path_text.push_str(&txt),
                        _ => {}
                    }
                }
            }
            Ok(Event::CData(c)) => {
                if let Some(field) = capture {
                    let txt = String::from_utf8_lossy(c.as_ref()).into_owned();
                    match field {
                        "author" => author.push_str(&txt),
                        "date" => date.push_str(&txt),
                        "msg" => message.push_str(&txt),
                        "path" => path_text.push_str(&txt),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "path" {
                    if let Some(last) = paths.last_mut() {
                        last.path = path_text.trim().to_string();
                    }
                    capture = None;
                }
                if matches!(name.as_str(), "author" | "date" | "msg") {
                    capture = None;
                }
                if name == "logentry" && in_entry {
                    in_entry = false;
                    let copy_from = paths
                        .iter()
                        .rev()
                        .find(|p| p.copy_from_path.is_some() || p.copy_from_rev.is_some());
                    let entry = LogEntry {
                        revision,
                        author: if author.trim().is_empty() {
                            None
                        } else {
                            Some(author.trim().to_string())
                        },
                        date: if date.trim().is_empty() {
                            None
                        } else {
                            Some(date.trim().to_string())
                        },
                        message: message.trim_end().to_string(),
                        path_count: Some(paths.len() as u64),
                        copy_from_path: copy_from.and_then(|p| p.copy_from_path.clone()),
                        copy_from_rev: copy_from.and_then(|p| p.copy_from_rev),
                        paths: std::mem::take(&mut paths),
                    };
                    on_entry(entry);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                if cancel.load(Ordering::SeqCst) {
                    return Err(SvnError::Cancelled);
                }
                return Err(SvnError::Parse(e.to_string()));
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_log_string(xml: &str) -> SvnResult<Vec<LogEntry>> {
    let cancel = AtomicBool::new(false);
    let mut out = Vec::new();
    read_log_entries(Cursor::new(xml.as_bytes()), &cancel, |e| out.push(e))?;
    Ok(out)
}
#[cfg(test)]
mod output_encoding_tests {
    use super::decode_svn_output;

    #[test]
    fn decodes_gbk_plain_svn_output() {
        // "周六" 的 GBK 字节（D6 DC C1 F9）：中文 Windows 下 svn update/info 纯文本输出就是这种编码
        let line = b"Last Changed Date: 2026-12-26 11:46:29 +0800 (\xD6\xDC\xC1\xF9, 26 12\xD4\xC2 2026)";
        let decoded = decode_svn_output(line);
        assert!(decoded.contains("周六"), "decoded: {decoded}");
        assert!(decoded.contains("12月"), "decoded: {decoded}");
    }

    #[test]
    fn keeps_utf8_output_intact() {
        let line = "已删除: F:/gexuan/p4/meishu/UI/图鉴.png".as_bytes();
        assert_eq!(decode_svn_output(line), "已删除: F:/gexuan/p4/meishu/UI/图鉴.png");
    }
}

#[cfg(test)]
mod batch_path_chunk_tests {
    use super::split_paths_for_cmdline;
    use std::path::PathBuf;

    #[test]
    fn splits_long_path_lists_into_bounded_chunks() {
        let paths: Vec<PathBuf> = (0..965)
            .map(|i| PathBuf::from(format!("G:\\gexuan\\p3\\client\\bin\\res\\ui\\activeToken\\huoyuezhanling_{i}.png")))
            .collect();
        let head_len = 48;
        let chunks = split_paths_for_cmdline(head_len, &paths, 12000);
        assert!(chunks.len() > 3, "chunks={}", chunks.len());
        let mut covered = 0usize;
        for c in &chunks {
            let len: usize = head_len + c.iter().map(|&i| paths[i].as_os_str().len() + 3).sum::<usize>();
            assert!(len <= 12000 + head_len + 120, "chunk too long: {len}");
            covered += c.len();
        }
        assert_eq!(covered, paths.len());
        let flat: Vec<usize> = chunks.iter().flatten().copied().collect();
        assert_eq!(flat, (0..965).collect::<Vec<_>>());
    }
}
