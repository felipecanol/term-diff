//! Keeps README.md honest: the keybinding table, the Copy-for-AI sample and the documented
//! configuration are all checked against the code.
use term_diff::app::keymap::readme_table;
use term_diff::config::Config;
use term_diff::diff::parse::parse_patch;
use term_diff::export::snippet::{ExportContext, Scope, snippet};

const README: &str = include_str!("../README.md");

const SAMPLE_PATCH: &str = "diff --git a/src/auth/session.rs b/src/auth/session.rs\n--- a/src/auth/session.rs\n+++ b/src/auth/session.rs\n@@ -10,4 +12,5 @@ fn refresh()\n   let ttl = cfg.ttl;\n-  if now > exp {\n+  if now >= exp - SKEW {\n+  // margin\n   return refresh(tok);\n";
const SAMPLE_PREFIX: &str = "Review this change for bugs:";

/// Text between `<!-- name:start -->` and `<!-- name:end -->`, trimmed of surrounding newlines.
fn section(name: &str) -> String {
    let start = format!("<!-- {name}:start -->");
    let end = format!("<!-- {name}:end -->");
    let a = README
        .find(&start)
        .unwrap_or_else(|| panic!("README is missing {start}"))
        + start.len();
    let b = README[a..]
        .find(&end)
        .unwrap_or_else(|| panic!("README is missing {end}"))
        + a;
    README[a..b].trim_matches('\n').to_string()
}

/// The contents of the first fenced block in `s` (any language).
fn fenced(s: &str) -> String {
    let mut lines = s.lines();
    let fence = lines.find(|l| l.starts_with("```")).expect("opening fence");
    let ticks = fence.chars().take_while(|c| *c == '`').count();
    let close = "`".repeat(ticks);
    let mut out = vec![];
    for l in lines {
        if l == close {
            break;
        }
        out.push(l);
    }
    out.join("\n")
}

fn sample_snippet() -> String {
    let ctx = ExportContext {
        label: "main...feature/auth".into(),
        merge_base: Some("a1b2c3d4e5".into()),
        ..Default::default()
    };
    let file = parse_patch(SAMPLE_PATCH).remove(0);
    snippet(&ctx, &file, &Scope::Hunk(0), Some(SAMPLE_PREFIX))
        .unwrap()
        .text
}

#[test]
fn keybinding_table_matches_the_keymap() {
    assert_eq!(
        section("keymap").trim(),
        readme_table().trim(),
        "README keybinding table is out of date; regenerate it with `cargo test --test readme -- --ignored print_keymap --nocapture`"
    );
}

#[test]
fn copy_for_ai_sample_matches_snippet_output() {
    let shown = fenced(&section("sample"));
    assert_eq!(shown.trim_end(), sample_snippet().trim_end());
}

#[test]
fn documented_configs_parse() {
    let mut n = 0;
    for part in README.split("<!-- config:start -->").skip(1) {
        let block = part.split("<!-- config:end -->").next().unwrap();
        let toml = fenced(block);
        let cfg = Config::parse(&toml)
            .unwrap_or_else(|e| panic!("documented config does not parse: {e}\n{toml}"));
        let _ = cfg.prompt_templates();
        n += 1;
    }
    assert!(
        n >= 4,
        "expected the claude, llm, ollama and template examples, found {n}"
    );
}

#[test]
fn documented_explain_commands_are_picked_up() {
    let claude = Config::parse(&fenced(&section("config-claude"))).unwrap();
    assert!(
        claude
            .explain
            .command
            .as_deref()
            .unwrap()
            .contains("claude -p")
    );
    assert!(term_diff::ai::from_config(&claude.explain).is_some());
}

#[test]
fn documented_themes_exist() {
    let list = README
        .split("Bundled themes:")
        .nth(1)
        .expect("theme list")
        .split("The theme only")
        .next()
        .unwrap();
    let names: Vec<&str> = list.split('`').skip(1).step_by(2).collect();
    assert_eq!(names.len(), 7);
    for n in names {
        assert!(term_diff::highlight::load_theme(n).is_some(), "{n}");
    }
}

#[test]
#[ignore]
fn print_keymap() {
    println!("{}", readme_table());
}

#[test]
#[ignore]
fn print_sample() {
    println!("{}", sample_snippet());
}
