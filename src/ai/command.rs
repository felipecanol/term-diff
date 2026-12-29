//! Explainer that pipes the prompt into a user-configured shell command.
use super::{CancelToken, ExplainError, Explainer};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct CommandExplainer {
    command: String,
    timeout: Duration,
}

impl CommandExplainer {
    pub fn new(command: &str, timeout: Duration) -> Self {
        CommandExplainer {
            command: command.to_string(),
            timeout,
        }
    }
}

fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".into())
}

#[cfg(unix)]
fn kill_tree(child: &mut Child) {
    // The child leads its own process group, so this reaches grandchildren too.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let _ = child.kill();
}

#[cfg(not(unix))]
fn kill_tree(child: &mut Child) {
    let _ = child.kill();
}

fn tail(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.trim_end().lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

impl Explainer for CommandExplainer {
    fn id(&self) -> String {
        format!("cmd:{}", self.command)
    }

    fn explain(&self, prompt: &str, cancel: &CancelToken) -> Result<String, ExplainError> {
        if cancel.is_cancelled() {
            return Err(ExplainError::Cancelled);
        }
        let mut cmd = Command::new(shell());
        cmd.arg("-c")
            .arg(&self.command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| ExplainError::Spawn(e.to_string()))?;

        // Feed stdin and drain outputs on their own threads so no pipe can block us.
        let mut stdin = child.stdin.take().unwrap();
        let prompt = prompt.to_string();
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(prompt.as_bytes());
        });
        let mut out = child.stdout.take().unwrap();
        let mut err = child.stderr.take().unwrap();
        let out_t = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = out.read_to_end(&mut b);
            b
        });
        let err_t = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = err.read_to_end(&mut b);
            b
        });

        let start = Instant::now();
        let outcome = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(e) => break Err(ExplainError::Spawn(e.to_string())),
            }
            if cancel.is_cancelled() {
                kill_tree(&mut child);
                let _ = child.wait();
                break Err(ExplainError::Cancelled);
            }
            if start.elapsed() >= self.timeout {
                kill_tree(&mut child);
                let _ = child.wait();
                break Err(ExplainError::Timeout(self.timeout));
            }
            std::thread::sleep(Duration::from_millis(10));
        };

        let _ = writer.join();
        let stdout = String::from_utf8_lossy(&out_t.join().unwrap_or_default()).into_owned();
        let stderr = String::from_utf8_lossy(&err_t.join().unwrap_or_default()).into_owned();
        let status = outcome?;
        if !status.success() {
            return Err(ExplainError::Failed {
                code: status.code(),
                stderr_tail: tail(&stderr, 8),
            });
        }
        let text = stdout.trim().to_string();
        if text.is_empty() {
            return Err(ExplainError::EmptyOutput);
        }
        Ok(text)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn run(cmd: &str, secs_ms: u64, prompt: &str) -> Result<String, ExplainError> {
        CommandExplainer::new(cmd, Duration::from_millis(secs_ms))
            .explain(prompt, &CancelToken::new())
    }

    #[test]
    fn success_returns_stdout_from_stdin() {
        assert_eq!(run("cat", 5000, "hello prompt\n").unwrap(), "hello prompt");
    }

    #[test]
    fn large_prompts_do_not_deadlock() {
        let big = "x".repeat(2_000_000);
        assert_eq!(run("cat", 20_000, &big).unwrap().len(), big.len());
    }

    #[test]
    fn failure_reports_code_and_stderr_tail() {
        match run("echo boom >&2; exit 3", 5000, "") {
            Err(ExplainError::Failed { code, stderr_tail }) => {
                assert_eq!(code, Some(3));
                assert_eq!(stderr_tail, "boom");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            run("false", 5000, ""),
            Err(ExplainError::Failed { code: Some(1), .. })
        ));
    }

    #[test]
    fn empty_output_is_an_error() {
        assert_eq!(run("true", 5000, "x"), Err(ExplainError::EmptyOutput));
    }

    #[test]
    fn missing_command_fails_cleanly() {
        assert!(matches!(
            run("definitely-not-a-real-command-xyz", 5000, ""),
            Err(ExplainError::Failed {
                code: Some(127),
                ..
            })
        ));
    }

    #[test]
    fn timeout_kills_the_command() {
        let t = Instant::now();
        assert!(matches!(
            run("sleep 30", 200, ""),
            Err(ExplainError::Timeout(_))
        ));
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn cancel_kills_the_whole_process_group_promptly() {
        let token = CancelToken::new();
        let t2 = token.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            t2.cancel();
        });
        let t = Instant::now();
        // A background grandchild holds the output pipes open; killing only the shell would hang.
        let r =
            CommandExplainer::new("sleep 30 & wait", Duration::from_secs(60)).explain("", &token);
        assert_eq!(r, Err(ExplainError::Cancelled));
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "took {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn pre_cancelled_token_never_spawns() {
        let token = CancelToken::new();
        token.cancel();
        let r = CommandExplainer::new("echo hi", Duration::from_secs(5)).explain("", &token);
        assert_eq!(r, Err(ExplainError::Cancelled));
    }

    #[test]
    fn id_includes_command() {
        assert_eq!(
            CommandExplainer::new("claude -p", Duration::from_secs(1)).id(),
            "cmd:claude -p"
        );
    }
}
