//! TAPD（https://www.tapd.cn）个人访问令牌集成：配置存取 + 需求 / 缺陷查询。
//!
//! 免费版实测可用的接口：
//! - `GET /quickstart/testauth`                         校验令牌
//! - `GET /workspaces/user_participant_projects`        我参与的项目
//! - `GET /user_oauth/get_user_todo_story`              我的待办需求（用户态，个人令牌可调）
//! - `GET /stories`、`GET /bugs`                        需求 / 缺陷查询（免费版没有「任务」应用）

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

const API_BASE: &str = "https://api.tapd.cn";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TapdConfig {
    pub token: String,
    pub workspace_id: String,
    pub workspace_name: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TapdProject {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TapdItem {
    /// "story" | "bug"
    pub kind: String,
    pub id: String,
    pub title: String,
    pub status: String,
    pub owner: String,
    pub iteration_id: String,
}

fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)?;
    Some(base.join("ColaSvn").join("tapd.json"))
}

pub fn load_tapd_config() -> TapdConfig {
    config_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<TapdConfig>(&t).ok())
        .unwrap_or_default()
}

fn persist_tapd_config(cfg: &TapdConfig) -> Result<(), String> {
    let Some(file) = config_file() else {
        return Err("找不到本机配置目录".to_string());
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&file, text).map_err(|e| format!("保存 TAPD 配置失败：{e}"))
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .connect_timeout(Duration::from_secs(10))
        .user_agent("ColaSvn TAPD Integration")
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{e}"))
}

fn enc(input: &str) -> String {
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

/// 调 TAPD GET 接口，校验 `status == 1` 并返回 `data`。
async fn tapd_get(
    client: &reqwest::Client,
    token: &str,
    path_and_query: &str,
) -> Result<serde_json::Value, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("尚未配置 TAPD 个人访问令牌，请先到「设置 → TAPD 集成」里填写。".to_string());
    }
    let url = format!("{API_BASE}{path_and_query}");
    let resp = client
        .get(&url)
        .bearer_auth(token)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("请求 TAPD 失败：{e}"))?;
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取 TAPD 响应失败：{e}"))?;
    let trimmed = text.trim_start();
    if trimmed.starts_with('<') {
        return Err("TAPD 返回了登录页面而不是接口数据，请检查个人访问令牌是否有效。".to_string());
    }
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        let preview: String = trimmed.chars().take(120).collect();
        format!("解析 TAPD 响应失败：{e}（{preview}）")
    })?;
    if value.get("status").and_then(|s| s.as_i64()) != Some(1) {
        let info = value
            .get("info")
            .and_then(|v| v.as_str())
            .unwrap_or("未知错误");
        return Err(format!("TAPD 接口返回错误：{info}"));
    }
    Ok(value.get("data").cloned().unwrap_or(serde_json::Value::Null))
}

