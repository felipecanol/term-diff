//! Thin wrapper around the `git` CLI.
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug)]
pub enum GitError {
    NotInstalled,
    NotARepo(PathBuf),
    BadRev(String),
    NoCommits,
    NoMergeBase(String, String),
    Failed {
        args: String,
        code: Option<i32>,
        stderr: String,
    },
    Io(String),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::NotInstalled => write!(f, "`git` was not found on PATH"),
            GitError::NotARepo(p) => write!(f, "not a Git repository: {}", p.display()),
            GitError::BadRev(r) => write!(f, "unknown revision or ref: {r}"),
            GitError::NoCommits => write!(f, "this repository has no commits yet"),
            GitError::NoMergeBase(a, b) => write!(f, "no merge base between {a} and {b}"),
            GitError::Failed { args, code, stderr } => {
                write!(f, "git {args} failed")?;
                if let Some(c) = code {
                    write!(f, " (exit {c})")?;
                }
                let s = stderr.trim();
                if !s.is_empty() {
                    write!(f, ": {s}")?;
                }
                Ok(())
            }
            GitError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for GitError {}

pub type Result<T> = std::result::Result<T, GitError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadState {
    Branch(String),
    Detached(String),
    Unborn,
}

#[derive(Debug, Clone)]
pub struct Repo {
    pub root: PathBuf,
}

fn base_command(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("--no-pager")
        .args(["-c", "core.quotepath=off"])
        .current_dir(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0");
    c
}

fn spawn_err(e: std::io::Error) -> GitError {
    if e.kind() == std::io::ErrorKind::NotFound {
        GitError::NotInstalled
    } else {
        GitError::Io(e.to_string())
    }
}

impl Repo {
    /// Find the repository containing `dir`.
    pub fn discover(dir: &Path) -> Result<Repo> {
        if !dir.is_dir() {
            return Err(GitError::Io(format!(
                "directory not found: {}",
                dir.display()
            )));
        }
        let out = base_command(dir)
            .args(["rev-parse", "--show-toplevel"])
            .stderr(Stdio::null())
            .output()
            .map_err(spawn_err)?;
        if !out.status.success() {
            return Err(GitError::NotARepo(dir.to_path_buf()));
        }
        let root = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
        Ok(Repo {
            root: PathBuf::from(root),
        })
    }

    fn command(&self) -> Command {
        base_command(&self.root)
    }

    /// Run git and return stdout as text (lossy UTF-8).
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let out = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(spawn_err)?;
        if !out.status.success() {
            return Err(GitError::Failed {
                args: args.join(" "),
                code: out.status.code(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn run_owned(&self, args: &[String]) -> Result<String> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run(&refs)
    }

    /// Run git, reading at most `max_bytes` of stdout. Returns (bytes, exceeded).
    pub fn run_limited(&self, args: &[String], max_bytes: usize) -> Result<(Vec<u8>, bool)> {
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(spawn_err)?;
        let mut stderr = child.stderr.take().unwrap();
        let err_thread = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });
        let mut buf = Vec::new();
        let stdout = child.stdout.take().unwrap();
        stdout
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| GitError::Io(e.to_string()))?;
        let exceeded = buf.len() > max_bytes;
        if exceeded {
            buf.truncate(max_bytes);
            let _ = child.kill();
        }
        let status = child.wait().map_err(|e| GitError::Io(e.to_string()))?;
        let stderr = err_thread.join().unwrap_or_default();
        if !exceeded && !status.success() {
            return Err(GitError::Failed {
                args: args.join(" "),
                code: status.code(),
                stderr,
            });
        }
        Ok((buf, exceeded))
    }

    fn ok(&self, args: &[&str]) -> bool {
        self.command()
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    pub fn has_commits(&self) -> bool {
        self.ok(&["rev-parse", "--verify", "-q", "HEAD"])
    }

    pub fn head_state(&self) -> HeadState {
        if let Ok(b) = self.run(&["symbolic-ref", "-q", "--short", "HEAD"]) {
            let b = b.trim();
            if !b.is_empty() {
                return if self.has_commits() {
                    HeadState::Branch(b.to_string())
                } else {
                    HeadState::Unborn
                };
            }
        }
        match self.run(&["rev-parse", "--short", "HEAD"]) {
            Ok(s) => HeadState::Detached(s.trim().to_string()),
            Err(_) => HeadState::Unborn,
        }
    }

    pub fn empty_tree(&self) -> String {
        self.run(&["hash-object", "-t", "tree", "/dev/null"])
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_string())
    }

    /// Resolve a revision to a full commit SHA.
    pub fn resolve_commit(&self, rev: &str) -> Result<String> {
        if rev.is_empty() || rev.starts_with('-') {
            return Err(GitError::BadRev(rev.to_string()));
        }
        let spec = format!("{rev}^{{commit}}");
        match self.run(&["rev-parse", "--verify", "-q", &spec]) {
            Ok(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
            _ => Err(GitError::BadRev(rev.to_string())),
        }
    }

    pub fn has_parent(&self, sha: &str) -> bool {
        self.ok(&["rev-parse", "--verify", "-q", &format!("{sha}^1")])
    }

    pub fn merge_base(&self, a: &str, b: &str) -> Result<String> {
        match self.run(&["merge-base", a, b]) {
            Ok(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
            _ => Err(GitError::NoMergeBase(a.to_string(), b.to_string())),
        }
    }

    /// True when the working tree or index differs from HEAD, or has untracked files.
    pub fn is_dirty(&self) -> bool {
        self.run(&["status", "--porcelain", "-z"])
            .map(|s| !s.is_empty())
            .unwrap_or(false)
    }

    pub fn blob_size(&self, rev: &str, path: &str) -> Option<u64> {
        self.run(&["cat-file", "-s", &format!("{rev}:{path}")])
            .ok()
            .and_then(|s| s.trim().parse().ok())
    }
}
