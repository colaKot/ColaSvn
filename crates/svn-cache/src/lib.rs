use std::collections::HashMap;
use svn_core::{LogEntry, LogQuery};

/// 轻量日志缓存：相同查询分桶缓存最近一次结果。
/// 后续可以无缝替换为 SQLite 分桶缓存。
#[derive(Default, Debug)]
pub struct MemoryLogCache {
    buckets: HashMap<String, Vec<LogEntry>>,
}

impl MemoryLogCache {
    /// 缓存桶必须带上修订范围和是否含变更路径，否则「再拉取更早的 N 条」会命中首屏的缓存，
    /// 回放同一批最新修订导致加了等于没加。
    pub fn bucket_key(query: &LogQuery, repo_uuid: &str) -> String {
        format!(
            "{}|{}|{:?}|{:?}|{:?}|{}|{}|{}|{}",
            repo_uuid,
            query.target,
            query.peg_revision,
            query.start_revision,
            query.end_revision,
            query.limit,
            query.stop_on_copy,
            query.include_merged,
            query.include_paths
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_key_separates_revision_ranges_and_paths() {
        let base = LogQuery {
            target: "G:\\repo\\client".into(),
            limit: 100,
            ..Default::default()
        };
        let mut older = base.clone();
        older.start_revision = Some(3758);
        older.end_revision = Some(1);
        let mut with_paths = base.clone();
        with_paths.include_paths = true;
        let k = |q: &LogQuery| MemoryLogCache::bucket_key(q, "local");
        assert_ne!(k(&base), k(&older));
        assert_ne!(k(&base), k(&with_paths));
    }
}