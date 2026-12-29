//! Pluggable AI explanation providers. v1 ships a shell-command provider.
pub mod cache;
pub mod command;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Cooperative cancellation flag shared between the UI and a worker.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplainError {
    Cancelled,
    Timeout(Duration),
    Failed {
        code: Option<i32>,
        stderr_tail: String,
    },
    Spawn(String),
    EmptyOutput,
}

impl fmt::Display for ExplainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExplainError::Cancelled => write!(f, "cancelled"),
            ExplainError::Timeout(d) => write!(f, "timed out after {}s", d.as_secs()),
            ExplainError::Failed { code, stderr_tail } => {
                match code {
                    Some(c) => write!(f, "command exited with status {c}")?,
                    None => write!(f, "command was terminated by a signal")?,
                }
                if !stderr_tail.is_empty() {
                    write!(f, "\n{stderr_tail}")?;
                }
                Ok(())
            }
            ExplainError::Spawn(e) => write!(f, "could not start command: {e}"),
            ExplainError::EmptyOutput => write!(f, "command produced no output"),
        }
    }
}

impl std::error::Error for ExplainError {}

/// Turns a prompt into an explanation. Implementations must honour `cancel` promptly.
pub trait Explainer: Send + Sync {
    /// Stable identifier included in cache keys (e.g. `cmd:claude -p`).
    fn id(&self) -> String;
    fn explain(&self, prompt: &str, cancel: &CancelToken) -> Result<String, ExplainError>;
}

/// Build the configured explainer, or `None` when explain is not configured.
pub fn from_config(cfg: &crate::config::ExplainConfig) -> Option<Arc<dyn Explainer>> {
    let cmd = cfg.command.as_deref()?.trim();
    if cmd.is_empty() {
        return None;
    }
    Some(Arc::new(command::CommandExplainer::new(
        cmd,
        Duration::from_secs(cfg.timeout_secs.max(1)),
    )))
}
