//! Clipboard delivery: the system clipboard via arboard, with OSC 52 as fallback
//! (and the first choice in SSH sessions, where the system clipboard is the wrong machine).
use crate::app::msg::CopyMethod;
use std::io::Write;

/// Most terminals drop OSC 52 payloads above roughly this many base64 bytes.
pub const OSC52_MAX_B64: usize = 100_000;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The OSC 52 "set clipboard" sequence; wrapped in a tmux passthrough when `tmux` is set.
pub fn osc52(text: &str, tmux: bool) -> String {
    let seq = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
    if tmux {
        // Inside tmux every ESC in the payload must be doubled.
        format!("\x1bPtmux;{}\x1b\\", seq.replace('\x1b', "\x1b\x1b"))
    } else {
        seq
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Env {
    pub ssh: bool,
    pub tmux: bool,
}

impl Env {
    pub fn detect() -> Env {
        let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
        Env {
            ssh: set("SSH_TTY") || set("SSH_CONNECTION"),
            tmux: set("TMUX"),
        }
    }
}

fn via_osc52(text: &str, env: Env, out: &mut dyn Write) -> Result<CopyMethod, String> {
    if base64(text.as_bytes()).len() > OSC52_MAX_B64 {
        return Err("selection is too large for the terminal clipboard (OSC 52)".into());
    }
    out.write_all(osc52(text, env.tmux).as_bytes())
        .and_then(|_| out.flush())
        .map_err(|e| format!("could not write OSC 52: {e}"))?;
    Ok(CopyMethod::Osc52)
}

/// Deliver `text`. `clip` sets the system clipboard; `out` is the terminal for OSC 52.
pub fn copy_with(
    text: &str,
    env: Env,
    clip: &dyn Fn(&str) -> Result<(), String>,
    out: &mut dyn Write,
) -> Result<CopyMethod, String> {
    if env.ssh {
        return via_osc52(text, env, out);
    }
    match clip(text) {
        Ok(()) => Ok(CopyMethod::Clipboard),
        Err(e) => via_osc52(text, env, out).map_err(|e2| format!("{e}; {e2}")),
    }
}

fn system_clip(text: &str) -> Result<(), String> {
    let mut c = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    c.set_text(text.to_string()).map_err(|e| e.to_string())
}

pub fn copy(text: &str) -> Result<CopyMethod, String> {
    copy_with(text, Env::detect(), &system_clip, &mut std::io::stdout())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn osc52_sequence_shape() {
        assert_eq!(osc52("hello", false), "\x1b]52;c;aGVsbG8=\x07");
    }

    #[test]
    fn osc52_is_wrapped_for_tmux_with_doubled_escapes() {
        let s = osc52("hello", true);
        assert_eq!(s, "\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x07\x1b\\");
    }

    #[test]
    fn utf8_is_encoded_as_bytes() {
        assert_eq!(
            base64("é日".as_bytes()),
            base64(&[0xc3, 0xa9, 0xe6, 0x97, 0xa5])
        );
    }

    #[test]
    fn local_session_uses_the_system_clipboard() {
        let mut out = Vec::new();
        let r = copy_with("x", Env::default(), &|_| Ok(()), &mut out);
        assert_eq!(r, Ok(CopyMethod::Clipboard));
        assert!(
            out.is_empty(),
            "no escape sequence when the clipboard works"
        );
    }

    #[test]
    fn remote_session_goes_straight_to_osc52() {
        let called = Cell::new(false);
        let mut out = Vec::new();
        let r = copy_with(
            "hi",
            Env {
                ssh: true,
                tmux: false,
            },
            &|_| {
                called.set(true);
                Ok(())
            },
            &mut out,
        );
        assert_eq!(r, Ok(CopyMethod::Osc52));
        assert!(!called.get());
        assert_eq!(String::from_utf8(out).unwrap(), osc52("hi", false));
    }

    #[test]
    fn clipboard_failure_falls_back_to_osc52_and_keeps_tmux_wrapping() {
        let mut out = Vec::new();
        let r = copy_with(
            "hi",
            Env {
                ssh: false,
                tmux: true,
            },
            &|_| Err("no display".into()),
            &mut out,
        );
        assert_eq!(r, Ok(CopyMethod::Osc52));
        assert_eq!(String::from_utf8(out).unwrap(), osc52("hi", true));
    }

    #[test]
    fn oversized_payloads_fail_with_a_clear_error() {
        let big = "x".repeat(OSC52_MAX_B64);
        let mut out = Vec::new();
        let e = copy_with(
            &big,
            Env {
                ssh: true,
                tmux: false,
            },
            &|_| Ok(()),
            &mut out,
        )
        .unwrap_err();
        assert!(e.contains("too large"));
        assert!(out.is_empty());
        let e = copy_with(
            &big,
            Env::default(),
            &|_| Err("no display".into()),
            &mut out,
        )
        .unwrap_err();
        assert!(e.contains("no display") && e.contains("too large"), "{e}");
    }

    #[test]
    fn write_errors_are_reported() {
        struct Bad;
        impl Write for Bad {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("closed"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let e = copy_with(
            "x",
            Env {
                ssh: true,
                tmux: false,
            },
            &|_| Ok(()),
            &mut Bad,
        )
        .unwrap_err();
        assert!(e.contains("closed"));
    }

    /// Manual check (macOS): `cargo test -- --ignored clipboard_roundtrip`.
    /// Saves the current text clipboard, copies through `copy()`, reads it back with `pbpaste`, restores it.
    #[test]
    #[ignore]
    #[cfg(target_os = "macos")]
    fn clipboard_roundtrip_with_pbpaste() {
        let paste = || {
            String::from_utf8(
                std::process::Command::new("pbpaste")
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap()
        };
        let saved = paste();
        let probe = "term_diff clipboard probe\n```diff\n-a\n+b\n```\n";
        let r = copy_with(
            probe,
            Env {
                ssh: false,
                tmux: false,
            },
            &system_clip,
            &mut Vec::new(),
        );
        let got = paste();
        let _ = system_clip(&saved);
        assert_eq!(r, Ok(CopyMethod::Clipboard));
        assert_eq!(got, probe);
    }
}
