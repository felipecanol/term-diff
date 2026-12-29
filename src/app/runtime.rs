//! The impure shell around the pure `update`: terminal setup, the input thread, worker dispatch
//! over `mpsc`, and the main loop.
use super::msg::{AiOutput, Cmd, Loaded, Msg};
use super::state::{AppState, InitOptions, ToastKind};
use super::update::{start, toast, update};
use crate::ai::cache::ExplainCache;
use crate::ai::{CancelToken, ExplainError, Explainer};
use crate::config::{self, Config, DEFAULT_THEME};
use crate::git::Repo;
use crate::git::comparison::default_comparison;
use crate::git::load::{list_files, load_patch};
use crate::git::log::list_commits;
use crate::git::refs::list_refs;
use crate::git::{Comparison, Resolved};
use crate::highlight::{default_theme, highlight_file, load_theme};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use crossterm::execute;
use std::collections::HashMap;
use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use syntect::highlighting::Theme;

const TICK: Duration = Duration::from_millis(100);

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

struct Runtime {
    repo: Arc<Repo>,
    tx: Sender<Msg>,
    /// The comparison resolved for the current generation, shared with patch workers.
    resolved: Arc<Mutex<Option<(u64, Resolved)>>>,
    cache: Arc<Mutex<ExplainCache>>,
    explainer: Option<Arc<dyn Explainer>>,
    tokens: HashMap<u64, CancelToken>,
    theme: Arc<Theme>,
    /// No target was given: pick working tree vs last commit on the first load, off the UI
    /// thread, so the first frame never waits on `git status`.
    auto_start: bool,
    /// Generation of the initial load; its failure ends the program instead of showing a pane.
    first_load: Option<u64>,
}

impl Runtime {
    /// Run one command. Returns `true` when the app should quit.
    fn dispatch(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Quit => return true,
            Cmd::LoadComparison {
                generation,
                cmp,
                opts,
            } => {
                let first = self.first_load.is_none();
                if first {
                    self.first_load = Some(generation);
                }
                let auto = first && std::mem::take(&mut self.auto_start);
                let (repo, tx, shared) =
                    (self.repo.clone(), self.tx.clone(), self.resolved.clone());
                std::thread::spawn(move || {
                    let result = (|| -> Result<Box<Loaded>, String> {
                        let cmp = if auto { default_comparison(&repo) } else { cmp };
                        let resolved = Resolved::new(&repo, cmp).map_err(|e| e.to_string())?;
                        let files =
                            list_files(&repo, &resolved, opts).map_err(|e| e.to_string())?;
                        *shared.lock().unwrap() = Some((generation, resolved.clone()));
                        Ok(Box::new(Loaded {
                            resolved,
                            files,
                            head: repo.head_state(),
                            now: now(),
                        }))
                    })();
                    let _ = tx.send(Msg::ComparisonLoaded { generation, result });
                });
            }
            Cmd::LoadPatch {
                generation,
                entry,
                opts,
            } => {
                let (repo, tx, shared) =
                    (self.repo.clone(), self.tx.clone(), self.resolved.clone());
                std::thread::spawn(move || {
                    let resolved = match shared.lock().unwrap().as_ref() {
                        Some((g, r)) if *g == generation => r.clone(),
                        _ => return, // stale: a newer comparison replaced this one
                    };
                    let path = entry.path.clone();
                    let result =
                        load_patch(&repo, &resolved, &entry, opts).map_err(|e| e.to_string());
                    let _ = tx.send(Msg::PatchLoaded {
                        generation,
                        path,
                        result,
                    });
                });
            }
            Cmd::LoadCommits {
                generation,
                skip,
                limit,
            } => {
                let (repo, tx) = (self.repo.clone(), self.tx.clone());
                std::thread::spawn(move || {
                    let result =
                        list_commits(&repo, "HEAD", skip, limit).map_err(|e| e.to_string());
                    let _ = tx.send(Msg::CommitsLoaded {
                        generation,
                        skip,
                        result,
                    });
                });
            }
            Cmd::LoadRefs { generation } => {
                let (repo, tx) = (self.repo.clone(), self.tx.clone());
                std::thread::spawn(move || {
                    let result = list_refs(&repo).map_err(|e| e.to_string());
                    let _ = tx.send(Msg::RefsLoaded { generation, result });
                });
            }
            Cmd::Highlight {
                generation,
                path,
                file,
            } => {
                let (tx, theme) = (self.tx.clone(), self.theme.clone());
                std::thread::spawn(move || {
                    let hl = Arc::new(highlight_file(&file, &theme));
                    let _ = tx.send(Msg::Highlighted {
                        generation,
                        path,
                        hl,
                    });
                });
            }
            Cmd::Copy { text, what } => {
                // Synchronous: arboard is quick, and OSC 52 must not interleave with a frame.
                let result = crate::clipboard::copy(&text);
                let _ = self.tx.send(Msg::Copied { what, result });
            }
            Cmd::Explain {
                req,
                key,
                prompt,
                force,
            } => {
                let Some(explainer) = self.explainer.clone() else {
                    let _ = self.tx.send(Msg::AiDone {
                        req,
                        result: Err(ExplainError::Spawn("explain is not configured".into())),
                    });
                    return false;
                };
                {
                    let mut cache = self.cache.lock().unwrap();
                    if force {
                        cache.remove(&key);
                    } else if let Some(text) = cache.get(&key) {
                        let _ = self.tx.send(Msg::AiDone {
                            req,
                            result: Ok(AiOutput { text, cached: true }),
                        });
                        return false;
                    }
                }
                let token = CancelToken::new();
                self.tokens.insert(req, token.clone());
                let (tx, cache) = (self.tx.clone(), self.cache.clone());
                std::thread::spawn(move || {
                    let result = explainer.explain(&prompt, &token).map(|text| {
                        if !token.is_cancelled() {
                            cache.lock().unwrap().put(&key, &text);
                        }
                        AiOutput {
                            text,
                            cached: false,
                        }
                    });
                    let _ = tx.send(Msg::AiDone { req, result });
                });
            }
            Cmd::CancelExplain { req } => {
                if let Some(t) = self.tokens.remove(&req) {
                    t.cancel();
                }
            }
        }
        false
    }
}

