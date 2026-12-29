//! Cache for explanations: always in memory, optionally on disk (opt-in).
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;

/// Bump when the explain prompt wording changes so stale entries are not reused.
pub const TEMPLATE_VERSION: &str = "v1";

/// Stable key: hex SHA-256 over explainer id, template version and exact prompt.
pub fn cache_key(explainer_id: &str, prompt: &str) -> String {
    let mut h = Sha256::new();
    for part in [explainer_id, TEMPLATE_VERSION, prompt] {
        h.update(part.as_bytes());
        h.update([0u8]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Default)]
pub struct ExplainCache {
    mem: HashMap<String, String>,
    /// `Some` only when disk caching is enabled.
    disk: Option<PathBuf>,
}

impl ExplainCache {
    pub fn new(disk_dir: Option<PathBuf>) -> Self {
        ExplainCache {
            mem: HashMap::new(),
            disk: disk_dir,
        }
    }

    pub fn disk_enabled(&self) -> bool {
        self.disk.is_some()
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        // Keys are hex digests; reject anything else defensively.
        if !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.disk.as_ref().map(|d| d.join(key))
    }

    pub fn get(&mut self, key: &str) -> Option<String> {
        if let Some(v) = self.mem.get(key) {
            return Some(v.clone());
        }
        let text = std::fs::read_to_string(self.path(key)?).ok()?;
        self.mem.insert(key.to_string(), text.clone());
        Some(text)
    }

    pub fn put(&mut self, key: &str, text: &str) {
        self.mem.insert(key.to_string(), text.to_string());
        if let Some(p) = self.path(key) {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, text);
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.mem.remove(key);
        if let Some(p) = self.path(key) {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_stable_and_hex() {
        let a = cache_key("cmd:claude -p", "prompt");
        assert_eq!(a, cache_key("cmd:claude -p", "prompt"));
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn key_changes_with_each_input() {
        let base = cache_key("cmd:a", "p");
        assert_ne!(base, cache_key("cmd:b", "p"));
        assert_ne!(base, cache_key("cmd:a", "p2"));
        assert_ne!(base, cache_key("cmd:a", "p "));
    }

    #[test]
    fn key_fields_cannot_collide_by_shifting_boundaries() {
        assert_ne!(cache_key("ab", "c"), cache_key("a", "bc"));
    }

    #[test]
    fn memory_cache_roundtrip_and_remove() {
        let mut c = ExplainCache::new(None);
        assert!(c.get("abc").is_none());
        c.put("abc", "text");
        assert_eq!(c.get("abc").as_deref(), Some("text"));
        c.remove("abc");
        assert!(c.get("abc").is_none());
    }

    #[test]
    fn nothing_is_written_when_disk_disabled() {
        let d = tempfile::tempdir().unwrap();
        let mut c = ExplainCache::new(None);
        c.put(&cache_key("a", "b"), "secret explanation");
        assert!(!c.disk_enabled());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn disk_cache_persists_across_instances() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("explain");
        let key = cache_key("a", "b");
        ExplainCache::new(Some(dir.clone())).put(&key, "saved");
        let mut fresh = ExplainCache::new(Some(dir.clone()));
        assert_eq!(fresh.get(&key).as_deref(), Some("saved"));
        fresh.remove(&key);
        assert!(ExplainCache::new(Some(dir)).get(&key).is_none());
    }

    #[test]
    fn put_replaces_existing_entry() {
        let d = tempfile::tempdir().unwrap();
        let mut c = ExplainCache::new(Some(d.path().to_path_buf()));
        let k = cache_key("a", "b");
        c.put(&k, "old");
        c.put(&k, "new");
        assert_eq!(
            ExplainCache::new(Some(d.path().to_path_buf()))
                .get(&k)
                .as_deref(),
            Some("new")
        );
    }

    #[test]
    fn non_hex_keys_never_touch_the_filesystem() {
        let d = tempfile::tempdir().unwrap();
        let mut c = ExplainCache::new(Some(d.path().to_path_buf()));
        c.put("../escape", "x");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }
}
