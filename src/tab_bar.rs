// SPDX-License-Identifier: MIT
//! Tab display preferences and drag/scroll behavior shared across views.
use crate::app::Editor;
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabButtons {
    pub(crate) pin: bool,
    pub(crate) close: bool,
}

pub(crate) const NAV_WIDTH: f32 = 75.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TabHit {
    pub(crate) index: usize,
    pub(crate) x: f32,
    pub(crate) width: f32,
    pub(crate) row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TabGeometry {
    pub(crate) length: f32,
    pub(crate) row_height: f32,
    pub(crate) max_rows: usize,
    pub(crate) vertical: bool,
    pub(crate) pad: f32,
}

impl Default for TabGeometry {
    fn default() -> Self {
        Self {
            length: 0.,
            row_height: 29.,
            max_rows: 1,
            vertical: false,
            pad: 0.,
        }
    }
}

impl TabGeometry {
    pub(crate) fn pointer(self, area: cpui::Rect, (x, y): (f32, f32)) -> (f32, f32) {
        if self.vertical {
            // The painted area is a clockwise rotation of the horizontal
            // strip. Hit-testing must follow the exact same transform.
            (y - area.y, (area.x + area.w - x - 0.001).max(0.))
        } else {
            (x - area.x, y - area.y)
        }
    }
}

#[derive(Default)]
pub(crate) struct TabStrip {
    pub(crate) first: usize,
    pub(crate) hits: Vec<TabHit>,
    pub(crate) hover: Option<(usize, bool)>,
    pub(crate) hover_nav: Option<usize>,
    pub(crate) geometry: TabGeometry,
    pub(crate) revealed: Option<u64>,
    end: usize,
    count: usize,
}

impl TabStrip {
    /// Pack whole tabs into successive rows. Reserve navigation at the
    /// trailing end of the first row only (right edge or bottom of the rail).
    /// Tabs remain ordered across row/column boundaries.
    pub(crate) fn reflow(
        &mut self,
        geometry: TabGeometry,
        entries: &[(usize, f32)],
        active: Option<(usize, u64)>,
    ) {
        let active = active.filter(|&(position, _)| position < entries.len());
        let mode_changed = self.geometry.vertical != geometry.vertical
            || self.geometry.max_rows != geometry.max_rows;
        let reveal = self.geometry != geometry || self.revealed != active.map(|a| a.1);
        if mode_changed {
            self.first = 0;
        }
        self.geometry = geometry;
        self.revealed = active.map(|a| a.1);
        self.count = entries.len();
        self.first = self.first.min(entries.len().saturating_sub(1));
        if reveal && let Some((active, _)) = active {
            self.first = self.first.min(active);
            // Find the nearest leading offset that includes the active tab
            // without repeatedly laying out unrelated tabs.
            if Self::pack(geometry, entries, self.first, None) <= active {
                // At most this many minimum-width tabs fit in the view.
                // Jump directly near the target in very long sessions.
                let capacity = ((geometry.length / 94.).ceil() as usize + 1) * geometry.max_rows;
                self.first = self.first.max(active.saturating_sub(capacity));
                while Self::pack(geometry, entries, self.first, None) <= active {
                    self.first += 1;
                }
            }
        }
        self.hits.clear();
        self.end = Self::pack(geometry, entries, self.first, Some(&mut self.hits));
    }

    fn pack(
        geometry: TabGeometry,
        entries: &[(usize, f32)],
        from: usize,
        mut output: Option<&mut Vec<TabHit>>,
    ) -> usize {
        let first_end = (geometry.length - NAV_WIDTH - 3.).max(geometry.pad + 1.);
        let mut row = 0;
        let mut x = geometry.pad;
        for (position, &(index, requested)) in entries.iter().enumerate().skip(from) {
            let mut limit = if row == 0 { first_end } else { geometry.length };
            let mut width = requested.min(limit - geometry.pad);
            if x + width > limit && x > geometry.pad {
                row += 1;
                if row >= geometry.max_rows {
                    return position;
                }
                x = geometry.pad;
                limit = geometry.length;
                width = requested.min(limit - geometry.pad).max(1.);
            }
            if let Some(out) = output.as_mut() {
                out.push(TabHit {
                    index,
                    x,
                    width,
                    row,
                });
            }
            x += width;
        }
        entries.len()
    }

    pub(crate) fn thickness(&self) -> f32 {
        let n = self.hits.last().map_or(1, |h| h.row + 1);
        n as f32 * self.geometry.row_height
    }

    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<TabHit> {
        if x < 0. || y < 0. {
            return None;
        }
        let row = (y / self.geometry.row_height) as usize;
        self.hits
            .iter()
            .copied()
            .find(|h| h.row == row && x >= h.x && x < h.x + h.width)
    }

    pub(crate) fn nav_hit(&self, x: f32, y: f32) -> Option<usize> {
        let offset = x - (self.geometry.length - NAV_WIDTH);
        (y >= 0. && y < self.geometry.row_height && (0. ..NAV_WIDTH).contains(&offset))
            .then(|| (offset / 25.) as usize)
    }

    pub(crate) fn can_scroll(&self, forward: bool) -> bool {
        if forward {
            self.end < self.count
        } else {
            self.first != 0
        }
    }

    pub(crate) fn scroll(&mut self, forward: bool) {
        if self.can_scroll(forward) {
            if forward {
                self.first += 1;
            } else {
                self.first -= 1;
            }
        }
    }
}

/// Original 16 px geometry for tab controls. Drawing a vector path
/// lets CPUI antialias at the display's logical-to-physical scale.
#[derive(Clone, Copy)]
pub(crate) enum TabGlyph {
    Pin,
    Pinned,
    Close,
    Previous,
    Next,
    Add,
}

impl TabGlyph {
    pub(crate) fn paint(
        self,
        f: &mut cpui::Frame<'_>,
        rect: cpui::Rect,
        color: cpui::Color,
        clip: cpui::Rect,
    ) {
        use cpui::{FillRule, LineCap, LineJoin, Path, StrokeStyle};
        let mut geometry = Path::new();
        let x = |n: f32| rect.x + n * rect.w / 16.;
        let y = |n: f32| rect.y + n * rect.h / 16.;
        let mut stroke = |points: &[(f32, f32)]| {
            if let Some((first, rest)) = points.split_first() {
                geometry.move_to(x(first.0), y(first.1));
                for &(a, b) in rest {
                    geometry.line_to(x(a), y(b));
                }
            }
        };
        match self {
            Self::Pin | Self::Pinned => {
                stroke(&[
                    (7.55, 2.15),
                    (13.7, 8.3),
                    (12.6, 9.45),
                    (10.55, 8.9),
                    (8.45, 11.0),
                    (6.35, 9.9),
                    (5.0, 7.6),
                    (7.05, 5.55),
                    (6.4, 3.3),
                    (7.55, 2.15),
                ]);
            }
            Self::Close => {
                stroke(&[(4.1, 4.1), (11.9, 11.9)]);
                stroke(&[(11.9, 4.1), (4.1, 11.9)]);
            }
            Self::Previous => stroke(&[(9.7, 4.0), (5.7, 8.0), (9.7, 12.0)]),
            Self::Next => stroke(&[(6.3, 4.0), (10.3, 8.0), (6.3, 12.0)]),
            Self::Add => {
                stroke(&[(3.4, 8.0), (12.6, 8.0)]);
                stroke(&[(8.0, 3.4), (8.0, 12.6)]);
            }
        }
        if matches!(self, Self::Pin | Self::Pinned) {
            geometry.close();
            if matches!(self, Self::Pinned) {
                f.fill_path(&geometry, FillRule::NonZero, color, clip);
            }
            geometry.move_to(x(6.6), y(9.4)).line_to(x(2.8), y(13.2));
        }
        f.stroke_path(
            &geometry,
            StrokeStyle::new(1.4)
                .cap(LineCap::Round)
                .join(LineJoin::Round),
            color,
            clip,
        );
    }
}

/// CPUI paints one strip horizontally. A left rail reuses that exact
/// paint path (including icons and Unicode shaping), then transposes its
/// native software buffer once; there is no browser or separate widget.
#[derive(Default)]
pub(crate) struct RotatedTabPaint {
    renderer: Option<cpui_render::Renderer>,
    rgba: Vec<u8>,
}

impl RotatedTabPaint {
    pub(crate) fn draw(
        &mut self,
        f: &mut cpui::Frame<'_>,
        area: cpui::Rect,
        background: cpui::Color,
        paint: impl FnMut(&mut cpui::Frame<'_>),
    ) {
        let scale = f.scale();
        if self.renderer.as_ref().is_none_or(|r| r.scale() != scale) {
            self.renderer = cpui_render::Renderer::offscreen(1., 1., scale, background).ok();
        }
        let Some(roller) = self.renderer.as_mut() else {
            f.rect(area, background);
            return;
        };
        roller.set_background(background);
        let snapshot = roller.draw_transparent(area.h, area.w, paint);
        let (w, h) = (snapshot.width as usize, snapshot.height as usize);
        self.rgba.resize(4 * w * h, 0);
        for (row, pixels) in snapshot.pixels.chunks_exact(w.max(1)).enumerate() {
            for (column, &pixel) in pixels.iter().enumerate() {
                let target = 4 * (column * h + h - 1 - row);
                let [a, r, g, b] = pixel.to_be_bytes();
                self.rgba[target..target + 4].copy_from_slice(&[r, g, b, a]);
            }
        }
        f.pixels_scaled(area, snapshot.height, snapshot.width, &self.rgba, area);
    }
}

impl Editor {
    pub(crate) fn active_tab_bar_pane(&self) -> Option<usize> {
        self.pane_groups
            .is_some()
            .then_some(usize::from(self.right))
    }

    /// Resolve the controls once for both painting and hit testing. Hiding
    /// controls never removes a saved pin or changes its close protection.
    pub(crate) fn tab_buttons(&self, index: usize, selected: bool, hovered: bool) -> TabButtons {
        let Some(tab) = self.tabs.get(index) else {
            return TabButtons {
                pin: false,
                close: false,
            };
        };
        let show = selected || hovered || self.prefs.tab_buttons_on_inactive;
        TabButtons {
            pin: self.prefs.tab_pin_controls
                && (tab.pinned || (show && !self.prefs.tab_pinned_icon_only)),
            close: show && self.prefs.tab_close_button && self.can_close_tab(index),
        }
    }

    pub(crate) fn display_tab_label<'a>(&self, name: &'a str) -> Cow<'a, str> {
        let n = self.prefs.tab_max_label;
        if n == 0 || name.graphemes(true).count() <= n {
            return Cow::Borrowed(name);
        }
        let mut head: String = name.graphemes(true).take(n.saturating_sub(3)).collect();
        head.push_str(&"..."[..n.min(3)]);
        Cow::Owned(head)
    }

    pub(crate) fn tab_strip(&self, pane: Option<usize>) -> &TabStrip {
        if let Some(group) = pane.and_then(|side| self.pane_groups.as_ref().map(|g| &g[side])) {
            &group.strip
        } else {
            &self.tab_strip
        }
    }

    pub(crate) fn tab_strip_mut(&mut self, pane: Option<usize>) -> &mut TabStrip {
        if let Some(group) = pane.and_then(|side| self.pane_groups.as_mut().map(|g| &mut g[side])) {
            &mut group.strip
        } else {
            &mut self.tab_strip
        }
    }

    pub(crate) fn tab_member_neighbor(
        &self,
        pane: Option<usize>,
        forward: bool,
        wrap: bool,
    ) -> Option<(usize, usize)> {
        let rows = pane.map_or_else(
            || (0..self.tabs.len()).collect(),
            |side| self.pane_members(side),
        );
        let active = pane.map_or(Some(self.current), |side| self.displayed_in_pane(side))?;
        let at = rows.iter().position(|&i| i == active)?;
        let next = if forward {
            (at + 1 < rows.len())
                .then_some(at + 1)
                .or_else(|| wrap.then_some(0))
        } else {
            at.checked_sub(1)
                .or_else(|| wrap.then_some(rows.len().saturating_sub(1)))
        }?;
        let other = rows[next];
        (other != active).then_some((active, other))
    }

    pub(crate) fn move_tab_neighbor(&mut self, pane: Option<usize>, forward: bool, wrap: bool) {
        let Some((active, other)) = self.tab_member_neighbor(pane, forward, wrap) else {
            return;
        };
        if self.tabs[active].pinned != self.tabs[other].pinned {
            return;
        }
        if let Some(side) = pane {
            self.reorder_pane_member(side, self.tabs[active].id, self.tabs[other].id);
        } else {
            self.move_tab(active, other);
        }
    }
}
