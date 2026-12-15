//! FDX multi-link monitor state and rendering:
//! - Wide Fullscreen (`width >= 100` & expanded): right-hand split pane.
//! - Narrow Fullscreen / Inline: collapsible preview bar (`Ctrl+O` toggles drawer).
//! - Unified Composer mode cycling via `Shift+Tab` (`Command` -> `FdxSingle` -> `FdxAll`).

use std::collections::VecDeque;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use super::ansi::{self, truncate_right};
use super::theme::Theme;
use unicode_width::UnicodeWidthStr;

const MAX_FDX_LINES: usize = 1000;
pub(super) const WIDE_SPLIT_MIN_WIDTH: u16 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InputMode {
    Command,
    FdxSingle,
    FdxAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LinkSummary {
    pub name: String,
    pub open: bool,
}

pub(super) struct FdxView {
    pub active: bool,
    pub target: String,
    pub status: String,
    pub links: Vec<LinkSummary>,
    pub target_words: Vec<String>,
    pub expanded: bool,
    pub unread: usize,
    lines: VecDeque<Line<'static>>,
    scroll: usize,
    wrap_width: usize,
}

impl FdxView {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            target: "el2".into(),
            status: String::new(),
            links: Vec::new(),
            target_words: Vec::new(),
            expanded: true,
            unread: 0,
            lines: VecDeque::new(),
            scroll: 0,
            wrap_width: 0,
        }
    }

    pub(super) fn open(&mut self, target: String) {
        self.active = true;
        self.target = target;
        self.status = "Checking links".into();
        self.expanded = true;
        self.unread = 0;
        self.scroll = 0;
    }

    pub(super) fn close(&mut self) {
        self.active = false;
        self.links.clear();
        self.target_words.clear();
        self.status.clear();
        self.unread = 0;
        self.scroll = 0;
    }

    pub(super) fn update_status(&mut self, target: String, status: String) {
        self.target = target;
        self.links = parse_link_summaries(&status);
        self.status = status;
    }

    pub(super) fn set_words(&mut self, words: Vec<String>) {
        self.target_words = words;
    }

    pub(super) fn push_line(&mut self, raw: &str, theme: Theme, is_boundary: bool, focused: bool) {
        let base = if is_boundary {
            theme.dim()
        } else {
            theme.plain()
        };
        for line in ansi::parse_lines(raw, base, theme.color) {
            let styled = if is_boundary {
                line
            } else {
                style_fdx_line(&ansi::plain_text(&line), theme)
            };
            if self.lines.len() >= MAX_FDX_LINES {
                self.lines.pop_front();
            }
            if self.scrolled() {
                self.scroll = self
                    .scroll
                    .saturating_add(ansi::wrap_line(&styled, self.wrap_width, 1).len());
            }
            self.lines.push_back(styled);
            if !focused && !self.expanded {
                self.unread = self.unread.saturating_add(1);
            }
        }
    }

    pub(super) fn toggle_expanded(&mut self) {
        self.expanded = !self.expanded;
        if self.expanded {
            self.unread = 0;
        }
    }

    pub(super) fn mark_seen(&mut self) {
        self.unread = 0;
    }

    pub(super) fn link_names(&self) -> Vec<String> {
        if self.links.is_empty() {
            vec![self.target.clone()]
        } else {
            self.links.iter().map(|l| l.name.clone()).collect()
        }
    }

    pub(super) fn open_counts(&self) -> (usize, usize) {
        let total = self.links.len();
        let open = self.links.iter().filter(|l| l.open).count();
        (open, total)
    }

    pub(super) fn scrolled(&self) -> bool {
        self.scroll > 0
    }

    pub(super) fn scroll_up(&mut self, rows: usize) {
        self.scroll = self.scroll.saturating_add(rows);
    }

    pub(super) fn scroll_down(&mut self, rows: usize) {
        self.scroll = self.scroll.saturating_sub(rows);
    }

    pub(super) fn scroll_to_bottom(&mut self) {
        self.scroll = 0;
    }

    /// Height required when rendered as a horizontal drawer above the Composer.
    pub(super) fn drawer_height(&self) -> u16 {
        if !self.active {
            return 0;
        }
        if self.expanded { 10 } else { 3 }
    }

    /// Render the FDX panel inside `area` (used for both wide right-split pane and drawer).
    pub(super) fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        theme: Theme,
        paused_by: Option<&str>,
        focused: bool,
    ) {
        if area.is_empty() || !self.active {
            return;
        }
        let width = usize::from(area.width);
        let toggle_hint = if self.scrolled() {
            "End live · Ctrl+O".to_string()
        } else if self.expanded {
            "Ctrl+O collapse".to_string()
        } else if self.unread > 0 {
            format!("Ctrl+O expand (+{})", self.unread)
        } else {
            "Ctrl+O expand".to_string()
        };
        let hint_reserve = toggle_hint.width() + 2;
        let max_left = width.saturating_sub(hint_reserve);

        // Header line: link state indicators + always-visible toggle hint.
        let mut header = Vec::new();
        let mut used = 0usize;
        let title = if focused { " › FDX " } else { " FDX " };
        header.push(Span::styled(
            title,
            if focused {
                theme.magenta()
            } else {
                theme.bold()
            },
        ));
        used += title.width();

        if let Some(cmd) = paused_by {
            let text = truncate_right(&format!("· Paused ({cmd}) "), max_left.saturating_sub(used));
            used += unicode_width::UnicodeWidthStr::width(text.as_str());
            header.push(Span::styled(text, theme.yellow()));
        } else if !self.links.is_empty() {
            let mut hidden = 0usize;
            // Keep the destination visible even if other links overflow.
            let links = self
                .links
                .iter()
                .filter(|l| l.name == self.target)
                .chain(self.links.iter().filter(|l| l.name != self.target));
            for (idx, link) in links.enumerate() {
                let pill_w = 2 + unicode_width::UnicodeWidthStr::width(link.name.as_str()) + 2;
                let remaining_after = self.links.len() - idx - 1;
                let overflow_reserve = if remaining_after > 0 { 5 } else { 0 };
                if used + pill_w + overflow_reserve > max_left {
                    hidden = self.links.len() - idx;
                    break;
                }
                let (dot, dot_style) = if link.open {
                    ("● ", theme.green())
                } else {
                    ("○ ", theme.dim())
                };
                let name_style = if link.name == self.target && focused {
                    theme.magenta()
                } else if link.open {
                    theme.plain()
                } else {
                    theme.dim()
                };
                header.push(Span::styled(dot, dot_style));
                header.push(Span::styled(format!("{}  ", link.name), name_style));
                used += pill_w;
            }
            if hidden > 0 {
                let more = format!("+{hidden}");
                used += more.len();
                header.push(Span::styled(more, theme.dim()));
            }
        } else {
            let text = truncate_right(&self.status, max_left.saturating_sub(used));
            used += unicode_width::UnicodeWidthStr::width(text.as_str());
            header.push(Span::styled(text, theme.dim()));
        }

        if used + toggle_hint.width() < width {
            let pad = width - used - toggle_hint.width() - 1;
            header.push(Span::raw(" ".repeat(pad)));
            header.push(Span::styled(toggle_hint, theme.dim()));
        }
        Line::from(header).render(Rect::new(area.x, area.y, area.width, 1), buf);

        if area.height == 1 {
            return;
        }

        // Subtle divider when tall enough.
        let (log_y, log_height) = if area.height >= 4 {
            let rule = "─".repeat(width);
            Line::styled(rule, theme.dim())
                .render(Rect::new(area.x, area.y + 1, area.width, 1), buf);
            (area.y + 2, usize::from(area.height - 2))
        } else {
            (area.y + 1, usize::from(area.height - 1))
        };

        if log_height == 0 {
            return;
        }

        self.wrap_width = width.saturating_sub(1);
        let mut wrapped = Vec::new();
        for line in &self.lines {
            wrapped.extend(ansi::wrap_line(line, self.wrap_width, 1));
        }
        let total = wrapped.len();
        let max_scroll = total.saturating_sub(log_height);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
        let end = total.saturating_sub(self.scroll);
        let start = end.saturating_sub(log_height);
        for (row, line) in wrapped[start..end].iter().enumerate() {
            line.clone()
                .render(Rect::new(area.x, log_y + row as u16, area.width, 1), buf);
        }
    }
}

