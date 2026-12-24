use std::collections::HashMap;
use svn_core::{LogEntry, LogQuery};

/// 轻量日志缓存：相同查询分桶缓存最近一次结果。
/// 后续可以无缝替换为 SQLite 分桶缓存。
#[derive(Default, Debug)]
pub struct MemoryLogCache {
    buckets: HashMap<String, Vec<LogEntry>>,
}

impl MemoryLogCache {
    pub fn bucket_key(query: &LogQuery, repo_uuid: &str) -> String {
        format!(
            "{}|{}|{:?}|{}|{}|{}",
            repo_uuid,
            query.target,
            query.peg_revision,
            query.limit,
            query.stop_on_copy,
            query.include_merged
        )
    }

    pub fn get(&self, key: &str) -> Option<&[LogEntry]> {
        self.buckets.get(key).map(|v| v.as_slice())
    }

    pub fn put(&mut self, key: String, entries: Vec<LogEntry>) {
        self.buckets.insert(key, entries);
    }

    pub fn invalidate(&mut self) {
        self.buckets.clear();
    }
}