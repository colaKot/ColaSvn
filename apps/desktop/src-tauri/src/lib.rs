use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use svn_app::{ShellAction, ShellActionKind};
use svn_core::{
    LogQuery, LogStreamEvent, MergeRevisionsResult, RevertRevisionResult, StatusEntry,
    WorkingCopyInfo,
};
use svn_engine::{discover_svn_candidates, probe_svn_version, resolve_svn_path, SvnCliEngine};
mod tapd;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
#[cfg(windows)]
use std::os::windows::process::CommandExt;

struct AppState {
    svn_path: Mutex<Option<PathBuf>>,
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    log_cache: Arc<Mutex<svn_cache::MemoryLogCache>>,
    startup_action: Mutex<Option<ShellAction>>,
}

impl AppState {
    fn new(startup_action: Option<ShellAction>) -> Self {
        Self {
            svn_path: Mutex::new(load_saved_svn_path()),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            log_cache: Arc::new(Mutex::new(svn_cache::MemoryLogCache::default())),
            startup_action: Mutex::new(startup_action),
        }
    }

    fn peek_startup_action(&self) -> Option<ShellAction> {
        self.startup_action
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    fn set_startup_action(&self, action: Option<ShellAction>) {
        if let Ok(mut guard) = self.startup_action.lock() {
            *guard = action;
        }
    }
}

fn is_task_dialog_action(kind: &ShellActionKind) -> bool {
    matches!(
        kind,
        ShellActionKind::Update
            | ShellActionKind::Commit
            | ShellActionKind::Revert
            | ShellActionKind::ShowLog
            | ShellActionKind::Cleanup
            | ShellActionKind::RepoBrowser
            | ShellActionKind::Diff
            | ShellActionKind::Resolve
            | ShellActionKind::Settings
            | ShellActionKind::Compare
            | ShellActionKind::Merge
    )
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.as_bytes() {
        let b = *byte;
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn svn_path_config_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)?;
    Some(base.join("ColaSvn").join("svn-path.txt"))
}

fn load_saved_svn_path() -> Option<PathBuf> {
    let file = svn_path_config_file()?;
    let text = std::fs::read_to_string(file).ok()?;
    let path = PathBuf::from(text.trim());
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn persist_svn_path(path: Option<&Path>) -> Result<(), String> {
    let Some(file) = svn_path_config_file() else {
        return Ok(());
    };
    match path {
        Some(p) => {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&file, p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
        }
        None => {
            if file.exists() {
                std::fs::remove_file(&file).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    }
}

/* ---------------- 窗口大小持久化（按窗口键保存，逻辑像素） ---------------- */
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedWindowSize {
    w: f64,
    h: f64,
}

fn window_sizes_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)?;
    Some(base.join("ColaSvn").join("window-sizes.json"))
}

fn load_window_sizes() -> HashMap<String, SavedWindowSize> {
    window_sizes_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn persist_window_size(key: &str, w: f64, h: f64) -> Result<(), String> {
    let Some(file) = window_sizes_file() else {
        return Ok(());
    };
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut map = load_window_sizes();
    map.insert(key.to_string(), SavedWindowSize { w, h });
    let text = serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?;
    std::fs::write(&file, text).map_err(|e| e.to_string())
}

/// 取上次保存的窗口大小；没有或尺寸不合法时用默认值。
fn saved_or_default_window_size(key: &str, def_w: f64, def_h: f64, min_w: f64, min_h: f64) -> (f64, f64) {
    match load_window_sizes().get(key) {
        Some(s)
            if s.w.is_finite()
                && s.h.is_finite()
                && s.w >= min_w
                && s.h >= min_h
                && s.w <= 10000.0
                && s.h <= 8000.0 =>
        {
            (s.w, s.h)
        }
        _ => (def_w, def_h),
    }
}

/// 监听窗口尺寸变化，窗口销毁（关闭）时把最后的逻辑尺寸写入配置文件。
fn attach_window_size_memory(window: &tauri::WebviewWindow, key: &str) {
    let key = key.to_string();
    let scale = window.scale_factor().unwrap_or(1.0);
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let last: Arc<Mutex<Option<(f64, f64)>>> = Arc::new(Mutex::new(None));
    let last_in_event = last.clone();
    window.on_window_event(move |event| match event {
        tauri::WindowEvent::Resized(ps) => {
            if ps.width == 0 || ps.height == 0 {
                return;
            }
            let w = ps.width as f64 / scale;
            let h = ps.height as f64 / scale;
            if w >= 200.0 && h >= 150.0 {
                if let Ok(mut guard) = last_in_event.lock() {
                    *guard = Some((w, h));
                }
            }
        }
        tauri::WindowEvent::Destroyed => {
            if let Ok(guard) = last_in_event.lock() {
                if let Some((w, h)) = *guard {
                    let _ = persist_window_size(&key, w, h);
                }
            }
        }
        _ => {}
    });
}

fn detection_from_path(path: Option<PathBuf>) -> SvnDetection {
    match path.filter(|p| p.is_file()) {
        Some(p) => {
            let version = probe_svn_version(&p);
            SvnDetection {
                available: true,
                path: Some(p.to_string_lossy().to_string()),
                version,
            }
        }
        None => SvnDetection {
            available: false,
            path: None,
            version: None,
        },
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusResponse {
    info: WorkingCopyInfo,
    entries: Vec<StatusEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SvnDetection {
    available: bool,
    path: Option<String>,
    version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SvnCandidate {
    path: String,
    version: Option<String>,
    source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LogEventPayload {
    job_id: String,
    phase: String,
    entries: Vec<svn_core::LogEntry>,
    hit_copy_boundary: bool,
    error: Option<String>,
}

fn engine_for(state: &AppState) -> Result<SvnCliEngine, String> {
    {
        let guard = state.svn_path.lock().map_err(|e| e.to_string())?;
        if let Some(p) = guard.as_ref() {
            if p.is_file() {
                return Ok(SvnCliEngine::new(p.clone()));
            }
        }
    }
    let path = resolve_svn_path().ok_or_else(|| {
        "找不到 svn.exe。请确认已安装 Subversion 命令行工具，或在设置中自动查找 / 指定 svn.exe 路径。".to_string()
    })?;
    if let Ok(mut guard) = state.svn_path.lock() {
        *guard = Some(path.clone());
    }
    Ok(SvnCliEngine::new(path))
}

#[tauri::command]
fn detect_svn(state: State<'_, AppState>) -> SvnDetection {
    if let Ok(guard) = state.svn_path.lock() {
        if let Some(p) = guard.as_ref() {
            if p.is_file() {
                return detection_from_path(Some(p.clone()));
            }
        }
    }
    let resolved = resolve_svn_path();
    if let Some(p) = resolved.clone() {
        if let Ok(mut guard) = state.svn_path.lock() {
            *guard = Some(p);
        }
    }
    detection_from_path(resolved)
}

#[tauri::command]
fn set_svn_path(state: State<'_, AppState>, path: Option<String>) -> Result<SvnDetection, String> {
    let mut guard = state.svn_path.lock().map_err(|e| e.to_string())?;
    match path {
        Some(p) if !p.trim().is_empty() => {
            let pb = PathBuf::from(p.trim());
            if !pb.is_file() {
                return Err(format!("找不到 svn.exe：{}", pb.display()));
            }
            if probe_svn_version(&pb).is_none() {
                return Err(format!("该路径不是可用的 svn.exe：{}", pb.display()));
            }
            persist_svn_path(Some(&pb))?;
            *guard = Some(pb.clone());
            Ok(detection_from_path(Some(pb)))
        }
        _ => {
            persist_svn_path(None)?;
            *guard = None;
            drop(guard);
            Ok(detect_svn(state))
        }
    }
}

#[tauri::command]
async fn auto_detect_svn() -> Result<Vec<SvnCandidate>, String> {
    let list = tauri::async_runtime::spawn_blocking(|| discover_svn_candidates(true, 15))
        .await
        .map_err(|e| format!("查找 svn.exe 失败：{e}"))?;
    Ok(list
        .into_iter()
        .map(|c| SvnCandidate {
            path: c.path.to_string_lossy().to_string(),
            version: c.version,
            source: c.source,
        })
        .collect())
}

#[tauri::command]
fn get_initial_language() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    for (i, arg) in args.iter().enumerate() {
        if arg == "--lang" || arg == "-l" {
            if let Some(v) = args.get(i + 1) {
                let v = v.to_ascii_lowercase();
                if v == "en" || v == "zh" {
                    return Some(v);
                }
            }
        } else if let Some(v) = arg.strip_prefix("--lang=") {
            let v = v.to_ascii_lowercase();
            if v == "en" || v == "zh" {
                return Some(v);
            }
        }
    }
    std::env::var("COLASVN_LANG")
        .ok()
        .map(|v| v.to_ascii_lowercase())
        .filter(|v| v == "en" || v == "zh")
}

#[tauri::command]
fn get_startup_action(state: State<'_, AppState>) -> Option<ShellAction> {
    state
        .startup_action
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}

#[tauri::command]
fn close_current_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window.close().map_err(|e| e.to_string())
}

#[tauri::command]
fn notify_working_copy_changed(app: AppHandle, path: String) {
    let _ = app.emit("working-copy-changed", path);
}

#[tauri::command]
async fn svn_info(state: State<'_, AppState>, path: String) -> Result<WorkingCopyInfo, String> {
    let engine = engine_for(&state)?;
    let is_remote = path.contains("://") || path.starts_with("^/");
    tauri::async_runtime::spawn_blocking(move || {
        let mut info = engine.info(&path)?;
        // svn info 收到相对路径（例如 Shell 动作里的 "."）时会返回 path="."，
        // 这里统一还原成本地绝对路径，避免最近列表出现 "." 重复项。
        if !is_remote {
            if let Ok(abs) = std::path::absolute(&path) {
                let mut s = abs.to_string_lossy().to_string();
                while s.len() > 3 && (s.ends_with('\\') || s.ends_with('/')) {
                    s.pop();
                }
                info.path = s;
            }
        }
        Ok::<_, svn_core::SvnError>(info)
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_status(
    state: State<'_, AppState>,
    root: String,
    scope: Option<String>,
    include_ignored: Option<bool>,
) -> Result<StatusResponse, String> {
    let engine = engine_for(&state)?;
    let include_ignored = include_ignored.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let (mut info, entries) = engine.status_for_commit(&root, scope.as_deref(), include_ignored)?;
        if info.revision == 0 {
            if let Some(max_rev) = entries.iter().filter_map(|e| e.revision).max() {
                info.revision = max_rev;
            }
        }
        Ok::<_, svn_core::SvnError>(StatusResponse { info, entries })
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_repo_list(
    state: State<'_, AppState>,
    url: String,
) -> Result<Vec<svn_core::RepoEntry>, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.list_repo(&url))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_update(state: State<'_, AppState>, path: String) -> Result<svn_core::UpdateResult, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.update(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_commit(
    state: State<'_, AppState>,
    root: String,
    paths: Vec<String>,
    message: String,
    scope: Option<String>,
) -> Result<svn_core::CommitResult, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        engine.commit(&root, &paths, &message, scope.as_deref())
    })
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_diff(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.diff(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_compare_data(
    state: State<'_, AppState>,
    path: String,
    kind: Option<String>,
    ignore_whitespace: Option<bool>,
    ignore_case: Option<bool>,
) -> Result<svn_engine::CompareResult, String> {
    let engine = engine_for(&state)?;
    let opts = svn_conflict::CompareOptions {
        ignore_whitespace: ignore_whitespace.unwrap_or(false),
        ignore_case: ignore_case.unwrap_or(false),
    };
    tauri::async_runtime::spawn_blocking(move || engine.compare(&path, kind.as_deref(), &opts))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_conflict_model(
    state: State<'_, AppState>,
    path: String,
) -> Result<svn_engine::ConflictFileModel, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.conflict_model(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_conflict_apply(
    state: State<'_, AppState>,
    path: String,
    resolutions: Vec<svn_conflict::BlockResolutionInput>,
    mark_resolved: Option<bool>,
    binary_choice: Option<String>,
) -> Result<svn_engine::ConflictApplyResult, String> {
    let engine = engine_for(&state)?;
    let mark = mark_resolved.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        engine.apply_conflict(&path, &resolutions, mark, binary_choice.as_deref())
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_add(state: State<'_, AppState>, paths: Vec<String>) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.add(&paths))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_add_force(state: State<'_, AppState>, paths: Vec<String>) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.add_force(&paths))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_ignore_explain(
    state: State<'_, AppState>,
    path: String,
) -> Result<svn_engine::IgnoreInfo, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.explain_ignore(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_ignore_add(
    state: State<'_, AppState>,
    path: String,
) -> Result<svn_engine::IgnoreEdit, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.ignore_path(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_ignore_remove(
    state: State<'_, AppState>,
    path: String,
) -> Result<svn_engine::IgnoreEdit, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.unignore_path(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_ignore_add_patterns(
    state: State<'_, AppState>,
    dir: String,
    patterns: Vec<String>,
) -> Result<svn_engine::IgnoreEdit, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.add_ignore_patterns(&dir, &patterns))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_delete(
    state: State<'_, AppState>,
    root: String,
    paths: Vec<String>,
    scope: Option<String>,
) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.delete(&root, &paths, scope.as_deref()))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_revert(state: State<'_, AppState>, paths: Vec<String>) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.revert(&paths))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_revert_to_revision(
    state: State<'_, AppState>,
    path: String,
    revision: u64,
) -> Result<RevertRevisionResult, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.revert_to_revision(&path, revision))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_merge_revisions(
    state: State<'_, AppState>,
    source: String,
    target: String,
    revisions: Vec<u64>,
    ignore_ancestry: Option<bool>,
    ignore_externals: Option<bool>,
) -> Result<MergeRevisionsResult, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        engine.merge_revisions(
            &source,
            &target,
            &revisions,
            ignore_ancestry.unwrap_or(false),
            ignore_externals.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_cleanup(state: State<'_, AppState>, root: String) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.cleanup(&root))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_resolve(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.resolve(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_resolve_conflict(
    state: State<'_, AppState>,
    path: String,
    choice: String,
) -> Result<svn_engine::ConflictResolveResult, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.resolve_conflict(&path, &choice))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_tree_conflict_info(
    state: State<'_, AppState>,
    path: String,
) -> Result<svn_engine::TreeConflictInfo, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.tree_conflict_info(&path))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_resolve_tree_conflict(
    state: State<'_, AppState>,
    path: String,
    choice: String,
) -> Result<svn_engine::ConflictResolveResult, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.resolve_tree_conflict(&path, &choice))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_checkout(
    state: State<'_, AppState>,
    url: String,
    dest: String,
    revision: Option<String>,
    depth: Option<String>,
    ignore_externals: Option<bool>,
) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        engine.checkout(
            &url,
            &dest,
            revision.as_deref(),
            depth.as_deref(),
            ignore_externals.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn svn_switch(
    state: State<'_, AppState>,
    path: String,
    url: String,
    revision: Option<String>,
    depth: Option<String>,
    ignore_externals: Option<bool>,
    ignore_ancestry: Option<bool>,
) -> Result<String, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        engine.switch(
            &path,
            &url,
            revision.as_deref(),
            depth.as_deref(),
            ignore_externals.unwrap_or(false),
            ignore_ancestry.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn log_start(
    app: AppHandle,
    state: State<'_, AppState>,
    query: LogQuery,
) -> Result<String, String> {
    let engine = engine_for(&state)?;
    let job_id = uuid::Uuid::new_v4().to_string();
    let cache_key = svn_cache::MemoryLogCache::bucket_key(&query, "local");

    // 1) 精确查询分桶命中：先回列表，不重复打仓库
    let cached = state
        .log_cache
        .lock()
        .ok()
        .and_then(|c| c.get(&cache_key).map(|v| v.to_vec()));
    if let Some(entries) = cached {
        let _ = app.emit(
            "log-event",
            LogEventPayload {
                job_id: job_id.clone(),
                phase: "waiting".into(),
                entries: Vec::new(),
                hit_copy_boundary: false,
                error: None,
            },
        );
        let hit = entries.last().map(|e| e.has_copy_boundary()).unwrap_or(false);
        for chunk in entries.chunks(8) {
            let _ = app.emit(
                "log-event",
                LogEventPayload {
                    job_id: job_id.clone(),
                    phase: "batch".into(),
                    entries: chunk.to_vec(),
                    hit_copy_boundary: chunk.last().map(|e| e.has_copy_boundary()).unwrap_or(false),
                    error: None,
                },
            );
        }
        let _ = app.emit(
            "log-event",
            LogEventPayload {
                job_id: job_id.clone(),
                phase: "done".into(),
                entries: Vec::new(),
                hit_copy_boundary: hit,
                error: None,
            },
        );
        return Ok(job_id);
    }

    // 2) 未命中：启动可取消的后台流式任务
    let cancel = Arc::new(AtomicBool::new(false));
    let jobs_map = state.jobs.clone();
    {
        let mut jobs = jobs_map.lock().map_err(|e| e.to_string())?;
        jobs.insert(job_id.clone(), cancel.clone());
    }
    let _ = app.emit(
        "log-event",
        LogEventPayload {
            job_id: job_id.clone(),
            phase: "waiting".into(),
            entries: Vec::new(),
            hit_copy_boundary: false,
            error: None,
        },
    );
    let app2 = app.clone();
    let job_id2 = job_id.clone();
    let cancel2 = cancel.clone();
    let log_cache = state.log_cache.clone();
    let finished = Arc::new(AtomicBool::new(false));
    // 本地目录首次查询时，并行预取最近 2 条，避免历史里的巨型修订（如 r5）阻塞首屏。
    let is_local_dir = !query.target.contains("://")
        && !query.target.starts_with("^/")
        && Path::new(&query.target).is_dir();
    let probe_query = if is_local_dir
        && query.start_revision.is_none()
        && query.end_revision.is_none()
        && query.limit > 2
        && !query.include_paths
    {
        let mut q = query.clone();
        q.limit = 2;
        Some(q)
    } else {
        None
    };
    let probe_engine = engine.clone();
    let probe_app = app.clone();
    let probe_job = job_id.clone();
    let probe_cancel = cancel.clone();
    let probe_finished = finished.clone();
    thread::spawn(move || {
        let mut collected: Vec<svn_core::LogEntry> = Vec::new();
        let finished_flag = finished.clone();
        let mut emit = |ev: LogStreamEvent| {
            if ev.error.is_some() || ev.stopped || ev.done {
                finished_flag.store(true, Ordering::SeqCst);
            }
            if !ev.entries.is_empty() {
                collected.extend(ev.entries.iter().cloned());
            }
            let phase = if ev.error.is_some() {
                "error"
            } else if ev.stopped {
                "stopped"
            } else if ev.done {
                "done"
            } else if ev.entries.is_empty() {
                "progress"
            } else {
                "batch"
            };
            let _ = app2.emit(
                "log-event",
                LogEventPayload {
                    job_id: job_id2.clone(),
                    phase: phase.into(),
                    entries: ev.entries,
                    hit_copy_boundary: ev.hit_copy_boundary,
                    error: ev.error,
                },
            );
        };
        let result = engine.stream_log(&query, cancel2.clone(), &mut emit);
        if let Err(err) = result {
            if !cancel2.load(Ordering::SeqCst) {
                let _ = app2.emit(
                    "log-event",
                    LogEventPayload {
                        job_id: job_id2.clone(),
                        phase: "error".into(),
                        entries: Vec::new(),
                        hit_copy_boundary: false,
                        error: Some(err.to_string()),
                    },
                );
            }
        } else if query.start_revision.is_none()
            && query.end_revision.is_none()
            && !collected.is_empty()
        {
            if let Ok(mut cache) = log_cache.lock() {
                cache.put(cache_key, collected);
            }
        }
        if let Ok(mut jobs) = jobs_map.lock() {
            jobs.remove(&job_id2);
        }
    });
    if let Some(pq) = probe_query {
        thread::spawn(move || {
            let mut emit = |ev: LogStreamEvent| {
                if probe_finished.load(Ordering::SeqCst) {
                    return;
                }
                if ev.error.is_some() || ev.stopped || ev.done || ev.entries.is_empty() {
                    return;
                }
                let _ = probe_app.emit(
                    "log-event",
                    LogEventPayload {
                        job_id: probe_job.clone(),
                        phase: "batch".into(),
                        entries: ev.entries,
                        hit_copy_boundary: false,
                        error: None,
                    },
                );
            };
            let _ = probe_engine.stream_log(&pq, probe_cancel, &mut emit);
        });
    }
    Ok(job_id)
}

#[tauri::command]
fn log_cancel(state: State<'_, AppState>, job_id: String) -> bool {
    if let Ok(jobs) = state.jobs.lock() {
        if let Some(flag) = jobs.get(&job_id) {
            flag.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

#[tauri::command]
async fn fetch_revision_paths(
    state: State<'_, AppState>,
    target: String,
    revision: u64,
) -> Result<svn_core::RevisionPaths, String> {
    let engine = engine_for(&state)?;
    tauri::async_runtime::spawn_blocking(move || engine.fetch_revision_paths(&target, revision))
        .await
        .map_err(|e| format!("任务执行失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_revision_paths(
    state: State<'_, AppState>,
    target: String,
    revision: u64,
    format: String,
) -> Result<String, String> {
    let engine = engine_for(&state)?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        engine.fetch_revision_paths(&target, revision)
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
    .map_err(|e| e.to_string())?;
    let dir = std::env::temp_dir().join("colasvn-export");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let is_csv = format.eq_ignore_ascii_case("csv");
    let path = dir.join(format!("r{}-paths.{}", revision, if is_csv { "csv" } else { "txt" }));
    let mut content = String::new();
    if is_csv {
        content.push_str("action,kind,path,copyfrom_rev,copyfrom_path\n");
        for p in &data.paths {
            content.push_str(&format!(
                "{},{},\"{}\",{},\"{}\"\n",
                p.action,
                p.kind.clone().unwrap_or_default(),
                p.path.replace('"', "\"\""),
                p.copy_from_rev.map(|v| v.to_string()).unwrap_or_default(),
                p.copy_from_path.clone().unwrap_or_default().replace('"', "\"\"")
            ));
        }
    } else {
        content.push_str(&format!(
            "Revision r{} — {} paths\n\n",
            data.revision, data.total
        ));
        for p in &data.paths {
            let copy = match (&p.copy_from_path, p.copy_from_rev) {
                (Some(from), Some(rev)) => format!("  (from {from}@{rev})"),
                _ => String::new(),
            };
            content.push_str(&format!("{} {} {}{}\n", p.action, p.kind.clone().unwrap_or_default(), p.path, copy));
        }
    }
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
async fn delete_local_path(root: String, path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root_path = Path::new(&root);
        let target = Path::new(&path);
        if !root_path.is_absolute() || !target.is_absolute() {
            return Err("只能删除工作副本内的绝对路径".to_string());
        }
        if target
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err("路径不能包含 ..".to_string());
        }
        let norm = |p: &Path| {
            p.to_string_lossy()
                .replace(['\\', '/'], "/")
                .trim_end_matches('/')
                .to_ascii_lowercase()
        };
        let root_key = norm(root_path);
        let target_key = norm(target);
        let prefix = format!("{root_key}/");
        if target_key == root_key || !target_key.starts_with(&prefix) {
            return Err("拒绝删除工作副本根目录或工作副本之外的路径".to_string());
        }
        let meta = std::fs::symlink_metadata(target).map_err(|e| e.to_string())?;
        if meta.is_dir() {
            std::fs::remove_dir_all(target).map_err(|e| e.to_string())
        } else {
            std::fs::remove_file(target).map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| format!("任务执行失败：{e}"))?
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let p = std::path::PathBuf::from(&path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("explorer.exe");
        if p.is_dir() {
            cmd.arg(&path);
        } else {
            cmd.arg(format!("/select,{}", path));
        }
        cmd.creation_flags(0x0800_0000);
        cmd.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        Err("open_path is only implemented on Windows".into())
    }
}

#[tauri::command]
fn install_shell_menu() -> Result<ShellMenuStatus, String> {
    shell_menu::install()
}

#[tauri::command]
fn uninstall_shell_menu() -> Result<ShellMenuStatus, String> {
    shell_menu::uninstall()
}

#[tauri::command]
fn shell_menu_status() -> ShellMenuStatus {
    shell_menu::status()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ShellMenuStatus {
    installed: bool,
    exe_path: Option<String>,
    current_exe: Option<String>,
}

#[cfg(windows)]
mod shell_menu {
    use super::ShellMenuStatus;
    use std::path::Path;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;

    const DIR_BASE: &str = r"Software\Classes\Directory\shell\ColaSvn";
    const FILE_BASE: &str = r"Software\Classes\*\shell\ColaSvn";
    const BG_BASE: &str = r"Software\Classes\Directory\Background\shell\ColaSvn";
    const LEGACY_DIR: &str = r"Software\Classes\Directory\shell\RustSVN";
    const LEGACY_FILE: &str = r"Software\Classes\*\shell\RustSVN";
    const LEGACY_BG: &str = r"Software\Classes\Directory\Background\shell\RustSVN";

    // 动态右键菜单 Shell 扩展（ColaSvnShellExt.dll）：按目录是否为 SVN 工作副本决定显示哪些项。
    const SHELL_EXT_GUID: &str = "{9C6D1B6E-3F3B-4B8F-9C34-7A5E2E9A71D4}";
    const SHELL_EXT_CLSID: &str =
        r"Software\Classes\CLSID\{9C6D1B6E-3F3B-4B8F-9C34-7A5E2E9A71D4}";
    const DIR_HANDLER: &str = r"Software\Classes\Directory\shellex\ContextMenuHandlers\ColaSvn";
    const BG_HANDLER: &str =
        r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\ColaSvn";
    const DRIVE_HANDLER: &str = r"Software\Classes\Drive\shellex\ContextMenuHandlers\ColaSvn";

    pub fn status() -> ShellMenuStatus {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let dir_installed = hkcu.open_subkey_with_flags(DIR_BASE, KEY_READ).is_ok();
        let handler_installed = hkcu.open_subkey_with_flags(DIR_HANDLER, KEY_READ).is_ok();
        let installed = dir_installed || handler_installed;
        let exe_path = if installed {
            ["ColaSvnExe", "Icon"]
                .iter()
                .find_map(|name| {
                    hkcu.open_subkey_with_flags(DIR_HANDLER, KEY_READ)
                        .ok()
                        .and_then(|k| k.get_value::<String, _>(*name).ok())
                        .or_else(|| {
                            hkcu.open_subkey_with_flags(DIR_BASE, KEY_READ)
                                .ok()
                                .and_then(|k| k.get_value::<String, _>(*name).ok())
                        })
                })
        } else {
            None
        };
        ShellMenuStatus {
            installed,
            exe_path,
            current_exe: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string()),
        }
    }

    fn register_shell_ext(hkcu: &RegKey, exe: &Path, dll: &Path) -> std::io::Result<()> {
        // 改用动态 Shell 扩展后，清掉文件夹上的静态菜单，避免重复。
        let _ = hkcu.delete_subkey_all(DIR_BASE);
        let _ = hkcu.delete_subkey_all(BG_BASE);

        let (clsid, _) = hkcu.create_subkey(SHELL_EXT_CLSID)?;
        clsid.set_value("", &"ColaSvn Shell Extension")?;
        let (inproc, _) = hkcu.create_subkey(format!(r"{SHELL_EXT_CLSID}\InprocServer32"))?;
        inproc.set_value("", &"mscoree.dll")?;
        inproc.set_value("ThreadingModel", &"Both")?;
        inproc.set_value("Class", &"ColaSvnShellExt.ColaSvnContextMenu")?;
        inproc.set_value(
            "Assembly",
            &"ColaSvnShellExt, Version=1.0.0.0, Culture=neutral, PublicKeyToken=null",
        )?;
        let codebase = format!(
            "file:///{}",
            dll.to_string_lossy().replace('\\', "/")
        );
        inproc.set_value("CodeBase", &codebase)?;
        inproc.set_value("RuntimeVersion", &"v4.0.30319")?;

        let exe_str = exe.to_string_lossy().to_string();
        for handler in [DIR_HANDLER, BG_HANDLER, DRIVE_HANDLER] {
            let (key, _) = hkcu.create_subkey(handler)?;
            key.set_value("", &SHELL_EXT_GUID)?;
            key.set_value("ColaSvnExe", &exe_str)?;
        }
        Ok(())
    }

    fn command_value(exe: &Path, action: &str, arg: &str) -> String {
        format!(
            "\"{}\" --action {} --path \"{}\"",
            exe.display(),
            action,
            arg
        )
    }

    fn write_menu(
        hkcu: &RegKey,
        base: &str,
        exe: &Path,
        verbs: &[(&str, &str, &str)],
    ) -> std::io::Result<()> {
        // 先清掉旧结构，避免历史 SubCommands 键残留导致 Windows 11 子菜单显示“(空)”。
        let _ = hkcu.delete_subkey_all(base);
        let (root, _) = hkcu.create_subkey(base)?;
        let exe_str = exe.to_string_lossy().to_string();
        let icons_dir = exe.parent().map(|p| p.join("icons"));
        // 彩色图标放在 icons/colored，使用独立路径绕开 Windows 图标缓存。
        let action_icons_dir = icons_dir.as_ref().map(|d| {
            for name in ["colored2", "colored"] {
                let candidate = d.join(name);
                if candidate.is_dir() {
                    return candidate;
                }
            }
            d.clone()
        });
        // 根图标直接引用 exe 内嵌的应用图标（与品牌 logo 相同）。
        // 独立 .ico 路径每次右键都要重新解析图标，会出现约 1 秒延迟；
        // exe 图标走资源管理器已有的文件图标缓存，可立即显示。
        let logo_ico_str = exe_str.clone();
        root.set_value("MUIVerb", &"ColaSvn")?;
        root.set_value("Icon", &logo_ico_str)?;
        root.set_value("ColaSvnExe", &exe_str)?;
        // Windows 11 新右键菜单不支持把子命令直接挂在父键的 shell 下；
        // ExtendedSubCommandsKey 需指向 HKCR 相对路径的 submenu 键。
        let hkcr_base = base.trim_start_matches(r"Software\Classes\");
        let submenu_key = format!(r"{base}\submenu");
        root.set_value("ExtendedSubCommandsKey", &format!(r"{hkcr_base}\submenu"))?;
        let sub_shell = format!(r"{submenu_key}\shell");
        for (idx, (name, label, arg)) in verbs.iter().enumerate() {
            // 用数字前缀保证资源管理器按给定顺序展示；动作名仍使用原始 name。
            let key_name = format!("{:02}_{name}", idx + 1);
            let (verb, _) = hkcu.create_subkey(format!(r"{sub_shell}\{key_name}"))?;
            verb.set_value("", label)?;
            verb.set_value("MUIVerb", label)?;
            let icon_key = if *name == "showlog" { "log" } else { *name };
            let action_icon = action_icons_dir
                .as_ref()
                .map(|d| d.join(format!("{icon_key}.ico")))
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| logo_ico_str.clone());
            verb.set_value("Icon", &action_icon)?;
            let (cmd, _) = hkcu.create_subkey(format!(r"{sub_shell}\{key_name}\command"))?;
            cmd.set_value("", &command_value(exe, name, arg))?;
        }
        Ok(())
    }

    pub fn install() -> Result<ShellMenuStatus, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        // 清理旧命名 RustSVN 的菜单，避免和 ColaSvn 菜单重复
        let _ = hkcu.delete_subkey_all(LEGACY_DIR);
        let _ = hkcu.delete_subkey_all(LEGACY_FILE);
        let _ = hkcu.delete_subkey_all(LEGACY_BG);

        let shell_ext = exe.parent().map(|p| p.join("ColaSvnShellExt.dll"));
        let has_shell_ext = shell_ext.as_ref().map(|p| p.is_file()).unwrap_or(false);
        if let Some(dll) = shell_ext.as_ref().filter(|_| has_shell_ext) {
            register_shell_ext(&hkcu, &exe, dll).map_err(|e| e.to_string())?;
        } else {
            write_menu(
                &hkcu,
                DIR_BASE,
                &exe,
                &[
                    ("update", "更新", "%1"),
                    ("commit", "提交…", "%1"),
                    ("revert", "还原…", "%1"),
                    ("showlog", "日志", "%1"),
                    ("switch", "切换分支 / 标签…", "%1"),
                    ("cleanup", "清理工作副本…", "%1"),
                    ("repobrowser", "仓库浏览", "%1"),
                    ("main", "主菜单", "%1"),
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        write_menu(
            &hkcu,
            FILE_BASE,
            &exe,
            &[
                ("update", "更新", "%1"),
                ("commit", "提交…", "%1"),
                ("revert", "还原…", "%1"),
                ("showlog", "日志", "%1"),
                ("repobrowser", "仓库浏览", "%1"),
                ("diff", "与基准比较", "%1"),
                ("resolve", "标记为解决", "%1"),
                ("main", "主菜单", "%1"),
            ],
        )
        .map_err(|e| e.to_string())?;
        if !has_shell_ext {
            write_menu(
                &hkcu,
                BG_BASE,
                &exe,
                &[
                    ("update", "更新", "%V"),
                    ("commit", "提交…", "%V"),
                    ("revert", "还原…", "%V"),
                    ("showlog", "日志", "%V"),
                    ("switch", "切换分支 / 标签…", "%V"),
                    ("cleanup", "清理工作副本…", "%V"),
                    ("repobrowser", "仓库浏览", "%V"),
                    ("main", "主菜单", "%V"),
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(status())
    }

    pub fn uninstall() -> Result<ShellMenuStatus, String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu.delete_subkey_all(DIR_BASE);
        let _ = hkcu.delete_subkey_all(FILE_BASE);
        let _ = hkcu.delete_subkey_all(BG_BASE);
        let _ = hkcu.delete_subkey_all(LEGACY_DIR);
        let _ = hkcu.delete_subkey_all(LEGACY_FILE);
        let _ = hkcu.delete_subkey_all(LEGACY_BG);
        let _ = hkcu.delete_subkey_all(DIR_HANDLER);
        let _ = hkcu.delete_subkey_all(BG_HANDLER);
        let _ = hkcu.delete_subkey_all(DRIVE_HANDLER);
        let _ = hkcu.delete_subkey_all(SHELL_EXT_CLSID);
        Ok(status())
    }
}

#[cfg(not(windows))]
mod shell_menu {
    use super::ShellMenuStatus;

    pub fn status() -> ShellMenuStatus {
        ShellMenuStatus {
            installed: false,
            exe_path: None,
            current_exe: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string()),
        }
    }

    pub fn install() -> Result<ShellMenuStatus, String> {
        Err("资源管理器右键菜单仅支持 Windows".into())
    }

    pub fn uninstall() -> Result<ShellMenuStatus, String> {
        Ok(status())
    }
}

fn ensure_main_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(window) = app.get_webview_window("main") {
        return Ok(window);
    }
    let (size_w, size_h) = saved_or_default_window_size("main", 1440.0, 900.0, 1080.0, 680.0);
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("ColaSvn")
        .inner_size(size_w, size_h)
        .min_inner_size(1080.0, 680.0)
        .resizable(true)
        .center()
        .build()
        .map_err(|e| e.to_string())?;
    attach_window_size_memory(&window, "main");
    Ok(window)
}

fn focus_main_window(app: &AppHandle) {
    if let Ok(window) = ensure_main_window(app) {
        raise_task_window(&window);
    }
}

fn dispatch_shell_action(app: &AppHandle, action: ShellAction) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit("shell-action", action);
    } else {
        app.state::<AppState>().set_startup_action(Some(action));
        focus_main_window(app);
    }
}

fn open_settings_window(app: &AppHandle) {
    let action = ShellAction {
        action: ShellActionKind::Settings,
        path: String::new(),
    };
    if let Err(err) = open_task_window(app, &action) {
        eprintln!("无法打开设置窗口：{err}");
    }
}

#[cfg(windows)]
mod win_foreground {
    use std::ffi::c_void;

    type Hwnd = *mut c_void;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const HWND_TOPMOST: isize = -1;
    const HWND_NOTOPMOST: isize = -2;

    #[link(name = "user32")]
    extern "system" {
        fn ShowWindow(hwnd: Hwnd, cmd_show: i32) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn SetActiveWindow(hwnd: Hwnd) -> Hwnd;
        fn SetFocus(hwnd: Hwnd) -> Hwnd;
        fn BringWindowToTop(hwnd: Hwnd) -> i32;
        fn SetWindowPos(
            hwnd: Hwnd,
            insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, process_id: *mut u32) -> u32;
        fn AttachThreadInput(attach: u32, attach_to: u32, do_attach: i32) -> i32;
        fn GetCurrentThreadId() -> u32;
    }

    /// 强制把窗口提到最前台：恢复最小化、临时置顶再取消、必要时附加前台线程输入。
    pub fn force_foreground(hwnd: *mut c_void) {
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            // 先临时置顶，确保窗口在 Z 序最上层，再附加前台线程输入并激活。
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            BringWindowToTop(hwnd);
            let foreground = GetForegroundWindow();
            let foreground_thread = if foreground.is_null() {
                0
            } else {
                GetWindowThreadProcessId(foreground, std::ptr::null_mut())
            };
            let current_thread = GetCurrentThreadId();
            let attached = foreground_thread != 0
                && foreground_thread != current_thread
                && AttachThreadInput(current_thread, foreground_thread, 1) != 0;
            SetActiveWindow(hwnd);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            if attached {
                AttachThreadInput(current_thread, foreground_thread, 0);
            }
        }
    }
}

fn raise_task_window(window: &tauri::WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        win_foreground::force_foreground(hwnd.0 as *mut std::ffi::c_void);
    }
}

/// 窗口刚创建时 Windows 可能还没完成显示，补几次聚焦确保它真的来到最前台。
fn raise_task_window_deferred(app: &AppHandle, label: &str) {
    let app_handle = app.clone();
    let label = label.to_string();
    std::thread::spawn(move || {
        for delay in [60u64, 140, 280, 520] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            let app_inner = app_handle.clone();
            let label_inner = label.clone();
            let _ = app_handle.run_on_main_thread(move || {
                if let Some(window) = app_inner.get_webview_window(&label_inner) {
                    raise_task_window(&window);
                }
            });
        }
    });
}

/// 在独立的小窗口中执行右键动作，不唤起主窗口（只有显式「主菜单」才打开主窗口）。
fn open_task_window(app: &AppHandle, action: &ShellAction) -> Result<(), String> {
    let (key, title_zh, width, height, min_width, min_height) = match action.action {
        ShellActionKind::Update => ("update", "更新", 840.0, 660.0, 660.0, 520.0),
        ShellActionKind::Commit => ("commit", "提交", 1060.0, 720.0, 860.0, 560.0),
        ShellActionKind::Revert => ("revert", "还原", 780.0, 560.0, 620.0, 440.0),
        ShellActionKind::ShowLog => ("log", "日志", 1220.0, 780.0, 900.0, 560.0),
        ShellActionKind::Cleanup => ("cleanup", "清理工作副本", 780.0, 520.0, 640.0, 400.0),
        ShellActionKind::RepoBrowser => ("repobrowser", "仓库浏览", 1160.0, 760.0, 900.0, 560.0),
        ShellActionKind::Diff => ("diff", "差异", 1080.0, 720.0, 860.0, 520.0),
        ShellActionKind::Resolve => ("resolve", "标记为解决", 700.0, 470.0, 560.0, 360.0),
        ShellActionKind::Compare => ("compare", "比较", 1320.0, 820.0, 980.0, 620.0),
        ShellActionKind::Merge => ("merge", "解决冲突", 1320.0, 820.0, 1000.0, 640.0),
        ShellActionKind::Settings => ("settings", "设置", 820.0, 680.0, 660.0, 520.0),
        _ => return Err("不是独立动作窗口".into()),
    };
    let config_only = matches!(action.action, ShellActionKind::Settings);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let label = if matches!(action.action, ShellActionKind::Compare | ShellActionKind::Merge) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        action.path.replace('\\', "/").to_lowercase().hash(&mut hasher);
        format!("task-{key}-{:x}", hasher.finish())
    } else if config_only {
        "task-settings".to_string()
    } else {
        format!("task-{key}-{millis}-{}", std::process::id())
    };
    if let Some(existing) = app.get_webview_window(&label) {
        raise_task_window(&existing);
        raise_task_window_deferred(app, &label);
        return Ok(());
    }
    let url = format!("index.html?task={key}&path={}", url_encode(&action.path));
    let title = if action.action == ShellActionKind::Settings || action.path.is_empty() {
        format!("{} - ColaSvn", title_zh)
    } else {
        format!("{} - {} - ColaSvn", action.path, title_zh)
    };
    let (width, height) = saved_or_default_window_size(key, width, height, min_width, min_height);
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(min_width, min_height)
        .resizable(true)
        .center()
        .focused(true)
        .build()
        .map_err(|e| e.to_string())?;
    attach_window_size_memory(&window, key);
    raise_task_window(&window);
    raise_task_window_deferred(app, &label);
    Ok(())
}

/// 通过再次启动自身并携带 CLI 参数，走单实例转发到主线程创建独立窗口。
/// 直接在 Tauri command 中创建 WebView2 窗口时，新窗口在部分 WebView2 版本会停在 about:blank。
fn spawn_task_window(action: &str, path: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("获取程序路径失败：{e}"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--action").arg(action).arg("--path").arg(path);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("打开窗口失败：{e}"))
}

#[tauri::command]
fn open_compare_window(_app: AppHandle, path: String) -> Result<(), String> {
    spawn_task_window("compare", &path)
}

#[tauri::command]
fn open_merge_window(_app: AppHandle, path: String) -> Result<(), String> {
    spawn_task_window("merge", &path)
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "tray-show", "显示 ColaSvn", true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "tray-settings", "设置…", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &settings_item, &separator, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("colasvn-tray")
        .tooltip("ColaSvn")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray-show" => focus_main_window(app),
            "tray-settings" => open_settings_window(app),
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                focus_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let tray = builder.build(app)?;
    // 保持托盘图标句柄存活，避免 setup 返回后被析构移除。
    app.manage(tray);
    Ok(())
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--install-shell-menu") {
        let code = if shell_menu::install().is_ok() { 0 } else { 1 };
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--uninstall-shell-menu") {
        let code = if shell_menu::uninstall().is_ok() { 0 } else { 1 };
        std::process::exit(code);
    }
    let startup_action = ShellAction::parse(std::env::args());
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(action) = ShellAction::parse(argv) {
                if is_task_dialog_action(&action.action) {
                    if let Err(err) = open_task_window(app, &action) {
                        eprintln!("无法打开操作窗口：{err}");
                    }
                    return;
                }
                dispatch_shell_action(app, action);
            } else {
                focus_main_window(app);
            }
        }))
        .manage(AppState::new(startup_action))
        .setup(|app| {
            setup_tray(app)?;
            let startup = app.state::<AppState>().peek_startup_action();
            match startup {
                Some(action) if is_task_dialog_action(&action.action) => {
                    app.state::<AppState>().set_startup_action(None);
                    if let Err(err) = open_task_window(app.handle(), &action) {
                        eprintln!("无法打开操作窗口：{err}");
                        app.state::<AppState>().set_startup_action(Some(action));
                        focus_main_window(app.handle());
                    }
                }
                _ => focus_main_window(app.handle()),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            detect_svn,
            set_svn_path,
            auto_detect_svn,
            get_initial_language,
            get_startup_action,
            close_current_window,
            notify_working_copy_changed,
            svn_info,
            svn_status,
            svn_repo_list,
            svn_update,
            svn_commit,
            svn_diff,
            svn_compare_data,
            svn_conflict_model,
            svn_conflict_apply,
            open_compare_window,
            open_merge_window,
            svn_add,
            svn_add_force,
            svn_ignore_explain,
            svn_ignore_add,
            svn_ignore_remove,
            svn_ignore_add_patterns,
            svn_delete,
            svn_revert,
            svn_revert_to_revision,
            svn_merge_revisions,
            svn_cleanup,
            svn_resolve,
            svn_resolve_conflict,
            svn_tree_conflict_info,
            svn_resolve_tree_conflict,
            svn_checkout,
            svn_switch,
            log_start,
            log_cancel,
            fetch_revision_paths,
            export_revision_paths,
            delete_local_path,
            open_path,
            install_shell_menu,
            uninstall_shell_menu,
            shell_menu_status,
            tapd::tapd_get_config,
            tapd::tapd_save_config,
            tapd::tapd_verify_token,
            tapd::tapd_list_projects,
            tapd::tapd_my_items,
            tapd::tapd_search_items,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ColaSvn");
}