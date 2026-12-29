//! The diff pane: unified and side-by-side views with syntax and word-level highlighting.
use super::layout::{UNI_GUTTER, inner};
use super::{
    ADD_BG, ADD_EMPH_BG, DEL_BG, DEL_EMPH_BG, HUNK_BG, PAD_BG, SELECT_BG, border_style, dim,
};
use crate::app::state::{AppState, Focus, PatchState};
use crate::diff::layout::{Row, TAB_WIDTH, ViewMode, display_text};
use crate::diff::model::{FileDiff, Hunk, Line as DLine, LineKind};
use crate::diff::words::{pair_lines, word_diff};
use crate::highlight::FileHighlight;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use std::collections::HashMap;

/// Columns of line-number gutter per pane in side-by-side: `{no:>5} {marker} `.
pub const SIDE_GUTTER: usize = 8;

fn base_bg(kind: LineKind) -> Option<Color> {
    match kind {
        LineKind::Add => Some(ADD_BG),
        LineKind::Del => Some(DEL_BG),
        _ => None,
    }
}

fn emph_bg(kind: LineKind) -> Option<Color> {
    match kind {
        LineKind::Add => Some(ADD_EMPH_BG),
        LineKind::Del => Some(DEL_EMPH_BG),
        _ => None,
    }
}

/// Per-line "this character changed" flags from word-level diffs, keyed by line index.
pub fn emphasis(hunk: &Hunk) -> HashMap<usize, Vec<bool>> {
    let mut out = HashMap::new();
    for p in pair_lines(hunk) {
        if let Some((l, r)) = word_diff(&hunk.lines[p.del].text, &hunk.lines[p.add].text) {
            let flags = |spans: Vec<crate::diff::words::Span>| -> Vec<bool> {
                spans
                    .iter()
                    .flat_map(|s| s.text.chars().map(move |_| s.changed))
                    .collect()
            };
            out.insert(p.del, flags(l));
            out.insert(p.add, flags(r));
        }
    }
    out
}

/// Styled display characters for a line: syntax colors over the diff background, word-level
/// emphasis on changed words, tabs expanded and carriage returns dropped.
pub fn styled_chars(
    l: &DLine,
    hl: Option<&[crate::highlight::HlSpan]>,
    emph: Option<&Vec<bool>>,
) -> Vec<(char, Style)> {
    let mut out: Vec<(char, Style)> = Vec::with_capacity(l.text.len());
    let mut col = 0usize;
    let mut span_i = 0usize;
    let mut span_end = hl.and_then(|h| h.first()).map_or(0, |s| s.len);
    for (ci, (byte, c)) in l.text.char_indices().enumerate() {
        let mut style = Style::default();
        if let Some(spans) = hl {
            while byte >= span_end && span_i + 1 < spans.len() {
                span_i += 1;
                span_end += spans[span_i].len;
            }
            if let Some(sp) = spans.get(span_i).filter(|_| byte < span_end) {
                style = style.fg(Color::Rgb(sp.fg.0, sp.fg.1, sp.fg.2));
                if sp.bold {
                    style = style.add_modifier(Modifier::BOLD);
                }
                if sp.italic {
                    style = style.add_modifier(Modifier::ITALIC);
                }
            }
        }
        let changed = emph.and_then(|e| e.get(ci)).copied().unwrap_or(false);
        let bg = if changed {
            emph_bg(l.kind)
        } else {
            base_bg(l.kind)
        };
        if let Some(bg) = bg {
            style = style.bg(bg);
        }
        match c {
            '\r' => {}
            '\t' => {
                let n = TAB_WIDTH - col % TAB_WIDTH;
                out.extend(std::iter::repeat_n((' ', style), n));
                col += n;
            }
            c => {
                out.push((c, style));
                col += 1;
            }
        }
    }
    out
}

fn to_spans(chars: &[(char, Style)], fill: Option<Color>, min_width: usize) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut cur = String::new();
    let mut cur_style: Option<Style> = None;
    for &(c, st) in chars {
        if cur_style != Some(st) {
            if let Some(s) = cur_style {
                spans.push(Span::styled(std::mem::take(&mut cur), s));
            }
            cur_style = Some(st);
        }
        cur.push(c);
    }
    if let Some(s) = cur_style {
        spans.push(Span::styled(cur, s));
    }
    // Pad so the diff background reaches the right edge.
    if let Some(bg) = fill
        && chars.len() < min_width
    {
        spans.push(Span::styled(
            " ".repeat(min_width - chars.len()),
            Style::default().bg(bg),
        ));
    }
    spans
}

