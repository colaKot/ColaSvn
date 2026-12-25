use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShellActionKind {
    Update,
    Commit,
    ShowLog,
    Diff,
    Revert,
    Resolve,
    Cleanup,
    Checkout,
    Switch,
    Settings,
    RepoBrowser,
    Compare,
    Merge,
    Open,
    Main,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShellAction {
    pub action: ShellActionKind,
    pub path: String,
}

impl ShellAction {
    /// 解析 `rustsvn.exe --action update --path "C:\\wc"` 形式的参数。
    pub fn parse<I, S>(args: I) -> Option<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut action: Option<ShellActionKind> = None;
        let mut path: Option<String> = None;
        let mut iter = args.into_iter().skip(1);
        while let Some(arg) = iter.next() {
            let arg = arg.as_ref();
            match arg {
                "--action" => {
                    if let Some(v) = iter.next() {
                        action = parse_kind(v.as_ref());
                    }
                }
                "--path" => {
                    if let Some(v) = iter.next() {
                        path = Some(v.as_ref().to_string());
                    }
                }
                _ => {
                    if let Some(rest) = arg.strip_prefix("--action=") {
                        action = parse_kind(rest);
                    } else if let Some(rest) = arg.strip_prefix("--path=") {
                        path = Some(rest.to_string());
                    }
                }
            }
        }
        Some(Self {
            action: action?,
            path: path?,
        })
    }
}

fn parse_kind(s: &str) -> Option<ShellActionKind> {
    match s.to_ascii_lowercase().as_str() {
        "update" => Some(ShellActionKind::Update),
        "commit" => Some(ShellActionKind::Commit),
        "showlog" | "show_log" | "log" => Some(ShellActionKind::ShowLog),
        "diff" => Some(ShellActionKind::Diff),
        "revert" => Some(ShellActionKind::Revert),
        "resolve" => Some(ShellActionKind::Resolve),
        "cleanup" => Some(ShellActionKind::Cleanup),
        "checkout" => Some(ShellActionKind::Checkout),
        "switch" => Some(ShellActionKind::Switch),
        "settings" | "setting" => Some(ShellActionKind::Settings),
        "repobrowser" | "repo_browser" | "repo-browser" | "browse" => Some(ShellActionKind::RepoBrowser),
        "compare" => Some(ShellActionKind::Compare),
        "merge" => Some(ShellActionKind::Merge),
        "open" => Some(ShellActionKind::Open),
        "main" | "mainmenu" | "main_menu" | "home" => Some(ShellActionKind::Main),
        _ => None,
    }
}