fn parse_link_summaries(status: &str) -> Vec<LinkSummary> {
    if status.starts_with("Waiting")
        || status.starts_with("Unavailable")
        || status.starts_with("Checking")
    {
        return Vec::new();
    }
    status
        .split(" · ")
        .filter_map(|part| {
            let (name, state) = part.rsplit_once(' ')?;
            match state {
                "open" => Some(LinkSummary {
                    name: name.to_string(),
                    open: true,
                }),
                "waiting" => Some(LinkSummary {
                    name: name.to_string(),
                    open: false,
                }),
                _ => None,
            }
        })
        .collect()
}

fn style_fdx_line(text: &str, theme: Theme) -> Line<'static> {
    let received = text.strip_prefix('<').or_else(|| {
        text.strip_prefix('[')?
            .split_once("] <")
            .map(|(_, rest)| rest)
    });
    let sent = text
        .split_once("> ")
        .filter(|(who, _)| !who.contains(char::is_whitespace));
    let payload = received
        .or_else(|| sent.map(|(_, rest)| rest))
        .unwrap_or(text);
    let prefix = &text[..text.len() - payload.len()];
    let style = if sent.is_some() && received.is_none() {
        theme.plain()
    } else {
        log_style(payload, theme, received.is_some())
    };
    if prefix.is_empty() {
        return Line::from(Span::styled(payload.to_owned(), style));
    }
    Line::from(vec![
        Span::styled(prefix.to_owned(), theme.dim()),
        Span::styled(payload.to_owned(), style),
    ])
}

