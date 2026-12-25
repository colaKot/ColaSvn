use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Conflicted,
    Unversioned,
    Missing,
    Replaced,
    Ignored,
    External,
    Normal,
    Other(String),
}

impl ChangeKind {
    pub fn from_svn_item(item: &str) -> Self {
        match item.trim().to_ascii_lowercase().as_str() {
            "modified" => Self::Modified,
            "added" => Self::Added,
            "deleted" => Self::Deleted,
            "conflicted" => Self::Conflicted,
            "unversioned" => Self::Unversioned,
            "missing" => Self::Missing,
            "replaced" => Self::Replaced,
            "ignored" => Self::Ignored,
            "external" => Self::External,
            "normal" => Self::Normal,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn is_change(&self) -> bool {
        !matches!(self, Self::Normal | Self::Ignored | Self::External)
    }

    pub fn label_cn(&self) -> &'static str {
        match self {
            Self::Modified => "已修改",
            Self::Added => "已新增",
            Self::Deleted => "已删除",
            Self::Conflicted => "冲突",
            Self::Unversioned => "未受控",
            Self::Missing => "缺失",
            Self::Replaced => "已替换",
            Self::Ignored => "已忽略",
            Self::External => "外部",
            Self::Normal => "正常",
            Self::Other(_) => "其他",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkingCopyInfo {
    pub path: String,
    pub root: String,
    pub url: String,
    pub repo_root: String,
    pub repo_uuid: String,
    pub revision: u64,
    /// 节点类型：`file` / `dir`，用于识别单文件日志。
    #[serde(default)]
    pub node_kind: Option<String>,
    /// 该节点最后一次被修改的修订（本机 wc 元数据，无需访问服务器）。
    #[serde(default)]
    pub last_changed_rev: Option<u64>,
    #[serde(default)]
    pub last_changed_author: Option<String>,
    #[serde(default)]
    pub last_changed_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusEntry {
    pub path: String,
    pub rel_path: String,
    pub name: String,
    pub dir: String,
    pub kind: ChangeKind,
    pub props_modified: bool,
    pub conflicted: bool,
    pub tree_conflicted: bool,
    pub revision: Option<u64>,
}

impl StatusEntry {
    pub fn label(&self) -> &'static str {
        self.kind.label_cn()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResult {
    pub revision: Option<u64>,
    pub output: String,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitResult {
    pub revision: Option<u64>,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    pub target: String,
    pub peg_revision: Option<u64>,
    pub start_revision: Option<u64>,
    pub end_revision: Option<u64>,
    pub limit: u32,
    pub stop_on_copy: bool,
    pub include_merged: bool,
    pub include_paths: bool,
}

impl Default for LogQuery {
    fn default() -> Self {
        Self {
            target: String::new(),
            peg_revision: None,
            start_revision: None,
            end_revision: None,
            limit: 30,
            stop_on_copy: true,
            include_merged: false,
            include_paths: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedPath {
    pub action: String,
    pub kind: Option<String>,
    pub path: String,
    pub copy_from_path: Option<String>,
    pub copy_from_rev: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub revision: u64,
    pub author: Option<String>,
    pub date: Option<String>,
    pub message: String,
    #[serde(default)]
    pub paths: Vec<ChangedPath>,
    pub path_count: Option<u64>,
    pub copy_from_path: Option<String>,
    pub copy_from_rev: Option<u64>,
}

impl LogEntry {
    pub fn has_copy_boundary(&self) -> bool {
        self.copy_from_path.is_some() || self.copy_from_rev.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogStreamEvent {
    pub entries: Vec<LogEntry>,
    pub hit_copy_boundary: bool,
    pub done: bool,
    pub stopped: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirAggregate {
    pub dir: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionPaths {
    pub revision: u64,
    pub total: usize,
    pub protected: bool,
    pub directories: Vec<DirAggregate>,
    pub paths: Vec<ChangedPath>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoEntry {
    pub name: String,
    pub kind: String,
    pub size: Option<u64>,
    pub revision: Option<u64>,
    pub author: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertRevisionResult {
    /// 用户选择的目标修订号。
    pub revision: u64,
    /// 是否实际产生了工作副本修改（目标已在所选修订时为 false）。
    pub changed: bool,
    /// 还原后目标范围内遗留的冲突条目数。
    pub conflicts: usize,
    pub output: String,
}

/// 把指定修订（单个或多个，按 `-c` 变更集语义）合并到另一个工作副本的结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRevisionsResult {
    /// 实际参与合并的修订号（升序去重）。
    pub revisions: Vec<u64>,
    /// 合并来源 URL（已把本地路径解析为工作副本 URL）。
    pub source_url: String,
    /// 合并目标本地工作副本路径。
    pub target: String,
    /// 合并后目标范围内遗留的冲突条目数。
    pub conflicts: usize,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SvnPath {
    pub path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum SvnError {
    #[error("找不到 svn.exe，请安装 Subversion 命令行工具或在设置中指定路径")]
    SvnNotFound,
    #[error("不是有效的 SVN 工作副本：{0}")]
    NotWorkingCopy(String),
    #[error("存在未解决的冲突，提交已阻塞：{0}")]
    ConflictsBlockCommit(String),
    #[error("SVN 命令失败：{0}")]
    CommandFailed(String),
    #[error("解析 SVN 输出失败：{0}")]
    Parse(String),
    #[error("任务已取消")]
    Cancelled,
    #[error("其他错误：{0}")]
    Other(String),
}

pub type SvnResult<T> = Result<T, SvnError>;

pub const R1_PATH_PROTECTION_THRESHOLD: usize = 50_000;