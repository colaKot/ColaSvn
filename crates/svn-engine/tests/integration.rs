use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use svn_core::{ChangeKind, LogQuery};
use svn_engine::{discover_svn_candidates, resolve_svn_path, SvnCliEngine};

fn run_svn(svn: &Path, args: &[&str]) -> String {
    let out = Command::new(svn)
        .args(args)
        .output()
        .expect("spawn svn");
    if !out.status.success() {
        panic!(
            "svn {:?} failed:\nstdout: {}\nstderr: {}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn same_path(a: &str, b: &Path) -> bool {
    a.replace('/', "\\")
        .eq_ignore_ascii_case(&b.to_string_lossy().replace('/', "\\"))
}

fn setup_repo(engine: &SvnCliEngine) -> (PathBuf, PathBuf) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("rustsvn-it-{}-{stamp}", std::process::id()));
    let repo = base.join("repo");
    let wc = base.join("wc");
    fs::create_dir_all(&base).unwrap();
    let svnadmin = engine
        .svn_path()
        .parent()
        .unwrap()
        .join(if cfg!(windows) { "svnadmin.exe" } else { "svnadmin" });
    let out = Command::new(&svnadmin)
        .arg("create")
        .arg(&repo)
        .output()
        .expect("spawn svnadmin");
    assert!(out.status.success(), "svnadmin create failed");
    let url = format!("file:///{}", repo.to_string_lossy().replace('\\', "/"));
    run_svn(engine.svn_path(), &["checkout", &url, &wc.to_string_lossy(), "--non-interactive"]);
    let trunk = wc.join("trunk");
    fs::create_dir_all(trunk.join("art/scene")).unwrap();
    fs::write(trunk.join("art/scene/RoleHeadItem.scene"), "{\"hit\":\"v1\"}\n").unwrap();
    run_svn(
        engine.svn_path(),
        &["add", &trunk.to_string_lossy(), "--force", "--parents", "--non-interactive"],
    );
    run_svn(
        engine.svn_path(),
        &["commit", &trunk.to_string_lossy(), "-m", "r1: import", "--non-interactive", "--encoding", "UTF-8"],
    );
    (wc, repo)
}