fn as_str(obj: &serde_json::Value, key: &str) -> String {
    match obj.get(key) {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn status_of(obj: &serde_json::Value) -> String {
    let human = as_str(obj, "v_status");
    if !human.is_empty() {
        human
    } else {
        as_str(obj, "status")
    }
}

fn push_items(data: &serde_json::Value, kind: &str, out: &mut Vec<TapdItem>) {
    let Some(rows) = data.as_array() else {
        return;
    };
    for row in rows {
        let obj = if kind == "bug" {
            row.get("Bug")
        } else {
            row.get("Story")
        };
        let Some(obj) = obj else { continue };
        let id = as_str(obj, "id");
        if id.is_empty() {
            continue;
        }
        let title = if kind == "bug" {
            as_str(obj, "title")
        } else {
            as_str(obj, "name")
        };
        let owner = if kind == "bug" {
            as_str(obj, "current_owner")
        } else {
            as_str(obj, "owner")
        };
        out.push(TapdItem {
            kind: kind.to_string(),
            id,
            title,
            status: status_of(obj),
            owner,
            iteration_id: as_str(obj, "iteration_id"),
        });
    }
}

fn is_id_query(keyword: &str) -> bool {
    !keyword.is_empty() && keyword.chars().all(|c| c.is_ascii_digit())
}

#[tauri::command]
pub fn tapd_get_config() -> TapdConfig {
    load_tapd_config()
}

#[tauri::command]
pub fn tapd_save_config(config: TapdConfig) -> Result<TapdConfig, String> {
    let cleaned = TapdConfig {
        token: config.token.trim().to_string(),
        workspace_id: config.workspace_id.trim().to_string(),
        workspace_name: config.workspace_name.trim().to_string(),
        username: config.username.trim().to_string(),
    };
    persist_tapd_config(&cleaned)?;
    Ok(cleaned)
}

/// 校验令牌是否有效，并返回 TAPD 给出的账号标识。
#[tauri::command]
pub async fn tapd_verify_token(token: String) -> Result<String, String> {
    let client = http_client()?;
    let data = tapd_get(&client, &token, "/quickstart/testauth").await?;
    Ok(as_str(&data, "api_user"))
}

/// 获取当前令牌用户参与的项目列表。
#[tauri::command]
pub async fn tapd_list_projects(token: String) -> Result<Vec<TapdProject>, String> {
    let client = http_client()?;
    let data = tapd_get(&client, &token, "/workspaces/user_participant_projects").await?;
    let mut out = Vec::new();
    if let Some(rows) = data.as_array() {
        for row in rows {
            let Some(ws) = row.get("Workspace") else {
                continue;
            };
            let id = as_str(ws, "id");
            if id.is_empty() {
                continue;
            }
            out.push(TapdProject {
                id,
                name: as_str(ws, "name"),
            });
        }
    }
    Ok(out)
}

/// 我的待办：待办需求（用户态接口，失败时退回「我负责的需求」）+ 我处理的缺陷。
#[tauri::command]
pub async fn tapd_my_items(workspace_id: String, username: String) -> Result<Vec<TapdItem>, String> {
    let cfg = load_tapd_config();
    let ws = workspace_id.trim();
    if ws.is_empty() {
        return Err("尚未选择 TAPD 项目，请先到「设置 → TAPD 集成」里选择项目。".to_string());
    }
    if cfg.token.trim().is_empty() {
        return Err("尚未配置 TAPD 个人访问令牌，请先到「设置 → TAPD 集成」里填写。".to_string());
    }
    let client = http_client()?;
    let me = username.trim();
    let mut items = Vec::new();

    let todo_path = format!(
        "/user_oauth/get_user_todo_story?workspace_id={}&limit=100&with_v_status=1&fields=id,name,status,v_status,owner,iteration_id",
        enc(ws)
    );
    match tapd_get(&client, &cfg.token, &todo_path).await {
        Ok(data) => push_items(&data, "story", &mut items),
        Err(_) if !me.is_empty() => {
            // 待办接口不可用时退回「我负责的未完成需求」
            let fallback = format!(
                "/stories?workspace_id={}&owner={}&with_v_status=1&order=modified%20desc&limit=100&fields=id,name,status,v_status,owner,iteration_id",
                enc(ws),
                enc(me)
            );
            let data = tapd_get(&client, &cfg.token, &fallback).await?;
            push_items(&data, "story", &mut items);
        }
        Err(e) => return Err(e),
    }

    resolve_story_statuses(&client, &cfg.token, ws, &mut items).await;

    if !me.is_empty() {
        let bug_path = format!(
            "/bugs?workspace_id={}&current_owner={}&with_v_status=1&order=modified%20desc&limit=100&fields=id,title,status,v_status,current_owner",
            enc(ws),
            enc(me)
        );
        if let Ok(data) = tapd_get(&client, &cfg.token, &bug_path).await {
            push_items(&data, "bug", &mut items);
        }
    }
    Ok(items)
}

/// 搜索需求 / 缺陷：keyword 为空时列出「我负责的」，为纯数字时按 ID 精确查，其余按标题模糊查。
#[tauri::command]
pub async fn tapd_search_items(
    workspace_id: String,
    username: String,
    kind: String,
    keyword: String,
) -> Result<Vec<TapdItem>, String> {
    let cfg = load_tapd_config();
    let ws = workspace_id.trim();
    if ws.is_empty() {
        return Err("尚未选择 TAPD 项目，请先到「设置 → TAPD 集成」里选择项目。".to_string());
    }
    let client = http_client()?;
    let me = username.trim();
    let kw = keyword.trim();
    let is_bug = kind == "bug";

    let mut path = if is_bug {
        format!(
            "/bugs?workspace_id={}&with_v_status=1&order=modified%20desc&limit=50&fields=id,title,status,v_status,current_owner",
            enc(ws)
        )
    } else {
        format!(
            "/stories?workspace_id={}&with_v_status=1&order=modified%20desc&limit=50&fields=id,name,status,v_status,owner,iteration_id",
            enc(ws)
        )
    };
    if !kw.is_empty() {
        if is_id_query(kw) {
            path.push_str(&format!("&id={}", enc(kw)));
        } else if is_bug {
            path.push_str(&format!("&title={}", enc(kw)));
        } else {
            path.push_str(&format!("&name={}", enc(kw)));
        }
    } else if !me.is_empty() {
        if is_bug {
            path.push_str(&format!("&current_owner={}", enc(me)));
        } else {
            path.push_str(&format!("&owner={}", enc(me)));
        }
    }

    let data = tapd_get(&client, &cfg.token, &path).await?;
    let mut items = Vec::new();
    push_items(&data, if is_bug { "bug" } else { "story" }, &mut items);
    Ok(items)
}

/// 待办需求接口不返回中文状态（v_status），按 ID 批量回查一次，换成中文状态名。
async fn resolve_story_statuses(
    client: &reqwest::Client,
    token: &str,
    workspace_id: &str,
    items: &mut [TapdItem],
) {
    let ids: Vec<String> = items
        .iter()
        .filter(|i| i.kind == "story")
        .map(|i| i.id.clone())
        .collect();
    if ids.is_empty() {
        return;
    }
    for chunk in ids.chunks(40) {
        let path = format!(
            "/stories?workspace_id={}&id={}&with_v_status=1&fields=id,status,v_status",
            enc(workspace_id),
            chunk.join(",")
        );
        let Ok(data) = tapd_get(client, token, &path).await else {
            continue;
        };
        let Some(rows) = data.as_array() else { continue };
        for row in rows {
            let Some(obj) = row.get("Story") else { continue };
            let id = as_str(obj, "id");
            let human = as_str(obj, "v_status");
            if human.is_empty() {
                continue;
            }
            if let Some(item) = items.iter_mut().find(|i| i.id == id) {
                item.status = human;
            }
        }
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// 手动联网冒烟测试（不设置 TAPD_TEST_TOKEN 时直接跳过）：
    /// `$env:TAPD_TEST_TOKEN="<个人访问令牌>"; cargo test -p colasvn --lib live_tapd_flow -- --nocapture`
    #[test]
    fn live_tapd_flow() {
        let Ok(token) = std::env::var("TAPD_TEST_TOKEN") else {
            eprintln!("skip: TAPD_TEST_TOKEN not set");
            return;
        };
        let tmp = std::env::temp_dir().join(format!("colasvn-tapd-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("APPDATA", &tmp);

        tauri::async_runtime::block_on(async {
            let who = tapd_verify_token(token.clone()).await.expect("verify token");
            println!("verify ok: {who}");
            let projects = tapd_list_projects(token.clone()).await.expect("list projects");
            println!(
                "projects: {:?}",
                projects.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect::<Vec<_>>()
            );
            let ws = projects
                .iter()
                .find(|p| p.id == "59639661")
                .map(|p| p.id.clone())
                .unwrap_or_else(|| projects[0].id.clone());
            let saved = tapd_save_config(TapdConfig {
                token: token.clone(),
                workspace_id: ws.clone(),
                workspace_name: "P2W6项目组".into(),
                username: "G葛玄".into(),
            })
            .expect("save config");
            assert_eq!(saved.workspace_id, ws);

            let todos = tapd_my_items(ws.clone(), "G葛玄".into()).await.expect("my items");
            println!("todos: {} items", todos.len());
            for it in todos.iter().take(3) {
                println!("  [{}] {} {} ({})", it.kind, it.id, it.title, it.status);
            }
            let stories = tapd_search_items(ws.clone(), "G葛玄".into(), "story".into(), String::new())
                .await
                .expect("search my stories");
            println!("my stories: {}", stories.len());
            let kw = tapd_search_items(ws.clone(), "G葛玄".into(), "story".into(), "抽奖".into())
                .await
                .expect("search stories by keyword");
            println!("stories '抽奖': {}", kw.len());
            let bugs = tapd_search_items(ws.clone(), "G葛玄".into(), "bug".into(), String::new())
                .await
                .expect("search my bugs");
            println!("my bugs: {}", bugs.len());
            let by_id = tapd_search_items(ws, "G葛玄".into(), "story".into(), "1159639661001015411".into())
                .await
                .expect("search story by id");
            println!("story by id: {} -> {:?}", by_id.len(), by_id.first().map(|i| i.title.as_str()));
        });

        let _ = std::fs::remove_dir_all(&tmp);
    }
}