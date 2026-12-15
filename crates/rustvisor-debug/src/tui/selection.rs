//! Select visible terminal cells within the pane where the drag began.
use ratatui::{buffer::Buffer, layout::Rect, style::Modifier};
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Selection {
    screen: Buffer,
    drag: Option<Drag>,
}

struct Drag {
    pane: Rect,
    // Row first for reading-order comparisons.
    anchor: (u16, u16),
    end: (u16, u16),
}

impl Selection {
    pub fn remember(&mut self, buf: &Buffer) {
        self.screen.clone_from(buf);
    }

    pub fn start(&mut self, x: u16, y: u16, transcript: Rect, fdx: Rect) {
        let screen = self.screen.area;
        if !screen.contains((x, y).into()) {
            return;
        }
        let pane = [transcript, fdx]
            .into_iter()
            .find(|r| r.contains((x, y).into()))
            .unwrap_or(screen);
        self.drag = Some(Drag {
            pane,
            anchor: (y, x),
            end: (y, x),
        });
    }

    pub fn extend(&mut self, x: u16, y: u16) {
        if let Some(d) = &mut self.drag {
            d.end = (
                y.clamp(d.pane.y, d.pane.bottom() - 1),
                x.clamp(d.pane.x, d.pane.right() - 1),
            );
        }
    }

    pub fn is_click(&self, x: u16, y: u16) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|d| d.anchor == (y, x) && d.end == d.anchor)
    }

    pub fn cancel(&mut self) {
        self.drag = None;
    }

    // Keep the text under the pointer stable while live FDX packets arrive.
    pub fn paint(&mut self, buf: &mut Buffer) -> bool {
        if self.screen.area != buf.area {
            self.cancel();
        }
        let Some(d) = &self.drag else { return false };
        buf.clone_from(&self.screen);
        d.visit(&self.screen, |x, y, _| {
            buf[(x, y)].modifier.insert(Modifier::REVERSED);
        });
        true
    }

    pub fn finish(&mut self, x: u16, y: u16) -> Option<String> {
        self.extend(x, y);
        let d = self.drag.take()?;
        let mut rows = vec![String::new(); usize::from(d.anchor.0.abs_diff(d.end.0)) + 1];
        let first = d.anchor.0.min(d.end.0);
        d.visit(&self.screen, |_, y, s| {
            rows[usize::from(y - first)].push_str(s)
        });
        let text = rows
            .iter()
            .map(|s| s.trim_end())
            .collect::<Vec<_>>()
            .join("\n");
        (!text.trim().is_empty()).then_some(text)
    }
}

impl Drag {
    fn visit(&self, screen: &Buffer, mut visit: impl FnMut(u16, u16, &str)) {
        if self.anchor == self.end {
            return;
        }
        let start = self.anchor.min(self.end);
        let end = self.anchor.max(self.end);
        for y in start.0..=end.0 {
            let mut x = self.pane.x;
            while x < self.pane.right() && (y, x) <= end {
                let symbol = screen[(x, y)].symbol();
                // Ratatui pads a wide glyph with empty cells. Include it once,
                // even when the selection starts on its second column.
                let next = x.saturating_add(symbol.width().max(1) as u16);
                if (y, next) > start {
                    visit(x, y, symbol);
                }
                x = next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_drag_keeps_wide_glyphs_and_excludes_neighbor() {
        let screen = Buffer::with_lines(["abc│中文", "xyz│test"]);
        let mut sel = Selection::default();
        sel.remember(&screen);
        sel.start(6, 1, Rect::default(), Rect::new(4, 0, 4, 2));
        sel.extend(5, 0);
        let mut frame = Buffer::empty(screen.area);
        assert!(sel.paint(&mut frame));
        assert!(frame[(4, 0)].modifier.contains(Modifier::REVERSED));
        assert_eq!(sel.finish(5, 0).as_deref(), Some("中文\ntes"));
        sel.start(4, 0, Rect::default(), Rect::new(4, 0, 4, 2));
        assert_eq!(sel.finish(4, 0), None);
        sel.start(4, 0, Rect::default(), Rect::new(4, 0, 4, 2));
        assert_eq!(sel.finish(0, 1).as_deref(), Some("中文\nt"));
    }
}
