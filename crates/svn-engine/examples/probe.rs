use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use svn_core::LogQuery;
use svn_engine::SvnCliEngine;

fn main() {
    let path = std::env::args().nth(1).expect("path argument");
    let engine = SvnCliEngine::discover().expect("svn.exe not found");
    println!("svn: {}", engine.svn_path().display());
    let info = engine.info(&path).expect("info");
    println!("info root={} url={} rev={}", info.root, info.url, info.revision);
    let entries = engine.status(&info.root).expect("status");
    println!("status entries: {}", entries.len());
    for e in entries.iter().take(10) {
        println!("  {} {:?} {}", e.rel_path, e.kind, e.label());
    }
    let target = std::path::Path::new(&path)
        .join("trunk")
        .join("art")
        .join("scene")
        .join("RoleHeadItem.scene");
    if !target.is_file() {
        println!("log target missing: {}", target.display());
        return;
    }
    let target = target.to_string_lossy().to_string();
    let query = LogQuery {
        target: target.clone(),
        limit: 30,
        stop_on_copy: true,
        ..Default::default()
    };
    let collected = Arc::new(Mutex::new(Vec::new()));
    let c2 = collected.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    engine
        .stream_log(&query, cancel, move |ev| {
            println!(
                "event: entries={} hit_copy={} done={} stopped={} err={:?}",
                ev.entries.len(),
                ev.hit_copy_boundary,
                ev.done,
                ev.stopped,
                ev.error
            );
            c2.lock().unwrap().extend(ev.entries);
        })
        .expect("stream log");
    let entries = collected.lock().unwrap();
    println!("log entries: {}", entries.len());
    for e in entries.iter() {
        println!("  r{} copy={:?}@{:?} msg={}", e.revision, e.copy_from_path, e.copy_from_rev, e.message);
    }
    if let Some(last) = entries.last() {
        match engine.fetch_revision_paths(&target, last.revision) {
            Ok(paths) => {
                println!(
                    "r{} paths={} protected={} dirs={:?}",
                    last.revision,
                    paths.total,
                    paths.protected,
                    paths.directories.iter().take(5).collect::<Vec<_>>()
                );
                for p in paths.paths.iter().take(5) {
                    println!("    path {:?}", p);
                }
            }
            Err(e) => println!("fetch paths error: {e}"),
        }
    }
}