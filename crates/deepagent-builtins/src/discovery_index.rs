use deepagent_memory::Bm25Index;
use std::sync::{Arc, Mutex};

// Local design: cache only immutable search vocabulary. Never cache permissions,
// handles, activations, skill bodies, or the result of an access check.
pub(crate) struct Index {
    documents: Vec<String>,
    bm25: Bm25Index<usize>,
}

#[derive(Default)]
pub(crate) struct IndexCache(Mutex<Option<Arc<Index>>>);

impl IndexCache {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub(crate) fn get(&self, documents: Vec<String>) -> Arc<Index> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = slot.as_ref().filter(|index| index.documents == documents) {
            return index.clone();
        }
        let mut bm25 = Bm25Index::default();
        for (i, doc) in documents.iter().enumerate() {
            bm25.add(i, &terms(doc));
        }
        let index = Arc::new(Index { documents, bm25 });
        *slot = Some(index.clone());
        index
    }
}

impl Index {
    pub(crate) fn contains(&self, id: usize, term: &str) -> bool {
        self.documents[id].to_lowercase().contains(term)
    }

    pub(crate) fn search(
        &self,
        query: &str,
        limit: usize,
        allowed: impl Fn(usize) -> bool,
    ) -> Vec<usize> {
        self.bm25
            .search_filtered_covering(&terms(query), limit, |i| allowed(*i))
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    }
}

// Adjacent Han characters preserve words in unsegmented Chinese queries.
// Canonical English terms also let English queries find Chinese descriptions.
fn terms(text: &str) -> String {
    let mut out = String::new();
    let mut previous = None;
    let mut lower = false;
    for c in text.chars() {
        if matches!(c, '\u{3400}'..='\u{9fff}') {
            if let Some(p) = previous {
                out.extend([' ', p, c, ' ']);
            }
            previous = Some(c);
        } else {
            if previous.take().is_some() || (lower && c.is_uppercase()) {
                out.push(' ');
            }
            out.push(c);
        }
        lower = c.is_lowercase();
    }
    for (word, alias) in [
        ("数据库", "database"),
        ("查询", "query"),
        ("搜索", "search"),
        ("查找", "search"),
        ("文件", "file"),
        ("读取", "read"),
        ("写入", "write"),
        ("创建", "create"),
        ("新建", "create"),
        ("删除", "delete"),
        ("列出", "list"),
        ("仓库", "repository"),
        ("工作树", "worktree"),
        ("进入", "enter"),
        ("退出", "exit"),
        ("结束", "end"),
        ("会话", "session"),
        ("对话", "session"),
        ("历史", "history"),
        ("规划", "plan"),
        ("计划", "plan"),
        ("子任务", "subtask subtasks"),
        ("知识库", "knowledge"),
        ("定时任务", "cron"),
        ("代码", "code"),
        ("表格", "spreadsheet"),
        ("文档", "document"),
        ("发送", "send"),
        ("邮件", "email"),
        ("日历", "calendar"),
        ("部署", "deploy"),
        ("远程", "remote"),
        ("日志", "log"),
    ] {
        if text.contains(word) {
            out.push(' ');
            out.push_str(alias);
        }
    }
    out
}

pub(crate) fn schema_terms(schema: &serde_json::Value, out: &mut String) {
    if let Some(desc) = schema.get("description").and_then(|v| v.as_str()) {
        out.push(' ');
        out.push_str(desc);
    }
    if let Some(props) = schema.get("properties").and_then(|v| v.as_object()) {
        for (name, child) in props {
            out.push(' ');
            out.push_str(name);
            schema_terms(child, out);
        }
    }
    for key in [
        "items",
        "additionalProperties",
        "anyOf",
        "oneOf",
        "allOf",
        "prefixItems",
    ] {
        if let Some(child) = schema.get(key) {
            if let Some(children) = child.as_array() {
                for child in children {
                    schema_terms(child, out);
                }
            } else {
                schema_terms(child, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p41_cover_all_terms_before_top_k_without_bypassing_access() {
        let mut docs = vec![
            "read_spreadsheet spreadsheet spreadsheet".to_string(),
            "export_report Export report as a spreadsheet".to_string(),
        ];
        docs.extend((0..1000).map(|i| format!("archive_report_{i} report")));
        let index = IndexCache::new().get(docs);
        let q = "spreadsheet report";
        assert_eq!(index.search(q, 1, |_| true), vec![1]);
        assert_eq!(index.search(q, 1, |i| i != 1), vec![0]);
        assert_eq!(index.search(q, 2, |_| true), vec![1, 0]);
        assert!(index.search(q, 5, |_| false).is_empty());
    }

    #[test]
    fn reuse_only_an_unchanged_catalog() {
        let cache = IndexCache::new();
        let index = cache.get(vec!["alpha".into()]);
        assert!(Arc::ptr_eq(&index, &cache.get(vec!["alpha".into()])));
        assert!(!Arc::ptr_eq(&index, &cache.get(vec!["beta".into()])));
    }
}