fn marker(kind: LineKind) -> (&'static str, Color) {
    match kind {
        LineKind::Add => ("+", Color::Green),
        LineKind::Del => ("-", Color::Red),
        _ => (" ", Color::Gray),
    }
}

fn num(n: Option<u32>) -> String {
    n.map(|n| n.to_string()).unwrap_or_default()
}

struct Ctx<'a> {
    s: &'a AppState,
    file: &'a FileDiff,
    hl: Option<&'a FileHighlight>,
    emph: HashMap<usize, HashMap<usize, Vec<bool>>>,
}

impl<'a> Ctx<'a> {
    fn line(&mut self, hunk: usize, line: usize) -> Option<(&'a DLine, Vec<(char, Style)>)> {
        let h = self.file.hunks.get(hunk)?;
        let l = h.lines.get(line)?;
        let e = self.emph.entry(hunk).or_insert_with(|| emphasis(h));
        let spans = self.hl.and_then(|x| x.spans(hunk, line));
        Some((l, styled_chars(l, spans, e.get(&line))))
    }
}

fn gutter_style(selected: bool, cursor: bool) -> Style {
    let mut st = dim();
    if selected {
        st = st.bg(SELECT_BG);
    }
    if cursor {
        st = st
            .bg(Color::Rgb(80, 80, 80))
            .fg(Color::White)
            .add_modifier(Modifier::BOLD);
    }
    st
}

fn recolor(chars: &mut [(char, Style)], selected: bool) {
    if selected {
        for (_, st) in chars.iter_mut() {
            *st = st.bg(SELECT_BG);
        }
    }
}

fn hunk_line(h: &Hunk, width: usize, selected: bool, cursor: bool) -> Line<'static> {
    let bg = if selected { SELECT_BG } else { HUNK_BG };
    let mut text = h.header.clone();
    if text.chars().count() < width {
        text.push_str(&" ".repeat(width - text.chars().count()));
    }
    let mut st = Style::default().fg(Color::Cyan).bg(bg);
    if cursor {
        st = st.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    }
    Line::styled(text, st)
}

fn unified_lines(
    c: &mut Ctx,
    hunk: usize,
    line: usize,
    width: usize,
    selected: bool,
    cursor: bool,
) -> Vec<Line<'static>> {
    let Some((l, mut chars)) = c.line(hunk, line) else {
        return vec![Line::raw("")];
    };
    recolor(&mut chars, selected);
    let text_w = width.saturating_sub(UNI_GUTTER).max(1);
    let (m, mc) = marker(l.kind);
    let gst = gutter_style(selected, cursor);
    let fill = if selected {
        Some(SELECT_BG)
    } else {
        base_bg(l.kind)
    };
    let chunks: Vec<&[(char, Style)]> = if c.s.wrap {
        if chars.is_empty() {
            vec![&chars[..]]
        } else {
            chars.chunks(text_w).collect()
        }
    } else {
        vec![&chars[..chars.len().min(text_w)]]
    };
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, ch)| {
            let mut spans = if i == 0 {
                vec![
                    Span::styled(format!("{:>5} {:>5} ", num(l.old_no), num(l.new_no)), gst),
                    Span::styled(format!("{m} "), gst.fg(mc)),
                ]
            } else {
                vec![Span::styled(" ".repeat(UNI_GUTTER), gst)]
            };
            spans.extend(to_spans(ch, fill, text_w));
            Line::from(spans)
        })
        .collect()
}

fn side_pane(
    c: &mut Ctx,
    hunk: usize,
    idx: Option<usize>,
    left: bool,
    width: usize,
    selected: bool,
    cursor: bool,
) -> Vec<Span<'static>> {
    let text_w = width.saturating_sub(SIDE_GUTTER);
    let Some((l, mut chars)) = idx.and_then(|i| c.line(hunk, i)) else {
        return vec![Span::styled(" ".repeat(width), Style::default().bg(PAD_BG))];
    };
    recolor(&mut chars, selected);
    let (m, mc) = marker(l.kind);
    let no = if left { l.old_no } else { l.new_no };
    let gst = gutter_style(selected, cursor);
    let fill = if selected {
        Some(SELECT_BG)
    } else {
        base_bg(l.kind)
    };
    let mut spans = vec![
        Span::styled(format!("{:>5} ", num(no)), gst),
        Span::styled(format!("{m} "), gst.fg(mc)),
    ];
    spans.extend(to_spans(&chars[..chars.len().min(text_w)], fill, text_w));
    spans
}

