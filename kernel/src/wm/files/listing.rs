//! Explorer list rows and grid cards. File types are hints from cached names;
//! opening a document still validates its contents.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Folder,
    Text,
    Markdown,
    Config,
    Table,
    Image,
    File,
}

impl Kind {
    pub(super) fn of(name: &str, folder: bool) -> Self {
        if folder {
            return Self::Folder;
        }
        let Some((_, ext)) = name.rsplit_once('.') else { return Self::File };
        for (kind, extensions) in [
            (Self::Text, &["txt", "log"][..]),
            (Self::Markdown, &["md"][..]),
            (Self::Config, &["cfg", "conf", "ini"][..]),
            (Self::Table, &["csv"][..]),
            (Self::Image, &["qoi", "png", "jpg", "jpeg", "bmp"][..]),
        ] {
            if extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
                return kind;
            }
        }
        Self::File
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Folder => "Folder",
            Self::Text => "Text",
            Self::Markdown => "Markdown",
            Self::Config => "Config",
            Self::Table => "Table",
            Self::Image => "Image",
            Self::File => "File",
        }
    }

    fn tint(self) -> u32 {
        match self {
            Self::Folder => 0xEDCC8B,
            Self::Text => ACCENTS[2],
            Self::Markdown => ACCENTS[0],
            Self::Config => ACCENTS[3],
            Self::Table => ACCENTS[1],
            Self::Image => 0xF5AAD5,
            Self::File => MUTED,
        }
    }

    pub(super) fn draw_icon(self, f: &mut [u32], stride: usize, h: usize, x: i32, y: i32) {
        let tint = self.tint();
        let shadow = blend(WINDOW_BG, tint, 150);
        if self == Self::Folder {
            rounded_rect(f, stride, h, x, y + 1, 10, 8, 2, shadow);
            rounded_rect(f, stride, h, x, y + 4, 20, 13, 3, shadow);
            rounded_rect(f, stride, h, x + 1, y + 7, 18, 10, 2, tint);
        } else {
            rounded_rect(f, stride, h, x + 2, y, 15, 18, 3, shadow);
            rounded_rect(f, stride, h, x + 3, y + 1, 13, 16, 2, tint);
            fill(f, stride, h, x + 11, y + 1, 5, 4, shadow);
            fill(f, stride, h, x + 6, y + 8, 7, 2, shadow);
            fill(f, stride, h, x + 6, y + 12, 5, 1, shadow);
        }
    }
}

/// Keep the extension visible when a name is too wide for its row or card.
fn filename(f: &mut [u32], stride: usize, h: usize, x: i32, y: i32, right: i32, name: &str, folder: bool) {
    if ui_art::text_width(name) <= right - x {
        draw_text(f, stride, h, x, y, right, name, FG);
        return;
    }
    let suffix = if folder { "" } else { name.rfind('.').map_or("", |i| &name[i..]) };
    let dots = ui_art::text_width("...");
    let suffix = if ui_art::text_width(suffix) + dots + 20 <= right - x { suffix } else { "" };
    let limit = right - dots - ui_art::text_width(suffix);
    let mut end_x = x;
    let mut end = 0;
    for (i, c) in name.char_indices() {
        let next = i + c.len_utf8();
        let width = ui_art::text_width(&name[i..next]);
        if end_x + width > limit {
            break;
        }
        end_x += width;
        end = next;
    }
    draw_text(f, stride, h, x, y, limit, &name[..end], FG);
    draw_text(f, stride, h, end_x, y, right, "...", FG);
    draw_text(f, stride, h, end_x + dots, y, right, suffix, FG);
}

impl Files {
    pub(super) fn cell(&self, w: &Window, top: i32, offset: usize) -> Rect {
        let cols = self.columns(w);
        let width = (w.w - 24) / cols;
        Rect::new(
            w.x + 12 + (offset % cols * width) as i32,
            top + (offset / cols) as i32 * self.cell_height(w),
            width,
            self.cell_height(w) as usize,
        )
    }

