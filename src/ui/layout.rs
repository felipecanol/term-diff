//! Screen geometry shared by the renderer and mouse hit-testing (pure functions).
use ratatui::layout::Rect;

/// Columns before the diff text in the unified view: `old new marker `.
pub const UNI_GUTTER: usize = 14;
/// Below this terminal width side-by-side falls back to unified.
pub const SIDE_MIN_WIDTH: u16 = 120;
/// Smallest drawer (borders included).
pub const DRAWER_MIN: u16 = 6;
/// Rows always kept for the diff above the drawer.
pub const DIFF_MIN: u16 = 5;
pub const HEADER_HEIGHT: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Areas {
    pub header: Rect,
    pub files: Rect,
    pub diff: Rect,
    pub drawer: Option<Rect>,
    pub bar: Rect,
}

pub fn files_width(total: u16) -> u16 {
    (total / 4).clamp(20, 44).min(total.saturating_sub(10))
}

/// Drawer height for a right-hand column of `total` rows: the requested height, or about 40%
/// of the column by default, kept between `DRAWER_MIN` and what leaves `DIFF_MIN` for the diff.
pub fn drawer_height(total: u16, want: Option<u16>) -> u16 {
    let max = total.saturating_sub(DIFF_MIN).max(DRAWER_MIN);
    want.unwrap_or((total * 2 / 5).max(12))
        .clamp(DRAWER_MIN, max)
}

pub fn compute(area: Rect, drawer_open: bool, drawer_want: Option<u16>) -> Areas {
    let header_h = HEADER_HEIGHT.min(area.height);
    let bar_h = 1.min(area.height.saturating_sub(header_h));
    let body_h = area.height.saturating_sub(header_h + bar_h);
    let header = Rect::new(area.x, area.y, area.width, header_h);
    let body = Rect::new(area.x, area.y + header_h, area.width, body_h);
    let bar = Rect::new(area.x, area.y + header_h + body_h, area.width, bar_h);
    let fw = files_width(area.width);
    let files = Rect::new(body.x, body.y, fw, body.height);
    let right = Rect::new(body.x + fw, body.y, body.width - fw, body.height);
    let (diff, drawer) = if drawer_open && right.height >= DRAWER_MIN + DIFF_MIN {
        let h = drawer_height(right.height, drawer_want);
        let d = Rect::new(right.x, right.y + right.height - h, right.width, h);
        (
            Rect::new(right.x, right.y, right.width, right.height - h),
            Some(d),
        )
    } else {
        (right, None)
    };
    Areas {
        header,
        files,
        diff,
        drawer,
        bar,
    }
}

/// Inside a bordered block.
pub fn inner(r: Rect) -> Rect {
    Rect::new(
        r.x + 1,
        r.y + 1,
        r.width.saturating_sub(2),
        r.height.saturating_sub(2),
    )
}

pub fn contains(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_tile_the_screen() {
        let a = compute(Rect::new(0, 0, 100, 40), false, None);
        assert_eq!(a.header.height + a.files.height + a.bar.height, 40);
        assert_eq!(a.files.width + a.diff.width, 100);
        assert!(a.drawer.is_none());
    }

    #[test]
    fn drawer_takes_bottom_of_right_pane() {
        let a = compute(Rect::new(0, 0, 100, 40), true, None);
        let d = a.drawer.unwrap();
        assert_eq!(d.height, drawer_height(a.diff.height + d.height, None));
        assert!(d.height > 10, "default drawer is roomy");
        assert_eq!(a.diff.height + d.height, a.files.height);
    }

    #[test]
    fn tiny_terminals_do_not_panic() {
        for (w, h) in [(0, 0), (1, 1), (10, 3), (30, 5), (5, 50)] {
            let _ = compute(Rect::new(0, 0, w, h), true, None);
        }
    }
}
