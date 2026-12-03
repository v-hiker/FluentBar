use std::ops::Range;
use std::sync::Arc;

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};

use crate::config::Config;
use crate::i18n::Strings;
use crate::render::{
    draw_bitmap, draw_text, draw_text_clipped, fill_round_rect, stroke_round_rect, HitRect,
    RenderEngine, ThemePalette,
};
use crate::services::indexer::{is_recently_added_app, SearchEntry};

use crate::flyouts::app_icons::AppIcons;
use super::{clip_hit_y, draw_new_badge_pill, LetterSection, RightTarget, StartAction};

pub(super) const HEADER_HEIGHT: f32 = 32.0;
const GRID_COLUMNS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Rows {
    List,
    Grid,
}

impl Rows {
    fn step(self) -> f32 {
        if self == Self::Grid {
            86.0
        } else {
            42.0
        }
    }
    fn columns(self) -> usize {
        if self == Self::Grid {
            GRID_COLUMNS
        } else {
            1
        }
    }
    pub fn height(self, count: usize) -> f32 {
        count.div_ceil(self.columns()) as f32 * self.step()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Viewport {
    pub top: f32,
    pub bottom: f32,
}

impl Viewport {
    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(1.0)
    }

    pub fn clip(self, rect: HitRect) -> Option<HitRect> {
        clip_hit_y(rect, self.top, self.bottom)
    }

    pub fn push_clip(self, dc: &ID2D1DeviceContext, left: f32, right: f32) {
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left,
                    top: self.top,
                    right,
                    bottom: self.bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
    }
}

struct AppGroup {
    initial: char,
    items: Range<usize>,
    list_top: f32,
    grid_top: f32,
}

impl AppGroup {
    fn top(&self, rows: Rows) -> f32 {
        if rows == Rows::Grid {
            self.grid_top
        } else {
            self.list_top
        }
    }

    fn end(&self, rows: Rows) -> f32 {
        self.top(rows) + HEADER_HEIGHT + rows.height(self.items.len())
    }
}

pub(super) struct AppLayout {
    pub apps: Arc<[SearchEntry]>,
    groups: Vec<AppGroup>,
}

impl AppLayout {
    pub fn new(apps: Arc<[SearchEntry]>) -> Self {
        let mut groups = Vec::new();
        let (mut next_index, mut list_top, mut grid_top) = (0, 0.0, 0.0);
        for group in apps.chunk_by(|a, b| a.initial == b.initial) {
            let end = next_index + group.len();
            let section = AppGroup {
                initial: group[0].initial,
                items: next_index..end,
                list_top,
                grid_top,
            };
            list_top = section.end(Rows::List);
            grid_top = section.end(Rows::Grid);
            next_index = end;
            groups.push(section);
        }
        Self { apps, groups }
    }

    pub fn height(&self, rows: Rows) -> f32 {
        self.groups.last().map_or(0.0, |group| group.end(rows))
    }

    pub fn letter_sections(&self, rows: Rows, prefix: f32) -> Vec<LetterSection> {
        self.groups
            .iter()
            .map(|group| LetterSection {
                initial: group.initial,
                offset: prefix + group.top(rows),
            })
            .collect()
    }
}

fn visible_rows(view: Viewport, origin: f32, rows: Rows, count: usize) -> Range<usize> {
    let first = ((view.top - origin) / rows.step()).floor() as usize;
    let end = ((view.bottom - origin) / rows.step()).ceil() as usize;
    let total = count.div_ceil(rows.columns());
    first.min(total)..end.min(total)
}

pub(super) struct DrawApps<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub engine: &'a RenderEngine,
    pub palette: &'a ThemePalette,
    pub strings: &'a Strings,
    pub cfg: &'a Config,
    pub now_secs: u64,
    pub viewport: Viewport,
    pub x: f32,
    pub width: f32,
    pub rows: Rows,
    pub hovered: Option<usize>,
    pub icons: &'a mut AppIcons,
    pub hits: &'a mut Vec<(HitRect, StartAction)>,
    pub right_hits: &'a mut Vec<(HitRect, RightTarget)>,
}

