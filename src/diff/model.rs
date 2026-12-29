//! Core diff data model. No I/O.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Unmerged,
}

impl Status {
    pub fn badge(self) -> char {
        match self {
            Status::Added => 'A',
            Status::Modified => 'M',
            Status::Deleted => 'D',
            Status::Renamed => 'R',
            Status::Copied => 'C',
            Status::TypeChanged => 'T',
            Status::Unmerged => 'U',
        }
    }

    pub fn from_letter(c: char) -> Status {
        match c {
            'A' => Status::Added,
            'D' => Status::Deleted,
            'R' => Status::Renamed,
            'C' => Status::Copied,
            'T' => Status::TypeChanged,
            'U' => Status::Unmerged,
            _ => Status::Modified,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Del,
    /// `\ No newline at end of file`
    NoNewline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    /// Line content without the leading diff marker.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// Full `@@ -a,b +c,d @@ section` header.
    pub header: String,
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: Status,
    pub binary: bool,
    pub mode_change: Option<(String, String)>,
    pub hunks: Vec<Hunk>,
    pub truncated: bool,
    /// (old, new) sizes in bytes for binary files, when known.
    pub binary_sizes: Option<(Option<u64>, Option<u64>)>,
}

impl FileDiff {
    pub fn empty(path: &str) -> Self {
        FileDiff {
            old_path: Some(path.to_string()),
            new_path: Some(path.to_string()),
            status: Status::Modified,
            binary: false,
            mode_change: None,
            hunks: vec![],
            truncated: false,
            binary_sizes: None,
        }
    }

    /// The path to display: new path unless the file was deleted.
    pub fn path(&self) -> &str {
        match self.status {
            Status::Deleted => self.old_path.as_deref().or(self.new_path.as_deref()),
            _ => self.new_path.as_deref().or(self.old_path.as_deref()),
        }
        .unwrap_or("")
    }

    pub fn added(&self) -> usize {
        self.count(LineKind::Add)
    }

    pub fn deleted(&self) -> usize {
        self.count(LineKind::Del)
    }

    fn count(&self, k: LineKind) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .filter(|l| l.kind == k)
            .count()
    }
}

/// One entry of the file list (from `--raw` + `--numstat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub status: Status,
    pub path: String,
    pub old_path: Option<String>,
    /// `None` for binary files.
    pub added: Option<u32>,
    pub deleted: Option<u32>,
    pub binary: bool,
    pub untracked: bool,
}

impl FileEntry {
    pub fn label(&self) -> String {
        match &self.old_path {
            Some(o) if self.status == Status::Renamed || self.status == Status::Copied => {
                format!("{} -> {}", o, self.path)
            }
            _ => self.path.clone(),
        }
    }
}