#[test]
fn real_svn_engine_roundtrip() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => {
            eprintln!("svn.exe not found; skipping integration test");
            return;
        }
    };
    let (wc, repo) = setup_repo(&engine);
    let trunk = wc.join("trunk");
    let scene = trunk.join("art/scene/RoleHeadItem.scene");

    let info = engine.info(&trunk.to_string_lossy()).unwrap();
    assert!(info.root.to_lowercase().ends_with("wc"));
    assert!(info.repo_uuid.len() > 8);

    // 修改 + 状态 + 差异
    fs::write(&scene, "{\"hit\":\"v2\"}\n").unwrap();
    let entries = engine.status(&info.root).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "RoleHeadItem.scene");
    assert!(!entries[0].conflicted);
    let diff = engine.diff(&scene.to_string_lossy()).unwrap();
    assert!(diff.contains("v2"));

    // 日志：默认 stop-on-copy、没有 -v 也能返回条目
    let query = LogQuery {
        target: scene.to_string_lossy().to_string(),
        limit: 30,
        stop_on_copy: true,
        ..Default::default()
    };
    let logs = Arc::new(Mutex::new(Vec::new()));
    let logs2 = logs.clone();
    engine
        .stream_log(&query, Arc::new(AtomicBool::new(false)), move |ev| {
            logs2.lock().unwrap().extend(ev.entries);
        })
        .unwrap();
    let logs = logs.lock().unwrap();
    assert!(!logs.is_empty());
    drop(logs);

    // 提交
    let res = engine
        .commit(&trunk.to_string_lossy(), &[scene.to_string_lossy().to_string()], "test: commit scene change", None)
        .unwrap();
    assert!(res.revision.is_some());
    let entries = engine.status(&info.root).unwrap();
    assert!(entries.is_empty());

    // 还原
    fs::write(&scene, "{\"hit\":\"dirty\"}\n").unwrap();
    let out = engine.revert(&[scene.to_string_lossy().to_string()]).unwrap();
    assert!(out.contains("Reverted") || !out.is_empty());
    assert!(engine.status(&info.root).unwrap().is_empty());

    // 清理与更新
    let cleanup = engine.cleanup(&info.root).unwrap();
    assert!(cleanup.is_empty() || cleanup.contains("cleanup") || cleanup.contains("Cleaning"));
    let upd = engine.update(&trunk.to_string_lossy()).unwrap();
    assert_eq!(upd.conflicts, 0);

    // 冲突场景：第二个工作副本提交同一文件，本工作副本更新后产生冲突
    let wc2 = wc.parent().unwrap().join("wc2");
    let url = format!("file:///{}", repo.to_string_lossy().replace('\\', "/"));
    run_svn(engine.svn_path(), &["checkout", &url, &wc2.to_string_lossy(), "--non-interactive"]);
    let scene2 = wc2.join("trunk/art/scene/RoleHeadItem.scene");
    fs::write(&scene2, "{\"hit\":\"theirs\"}\n").unwrap();
    run_svn(
        engine.svn_path(),
        &["commit", &scene2.to_string_lossy(), "-m", "theirs: conflict change", "--non-interactive", "--encoding", "UTF-8"],
    );
    fs::write(&scene, "{\"hit\":\"mine\"}\n").unwrap();
    let upd = engine.update(&trunk.to_string_lossy()).unwrap();
    assert!(upd.conflicts >= 1, "expected conflict after update");
    let entries = engine.status(&info.root).unwrap();
    assert!(entries.iter().any(|e| e.conflicted), "status should mark conflicted");
    let blocked = engine.commit(
        &trunk.to_string_lossy(),
        &[scene.to_string_lossy().to_string()],
        "should be blocked",
        None,
    );
    assert!(blocked.is_err(), "commit must be blocked while conflicts remain");
    // 显式标记为解决后不再阻塞
    engine.resolve(&scene.to_string_lossy()).unwrap();
    let entries = engine.status(&info.root).unwrap();
    assert!(!entries.iter().any(|e| e.conflicted));

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn resolve_conflict_mine_full_and_theirs_full() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, repo) = setup_repo(&engine);
    let trunk = wc.join("trunk");
    let scene = trunk.join("art/scene/RoleHeadItem.scene");
    let wc2 = wc.parent().unwrap().join("wc2");
    let url = format!("file:///{}", repo.to_string_lossy().replace('\\', "/"));
    run_svn(engine.svn_path(), &["checkout", &url, &wc2.to_string_lossy(), "--non-interactive"]);
    let scene2 = wc2.join("trunk/art/scene/RoleHeadItem.scene");

    // 1) mine-full：保留本地版本并清除冲突
    fs::write(&scene2, "{\"hit\":\"theirs\"}\n").unwrap();
    run_svn(
        engine.svn_path(),
        &["commit", &scene2.to_string_lossy(), "-m", "theirs 1", "--non-interactive", "--encoding", "UTF-8"],
    );
    fs::write(&scene, "{\"hit\":\"mine\"}\n").unwrap();
    assert!(engine.update(&trunk.to_string_lossy()).unwrap().conflicts >= 1);
    let mine = engine.resolve_conflict(&scene.to_string_lossy(), "mine-full").unwrap();
    assert_eq!(mine.choice, "mine-full");
    assert!(mine.backup_path.as_ref().map(|p| Path::new(p).is_file()).unwrap_or(false));
    let entries = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(!entries.iter().any(|e| e.conflicted), "mine-full should clear conflict");
    let content = fs::read_to_string(&scene).unwrap();
    assert!(content.contains("mine"), "mine-full should keep local content: {content}");
    assert!(!content.contains("<<<<<<<"), "mine-full should remove conflict markers");

    // 2) theirs-full：采用 SVN 上的版本并清除冲突
    engine.revert(&[scene.to_string_lossy().to_string()]).unwrap();
    fs::write(&scene2, "{\"hit\":\"theirs2\"}\n").unwrap();
    run_svn(
        engine.svn_path(),
        &["commit", &scene2.to_string_lossy(), "-m", "theirs 2", "--non-interactive", "--encoding", "UTF-8"],
    );
    fs::write(&scene, "{\"hit\":\"mine2\"}\n").unwrap();
    assert!(engine.update(&trunk.to_string_lossy()).unwrap().conflicts >= 1);
    let theirs = engine.resolve_conflict(&scene.to_string_lossy(), "theirs-full").unwrap();
    assert_eq!(theirs.choice, "theirs-full");
    assert!(theirs.backup_path.as_ref().map(|p| Path::new(p).is_file()).unwrap_or(false));
    let entries = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(!entries.iter().any(|e| e.conflicted), "theirs-full should clear conflict");
    let content = fs::read_to_string(&scene).unwrap();
    assert!(content.contains("theirs2"), "theirs-full should use repository content: {content}");
    assert!(!content.contains("<<<<<<<"), "theirs-full should remove conflict markers");

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn property_only_directory_change_can_commit() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, _repo) = setup_repo(&engine);
    let trunk = wc.join("trunk");
    run_svn(
        engine.svn_path(),
        &["propset", "svn:ignore", "*.old", &trunk.to_string_lossy(), "--non-interactive"],
    );
    let entries = engine.status(&wc.to_string_lossy()).unwrap();
    let prop_entry = entries
        .iter()
        .find(|e| same_path(&e.path, &trunk))
        .expect("property-only directory should appear in status");
    assert_eq!(prop_entry.kind, ChangeKind::Normal);
    assert!(prop_entry.props_modified);
    let res = engine
        .commit(
            &wc.to_string_lossy(),
            &[trunk.to_string_lossy().to_string()],
            "test: commit svn:ignore property change",
            None,
        )
        .unwrap();
    assert!(res.revision.is_some());
    let remaining = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(
        !remaining.iter().any(|e| same_path(&e.path, &trunk)),
        "property change should be committed"
    );
    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn ignored_items_toggle_and_repo_list() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, repo) = setup_repo(&engine);
    let trunk = wc.join("trunk");
    run_svn(
        engine.svn_path(),
        &["propset", "svn:ignore", "*.log", &trunk.to_string_lossy(), "--non-interactive"],
    );
    run_svn(
        engine.svn_path(),
        &["commit", &trunk.to_string_lossy(), "-m", "set ignore", "--non-interactive", "--encoding", "UTF-8"],
    );
    fs::write(trunk.join("debug.log"), "ignored log\n").unwrap();

    let normal = engine.status_with_ignored(&wc.to_string_lossy(), false).unwrap();
    assert!(!normal.iter().any(|e| e.name == "debug.log"));
    let with_ignored = engine.status_with_ignored(&wc.to_string_lossy(), true).unwrap();
    assert!(
        with_ignored
            .iter()
            .any(|e| e.name == "debug.log" && matches!(e.kind, ChangeKind::Ignored)),
        "expected debug.log to be returned as ignored, got {with_ignored:?}"
    );

    let url = format!(
        "file:///{}/trunk",
        repo.to_string_lossy().replace('\\', "/")
    );
    let listed = engine.list_repo(&url).unwrap();
    assert!(
        listed.iter().any(|e| e.name == "art" && e.kind == "dir"),
        "expected art directory in repo listing, got {listed:?}"
    );

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn ignore_management_add_remove_and_force_add() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, _repo) = setup_repo(&engine);
    let trunk = wc.join("trunk");
    let trunk_str = trunk.to_string_lossy().to_string();

    // 1) 新增忽略：未受控文件 → 写入父目录 svn:ignore，status --no-ignore 变为 ignored
    let log = trunk.join("temp.log");
    fs::write(&log, "log\n").unwrap();
    let edit = engine.ignore_path(&log.to_string_lossy()).unwrap();
    assert_eq!(edit.added, vec!["temp.log".to_string()]);
    assert!(edit.patterns.contains(&"temp.log".to_string()));
    let st = engine.status_with_ignored(&wc.to_string_lossy(), true).unwrap();
    assert!(st
        .iter()
        .any(|e| e.name == "temp.log" && matches!(e.kind, ChangeKind::Ignored)));

    // 重复添加不会重复写规则
    let again = engine.ignore_path(&log.to_string_lossy()).unwrap();
    assert!(again.added.is_empty());

    // 2) 新增忽略：未受控文件夹
    let cache = trunk.join("cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("a.bin"), "x").unwrap();
    let edit_dir = engine.ignore_path(&cache.to_string_lossy()).unwrap();
    assert_eq!(edit_dir.added, vec!["cache".to_string()]);
    let info = engine.explain_ignore(&cache.to_string_lossy()).unwrap();
    assert_eq!(info.svn_ignore_pattern.as_deref(), Some("cache"));
    assert!(info.global_ignore_pattern.is_none());

    // 3) 取消忽略：从 svn:ignore 移除该名字，条目变回未受控
    let removed = engine.unignore_path(&log.to_string_lossy()).unwrap();
    assert_eq!(removed.removed, vec!["temp.log".to_string()]);
    assert!(!removed.patterns.contains(&"temp.log".to_string()));
    let st = engine.status_with_ignored(&wc.to_string_lossy(), true).unwrap();
    assert!(st
        .iter()
        .any(|e| e.name == "temp.log" && matches!(e.kind, ChangeKind::Unversioned)));

    // 4) 手动规则：带路径分隔符的规则被拒绝；通配符规则可写可删（连同匹配它的条目一起移出）
    let bad = engine.add_ignore_patterns(&trunk_str, &["sub/a.tmp".to_string()]);
    assert!(bad.is_err());
    let pat_edit = engine.add_ignore_patterns(&trunk_str, &["*.tmp".to_string()]).unwrap();
    assert_eq!(pat_edit.added, vec!["*.tmp".to_string()]);
    let tmpf = trunk.join("a.tmp");
    fs::write(&tmpf, "t").unwrap();
    let st = engine.status_with_ignored(&wc.to_string_lossy(), true).unwrap();
    assert!(st
        .iter()
        .any(|e| e.name == "a.tmp" && matches!(e.kind, ChangeKind::Ignored)));
    let exp = engine.explain_ignore(&tmpf.to_string_lossy()).unwrap();
    assert_eq!(exp.svn_ignore_pattern.as_deref(), Some("*.tmp"));
    let un = engine.unignore_path(&tmpf.to_string_lossy()).unwrap();
    assert_eq!(un.removed, vec!["*.tmp".to_string()]);

    // 5) 全局忽略（默认 global-ignores 的 *.pyc / __pycache__）：能解释来源，但不能用目录规则取消
    let pyc = trunk.join("mod.pyc");
    fs::write(&pyc, "p").unwrap();
    let exp = engine.explain_ignore(&pyc.to_string_lossy()).unwrap();
    assert!(exp.svn_ignore_pattern.is_none());
    assert_eq!(exp.global_ignore_pattern.as_deref(), Some("*.pyc"));
    assert!(exp.global_ignore_source.is_some());
    let err = engine.unignore_path(&pyc.to_string_lossy()).unwrap_err().to_string();
    assert!(err.contains("全局忽略"), "unexpected error: {err}");

    // 强制加入版本控制：被全局忽略的文件也能直接纳入版本控制
    engine.add_force(&[pyc.to_string_lossy().to_string()]).unwrap();
    let st = engine.status_with_ignored(&wc.to_string_lossy(), true).unwrap();
    assert!(st
        .iter()
        .any(|e| e.name == "mod.pyc" && matches!(e.kind, ChangeKind::Added)));

    // 6) 规则全部移除后重新读取为空
    let remaining = engine.get_ignore_patterns(&trunk_str).unwrap();
    assert!(!remaining.contains(&"*.tmp".to_string()));
    assert!(remaining.contains(&"cache".to_string()));

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn revert_directory_is_recursive() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, _repo) = setup_repo(&engine);
    let trunk = wc.join("trunk");
    let scene = trunk.join("art/scene/RoleHeadItem.scene");
    fs::write(&scene, "{\"hit\":\"dirty-nested\"}\n").unwrap();
    assert!(!engine.status(&wc.to_string_lossy()).unwrap().is_empty());

    engine.revert(&[trunk.to_string_lossy().to_string()]).unwrap();
    assert_eq!(fs::read_to_string(&scene).unwrap(), "{\"hit\":\"v1\"}\n");
    assert!(engine.status(&wc.to_string_lossy()).unwrap().is_empty());

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn deletion_and_commit_scope_are_strict() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, repo) = setup_repo(&engine);
    let info = engine.info(&wc.to_string_lossy()).unwrap();
    let root = info.root.clone();
    let trunk = wc.join("trunk");
    let guard = trunk.join("guard");
    let del_dir = guard.join("delDir");
    let del_files = guard.join("delFiles");
    let keep = guard.join("keep");
    fs::create_dir_all(del_dir.join("sub")).unwrap();
    fs::create_dir_all(&del_files).unwrap();
    fs::create_dir_all(&keep).unwrap();
    fs::write(del_dir.join("x.txt"), "x\n").unwrap();
    fs::write(del_dir.join("sub/y.txt"), "y\n").unwrap();
    fs::write(del_files.join("a.txt"), "a\n").unwrap();
    fs::write(del_files.join("b.txt"), "b\n").unwrap();
    fs::write(keep.join("k.txt"), "k\n").unwrap();
    run_svn(
        engine.svn_path(),
        &["add", &guard.to_string_lossy(), "--force", "--parents", "--non-interactive"],
    );
    run_svn(
        engine.svn_path(),
        &["commit", &trunk.to_string_lossy(), "-m", "guard base", "--non-interactive", "--encoding", "UTF-8"],
    );
    let url = format!("file:///{}", repo.to_string_lossy().replace('\\', "/"));
    let head_rev = || {
        let out = Command::new(engine.svn_path())
            .args(["info", "--show-item", "last-changed-revision", &url])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };

    // 未勾选的修改不能被删除提交顺带提交。
    fs::write(keep.join("k.txt"), "k modified\n").unwrap();
    let missing_file = del_files.join("a.txt");
    fs::remove_file(&missing_file).unwrap();
    fs::remove_dir_all(&del_dir).unwrap();

    // 防线 1：绝不允许把工作副本根目录或工作副本外路径当提交/删除目标。
    let root_err = engine.commit(&root, &[root.clone()], "must reject root", None);
    assert!(root_err.is_err(), "commit root must be rejected");
    let outside = wc.parent().unwrap().join("outside.txt");
    assert!(
        engine.commit(&root, &[outside.to_string_lossy().to_string()], "must reject outside", None).is_err(),
        "commit outside working copy must be rejected"
    );
    assert!(
        engine.delete(&root, &[outside.to_string_lossy().to_string()], None).is_err(),
        "delete outside working copy must be rejected"
    );
    // 缺失项未标记删除前不能直接提交。
    assert!(
        engine.commit(&root, &[missing_file.to_string_lossy().to_string()], "still missing", None).is_err(),
        "missing path must be marked deleted before commit"
    );
    // 防线 2：只能删除状态为 missing 的项，普通受控文件不能走删除入口。
    let delete_sibling = engine.delete(
        &root,
        &[del_files.join("b.txt").to_string_lossy().to_string()],
        None,
    );
    assert!(delete_sibling.is_err(), "non-missing file must not be deleted");

    let delete_out = engine
        .delete(
            &root,
            &[
                del_dir.to_string_lossy().to_string(),
                del_dir.join("sub/y.txt").to_string_lossy().to_string(),
                missing_file.to_string_lossy().to_string(),
            ],
            None,
        )
        .unwrap();
    assert!(delete_out.contains("delDir") || delete_out.contains("a.txt"));
    let entries = engine.status(&root).unwrap();
    let deleted_dir = entries.iter().find(|e| e.path.eq_ignore_ascii_case(&del_dir.to_string_lossy())).unwrap();
    assert!(matches!(deleted_dir.kind, ChangeKind::Deleted));
    let deleted_file = entries.iter().find(|e| e.path.eq_ignore_ascii_case(&missing_file.to_string_lossy())).unwrap();
    assert!(matches!(deleted_file.kind, ChangeKind::Deleted));
    // 子文件 y.txt 不应单独出现在删除列表（由文件夹删除覆盖）。
    assert!(!entries.iter().any(|e| e.path.ends_with("y.txt")));

    let res = engine
        .commit(
            &root,
            &[
                del_dir.to_string_lossy().to_string(),
                missing_file.to_string_lossy().to_string(),
            ],
            "delete only checked targets",
            None,
        )
        .unwrap();
    assert!(res.revision.is_some());
    let list = run_svn(engine.svn_path(), &["list", "-R", &url]);
    assert!(!list.contains("guard/delDir"), "deleted folder should be removed: {list}");
    assert!(!list.contains("guard/delFiles/a.txt"), "deleted file should be removed: {list}");
    assert!(list.contains("guard/delFiles/b.txt"), "unchecked sibling must remain: {list}");
    assert!(list.contains("guard/keep/k.txt"), "unchecked file must remain: {list}");
    let after = engine.status(&root).unwrap();
    assert!(after.iter().any(|e| e.path.eq_ignore_ascii_case(&keep.join("k.txt").to_string_lossy()) && matches!(e.kind, ChangeKind::Modified)));
    assert!(!after.iter().any(|e| e.path.to_lowercase().contains("deldir") || e.path.to_lowercase().contains("delfiles")));

    // 防线 3：目录属性变更只提交目录本身（--depth empty），不能把目录下未勾选的修改文件带进提交。
    let scope_dir = guard.join("scopeDir");
    fs::create_dir_all(&scope_dir).unwrap();
    let child = scope_dir.join("child.txt");
    fs::write(&child, "child v1\n").unwrap();
    run_svn(engine.svn_path(), &["add", &scope_dir.to_string_lossy(), "--non-interactive"]);
    run_svn(
        engine.svn_path(),
        &["commit", &scope_dir.to_string_lossy(), "-m", "add scope dir", "--non-interactive", "--encoding", "UTF-8"],
    );
    let rev_before = head_rev();
    run_svn(
        engine.svn_path(),
        &["propset", "guardnote", "only-folder", &scope_dir.to_string_lossy(), "--non-interactive"],
    );
    fs::write(&child, "child v2 unselected\n").unwrap();
    engine
        .commit(
            &root,
            &[scope_dir.to_string_lossy().to_string()],
            "commit folder prop only",
            None,
        )
        .unwrap();
    let list_after = run_svn(engine.svn_path(), &["list", "-R", &url]);
    assert!(list_after.contains("guard/scopeDir/child.txt"));
    let remote_child = run_svn(
        engine.svn_path(),
        &["cat", &format!("{url}/trunk/guard/scopeDir/child.txt"), "-r", &head_rev()],
    );
    assert_eq!(remote_child.trim(), "child v1", "unselected child must not be committed");
    assert_ne!(rev_before, head_rev());
    let st = engine.status(&root).unwrap();
    assert!(st.iter().any(|e| e.path.eq_ignore_ascii_case(&child.to_string_lossy()) && matches!(e.kind, ChangeKind::Modified)));
    assert!(!st.iter().any(|e| e.path.eq_ignore_ascii_case(&scope_dir.to_string_lossy())));

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn revert_to_revision_file_directory_and_conflict() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => return,
    };
    let (wc, repo) = setup_repo(&engine);
    let svn = engine.svn_path();
    let trunk = wc.join("trunk");
    let art = trunk.join("art");
    let scene = trunk.join("art/scene/RoleHeadItem.scene");
    let second = trunk.join("art/second.txt");
    let third = trunk.join("art/third.txt");
    let outside = trunk.join("outside.txt");

    // r1: scene=v1（setup_repo 已提交）；r2: scene=v2 + second=s2；r3: scene=v3 + second=s3 + third + outside=o3。
    fs::write(&scene, "v2\n").unwrap();
    fs::write(&second, "s2\n").unwrap();
    run_svn(svn, &["add", &second.to_string_lossy(), "--non-interactive"]);
    run_svn(
        svn,
        &["commit", &trunk.to_string_lossy(), "-m", "r2", "--non-interactive", "--encoding", "UTF-8"],
    );
    fs::write(&scene, "v3\n").unwrap();
    fs::write(&second, "s3\n").unwrap();
    fs::write(&third, "t3\n").unwrap();
    fs::write(&outside, "o3\n").unwrap();
    run_svn(svn, &["add", &third.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["add", &outside.to_string_lossy(), "--non-interactive"]);
    run_svn(
        svn,
        &["commit", &trunk.to_string_lossy(), "-m", "r3", "--non-interactive", "--encoding", "UTF-8"],
    );
    let url = format!("file:///{}", repo.to_string_lossy().replace('\\', "/"));
    let repo_scene = format!("{url}/trunk/art/scene/RoleHeadItem.scene");

    // 单文件还原到 r1：只改这个文件，同目录和目录外文件都不受影响，仓库 HEAD 不变。
    let res = engine
        .revert_to_revision(&scene.to_string_lossy(), 1)
        .unwrap();
    assert!(res.changed);
    assert_eq!(res.revision, 1);
    assert_eq!(res.conflicts, 0);
    assert_eq!(fs::read_to_string(&scene).unwrap(), "{\"hit\":\"v1\"}\n");
    assert_eq!(fs::read_to_string(&second).unwrap(), "s3\n");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "o3\n");
    let status = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(
        status
            .iter()
            .any(|e| same_path(&e.path, &scene) && matches!(e.kind, ChangeKind::Modified)),
        "expected modified scene, status={status:?}"
    );
    assert!(!status.iter().any(|e| same_path(&e.path, &second)));
    assert!(!status.iter().any(|e| same_path(&e.path, &outside)));
    let head_scene = run_svn(svn, &["cat", &repo_scene, "-r", "HEAD"]);
    assert_eq!(head_scene, "v3\n", "repo must not be modified by revert-to-revision");
    engine.revert(&[scene.to_string_lossy().to_string()]).unwrap();

    // 此时 art 目录元数据仍在 r1、子文件在 r3（混合版本）。选择 r1 不能因为目录 info.revision=1 就误判 no-op；
    // 应把混合子树真正还原到 r1（scene 回 v1，r2/r3 新增的 second/third 被删除），目标外 outside 不变。
    let mixed = engine
        .revert_to_revision(&art.to_string_lossy(), 1)
        .unwrap();
    assert!(mixed.changed);
    assert_eq!(mixed.conflicts, 0);
    assert_eq!(fs::read_to_string(&scene).unwrap(), "{\"hit\":\"v1\"}\n");
    assert!(!second.exists());
    assert!(!third.exists());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "o3\n");
    let status = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(status
        .iter()
        .any(|e| same_path(&e.path, &second) && matches!(e.kind, ChangeKind::Deleted)));
    assert!(status
        .iter()
        .any(|e| same_path(&e.path, &third) && matches!(e.kind, ChangeKind::Deleted)));
    assert!(!status.iter().any(|e| same_path(&e.path, &outside)));
    engine.revert(&[art.to_string_lossy().to_string()]).unwrap();

    // 目录还原到 r2：art 及其子文件全部回到 r2 内容，trunk 下未选中的 outside.txt 保持 r3。
    let res = engine
        .revert_to_revision(&art.to_string_lossy(), 2)
        .unwrap();
    assert!(res.changed);
    assert_eq!(res.conflicts, 0);
    assert_eq!(fs::read_to_string(&scene).unwrap(), "v2\n");
    assert_eq!(fs::read_to_string(&second).unwrap(), "s2\n");
    assert!(!third.exists(), "file added after r2 should be removed by directory revert");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "o3\n");
    let status = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(status
        .iter()
        .any(|e| same_path(&e.path, &scene) && matches!(e.kind, ChangeKind::Modified)));
    assert!(status
        .iter()
        .any(|e| same_path(&e.path, &second) && matches!(e.kind, ChangeKind::Modified)));
    assert!(status
        .iter()
        .any(|e| same_path(&e.path, &third) && matches!(e.kind, ChangeKind::Deleted)));
    assert!(!status.iter().any(|e| same_path(&e.path, &outside)));
    assert_eq!(run_svn(svn, &["cat", &repo_scene, "-r", "HEAD"]), "v3\n");
    engine.revert(&[art.to_string_lossy().to_string()]).unwrap();

    // 工作副本落后 HEAD 时，用 BASE:REV 还原仍然以当前基线为起点：准备 r4 后把 wc 降到 r2。
    fs::write(&scene, "v4\n").unwrap();
    run_svn(
        svn,
        &["commit", &trunk.to_string_lossy(), "-m", "r4", "--non-interactive", "--encoding", "UTF-8"],
    );
    run_svn(svn, &["update", "-r", "2", &wc.to_string_lossy(), "--non-interactive"]);
    assert_eq!(fs::read_to_string(&scene).unwrap(), "v2\n");

    // 所选修订等于当前 BASE 时是 no-op，不修改文件。
    let noop = engine
        .revert_to_revision(&scene.to_string_lossy(), 2)
        .unwrap();
    assert!(!noop.changed);
    assert_eq!(noop.conflicts, 0);
    assert_eq!(fs::read_to_string(&scene).unwrap(), "v2\n");

    // wc@r2 还原到 r3（高于当前 BASE）：内容变为 r3，并作为本地修改保留。
    let forward = engine
        .revert_to_revision(&scene.to_string_lossy(), 3)
        .unwrap();
    assert!(forward.changed);
    assert_eq!(forward.conflicts, 0);
    assert_eq!(fs::read_to_string(&scene).unwrap(), "v3\n");
    assert_eq!(run_svn(svn, &["cat", &repo_scene, "-r", "HEAD"]), "v4\n");
    engine.revert(&[scene.to_string_lossy().to_string()]).unwrap();

    // 本地修改与要还原的差异重叠时必须产生冲突，不能静默覆盖或被当成成功无冲突。
    fs::write(&scene, "local-conflict\n").unwrap();
    let conflicted = engine
        .revert_to_revision(&scene.to_string_lossy(), 3)
        .unwrap();
    assert!(conflicted.changed);
    assert!(conflicted.conflicts >= 1, "expected conflict, got {conflicted:?}");
    let status = engine.status(&wc.to_string_lossy()).unwrap();
    assert!(status.iter().any(|e| e.conflicted), "status should mark conflict");

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}