fn log_style(payload: &str, theme: Theme, received: bool) -> ratatui::style::Style {
    let lower = payload.to_ascii_lowercase();
    let mut words = lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    if lower.starts_with("[stop] ")
        || words
            .clone()
            .any(|w| matches!(w, "error" | "err" | "fatal" | "panic" | "failed" | "fault"))
    {
        theme.red()
    } else if words.any(|w| matches!(w, "warn" | "warning" | "unavailable"))
        || lower.contains("waiting for")
        || lower.contains("not sent")
        || lower.contains("not read")
    {
        theme.yellow()
    } else if received {
        theme.plain()
    } else {
        theme.dim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollback_stays_put_when_wrapped_packets_arrive() {
        let mut view = FdxView::new();
        view.open("el2".into());
        let area = Rect::new(0, 0, 24, 5);
        let render = |view: &mut FdxView| {
            let mut buf = Buffer::empty(area);
            view.render(area, &mut buf, Theme::PLAIN, None, true);
            buf
        };
        view.push_line("one\ntwo\nthree\nfour", Theme::PLAIN, false, true);
        view.scroll_up(1);
        let before = render(&mut view);
        view.push_line(
            "< a packet that wraps onto several rows\nnext",
            Theme::PLAIN,
            false,
            true,
        );
        assert_eq!(before, render(&mut view));
        view.scroll_to_bottom();
        assert_ne!(before, render(&mut view));
    }

    #[test]
    fn quiet_packets_and_severity_colors() {
        let theme = Theme {
            color: true,
            ..Theme::PLAIN
        };
        for (text, style) in [
            ("[el2] < error bad request", theme.red()),
            ("< [ERROR] timeout", theme.red()),
            ("[stop] C0C1 stopped", theme.red()),
            ("< WARN: late", theme.yellow()),
            ("< ready", theme.plain()),
            ("< error_count=0", theme.plain()),
            ("guest> error", theme.plain()),
        ] {
            let line = style_fdx_line(text, theme);
            assert_eq!(ansi::plain_text(&line), text);
            assert_eq!(line.spans.last().unwrap().style, style);
            if line.spans.len() > 1 {
                assert_eq!(line.spans[0].style, theme.dim());
            }
            assert!(
                style_fdx_line(text, Theme::PLAIN)
                    .spans
                    .iter()
                    .all(|s| s.style == Theme::PLAIN.plain())
            );
        }
    }

    #[test]
    fn parses_multi_link_status_pills() {
        let parsed = parse_link_summaries("el2 open · guest0 open · guest1 waiting");
        assert_eq!(
            parsed,
            vec![
                LinkSummary {
                    name: "el2".into(),
                    open: true
                },
                LinkSummary {
                    name: "guest0".into(),
                    open: true
                },
                LinkSummary {
                    name: "guest1".into(),
                    open: false
                },
            ]
        );
    }
}