    pub(super) fn mark_box(&self, cell: Rect) -> Rect {
        Rect::new(cell.right() - 23, cell.y + if self.tab.view.grid { 6 } else { 4 }, 16, 16)
    }

    pub(super) fn draw_entries(&self, f: &mut [u32], stride: usize, h: usize, w: &Window, accent: u32) {
        let (top, capacity, first) = self.list_geometry(w);
        let (mx, my) = mouse::position();
        for (offset, (name, folder)) in self.entries.iter().skip(first).take(capacity).enumerate() {
            let cell = self.cell(w, top, offset);
            let hovered = self.mode == Mode::Browse && cell.contains(mx, my);
            let current = first + offset == self.selected;
            let marked = self.marked.contains(name);
            let grid = self.tab.view.grid;
            let rect = Rect::new(
                cell.x,
                cell.y,
                cell.w - if grid { 4 } else { 0 },
                cell.h - if grid { 4 } else { 1 },
            );
            let surface = if current {
                blend(CARD_BG, accent, 52)
            } else if hovered {
                MENU_TILE_HOVER
            } else {
                CARD_BG
            };
            if current || grid {
                let rim = if current {
                    accent
                } else if hovered {
                    DIM
                } else {
                    CARD_LINE
                };
                voryael_ui::paint::panel(f, stride, rect, 7, rim, surface);
            } else if hovered || offset % 2 == 1 {
                rounded_rect(f, stride, h, rect.x, rect.y, rect.w, rect.h, 4, surface);
            }

            let kind = Kind::of(name, *folder);
            let checkbox = self.mark_box(cell);
            let (x, y) = (cell.x, cell.y);
            if grid && cell.h > 24 {
                rounded_rect(f, stride, h, x + 7, y + 4, 30, 24, 6, blend(SEARCH_BG, kind.tint(), 32));
                kind.draw_icon(f, stride, h, x + 12, y + 7);
                draw_text(f, stride, h, x + 43, y + 6, checkbox.x - 2, kind.label(), kind.tint());
                filename(f, stride, h, x + 8, y + 30, rect.right() - 6, name, *folder);
            } else if grid {
                filename(f, stride, h, x + 8, y + 1, checkbox.x - 4, name, *folder);
            } else {
                kind.draw_icon(f, stride, h, x + 8, y + 3);
                let type_x = rect.right() - KIND_COLUMN;
                draw_text(f, stride, h, type_x, y + 2, checkbox.x - 2, kind.label(), kind.tint());
                filename(f, stride, h, x + 36, y + 2, type_x - 8, name, *folder);
            }
            if marked || hovered || current {
                voryael_ui::paint::panel(
                    f,
                    stride,
                    checkbox,
                    4,
                    if marked { ACCENTS[1] } else { DIM },
                    if marked { ACCENTS[1] } else { SEARCH_BG },
                );
                if marked {
                    let (x, y) = (checkbox.x, checkbox.y);
                    draw_line(f, stride, h, x + 3, y + 8, x + 6, y + 11, WINDOW_BG);
                    draw_line(f, stride, h, x + 6, y + 11, x + 12, y + 4, WINDOW_BG);
                }
            }
        }
        if capacity > 0 && capacity < self.entries.len() {
            let cols = self.columns(w);
            let visible = capacity / cols;
            let total = self.entries.len().div_ceil(cols);
            let track = visible * self.cell_height(w) as usize;
            let thumb = (track * visible / total).max(5);
            let offset = (track - thumb) * (first / cols) / (total - visible);
            rounded_rect(f, stride, h, w.x + w.w as i32 - 8, top, 3, track, 1, SEARCH_BG);
            rounded_rect(f, stride, h, w.x + w.w as i32 - 8, top + offset as i32, 3, thumb, 1, DIM);
        }
    }
}