fn message(f: &mut Frame, area: Rect, text: &str, style: Style) {
    f.render_widget(
        Paragraph::new(text.to_string())
            .style(style)
            .wrap(ratatui::widgets::Wrap { trim: false }),
        area,
    );
}

fn title(s: &AppState) -> String {
    match s.selected_entry() {
        Some(e) => {
            let view = if s.effective_view() == ViewMode::Side {
                "side-by-side"
            } else {
                "unified"
            };
            format!(" {} {} · {view} ", e.status.badge(), e.path)
        }
        None => " Diff ".into(),
    }
}

pub fn render(f: &mut Frame, area: Rect, s: &AppState) {
    let mut block = Block::default()
        .borders(Borders::ALL)
        .title(title(s))
        .border_style(border_style(s.focus == Focus::Diff));
    if s.current_file().is_some_and(|x| x.truncated) {
        block = block.title_bottom(Line::styled(
            format!(
                " patch truncated at {} lines · press L to load the rest ",
                crate::git::load::MAX_PATCH_LINES
            ),
            Style::default().fg(Color::Yellow),
        ));
    }
    f.render_widget(block, area);
    let area = inner(area);
    if area.width == 0 || area.height == 0 {
        return;
    }
    if let Some(e) = &s.load_error {
        return message(f, area, e, Style::default().fg(Color::Red));
    }
    if s.files.is_empty() {
        let t = if s.loading {
            "Loading…"
        } else {
            "No changes in this comparison."
        };
        return message(f, area, t, dim());
    }
    let file = match s.patch() {
        None | Some(PatchState::Loading) => return message(f, area, "Loading diff…", dim()),
        Some(PatchState::Failed(e)) => {
            return message(
                f,
                area,
                &format!("Could not load diff: {e}"),
                Style::default().fg(Color::Red),
            );
        }
        Some(PatchState::Ready(file)) => file.as_ref(),
    };
    if s.is_collapsed() {
        return message(f, area, "File collapsed. Press x to expand.", dim());
    }
    if file.binary {
        let size = |b: Option<u64>| b.map_or("-".to_string(), |n| format!("{n} bytes"));
        let t = match file.binary_sizes {
            Some((o, n)) => format!("Binary file ({} → {}). No textual diff.", size(o), size(n)),
            None => "Binary file. No textual diff.".to_string(),
        };
        return message(f, area, &t, Style::default().fg(Color::Yellow));
    }
    if file.hunks.is_empty() {
        let mut t = String::from("No textual changes.");
        if let (Some(o), Some(n)) = (&file.old_path, &file.new_path)
            && o != n
        {
            t.push_str(&format!("\nRenamed: {o} → {n}"));
        }
        if let Some((o, n)) = &file.mode_change {
            t.push_str(&format!("\nMode changed: {o} → {n}"));
        }
        return message(f, area, &t, dim());
    }

    let mut ctx = Ctx {
        s,
        file,
        hl: s
            .highlights
            .get(s.selected_path().unwrap_or(""))
            .map(|a| a.as_ref()),
        emph: HashMap::new(),
    };
    let width = area.width as usize;
    let sel = s.visual_range();
    let side = s.effective_view() == ViewMode::Side;
    for (idx, y0, h) in s.visible_rows() {
        let selected = sel.is_some_and(|(a, b)| idx >= a && idx <= b);
        let cursor = s.focus == Focus::Diff && idx == s.cursor;
        let rect = Rect::new(
            area.x,
            area.y + y0 as u16,
            area.width,
            (h as u16).min(area.height - y0 as u16),
        );
        let lines: Vec<Line<'static>> = match s.rows[idx] {
            Row::HunkHeader(hh) => vec![hunk_line(&file.hunks[hh], width, selected, cursor)],
            Row::Unified { hunk, line } => {
                unified_lines(&mut ctx, hunk, line, width, selected, cursor)
            }
            Row::Side { hunk, left, right } => {
                let hw = width.saturating_sub(1) / 2;
                let mut spans = side_pane(&mut ctx, hunk, left, true, hw, selected, cursor);
                spans.push(Span::styled("│", dim()));
                spans.extend(side_pane(
                    &mut ctx,
                    hunk,
                    right,
                    false,
                    width - 1 - hw,
                    selected,
                    cursor,
                ));
                vec![Line::from(spans)]
            }
        };
        let _ = side;
        f.render_widget(Paragraph::new(lines), rect);
    }
}

/// Plain text of a rendered display line (used by tests).
pub fn line_text(l: &Line) -> String {
    l.spans.iter().map(|s| s.content.as_ref()).collect()
}

#[allow(dead_code)]
fn _assert_display_text_in_scope() {
    let _ = display_text("");
}