fn restore_terminal() {
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
}

/// Run the TUI until the user quits.
pub fn run(repo: Repo, cmp: Option<Comparison>, side_by_side: bool) -> io::Result<()> {
    use std::io::IsTerminal;
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        return Err(io::Error::other(
            "an interactive terminal is required (stdin and stdout must be a TTY)",
        ));
    }
    let (config, warning) = Config::load();
    let explainer = crate::ai::from_config(&config.explain);
    let disk = if config.explain.disk_cache {
        config::cache_dir()
    } else {
        None
    };
    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = mpsc::channel();

    let size = crossterm::terminal::size().unwrap_or((120, 30));
    let mut state = AppState::new(InitOptions {
        comparison: cmp.clone().unwrap_or(Comparison::Head),
        side_by_side: side_by_side || config.ui.side_by_side,
        templates: config.prompt_templates(),
        explainer_id: explainer.as_ref().map(|e| e.id()),
        size,
    });
    if let Some(w) = warning {
        toast(&mut state, &w, ToastKind::Error);
    }
    let theme = load_theme(&config.ui.theme).unwrap_or_else(|| {
        let w = format!(
            "unknown ui.theme \"{}\", using {DEFAULT_THEME}",
            config.ui.theme
        );
        toast(&mut state, w, ToastKind::Error);
        default_theme()
    });

    let mut rt = Runtime {
        repo: Arc::new(repo),
        tx: tx.clone(),
        resolved: Arc::new(Mutex::new(None)),
        cache: Arc::new(Mutex::new(ExplainCache::new(disk))),
        explainer,
        tokens: HashMap::new(),
        theme: Arc::new(theme),
        auto_start: cmp.is_none(),
        first_load: None,
    };

    let mut terminal = ratatui::try_init()?;
    execute!(io::stdout(), EnableMouseCapture)?;
    // `ratatui::init` installed a hook that restores the screen; also release the mouse.
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        prev(info);
    }));

    // Input thread: forwards terminal events; it ends with the process.
    let input_tx = tx.clone();
    std::thread::spawn(move || {
        while let Ok(ev) = event::read() {
            let msg = match ev {
                Event::Key(k) => Msg::Key(k),
                Event::Mouse(m) => Msg::Mouse(m),
                Event::Resize(w, h) => Msg::Resize(w, h),
                _ => continue,
            };
            if input_tx.send(msg).is_err() {
                break;
            }
        }
    });

    let result = main_loop(&mut terminal, &mut state, &mut rt, &rx);
    restore_terminal();
    result
}

fn main_loop(
    terminal: &mut ratatui::DefaultTerminal,
    state: &mut AppState,
    rt: &mut Runtime,
    rx: &Receiver<Msg>,
) -> io::Result<()> {
    let mut quit = false;
    for cmd in start(state) {
        quit |= rt.dispatch(cmd);
    }
    while !quit && !state.quit {
        terminal.draw(|f| crate::ui::draw(f, state))?;
        let first = match rx.recv_timeout(TICK) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => Msg::Tick,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // Handle everything queued before redrawing so a burst of events costs one frame.
        let mut batch = vec![first];
        while batch.len() < 256 {
            match rx.try_recv() {
                Ok(m) => batch.push(m),
                Err(_) => break,
            }
        }
        for msg in batch {
            if let Msg::ComparisonLoaded {
                generation,
                result: Err(e),
            } = &msg
                && rt.first_load == Some(*generation)
            {
                return Err(io::Error::other(e.clone()));
            }
            if let Msg::AiDone { req, .. } = &msg {
                rt.tokens.remove(req);
            }
            for cmd in update(state, msg) {
                quit |= rt.dispatch(cmd);
            }
        }
    }
    Ok(())
}