#[test]
fn bundled_svn_runtime_is_discoverable() {
    let resolved = resolve_svn_path().expect("resolve svn path");
    assert!(resolved.is_file(), "resolved svn path must exist: {resolved:?}");
    let list = discover_svn_candidates(false, 1);
    assert!(
        list.iter().any(|c| c.path.is_file() && c.version.is_some()),
        "expected at least one usable svn candidate, got {list:?}"
    );
}

#[test]
#[ignore]
fn deep_scan_lists_system_candidates() {
    let list = discover_svn_candidates(true, 15);
    for c in &list {
        eprintln!("{} | {:?} | {}", c.path.display(), c.version, c.source);
    }
    assert!(
        list.iter().any(|c| c.source == "磁盘扫描"),
        "deep scan should find svn.exe outside bundled/common paths"
    );
}

#[test]
fn tree_conflict_resolve_incoming_and_working() {
    let engine = match SvnCliEngine::discover() {
        Ok(e) => e,
        Err(_) => {
            eprintln!("svn.exe not found; skipping integration test");
            return;
        }
    };
    let (wc, repo) = setup_repo(&engine);
    let svn = engine.svn_path();
    let url = format!("file:///{}", repo.to_string_lossy().replace('\\', "/"));
    let other = wc.parent().unwrap().join("other");
    run_svn(svn, &["checkout", &url, &other.to_string_lossy(), "--non-interactive"]);
    let trunk = wc.join("trunk");
    let other_trunk = other.join("trunk");

    // ===== 场景 1（对应线上真实情况）：本地未受控同名文件 vs 服务端新增 =====
    let rel = "art/scene/UnversionedAdd.scene";
    let other1 = other_trunk.join(rel);
    fs::write(&other1, "v1\n").unwrap();
    run_svn(svn, &["add", &other1.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["commit", &other_trunk.to_string_lossy(), "-m", "r2: add unversioned add", "--non-interactive", "--encoding", "UTF-8"]);
    engine.update(&trunk.to_string_lossy()).unwrap();
    let local1 = trunk.join(rel);
    assert!(local1.is_file());
    // 远端删除 -> 本地更新后文件消失
    run_svn(svn, &["delete", &other1.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["commit", &other_trunk.to_string_lossy(), "-m", "r3: delete unversioned add", "--non-interactive", "--encoding", "UTF-8"]);
    engine.update(&trunk.to_string_lossy()).unwrap();
    assert!(!local1.exists());
    // 本地放一个未受控同名文件
    fs::write(&local1, "local unversioned content\n").unwrap();
    // 远端重新新增（add）
    run_svn(svn, &["update", &other_trunk.to_string_lossy(), "--non-interactive"]);
    fs::write(&other1, "server new content\n").unwrap();
    run_svn(svn, &["add", &other1.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["commit", &other_trunk.to_string_lossy(), "-m", "r4: add unversioned add again", "--non-interactive", "--encoding", "UTF-8"]);
    // 本地更新 -> 树冲突
    let upd = engine.update(&trunk.to_string_lossy()).unwrap();
    assert!(upd.conflicts >= 1, "expected tree conflict, got {upd:?}");
    let entries = engine.status(&trunk.to_string_lossy()).unwrap();
    let entry = entries
        .iter()
        .find(|e| e.name == "UnversionedAdd.scene")
        .expect("conflicted entry");
    assert!(entry.tree_conflicted && entry.conflicted, "expected tree conflict entry, got {entry:?}");
    let tc = engine.tree_conflict_info(&local1.to_string_lossy()).unwrap();
    println!("tc1: reason={} action={} op={} rev={:?} desc={}", tc.reason, tc.action, tc.operation, tc.incoming_revision, tc.description);
    assert_eq!(tc.reason, "unversioned");
    assert_eq!(tc.action, "add");
    assert_eq!(tc.incoming_revision, Some(4));
    assert!(tc.local_file_exists);
    // 旧方式对树冲突必然失败
    assert!(engine.resolve_conflict(&local1.to_string_lossy(), "theirs-full").is_err());
    // 采用服务端版本
    let res = engine.resolve_tree_conflict(&local1.to_string_lossy(), "theirs").unwrap();
    println!("resolved theirs: backup={:?} out={}", res.backup_path, res.output);
    assert!(res.backup_path.as_deref().map(|p| Path::new(p).is_file()).unwrap_or(false));
    assert_eq!(fs::read_to_string(&local1).unwrap(), "server new content\n");
    let entries = engine.status(&trunk.to_string_lossy()).unwrap();
    assert!(!entries.iter().any(|e| e.conflicted || e.tree_conflicted), "conflict should be cleared: {entries:?}");
    if let Some(p) = res.backup_path.as_deref() {
        let _ = fs::remove_file(p);
    }

    // ===== 场景 2：本地标记删除 + 未受控同名文件 vs 服务端替换，保留本地（working） =====
    let scene = trunk.join("art/scene/RoleHeadItem.scene");
    run_svn(svn, &["delete", &scene.to_string_lossy(), "--non-interactive"]);
    fs::write(&scene, "keep local content\n").unwrap();
    let other_scene = other_trunk.join("art/scene/RoleHeadItem.scene");
    run_svn(svn, &["update", &other_trunk.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["delete", &other_scene.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["commit", &other_trunk.to_string_lossy(), "-m", "r5: delete role", "--non-interactive", "--encoding", "UTF-8"]);
    run_svn(svn, &["update", &other_trunk.to_string_lossy(), "--non-interactive"]);
    fs::write(&other_scene, "server role content\n").unwrap();
    run_svn(svn, &["add", &other_scene.to_string_lossy(), "--non-interactive"]);
    run_svn(svn, &["commit", &other_trunk.to_string_lossy(), "-m", "r6: re-add role", "--non-interactive", "--encoding", "UTF-8"]);
    let upd2 = engine.update(&trunk.to_string_lossy()).unwrap();
    assert!(upd2.conflicts >= 1, "expected tree conflict #2, got {upd2:?}");
    let tc2 = engine.tree_conflict_info(&scene.to_string_lossy()).unwrap();
    println!("tc2: reason={} action={} op={} rev={:?} desc={}", tc2.reason, tc2.action, tc2.operation, tc2.incoming_revision, tc2.description);
    let res2 = engine.resolve_tree_conflict(&scene.to_string_lossy(), "working").unwrap();
    println!("resolved working: out={}", res2.output);
    assert!(res2.backup_path.is_none());
    assert_eq!(fs::read_to_string(&scene).unwrap(), "keep local content\n");
    let entries = engine.status(&trunk.to_string_lossy()).unwrap();
    assert!(!entries.iter().any(|e| e.conflicted || e.tree_conflicted), "tree conflict should be cleared: {entries:?}");
    let e2 = entries.iter().find(|e| e.name == "RoleHeadItem.scene").expect("RoleHeadItem entry after working resolve");
    println!("entry2 after working resolve: kind={:?}", e2.kind);
    assert_ne!(e2.kind, ChangeKind::Conflicted);
    // 「保留本地」后本地文件内容保持不动，冲突已清除，可继续提交
    assert_eq!(fs::read_to_string(&scene).unwrap(), "keep local content\n");

    let _ = fs::remove_dir_all(wc.parent().unwrap());
}
