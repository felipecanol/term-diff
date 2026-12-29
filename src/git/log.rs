//! Commit listing and formatting helpers.
use super::{Repo, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub sha: String,
    pub short: String,
    pub author: String,
    /// Author time, unix seconds.
    pub time: i64,
    pub subject: String,
}

pub const LOG_FORMAT: &str = "%H%x1f%h%x1f%an%x1f%at%x1f%s";

pub fn parse_commit(rec: &str) -> Option<CommitInfo> {
    let mut f = rec.split('\x1f');
    Some(CommitInfo {
        sha: f.next()?.trim().to_string(),
        short: f.next()?.to_string(),
        author: f.next()?.to_string(),
        time: f.next()?.parse().ok()?,
        subject: f.next().unwrap_or("").to_string(),
    })
    .filter(|c| !c.sha.is_empty())
}

pub fn parse_log(out: &str) -> Vec<CommitInfo> {
    out.split('\0')
        .map(|r| r.trim_start_matches('\n'))
        .filter(|r| !r.is_empty())
        .filter_map(parse_commit)
        .collect()
}

/// List up to `limit` commits reachable from `rev`, skipping the first `skip`.
pub fn list_commits(repo: &Repo, rev: &str, skip: usize, limit: usize) -> Result<Vec<CommitInfo>> {
    if !repo.has_commits() {
        return Ok(vec![]);
    }
    let fmt = format!("--format={LOG_FORMAT}");
    let skip_s = format!("--skip={skip}");
    let n = format!("-n{limit}");
    let out = repo.run(&["log", "-z", &fmt, &skip_s, &n, rev, "--"])?;
    Ok(parse_log(&out))
}

pub fn commit_info(repo: &Repo, rev: &str) -> Result<CommitInfo> {
    let fmt = format!("--format={LOG_FORMAT}");
    let out = repo.run(&["show", "-s", &fmt, rev, "--"])?;
    parse_commit(out.trim_end()).ok_or_else(|| super::GitError::BadRev(rev.to_string()))
}

/// "5 minutes ago", "2d ago", ... Compact relative time.
pub fn relative_time(now: i64, then: i64) -> String {
    let d = now - then;
    if d < 0 {
        return "in the future".into();
    }
    let (n, unit) = match d {
        0..=59 => return "just now".into(),
        60..=3599 => (d / 60, "m"),
        3600..=86_399 => (d / 3600, "h"),
        86_400..=2_591_999 => (d / 86_400, "d"),
        2_592_000..=31_535_999 => (d / 2_592_000, "mo"),
        _ => (d / 31_536_000, "y"),
    };
    format!("{n}{unit} ago")
}

/// Case-insensitive filter over hash, author and subject. Returns matching indices.
pub fn filter_commits(commits: &[CommitInfo], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    commits
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            q.is_empty()
                || c.sha.to_lowercase().starts_with(&q)
                || c.short.to_lowercase().contains(&q)
                || c.author.to_lowercase().contains(&q)
                || c.subject.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(short: &str, author: &str, subject: &str) -> CommitInfo {
        CommitInfo {
            sha: format!("{short}0000"),
            short: short.into(),
            author: author.into(),
            time: 0,
            subject: subject.into(),
        }
    }

    #[test]
    fn parses_log_records() {
        let out =
            "aaa1\x1fa1\x1fAnn\x1f100\x1ffirst\0bbb2\x1fb2\x1fBob\x1f200\x1fsecond: with colon\0";
        let v = parse_log(out);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].author, "Ann");
        assert_eq!(v[1].time, 200);
        assert_eq!(v[1].subject, "second: with colon");
    }

    #[test]
    fn relative_time_buckets() {
        assert_eq!(relative_time(100, 100), "just now");
        assert_eq!(relative_time(1000, 1000 - 300), "5m ago");
        assert_eq!(relative_time(100_000, 100_000 - 7200), "2h ago");
        assert_eq!(relative_time(1_000_000, 1_000_000 - 2 * 86_400), "2d ago");
        assert_eq!(
            relative_time(100_000_000, 100_000_000 - 3 * 2_592_000),
            "3mo ago"
        );
        assert_eq!(relative_time(100_000_000, 0), "3y ago");
    }

    #[test]
    fn filter_matches_hash_author_subject_case_insensitively() {
        let v = vec![
            c("abc1234", "Jane", "Fix TOKEN expiry"),
            c("def5678", "Bob", "Add readme"),
        ];
        assert_eq!(filter_commits(&v, ""), vec![0, 1]);
        assert_eq!(filter_commits(&v, "token"), vec![0]);
        assert_eq!(filter_commits(&v, "BOB"), vec![1]);
        assert_eq!(filter_commits(&v, "def5"), vec![1]);
        assert!(filter_commits(&v, "zzz").is_empty());
    }
}