impl DrawApps<'_> {
    pub fn groups(&mut self, layout: &AppLayout, origin: f32) {
        let first = layout
            .groups
            .partition_point(|group| origin + group.end(self.rows) <= self.viewport.top);
        for group in &layout.groups[first..] {
            let top = origin + group.top(self.rows);
            if top >= self.viewport.bottom {
                break;
            }
            self.heading(&group.initial.to_string(), top, 32.0);
            self.items(&layout.apps[group.items.clone()], top + HEADER_HEIGHT);
        }
    }

    fn heading(&mut self, text: &str, top: f32, width: f32) {
        let rect = HitRect::new(self.x, top + 2.0, width, 24.0);
        let row = HitRect::new(self.x, top, self.width, HEADER_HEIGHT);
        let Some(hit) = self.viewport.clip(row) else {
            return;
        };
        let hovered = self.hovered == Some(self.hits.len());
        let bg = if hovered {
            self.palette.card_hover
        } else {
            self.palette.card_bg
        };
        let background = if hovered { row } else { rect };
        fill_round_rect(
            self.dc,
            background.x,
            background.y,
            background.w,
            background.h,
            6.0,
            bg,
        );
        draw_text(
            self.dc,
            text,
            &self.engine.fonts.caption_bold,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            if hovered {
                self.palette.accent
            } else {
                self.palette.text_primary
            },
        );
        self.hits.push((hit, StartAction::OpenLetterJump));
    }

    fn items(&mut self, items: &[SearchEntry], origin: f32) {
        let columns = self.rows.columns();
        for row in visible_rows(self.viewport, origin, self.rows, items.len()) {
            let first = row * columns;
            let y = origin + row as f32 * self.rows.step();
            for (col, item) in items[first..(first + columns).min(items.len())]
                .iter()
                .enumerate()
            {
                self.item(item, y, col);
            }
        }
    }

    fn item(&mut self, item: &SearchEntry, y: f32, col: usize) {
        let grid = self.rows == Rows::Grid;
        let rect = if grid {
            let cell_width = ((self.width - 12.0) / GRID_COLUMNS as f32).max(1.0);
            HitRect::new(
                self.x + col as f32 * (cell_width + 4.0),
                y,
                cell_width,
                80.0,
            )
        } else {
            HitRect::new(self.x, y, self.width, 38.0)
        };
        let Some(hit) = self.viewport.clip(rect) else {
            return;
        };
        let pal = self.palette;
        let hovered = self.hovered == Some(self.hits.len());
        if hovered {
            fill_round_rect(self.dc, rect.x, rect.y, rect.w, rect.h, 8.0, pal.card_hover);
            stroke_round_rect(
                self.dc,
                rect.x + 0.5,
                rect.y + 0.5,
                rect.w - 1.0,
                rect.h - 1.0,
                8.0,
                1.0,
                pal.border,
            );
        }

        let icon_size = if grid { 30.0 } else { 24.0 };
        let icon_x = if grid {
            rect.x + (rect.w - icon_size) * 0.5
        } else {
            rect.x + 10.0
        };
        let icon_y = rect.y + if grid { 8.0 } else { 7.0 };
        if let Some(bitmap) = self.icons.get(&item.path) {
            draw_bitmap(
                self.dc,
                &bitmap,
                D2D_RECT_F {
                    left: icon_x,
                    top: icon_y,
                    right: icon_x + icon_size,
                    bottom: icon_y + icon_size,
                },
            );
        } else {
            let font = if grid {
                &self.engine.fonts.icon_md
            } else {
                &self.engine.fonts.icon_sm
            };
            draw_text(
                self.dc, "\u{E737}", font, icon_x, icon_y, icon_size, icon_size, pal.accent,
            );
        }

        let is_new = self.cfg.start_highlight_new_apps
            && is_recently_added_app(
                item.installed_secs,
                self.now_secs,
                self.cfg.start_new_app_days,
            );
        let badge = if is_new {
            let (x, y) = if grid {
                (rect.x + rect.w - 4.0, rect.y + 4.0)
            } else {
                (rect.x + rect.w - 10.0, rect.y + (rect.h - 15.0) * 0.5)
            };
            draw_new_badge_pill(
                self.engine,
                self.dc,
                self.strings.start_new_badge,
                x,
                y,
                pal,
            ) + 8.0
        } else {
            0.0
        };
        if grid {
            draw_text_clipped(
                self.dc,
                &item.name,
                &self.engine.fonts.start_pinned_label,
                rect.x + 4.0,
                rect.y + 44.0,
                (rect.w - 8.0).max(1.0),
                34.0,
                pal.text_primary,
            );
        } else {
            draw_text_clipped(
                self.dc,
                &item.name,
                &self.engine.fonts.body,
                rect.x + 44.0,
                rect.y,
                (rect.w - 54.0 - badge).max(1.0),
                rect.h,
                pal.text_primary,
            );
        }
        self.right_hits.push((
            hit,
            RightTarget::AllApp(item.name.clone(), item.path.clone()),
        ));
        self.hits
            .push((hit, StartAction::Launch(item.path.clone())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::indexer::EntryKind;

    #[test]
    fn groups_preserve_offsets_and_virtualize_rows_in_both_views() {
        let apps = ['A'; 18]
            .into_iter()
            .chain(['Z'; 5])
            .map(|initial| SearchEntry {
                initial,
                kind: EntryKind::App,
                name: initial.to_string(),
                path: Default::default(),
                subtitle: Default::default(),
                installed_secs: 0,
            })
            .collect::<Vec<_>>()
            .into();
        let layout = AppLayout::new(apps);
        assert_eq!(layout.letter_sections(Rows::List, 12.0)[1].offset, 800.0);
        assert_eq!(layout.letter_sections(Rows::Grid, 12.0)[1].offset, 474.0);
        assert_eq!(layout.height(Rows::Grid), 666.0);
        assert_eq!(
            visible_rows(
                Viewport {
                    top: 163.0,
                    bottom: 251.0
                },
                32.0,
                Rows::List,
                18
            ),
            3..6
        );
        assert_eq!(
            visible_rows(
                Viewport {
                    top: 200.0,
                    bottom: 220.0
                },
                32.0,
                Rows::Grid,
                18
            ),
            1..3
        );
    }
}
