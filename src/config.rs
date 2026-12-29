//! User configuration (`$XDG_CONFIG_HOME/term_diff/config.toml`).
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const DEFAULT_PROMPT: &str = "Explain this diff, potential bugs, and edge cases:";
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;
pub const DEFAULT_THEME: &str = "base16-ocean.dark";

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ExplainConfig {
    /// Shell command that reads the prompt on stdin and prints the explanation.
    pub command: Option<String>,
    pub timeout_secs: u64,
    pub disk_cache: bool,
}

impl Default for ExplainConfig {
    fn default() -> Self {
        ExplainConfig {
            command: None,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            disk_cache: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct TemplateConfig {
    pub name: String,
    pub prefix: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UiConfig {
    pub side_by_side: bool,
    /// Name of a bundled syntax highlighting theme.
    pub theme: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            side_by_side: false,
            theme: DEFAULT_THEME.into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub explain: ExplainConfig,
    pub templates: Vec<TemplateConfig>,
    pub ui: UiConfig,
}

/// A named prompt prefix for Copy for AI. `prefix == None` means "no prefix".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptTemplate {
    pub name: String,
    pub prefix: Option<String>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn load_from(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(t) => Config::parse(&t).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Load from the default location. On error returns defaults plus a warning message.
    pub fn load() -> (Config, Option<String>) {
        match config_path() {
            Some(p) => match Config::load_from(&p) {
                Ok(c) => (c, None),
                Err(w) => (Config::default(), Some(format!("config ignored: {w}"))),
            },
            None => (Config::default(), None),
        }
    }

    /// Templates cycled by `Y`: configured ones (or the built-in default), then "none".
    pub fn prompt_templates(&self) -> Vec<PromptTemplate> {
        let mut v: Vec<PromptTemplate> = if self.templates.is_empty() {
            vec![PromptTemplate {
                name: "default".into(),
                prefix: Some(DEFAULT_PROMPT.into()),
            }]
        } else {
            self.templates
                .iter()
                .map(|t| PromptTemplate {
                    name: t.name.clone(),
                    prefix: Some(t.prefix.clone()),
                })
                .collect()
        };
        v.push(PromptTemplate {
            name: "none".into(),
            prefix: None,
        });
        v
    }
}

fn dir_from(env_var: &str, home_rel: &[&str]) -> Option<PathBuf> {
    if let Some(x) = std::env::var_os(env_var).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(x));
    }
    let mut p = PathBuf::from(std::env::var_os("HOME")?);
    p.extend(home_rel);
    Some(p)
}

pub fn config_path() -> Option<PathBuf> {
    Some(
        dir_from("XDG_CONFIG_HOME", &[".config"])?
            .join("term_diff")
            .join("config.toml"),
    )
}

pub fn cache_dir() -> Option<PathBuf> {
    Some(
        dir_from("XDG_CACHE_HOME", &[".cache"])?
            .join("term_diff")
            .join("explain"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        let c = Config::load_from(&d.path().join("nope.toml")).unwrap();
        assert_eq!(c, Config::default());
        assert!(c.explain.command.is_none());
        assert_eq!(c.explain.timeout_secs, 60);
        assert!(!c.explain.disk_cache);
    }

    #[test]
    fn partial_config_fills_defaults() {
        let c = Config::parse("[explain]\ncommand = \"claude -p\"\n").unwrap();
        assert_eq!(c.explain.command.as_deref(), Some("claude -p"));
        assert_eq!(c.explain.timeout_secs, 60);
        assert!(!c.ui.side_by_side);
        assert_eq!(c.ui.theme, "base16-ocean.dark");
    }

    #[test]
    fn full_config_parses() {
        let c = Config::parse(
            "[explain]\ncommand = \"llm -m x\"\ntimeout_secs = 5\ndisk_cache = true\n\n[[templates]]\nname = \"review\"\nprefix = \"Review:\"\n\n[ui]\nside_by_side = true\n",
        )
        .unwrap();
        assert_eq!(c.explain.timeout_secs, 5);
        assert!(c.explain.disk_cache && c.ui.side_by_side);
        let t = c.prompt_templates();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].name, "review");
        assert_eq!(t[1].prefix, None);
    }

    #[test]
    fn invalid_config_is_an_error_and_load_from_reports_path() {
        assert!(Config::parse("explain = 5").is_err());
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.toml");
        std::fs::write(&p, "[explain\n").unwrap();
        let e = Config::load_from(&p).unwrap_err();
        assert!(e.contains("c.toml"));
    }

    #[test]
    fn built_in_template_when_none_configured() {
        let t = Config::default().prompt_templates();
        assert_eq!(t[0].prefix.as_deref(), Some(DEFAULT_PROMPT));
        assert_eq!(t.last().unwrap().prefix, None);
    }
}
