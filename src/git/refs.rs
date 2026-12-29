//! Branch listing.
use super::{Repo, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefInfo {
    pub name: String,
    pub kind: RefKind,
    pub current: bool,
}

pub fn parse_refs(out: &str) -> Vec<RefInfo> {
    out.lines()
        .filter_map(|l| {
            let mut f = l.split('\x1f');
            let name = f.next()?.to_string();
            let full = f.next()?;
            let head = f.next().unwrap_or("");
            // Skip symbolic "origin/HEAD" style refs.
            if name.is_empty() || name.ends_with("/HEAD") || name == "HEAD" {
                return None;
            }
            Some(RefInfo {
                name,
                kind: if full.starts_with("refs/remotes/") {
                    RefKind::Remote
                } else {
                    RefKind::Local
                },
                current: head.trim() == "*",
            })
        })
        .collect()
}

/// Local branches first (current one on top), then remote branches.
pub fn list_refs(repo: &Repo) -> Result<Vec<RefInfo>> {
    let out = repo.run(&[
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname:short)%1f%(refname)%1f%(HEAD)",
        "refs/heads",
        "refs/remotes",
    ])?;
    let mut v = parse_refs(&out);
    v.sort_by_key(|r| (r.kind == RefKind::Remote, !r.current));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_skips_symbolic_head() {
        let out = "main\x1frefs/heads/main\x1f*\nfeature/x\x1frefs/heads/feature/x\x1f \norigin/HEAD\x1frefs/remotes/origin/HEAD\x1f \norigin/main\x1frefs/remotes/origin/main\x1f \n";
        let v = parse_refs(out);
        assert_eq!(v.len(), 3);
        assert!(v[0].current);
        assert_eq!(v[2].kind, RefKind::Remote);
        assert!(v.iter().all(|r| !r.name.ends_with("/HEAD")));
    }
}
