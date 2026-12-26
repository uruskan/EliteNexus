//! The Elite Nexus component library (see theme.rs for colours and type, docs/DESIGN.md › Components for which to use
//! where): cards, grouped lists in the style of System Settings, segmented controls and tabs, switches, buttons, badges,
//! meters, tables. The kit page (`--page Kit`) shows each one in each of its states.

use crate::theme::{corner, display, pal, role, size, space, Role, Weight};
use egui::{Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, Ui, Vec2, WidgetInfo, WidgetType};

/// A figure in a row of figures ([`stat`]): the canvas's in-card figures, a size between `HEADING` and `PAGE_TITLE`.
const STAT_VALUE: Role = Role { size: 22.0, line: 28.0, tracking: -0.02, ..role::HEADING };
/// A figure's unit: smaller than the figure and `DIM` (`19.6 ly`).
const UNIT: Role = Role { weight: Weight::Medium, ..role::SECONDARY };
/// What a figure is, under it; a source note: 12 pt Regular `DIM`.
const CAPTION: Role = Role { size: 12.0, line: 17.0, ..role::SECONDARY };
/// A button's text, Medium; the primary and destructive buttons' are SemiBold.
const BUTTON_LABEL: Role = Role { weight: Weight::Medium, ..role::BODY };
/// Buttons, chips and pills: within the 28 to 36 pt of docs/DESIGN.md, the height the app's rows were laid out for.
const CONTROL_H: f32 = 30.0;

// ---------------------------------------------------------------------------------------------
// Surfaces

/// The card surface: a flat rounded panel one step lighter than the window, with no border.
pub fn card_frame() -> Frame {
    Frame::new().fill(pal::CARD).corner_radius(corner::CARD).inner_margin(Margin::same(space::CARD_PAD as i8))
}

/// A popover's surface (the alert history): a card that floats, with the theme's window rim and popup shadow.
pub fn popover_frame(style: &egui::Style) -> Frame {
    Frame::popup(style).fill(pal::CARD).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(16))
}

/// A titled card. Its title is small, SemiBold and `DIM` (`role::CARD_TITLE`): what the card holds reads first.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_with(ui, title, |_| {}, add)
}

/// A card with extra widgets right-aligned in the title row.
pub fn card_with<R>(ui: &mut Ui, title: &str, title_right: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> R {
    card_impl(ui, |ui| {
        if !title.is_empty() {
            ui.horizontal(|ui| {
                ui.label(role::CARD_TITLE.text(title));
                ui.with_layout(Layout::right_to_left(Align::Center), title_right);
            });
            ui.add_space(space::S8);
        }
        add(ui)
    })
}

/// A card whose title and subtle 1-pt rim carry a semantic colour (`pal::CYAN`, `pal::GOLD`, `pal::PURPLE`, etc.).
pub fn card_tinted<R>(ui: &mut Ui, title: &str, tint: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_tinted_with(ui, title, tint, |_| {}, add)
}

/// A tinted card with extra widgets right-aligned in the title row.
pub fn card_tinted_with<R>(ui: &mut Ui, title: &str, tint: Color32, title_right: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> R {
    // Reduce inner margin by 1 pt to compensate for the 1-pt stroke so total_margin stays CARD_PAD (16 pt) and
    // tinted cards keep exact row height parity with untinted cards in mixed `widgets::cards` rows.
    let frame = card_frame()
        .inner_margin(Margin::same((space::CARD_PAD as i8 - 1).max(0)))
        .stroke(Stroke::new(1.0, tint.gamma_multiply(0.30)));
    framed(ui, frame, |ui| {
        if !title.is_empty() {
            ui.horizontal(|ui| {
                ui.label(role::CARD_TITLE.with_color(tint).text(title));
                ui.with_layout(Layout::right_to_left(Align::Center), title_right);
            });
            ui.add_space(space::S8);
        }
        add(ui)
    })
}

/// A card that holds a chart or a table: its title in `role::PANEL_TITLE` with a line under it saying what it shows,
/// and `right` (a segmented control, a button) at the right of the title.
pub fn panel<R>(ui: &mut Ui, title: &str, note: &str, right: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> R {
    card_impl(ui, |ui| {
        ui.horizontal(|ui| {
            // The control first, from the right, so a long note wraps beside it instead of running under it.
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                right(ui);
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(role::PANEL_TITLE.text(title));
                        if !note.is_empty() {
                            ui.add(egui::Label::new(role::SECONDARY.paragraph(note)).wrap());
                        }
                    });
                });
            });
        });
        ui.add_space(space::S8);
        add(ui)
    })
}

fn card_impl<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    framed(ui, card_frame(), add)
}

/// A card in `frame`: inside [`cards`], a cell's card stretches to the row's tallest card. A cell with several cards
/// stacked in it stretches only its last, so the others take their content's height and follow each other directly.
fn framed<R>(ui: &mut Ui, frame: Frame, add: impl FnOnce(&mut Ui) -> R) -> R {
    let key = ui.id().with(ROW_FILL);
    let top = ui.cursor().top();
    let cell = ui.ctx().data_mut(|d| {
        let mut cell = d.get_temp::<CellFill>(key)?;
        cell.seen += 1;
        d.insert_temp(key, cell);
        Some(cell)
    });
    // The row's bottom, as a height from this card's top: only for the cell's last card (as the last frame counted them).
    let fill = cell.filter(|c| c.seen == c.cards).map(|c| (c.bottom - top).max(0.0));
    let shown = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Left-aligned and never justified (columns justify by default, which spreads words apart).
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                // Where a block at the card's bottom ([`card_bottom`]) aims for, and the space it adds to get there.
                let key = ui.unique_id().with(CARD_BOTTOM);
                let top = ui.max_rect().top();
                ui.data_mut(|d| d.insert_temp(key, CardBottom { y: fill.map(|h| top + h), pushed: 0.0 }));
                let inner = add(ui);
                let pushed = ui.data_mut(|d| d.remove_temp::<CardBottom>(key)).map_or(0.0, |b| b.pushed);
                let height = ui.min_rect().height();
                if let Some(h) = fill.filter(|h| *h > height) {
                    // (`set_min_height` would add the height below the content instead.)
                    let top = ui.min_rect().min;
                    ui.expand_to_include_rect(Rect::from_min_size(top, Vec2::new(0.0, h)));
                }
                // The space that put a block at the bottom isn't the card's own: counted, the row could never shrink.
                (inner, height - pushed, ui.min_rect())
            })
            .inner
        });
    let (inner, natural, content) = shown.inner;
    crate::layout_dump::frame(ui, "card", shown.response.rect, content);
    if crate::christmas::is_frame_active(ui.ctx()) {
        crate::christmas::paint_card_frost(ui, shown.response.rect);
    }
    if let (Some(c), Some(_)) = (cell, fill) {
        // The cell's own height: the cards above this one, and this one's content.
        ui.ctx().data_mut(|d| d.insert_temp(ui.id().with(ROW_NATURAL), top - c.top + natural));
    }
    inner
}

const ROW_FILL: &str = "card-row-fill";
const ROW_NATURAL: &str = "card-row-natural";
const CARD_BOTTOM: &str = "card-bottom";

/// What a cell of [`cards`] tells the cards in it: where it starts, where the row ends (its tallest card's bottom, from
/// the frame before), how many cards it held last frame (the last of them stretches), and how many have been drawn.
#[derive(Clone, Copy, Debug, Default)]
struct CellFill {
    top: f32,
    bottom: f32,
    cards: usize,
    seen: usize,
}

/// What [`card_bottom`] needs from the card it's in: where the card's content ends when the card is as tall as its row
/// (none outside a row of [`cards`], or before the row is measured), and the space it added to get there.
#[derive(Clone, Copy, Debug, Default)]
struct CardBottom {
    y: Option<f32>,
    pushed: f32,
}
/// Space between cards.
pub const GAP: f32 = space::CARD_GAP;

/// Moves down to where the page's next block starts: [`GAP`] under the last one, whatever the item spacing. Every two
/// blocks stacked on a page (cards, a filter card, its results line, a banner, a row of tabs or choices, an empty state)
/// are this far apart (docs/DESIGN.md › Space and shape); a page writes no other number between them.
pub fn page_gap(ui: &mut Ui) {
    ui.add_space(GAP - ui.spacing().item_spacing.y);
}

/// Cards in a responsive grid: up to `max_cols` per row, each at least `min_width` wide, wrapping to
/// fewer columns as the window narrows. Cards in a row share the height of the tallest.
pub fn cards(ui: &mut Ui, max_cols: usize, min_width: f32, add: impl FnOnce(&mut Cards)) {
    let avail = ui.available_width();
    let cols = (((avail + GAP) / (min_width + GAP)).floor() as usize).clamp(1, max_cols.max(1));
    let width = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    let spans = (0..cols).map(|c| (c as f32 * (width + GAP), width)).collect();
    cards_in(ui, spans, add);
}

/// Cards side by side at shares of the width (`weights`, one per column), as [`cards`] lays them out (a row shares the
/// height of its tallest) when every column is at least its `min_widths`; otherwise one under another, full width.
pub fn cards_weighted(ui: &mut Ui, weights: &[f32], min_widths: &[f32], add: impl FnOnce(&mut Cards)) {
    let avail = ui.available_width();
    let total: f32 = weights.iter().sum();
    let room = avail - GAP * (weights.len().max(1) - 1) as f32;
    let widths: Vec<f32> = weights.iter().map(|w| room * w / total.max(f32::EPSILON)).collect();
    let fits = !widths.is_empty() && widths.iter().zip(min_widths.iter().chain(std::iter::repeat(&0.0))).all(|(w, m)| w >= m);
    let spans = if fits {
        let mut x = 0.0;
        let mut spans = Vec::with_capacity(widths.len());
        for w in widths {
            spans.push((x, w));
            x += w + GAP;
        }
        spans
    } else {
        vec![(0.0, avail)]
    };
    cards_in(ui, spans, add);
}

/// [`cards`] with its columns given: each one's offset from the left and its width.
fn cards_in(ui: &mut Ui, spans: Vec<(f32, f32)>, add: impl FnOnce(&mut Cards)) {
    let avail = ui.available_width();
    let cols = spans.len().max(1);
    let key = ui.id().with(("cards", ui.next_auto_id()));
    let targets: Vec<f32> = ui.ctx().data(|d| d.get_temp(key)).unwrap_or_default();
    let origin = ui.cursor().min;
    let mut c = Cards { ui, cols, spans, origin, key, targets, naturals: Vec::new(), index: 0, y: origin.y, row_h: 0.0, row_natural: 0.0, avail };
    add(&mut c);
    c.finish();
}

/// A long list inside a card: at most `max_height` tall, scrolling inside it with its scroll bar showing, so the cards
/// beside it keep their height (in [`cards`] a row is as tall as its tallest card). A short list takes only the room it
/// needs. `id` keeps its scroll position apart from other lists'.
pub fn capped_list<R>(ui: &mut Ui, id: impl egui::AsIdSalt, max_height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    capped_list_reset(ui, id, max_height, false, add)
}

/// [`capped_list`] that scrolls back to the top on frames where `reset` is true, so callers can keep one fixed `id`
/// across changing items without leaking a persisted scroll state per item into `ui-state.ron`.
pub fn capped_list_reset<R>(ui: &mut Ui, id: impl egui::AsIdSalt, max_height: f32, reset: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        // The theme's floating bars hide until hovered; this one shows that there's more, beside the rows rather than
        // over their right edge (no room is taken while all of it fits).
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.dormant_handle_opacity = 0.5;
        scroll.floating_allocated_width = scroll.bar_width + space::S4;
        let mut area = egui::ScrollArea::vertical().id_salt(id).max_height(max_height).auto_shrink([false, true]);
        if reset {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show(ui, add).inner
    })
    .inner
}

/// [`capped_list`] for a list that can grow long: it looks the same, but only the rows in view are laid out each
/// frame, so a thousand rows scroll as smoothly as ten. Rows may differ in height (text that wraps): each one is
/// measured when it's drawn and remembered by `key` (what the row shows, so a filter or a new row at the top doesn't
/// mix them up); a row not drawn yet counts as `guess` tall. `row` draws row `i` of `items`; there's no space between
/// rows.
pub fn capped_virtual_list<T>(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    max_height: f32,
    items: &[T],
    key: impl Fn(&T) -> u64,
    guess: impl Fn(&T) -> f32,
    mut row: impl FnMut(&mut Ui, usize, &T),
) {
    let store = ui.id().with(("virtual-list", &id));
    ui.scope(|ui| {
        // As capped_list's.
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.dormant_handle_opacity = 0.5;
        scroll.floating_allocated_width = scroll.bar_width + space::S4;
        egui::ScrollArea::vertical().id_salt(id).max_height(max_height).auto_shrink([false, true]).show_viewport(ui, |ui, viewport| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width();
            let mut known = ui.data_mut(|d| d.remove_temp::<RowHeights>(store)).unwrap_or_default();
            if (known.width - width).abs() > 0.5 {
                // Another width wraps the text again: every row is measured afresh.
                known = RowHeights { width, of: Default::default() };
            }
            let keys: Vec<u64> = items.iter().map(&key).collect();
            let heights: Vec<f32> = items.iter().zip(&keys).map(|(item, k)| known.of.get(k).copied().unwrap_or_else(|| guess(item))).collect();
            ui.set_height(heights.iter().sum::<f32>());
            let (shown, start) = rows_in_view(&heights, viewport.min.y, viewport.max.y);
            let all = ui.max_rect();
            let top = all.top() + start;
            let mut moved = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_x_y_ranges(all.x_range(), top..=all.bottom().max(top))), |ui| {
                for i in shown {
                    let before = ui.cursor().top();
                    // Each row's ids come from what it shows, so a copy button's "Copied" stays on its row as the list scrolls.
                    ui.scope_builder(egui::UiBuilder::new().id_salt((keys[i], i)), |ui| row(ui, i, &items[i]));
                    let h = ui.cursor().top() - before;
                    moved |= (h - heights[i]).abs() > 0.5;
                    known.of.insert(keys[i], h);
                }
            });
            if known.of.len() > 2 * items.len() + 256 {
                let live: std::collections::HashSet<u64> = keys.iter().copied().collect();
                known.of.retain(|k, _| live.contains(k));
            }
            ui.data_mut(|d| d.insert_temp(store, known));
            if moved {
                // A row was taller or shorter than counted: the rows below it and the scroll bar settle next frame.
                ui.ctx().request_repaint();
            }
        });
    });
}

/// The rows of a [`capped_virtual_list`] measured so far, at the width they were laid out at.
#[derive(Clone, Default)]
struct RowHeights {
    width: f32,
    of: std::collections::HashMap<u64, f32>,
}

/// The rows of a list `heights` tall, top to bottom, that show between `top` and `bottom` (measured from the list's
/// top), and where the first of them starts.
fn rows_in_view(heights: &[f32], top: f32, bottom: f32) -> (std::ops::Range<usize>, f32) {
    let mut y = 0.0;
    let mut first = None;
    for (i, h) in heights.iter().enumerate() {
        if first.is_none() && y + h > top {
            first = Some((i, y));
        }
        if let Some((f, start)) = first
            && y >= bottom
        {
            return (f..i, start);
        }
        y += h;
    }
    match first {
        Some((f, start)) => (f..heights.len(), start),
        None => (heights.len()..heights.len(), y),
    }
}

/// The strip at a page's right edge that its scroll bar moves in and its content never enters.
pub const GUTTER: f32 = space::S12;

/// A page that scrolls: its content `GUTTER` narrower than the page, always, so the scroll bar never covers a card's
/// edge, a selected row's ring or a table's last figures, and the width doesn't change (and the layout doesn't jump)
/// as the bar comes and goes. Every page that scrolls itself uses this; `id` keeps its scroll position apart.
pub fn page_scroll<R>(ui: &mut Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut Ui) -> R) -> R {
    page_scroll_reset(ui, id, false, add)
}

/// [`page_scroll`] that scrolls back to the top on frames where `reset` is true, keeping one fixed scroll `id` across
/// changing targets instead of leaking one persisted scroll state per target.
pub fn page_scroll_reset<R>(ui: &mut Ui, id: impl egui::AsIdSalt, reset: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inner_bar = ui.spacing().scroll.floating_allocated_width;
    ui.scope(|ui| {
        // The gutter is kept by hand, whether the bar shows or not.
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]);
        if reset {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show(ui, |ui| {
            ui.spacing_mut().scroll.floating_allocated_width = inner_bar;
            let w = (ui.available_width() - GUTTER).max(0.0);
            ui.set_max_width(w);
            crate::layout_dump::mark(ui, "scroll", ui.clip_rect());
            add(ui)
        })
        .inner
    })
    .inner
}

/// Builder for [`cards`].
pub struct Cards<'a> {
    ui: &'a mut Ui,
    cols: usize,
    /// Each column's offset from the left and its width.
    spans: Vec<(f32, f32)>,
    origin: Pos2,
    key: egui::Id,
    targets: Vec<f32>,
    naturals: Vec<f32>,
    index: usize,
    y: f32,
    row_h: f32,
    row_natural: f32,
    avail: f32,
}

impl Cards<'_> {
    /// Adds one grid cell (normally one card).
    pub fn add(&mut self, add: impl FnOnce(&mut Ui)) {
        let col = self.index % self.cols;
        if col == 0 && self.index > 0 {
            self.end_row();
        }
        let row = self.naturals.len();
        let (dx, width) = self.spans.get(col).copied().unwrap_or((0.0, self.avail));
        let rect = Rect::from_min_size(Pos2::new(self.origin.x + dx, self.y), Vec2::new(width, f32::INFINITY));
        let mut child = self.ui.new_child(egui::UiBuilder::new().id_salt(self.key.with(self.index)).max_rect(rect).layout(Layout::top_down(Align::Min)));
        let target = self.targets.get(row).copied().unwrap_or(0.0);
        let id = child.id();
        let count_key = id.with("card-cell-count");
        let cards = child.ctx().data(|d| d.get_temp::<usize>(count_key)).unwrap_or(1).max(1);
        child.ctx().data_mut(|d| d.insert_temp(id.with(ROW_FILL), CellFill { top: self.y, bottom: self.y + target, cards, seen: 0 }));
        add(&mut child);
        let (natural, recount) = child.ctx().data_mut(|d| {
            let seen = d.remove_temp::<CellFill>(id.with(ROW_FILL)).map_or(1, |c| c.seen.max(1));
            // The next frame stretches the last card the cell holds now.
            if seen != cards {
                d.insert_temp(count_key, seen);
            }
            (d.remove_temp::<f32>(id.with(ROW_NATURAL)), seen != cards)
        });
        if recount {
            child.ctx().request_repaint();
        }
        self.row_natural = self.row_natural.max(natural.unwrap_or(0.0));
        self.row_h = self.row_h.max(child.min_rect().height());
        self.index += 1;
    }

    fn end_row(&mut self) {
        self.naturals.push(self.row_natural);
        self.y += self.row_h + GAP;
        self.row_h = 0.0;
        self.row_natural = 0.0;
    }

    fn finish(mut self) {
        if self.index == 0 {
            return;
        }
        self.end_row();
        let bottom = self.y - GAP;
        self.ui.advance_cursor_after_rect(Rect::from_min_max(self.origin, Pos2::new(self.origin.x + self.avail, bottom)));
        let changed = self.naturals.len() != self.targets.len() || self.naturals.iter().zip(&self.targets).any(|(a, b)| (a - b).abs() > 0.5);
        if changed {
            let n = self.naturals;
            self.ui.ctx().data_mut(|d| d.insert_temp(self.key, n));
            self.ui.ctx().request_repaint();
        }
    }
}

/// Cards of different heights in columns, each card going under the shortest column so far (a masonry layout): no gaps
/// under short cards, unlike [`cards`], whose rows share a height. Up to `max_cols` columns, each at least `min_width`
/// wide. `draw` adds the card for one item.
pub fn masonry<T>(ui: &mut Ui, max_cols: usize, min_width: f32, items: &[T], mut draw: impl FnMut(&mut Ui, &T)) {
    let avail = ui.available_width();
    let cols = (((avail + GAP) / (min_width + GAP)).floor() as usize).clamp(1, max_cols.max(1));
    let width = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    let origin = ui.cursor().min;
    let key = ui.id().with(("masonry", ui.next_auto_id()));
    let mut heights = vec![0.0f32; cols];
    for (i, item) in items.iter().enumerate() {
        let col = (0..cols).min_by(|a, b| heights[*a].total_cmp(&heights[*b])).unwrap_or(0);
        let rect = Rect::from_min_size(Pos2::new(origin.x + col as f32 * (width + GAP), origin.y + heights[col]), Vec2::new(width, f32::INFINITY));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(key.with(i)).max_rect(rect).layout(Layout::top_down(Align::Min)));
        draw(&mut child, item);
        heights[col] += child.min_rect().height() + GAP;
    }
    let bottom = heights.iter().copied().fold(0.0, f32::max) - GAP;
    ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(avail, bottom.max(0.0))));
}

/// Two panes side by side (`left_frac` of the width for the first) when there is room for both at
/// `min_width`, otherwise stacked.
pub fn split(ui: &mut Ui, left_frac: f32, min_width: f32, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    if avail < min_width * 2.0 + GAP {
        left(ui);
        page_gap(ui);
        right(ui);
        return;
    }
    let lw = ((avail - GAP) * left_frac).max(min_width);
    let rw = avail - GAP - lw;
    let origin = ui.cursor().min;
    // Panes get the parent's height, so a pane can fill it (lists with their own scroll area).
    let h = ui.available_height();
    let key = ui.id().with(("split", ui.next_auto_id()));
    let mut a = ui.new_child(egui::UiBuilder::new().id_salt(key.with(0)).max_rect(Rect::from_min_size(origin, Vec2::new(lw, h))).layout(Layout::top_down(Align::Min)));
    left(&mut a);
    let mut b = ui.new_child(
        egui::UiBuilder::new().id_salt(key.with(1)).max_rect(Rect::from_min_size(Pos2::new(origin.x + lw + GAP, origin.y), Vec2::new(rw, h))).layout(Layout::top_down(Align::Min)),
    );
    right(&mut b);
    let bottom = a.min_rect().bottom().max(b.min_rect().bottom());
    ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + avail, bottom)));
}

/// The width from which [`beside`] puts its two blocks side by side.
pub const BESIDE_FROM: f32 = 980.0;

/// Inside a wide card, a summary (a heading, figures, a meter) at the left and the table it sums up beside it, 32 apart:
/// the summary a third of the width, 320 to 420, the table the rest, each in a rect of its own so the table takes exactly
/// the width that's left. Below [`BESIDE_FROM`] the table goes under the summary, [`BLOCK`] apart.
pub fn beside(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    if avail < BESIDE_FROM {
        left(ui);
        block_gap(ui);
        right(ui);
        return;
    }
    let left_w = (avail * 0.34).clamp(320.0, 420.0);
    let origin = ui.cursor().min;
    let key = ui.id().with(("beside", ui.next_auto_id()));
    let pane = |x: f32, w: f32, salt: u8| {
        egui::UiBuilder::new().id_salt(key.with(salt)).max_rect(Rect::from_min_size(Pos2::new(x, origin.y), Vec2::new(w, f32::INFINITY))).layout(Layout::top_down(Align::Min))
    };
    let mut a = ui.new_child(pane(origin.x, left_w, 0));
    left(&mut a);
    let right_x = origin.x + left_w + space::S32;
    let mut b = ui.new_child(pane(right_x, origin.x + avail - right_x, 1));
    right(&mut b);
    let bottom = a.min_rect().bottom().max(b.min_rect().bottom());
    ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + avail, bottom)));
}

// ---------------------------------------------------------------------------------------------
// Grouped lists (System Settings style): rows in one rounded box, separated by hairlines.

/// A grouped list. Add rows through the `Group`; hairlines go between them.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Group) -> R) -> R {
    let shown = Frame::new()
        .fill(pal::CARD)
        .corner_radius(corner::CARD)
        .inner_margin(Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut g = Group { ui, rows: 0 };
                (add(&mut g), ui.min_rect())
            })
            .inner
        });
    crate::layout_dump::frame(ui, "group", shown.response.rect, shown.inner.1);
    shown.inner.0
}

pub struct Group<'a> {
    pub ui: &'a mut Ui,
    rows: usize,
}

impl Group<'_> {
    fn separator(&mut self) {
        if self.rows > 0 {
            let rect = self.ui.available_rect_before_wrap();
            let y = rect.top();
            self.ui.painter().hline(rect.x_range(), y, Stroke::new(1.0, pal::CARD_HI));
        }
        self.rows += 1;
    }

    /// A row: title (+ optional secondary detail underneath) on the left, `trailing` on the right.
    pub fn row<R>(&mut self, title: &str, detail: &str, trailing: impl FnOnce(&mut Ui) -> R) -> R {
        self.separator();
        let ui = &mut *self.ui;
        ui.add_space(9.0);
        let r = ui
            .horizontal(|ui| {
                ui.set_min_height(26.0);
                let full = ui.available_width();
                // Keep room for the title (up to half the row), so a long value such as a path
                // truncates instead of squeezing the title into one letter per line.
                let title_w = ui.painter().layout_no_wrap(title.to_owned(), BUTTON_LABEL.font(), pal::TEXT).size().x;
                let reserve = (title_w + 16.0).min(full * 0.5);
                // Trailing control first (right-to-left), then the text in the remaining width.
                let r = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = ui
                        .scope(|ui| {
                            ui.set_max_width(full - reserve);
                            trailing(ui)
                        })
                        .inner;
                    let rest = ui.available_width();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.set_max_width(rest);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(BUTTON_LABEL.text(title)).wrap());
                            if !detail.is_empty() {
                                ui.add(egui::Label::new(role::SECONDARY.text(detail)).wrap());
                            }
                        });
                    });
                    r
                });
                r.inner
            })
            .inner;
        ui.add_space(9.0);
        r
    }

    /// A row with a value on the right.
    pub fn value(&mut self, title: &str, value: impl Into<RichText>) {
        let v = value.into();
        self.row(title, "", |ui| {
            ui.add(egui::Label::new(v.color_if_default(pal::DIM)).truncate());
        });
    }

    /// A row with a switch on the right. Returns true when flipped.
    pub fn switch(&mut self, on: &mut bool, title: &str, detail: &str) -> bool {
        self.row(title, detail, |ui| switch(ui, on).changed())
    }

    /// Free content as a row (wraps).
    pub fn content<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> R {
        self.separator();
        self.ui.add_space(9.0);
        let r = add(self.ui);
        self.ui.add_space(9.0);
        r
    }

    /// A row whose control is too wide to sit beside its title (a folder's field and its buttons, a long voice name):
    /// the title and its `detail` over the control, which gets the row's whole width. Nothing is cut short, as it would
    /// be at the right of a [`Group::row`].
    pub fn stacked<R>(&mut self, title: &str, detail: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
        self.separator();
        let ui = &mut *self.ui;
        ui.add_space(9.0);
        let r = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(BUTTON_LABEL.text(title)).wrap());
                if !detail.is_empty() {
                    ui.add(egui::Label::new(role::SECONDARY.text(detail)).wrap());
                }
                ui.add_space(space::S8);
                ui.spacing_mut().item_spacing.y = space::S8;
                control(ui)
            })
            .inner;
        ui.add_space(9.0);
        r
    }
}

/// A settings card (docs/DESIGN.md › Components: settings card): a card whose title is a `role::PANEL_TITLE` with
/// `right` at its right (a state as a tag; added right to left, so a dot goes after its word), and the [`Group`]'s rows
/// straight on the card, hairlines between them, so a section of settings is one card and not a grouped list inset in
/// one.
pub fn settings_card<R>(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Group) -> R) -> R {
    card_impl(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.set_min_height(role::PANEL_TITLE.line);
            ui.label(role::PANEL_TITLE.text(title));
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        });
        ui.add_space(space::S4);
        let mut g = Group { ui, rows: 0 };
        add(&mut g)
    })
}

/// A state at the right of a [`settings_card`]'s title: a 7-pt dot in the state's colour, then the word in 13 pt `DIM`,
/// as [`status_dot`] draws one, for the card's right-to-left title row.
pub fn title_state(ui: &mut Ui, dot: Color32, word: &str) {
    ui.spacing_mut().item_spacing.x = space::S8;
    ui.label(role::SECONDARY.text(word));
    let (r, _) = ui.allocate_exact_size(Vec2::new(7.0, role::SECONDARY.line), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, dot);
}

trait ColorIfDefault {
    fn color_if_default(self, c: Color32) -> RichText;
}

impl ColorIfDefault for RichText {
    fn color_if_default(self, c: Color32) -> RichText {
        // RichText has no getter for its colour; values passed as plain text get the secondary colour.
        self.color(c)
    }
}

/// Small secondary heading above a group or a block of cards.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
    crate::layout_dump::mark(ui, "section", r);
    ui.painter().text(r.left_center() + Vec2::new(4.0, 0.0), Align2::LEFT_CENTER, title, role::CARD_TITLE.font(), pal::DIM);
    ui.add_space(2.0);
}

/// A source note: where the data comes from and what it can't show, or what a setting does, after an info icon in
/// `DIM`.
pub fn footnote(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.add(egui::Label::new(CAPTION.text(egui_phosphor::regular::INFO)).selectable(false));
        ui.add(egui::Label::new(CAPTION.paragraph(text)).wrap());
    });
}

/// An explanation inside the card it explains (where its figures come from, what it can't show, how it works): a row
/// with an info icon, a short `title` ("Where these figures come from") and a caret, closed by default; a click opens
/// the full `text` under it (paragraphs split at blank lines), and the app remembers it open or closed (`key`, unique
/// to this explanation, keeps that across starts). Nothing that changes what to do right now goes here: that is a
/// [`callout`] or a [`banner`].
pub fn explain(ui: &mut Ui, key: &str, title: &str, text: &str) {
    explain_with(ui, key, title, |ui| {
        for para in text.split("\n\n").filter(|p| !p.trim().is_empty()) {
            ui.add(egui::Label::new(role::SECONDARY.paragraph(para.trim())).wrap());
        }
    });
}

/// [`explain`] with content of its own when open (several notes, a list).
pub fn explain_with(ui: &mut Ui, key: &str, title: &str, add: impl FnOnce(&mut Ui)) {
    use egui_phosphor::regular as icon;
    let id = egui::Id::new(("explain", key));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, false));
    let caret = if open { icon::CARET_UP } else { icon::CARET_DOWN };
    let galley = ui.painter().layout_no_wrap(title.to_owned(), role::SECONDARY.semibold().font(), pal::DIM);
    let lead = 16.0 + space::S8;
    let size = Vec2::new(lead + galley.size().x + space::S8 + 12.0, galley.size().y.max(20.0) + 4.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, title));
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    if ui.is_rect_visible(rect) {
        let ink = if resp.hovered() { pal::TEXT } else { pal::DIM };
        let p = ui.painter();
        let y = rect.center().y;
        p.text(Pos2::new(rect.left() + 8.0, y), Align2::CENTER_CENTER, icon::INFO, FontId::proportional(15.0), ink);
        p.galley(Pos2::new(rect.left() + lead, y - galley.size().y / 2.0), galley.clone(), ink);
        p.text(Pos2::new(rect.left() + lead + galley.size().x + space::S8 + 6.0, y), Align2::CENTER_CENTER, caret, FontId::proportional(12.0), ink);
        if resp.has_focus() {
            p.rect_stroke(rect.expand(2.0), corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        }
    }
    if open {
        ui.add_space(space::S4);
        // Under the title, in from the icon; at most a comfortable reading width.
        ui.horizontal_top(|ui| {
            ui.add_space(lead);
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width()).min(820.0));
                ui.spacing_mut().item_spacing.y = space::S8;
                add(ui);
            });
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Text and figures

/// A figure with what it is under it: the number first in its colour, its unit smaller and `DIM` ("19.6" "ly"), the
/// caption in `DIM`. A colour should mean something (a gain, a loss); otherwise pass `pal::TEXT`. Never breaks inside:
/// measured first, so in a wrapping row the whole figure moves to the next line.
pub fn stat(ui: &mut Ui, caption: &str, value: impl Into<String>, color: Color32) -> Response {
    let (v, c) = stat_galleys(ui, caption, &value.into(), color);
    let (rect, resp) = ui.allocate_exact_size(stat_size(&v, &c), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_stat(ui, rect.min, v, c, color);
    }
    resp
}

/// A [`stat`]'s figure (its number in `color`, its unit smaller and `DIM`) and its caption, laid out.
fn stat_galleys(ui: &Ui, caption: &str, value: &str, color: Color32) -> (std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>) {
    let (number, unit) = split_unit(value);
    let mut job = egui::text::LayoutJob::default();
    job.append(number, 0.0, STAT_VALUE.with_color(color).format());
    if !unit.is_empty() {
        job.append(unit, 5.0, unit_format(ui.ctx(), UNIT, STAT_VALUE));
    }
    (ui.painter().layout_job(job), ui.painter().layout_no_wrap(caption.to_owned(), CAPTION.font(), pal::DIM))
}

/// The room a [`stat`] takes: its figure over its caption, 2 apart.
fn stat_size(v: &egui::Galley, c: &egui::Galley) -> Vec2 {
    Vec2::new(v.size().x.max(c.size().x), v.size().y + 2.0 + c.size().y)
}

fn paint_stat(ui: &Ui, at: Pos2, v: std::sync::Arc<egui::Galley>, c: std::sync::Arc<egui::Galley>, color: Color32) {
    let vh = v.size().y;
    ui.painter().galley(at, v, color);
    ui.painter().galley(at + Vec2::new(0.0, vh + 2.0), c, pal::DIM);
}

/// A figure's number and its unit ("19.6 ly": "19.6" and "ly"), for setting the unit smaller: the words after the last
/// figure, with a k, M or B kept with the number ("27.63 B Cr": "27.63 B" and "Cr"). Only a value that starts with a
/// figure has a unit, and only one whose words all come after its figures ("3h 05m", "4 / 7" and "Genome Mapper" stay
/// whole).
pub fn split_unit(value: &str) -> (&str, &str) {
    let whole = (value, "");
    let starts_with_figure = value.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '\u{2212}'));
    if !starts_with_figure {
        return whole;
    }
    let figure = |w: &str| w.chars().any(|c| c.is_ascii_digit());
    let magnitude = |w: &str| matches!(w, "k" | "K" | "M" | "B" | "T");
    // Each word with where it starts (`split_whitespace` hands out slices of `value`).
    let words: Vec<(usize, &str)> = value.split_whitespace().map(|w| (w.as_ptr() as usize - value.as_ptr() as usize, w)).collect();
    // The words after the last one with a figure in it; a magnitude among them stays with the number.
    let Some(last_figure) = words.iter().rposition(|(_, w)| figure(w)) else { return whole };
    let mut first_unit = last_figure + 1;
    if words.get(first_unit).is_some_and(|(_, w)| magnitude(w)) {
        first_unit += 1;
    }
    let Some(&(unit_start, _)) = words.get(first_unit) else { return whole };
    // Words in among the figures ("3 h 20 min") make it one value.
    if words[..first_unit].iter().any(|(_, w)| !figure(w) && !magnitude(w) && w.chars().any(char::is_alphabetic)) {
        return whole;
    }
    (value[..unit_start].trim_end(), value[unit_start..].trim())
}

#[cfg(test)]
mod component_tests {
    use super::{age_text, figure_columns, results_count, split_unit, stacked_height, tab_pad, wrap_lines, TAB_PAD, TAB_PAD_MIN};

    /// A figure row keeps every figure on one line while each fits its share, and takes fewer columns when one doesn't.
    #[test]
    fn figure_rows_take_fewer_columns_when_a_figure_does_not_fit() {
        // 300 wide, gap 12: three columns of 92, two of 144, one of 300.
        assert_eq!(figure_columns(&[80.0, 90.0, 60.0], 300.0, 12.0), 3);
        assert_eq!(figure_columns(&[80.0, 120.0, 60.0], 300.0, 12.0), 2);
        assert_eq!(figure_columns(&[80.0, 200.0, 60.0], 300.0, 12.0), 1);
        // Too wide for any column still gets one.
        assert_eq!(figure_columns(&[400.0], 300.0, 12.0), 1);
        assert_eq!(figure_columns(&[50.0, 50.0, 50.0, 50.0], 300.0, 12.0), 4);
    }

    /// A stat strip keeps one row while its title, figures and info icon fit; its note goes beside the figures only
    /// with room to wrap in two lines, else behind the icon; in two rows, by the title when it fits there whole.
    #[test]
    fn a_stat_strip_takes_one_row_while_it_fits() {
        use super::{strip_layout, StripNote};
        let two = |_: f32| 2;
        let three = |_: f32| 3;
        // 1,290 wide (1600 pt with the sidebar): title 165, figures 580, a 600 pt note wraps beside them.
        assert_eq!(strip_layout(1290.0, 165.0, 580.0, 600.0, two), (true, StripNote::Beside(1290.0 - 165.0 - 580.0 - 64.0)));
        // The same note needing three lines there: the icon.
        assert_eq!(strip_layout(1290.0, 165.0, 580.0, 600.0, three), (true, StripNote::Icon));
        // 830 wide: one row with no room for the note beside it.
        assert_eq!(strip_layout(830.0, 165.0, 580.0, 600.0, two), (true, StripNote::Icon));
        // 700 wide: two rows; the note doesn't fit by the title.
        assert_eq!(strip_layout(700.0, 165.0, 580.0, 600.0, two), (false, StripNote::Icon));
        // A short note by the title.
        assert_eq!(strip_layout(700.0, 165.0, 580.0, 300.0, two), (false, StripNote::ByTitle));
        // No note: no icon to make room for.
        assert_eq!(strip_layout(780.0, 165.0, 580.0, 0.0, two), (true, StripNote::None));
        assert_eq!(strip_layout(770.0, 165.0, 580.0, 0.0, two), (false, StripNote::None));
    }

    #[test]
    fn results_count_says_how_many_and_how_fast() {
        assert_eq!(results_count(0, None), "0 results");
        assert_eq!(results_count(1, None), "1 result");
        assert_eq!(results_count(1204, None), "1,204 results");
        assert_eq!(results_count(12, Some(std::time::Duration::from_micros(160_300))), "12 results in 160.3 ms");
    }

    #[test]
    fn tabs_and_badges_wrap_onto_lines_that_fit() {
        assert_eq!(wrap_lines(&[100.0, 100.0, 100.0], 400.0, 2.0), vec![vec![0, 1, 2]]);
        assert_eq!(wrap_lines(&[100.0, 100.0, 100.0], 250.0, 2.0), vec![vec![0, 1], vec![2]]);
        // One wider than the room still gets a line of its own.
        assert_eq!(wrap_lines(&[300.0, 50.0], 200.0, 2.0), vec![vec![0], vec![1]]);
        assert!(wrap_lines(&[], 200.0, 2.0).is_empty());
        // Exactly full: the gap counts between items, not after the last.
        assert_eq!(wrap_lines(&[97.0, 97.0], 200.0, 6.0), vec![vec![0, 1]]);
        assert_eq!(wrap_lines(&[97.0, 98.0], 200.0, 6.0), vec![vec![0], vec![1]]);
    }

    #[test]
    fn tabs_close_up_before_they_wrap() {
        let texts = [80.0; 10];
        // Room for the usual 12 each side: unchanged.
        assert_eq!(tab_pad(&texts, 1100.0, 2.0), TAB_PAD);
        // A little short: less room inside each tab, and they all fit on one line.
        let pad = tab_pad(&texts, 1000.0, 2.0);
        assert!((TAB_PAD_MIN..TAB_PAD).contains(&pad), "{pad}");
        let widths: Vec<f32> = texts.iter().map(|t| t + 2.0 * pad).collect();
        assert_eq!(wrap_lines(&widths, 1000.0, 2.0).len(), 1);
        // Far too short: the usual room, and they wrap.
        assert_eq!(tab_pad(&texts, 900.0, 2.0), TAB_PAD);
        assert_eq!(tab_pad(&[], 100.0, 2.0), TAB_PAD);
    }

    /// The header bar's tabs sit on its first row while everything fits there; on two rows they come back only with
    /// room to spare, so neither a resize across the edge nor a figure that grows and shrinks makes the bar flap.
    #[test]
    fn header_bar_takes_one_row_or_two_without_flapping() {
        use super::{bar_one_row, BAR_ROW_HYSTERESIS as H};
        // The first look: fits or not.
        assert!(bar_one_row(1200.0, 1274.0, None));
        assert!(bar_one_row(1274.0, 1274.0, None), "exactly full fits");
        assert!(!bar_one_row(1275.0, 1274.0, None));
        // On one row it stays while it fits.
        assert!(bar_one_row(1274.0, 1274.0, Some(true)));
        assert!(!bar_one_row(1274.5, 1274.0, Some(true)));
        // On two rows it goes back only with the margin to spare.
        assert!(!bar_one_row(1274.0, 1274.0, Some(false)));
        assert!(!bar_one_row(1274.0 - H + 1.0, 1274.0, Some(false)));
        assert!(bar_one_row(1274.0 - H, 1274.0, Some(false)));
        // A capsule whose figure drifts by a few points around the edge: one change, then it holds.
        let room = 1274.0;
        let mut one = None;
        let mut changes = 0;
        for need in [1270.0, 1276.0, 1271.0, 1277.0, 1269.0, 1275.0, 1272.0] {
            let now = bar_one_row(need, room, one);
            if one.is_some_and(|was| was != now) {
                changes += 1;
            }
            one = Some(now);
        }
        assert_eq!(changes, 1, "flipped back and forth");
        assert_eq!(one, Some(false));
        // A window dragged wider and narrower across the edge: one row only once well past it.
        let mut one = Some(false);
        for room in [1270.0, 1280.0, 1290.0] {
            one = Some(bar_one_row(1274.0, room, one));
            assert_eq!(one, Some(false));
        }
        assert!(bar_one_row(1274.0, 1274.0 + H, one));
    }

    /// The page's tabs hand-off: what the header bar drew and had clicked reaches the page's own `page_tabs` call in
    /// the same frame, which then takes no room; with no bar, the page draws its tabs itself.
    #[test]
    fn page_tabs_get_the_click_the_header_bar_had() {
        use super::{clear_bar_click, page_tabs, set_bar_click};
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let opts = [('a', "Alpha"), ('b', "Beta"), ('c', "Gamma")];
        let mut got = Vec::new();
        for click in [Some(Some(2)), Some(None), None] {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                clear_bar_click(ui.ctx());
                if let Some(c) = click {
                    set_bar_click(ui.ctx(), c);
                }
                let before = ui.cursor().top();
                got.push((page_tabs(ui, 'a', &opts), ui.cursor().top() > before));
                // Only the first call each frame gets the bar's click.
                assert_eq!(page_tabs(ui, 'a', &opts), None);
            });
            // Nothing is painted here: the font atlas egui would upload is dropped.
            out.textures_delta.clear();
        }
        assert_eq!(got, vec![(Some('c'), false), (None, false), (None, true)]);
    }

    /// A compact row of tabs: which show, which go into More (`tab_overflow`). Tabs 100 wide, 2 apart, More 60.
    #[test]
    fn compact_tabs_overflow_into_more() {
        use super::tab_overflow;
        let five = [100.0; 5];
        let none: Vec<usize> = Vec::new();
        // All fit (5 x 100 + 4 x 2 = 508): no More.
        assert_eq!(tab_overflow(&five, Some(4), 508.0, 2.0, 60.0), (vec![0, 1, 2, 3, 4], none.clone()));
        // One short: More takes 62 of 507, which leaves 445 for four tabs (406) in order.
        assert_eq!(tab_overflow(&five, Some(0), 507.0, 2.0, 60.0), (vec![0, 1, 2, 3], vec![4]));
        // The selected one in the overflow takes the last place; the tab it displaces goes to the menu, and the
        // others keep their order.
        assert_eq!(tab_overflow(&five, Some(4), 507.0, 2.0, 60.0), (vec![0, 1, 2, 4], vec![3]));
        assert_eq!(tab_overflow(&five, Some(4), 400.0, 2.0, 60.0), (vec![0, 1, 4], vec![2, 3]));
        // A wider selected tab can push out more than one.
        assert_eq!(tab_overflow(&[100.0, 100.0, 100.0, 100.0, 250.0], Some(4), 507.0, 2.0, 60.0), (vec![0, 4], vec![1, 2, 3]));
        // The selected one is the last that fits: unchanged.
        assert_eq!(tab_overflow(&five, Some(3), 507.0, 2.0, 60.0), (vec![0, 1, 2, 3], vec![4]));
        // Selected inside the row, or none selected: the same as plain order.
        assert_eq!(tab_overflow(&five, Some(1), 400.0, 2.0, 60.0), (vec![0, 1, 2], vec![3, 4]));
        assert_eq!(tab_overflow(&five, None, 400.0, 2.0, 60.0), (vec![0, 1, 2], vec![3, 4]));
        // The order never changes: a narrow tab after one that doesn't fit stays in the menu.
        assert_eq!(tab_overflow(&[100.0, 300.0, 20.0], Some(0), 300.0, 2.0, 60.0), (vec![0], vec![1, 2]));
        // A single very wide tab shows alone, with nothing to put in a menu.
        assert_eq!(tab_overflow(&[900.0], Some(0), 300.0, 2.0, 60.0), (vec![0], none.clone()));
        // A very wide tab first, none selected: one tab at least shows.
        assert_eq!(tab_overflow(&[900.0, 100.0], None, 300.0, 2.0, 60.0), (vec![0], vec![1]));
        // Selected wider than the row: it shows, the rest go into the menu.
        assert_eq!(tab_overflow(&[100.0, 900.0], Some(1), 300.0, 2.0, 60.0), (vec![1], vec![0]));
        // No tabs: nothing either way.
        assert_eq!(tab_overflow(&[], None, 300.0, 2.0, 60.0), (none.clone(), none));
    }

    /// A table row sized for wrapped badges is as tall as the lines they take, with the gap between lines only.
    #[test]
    fn wrapped_badges_take_the_height_of_their_lines() {
        assert_eq!(stacked_height(0, 24.0, 6.0), 0.0);
        assert_eq!(stacked_height(1, 24.0, 6.0), 24.0);
        assert_eq!(stacked_height(3, 24.0, 6.0), 84.0);
    }

    #[test]
    fn ages_read_in_the_largest_whole_unit() {
        for (secs, text) in [(-5, "just now"), (0, "just now"), (59, "just now"), (60, "1 min ago"), (2460, "41 min ago"), (3599, "59 min ago"), (3600, "1 h ago"), (64_800, "18 h ago"), (172_799, "47 h ago"), (172_800, "2 d ago"), (900_000, "10 d ago")] {
            assert_eq!(age_text(secs), text, "{secs}");
        }
    }

    /// Values as the pages pass them to `stat`: compact credits, light years, tonnes, durations, ranks and powers.
    #[test]
    fn a_unit_after_the_figure_is_set_apart() {
        for (value, number, unit) in [
            ("19.6 ly", "19.6", "ly"),
            ("27.63 B Cr", "27.63 B", "Cr"),
            ("35.5 M Cr", "35.5 M", "Cr"),
            ("50 k Cr", "50 k", "Cr"),
            ("999 Cr", "999", "Cr"),
            ("-1.2 M Cr", "-1.2 M", "Cr"),
            ("\u{2212}3.2 %", "\u{2212}3.2", "%"),
            ("430 t", "430", "t"),
            ("12.5 t", "12.5", "t"),
            ("0 / 3 t", "0 / 3", "t"),
            ("1,234 light years", "1,234", "light years"),
        ] {
            assert_eq!(split_unit(value), (number, unit), "{value}");
        }
        // Whole: no figure first, words in among the figures, nothing after the last figure.
        for value in ["Archon Delaine", "—", "3h 05m", "12m 09s", "3 h 20 min", "4 / 7", "12 / 30 / 4", "4 · 7", "97.5%", "2 of 3", "35.5 M", "42", ""] {
            assert_eq!(split_unit(value), (value, ""), "{value}");
        }
    }
}

/// A stat tile (docs/DESIGN.md): what it counts, the figure and its unit, one line under it (a note, or the change over
/// a named period) and a trend line in `GRAY` whose latest point is in `ACCENT`. Build it, then [`StatTile::show`].
pub struct StatTile<'a> {
    label: &'a str,
    value: &'a str,
    /// The line under the figure, and whether it's a change for the better (none: a note).
    sub: Option<(&'a str, Option<bool>)>,
    trend: &'a [f64],
    /// A second line under the first, in `DIM` ([`StatTile::detail`]).
    detail: Option<&'a str>,
    /// The trend line at the tile's bottom ([`StatTile::trend_at_bottom`]).
    trend_at_bottom: bool,
}

/// A stat tile's figure: `role::PAGE_TITLE` a little tighter, as the canvas sets it.
const TILE_VALUE: Role = Role { tracking: -0.025, ..role::PAGE_TITLE };
/// A stat tile's unit: 14 pt Medium in `DIM`.
const TILE_UNIT: Role = Role { weight: Weight::Medium, color: pal::DIM, ..role::BODY };

impl<'a> StatTile<'a> {
    /// `value` as [`stat`] takes it (`27.63 B Cr`): a unit after the figure is set smaller, in `DIM`.
    pub fn new(label: &'a str, value: &'a str) -> Self {
        StatTile { label, value, sub: None, trend: &[], detail: None, trend_at_bottom: false }
    }

    /// A second line in `DIM` under the first, for a tile that has a note as well as its change ("18 sessions over 19
    /// days" under "+132% on the 30 days before").
    pub fn detail(self, detail: &'a str) -> Self {
        StatTile { detail: Some(detail), ..self }
    }

    /// The trend line at the tile's bottom ([`card_bottom`]), level with the tiles beside it in a row of [`cards`]
    /// when they have more lines or fewer.
    pub fn trend_at_bottom(self) -> Self {
        StatTile { trend_at_bottom: true, ..self }
    }

    /// A line under the figure in `DIM`: what it counts, or how it's made up.
    pub fn note(self, note: &'a str) -> Self {
        StatTile { sub: Some((note, None)), ..self }
    }

    /// The change over a named period, with its sign (`+2.1 B Cr in the last 30 days`): SemiBold in `GOOD` when
    /// `good`, else `BAD_TEXT`, after an arrow the way the sign points.
    pub fn change(self, change: &'a str, good: bool) -> Self {
        StatTile { sub: Some((change, Some(good))), ..self }
    }

    /// The values the trend line runs through, oldest first (two at least, or there's no line).
    pub fn trend(self, values: &'a [f64]) -> Self {
        StatTile { trend: values, ..self }
    }

    pub fn show(self, ui: &mut Ui) {
        let frame = card_frame().inner_margin(Margin { left: 20, right: 20, top: 18, bottom: 16 });
        framed(ui, frame, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(role::CARD_TITLE.text(self.label));
            let (number, unit) = split_unit(self.value);
            let mut job = egui::text::LayoutJob::default();
            job.append(number, 0.0, TILE_VALUE.format());
            if !unit.is_empty() {
                job.append(unit, 6.0, unit_format(ui.ctx(), TILE_UNIT, TILE_VALUE));
            }
            ui.add(egui::Label::new(job).extend());
            match self.sub {
                Some((note, None)) => {
                    ui.add(egui::Label::new(role::SECONDARY.paragraph(note)).wrap());
                }
                Some((change, Some(good))) => {
                    let arrow = match change.chars().next() {
                        Some('+') => format!("{} ", egui_phosphor::regular::ARROW_UP),
                        Some('-' | '\u{2212}') => format!("{} ", egui_phosphor::regular::ARROW_DOWN),
                        _ => String::new(),
                    };
                    let ink = if good { pal::GOOD } else { pal::BAD_TEXT };
                    ui.add(egui::Label::new(role::SECONDARY.semibold().with_color(ink).paragraph(format!("{arrow}{change}"))).wrap());
                }
                None => {}
            }
            if let Some(detail) = self.detail {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(detail)).wrap());
            }
            if self.trend.len() >= 2 {
                let trend = |ui: &mut Ui| {
                    ui.add_space(space::S8);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
                    let points = trend_points(rect, self.trend);
                    if let Some(last) = points.last().copied() {
                        let p = ui.painter();
                        p.add(egui::Shape::line(points, Stroke::new(1.5, pal::GRAY)));
                        // The latest point on the right edge: an accent dot ringed in the card's colour.
                        p.circle_filled(last, 6.0, pal::CARD);
                        p.circle_filled(last, 4.0, pal::ACCENT);
                    }
                };
                if self.trend_at_bottom {
                    card_bottom(ui, trend);
                } else {
                    trend(ui);
                }
            }
        });
    }
}

/// A unit's section after a figure in `figure`, on the figure's baseline. egui lines up the bottoms of the fonts' boxes,
/// and the bigger font reaches further below its baseline, so the unit would sit low; a line height taller by the
/// difference in descent (Inter's is 494 of 2,048 units) lifts it by as much.
fn unit_format(ctx: &egui::Context, unit: Role, figure: Role) -> egui::TextFormat {
    const DESCENT: f32 = 494.0 / 2048.0;
    let own = ctx.fonts_mut(|f| f.row_height(&unit.font()));
    egui::TextFormat { line_height: Some(own + (figure.size - unit.size) * DESCENT), ..unit.format() }
}

/// A trend line's points across `rect` through `values`, oldest at the left: the lowest 2 pt over the bottom, the
/// highest 2 pt under the top; all alike, a flat line along the bottom. None for values that aren't all numbers. The
/// stat tile's trend draws through them, and the toolbar's EDDN rate.
pub fn trend_points(rect: Rect, values: &[f64]) -> Vec<Pos2> {
    let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    if !lo.is_finite() || !hi.is_finite() || values.iter().any(|v| !v.is_finite()) {
        return Vec::new();
    }
    let span = if hi > lo { hi - lo } else { 1.0 };
    let steps = values.len().saturating_sub(1).max(1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(i, v)| Pos2::new(rect.left() + rect.width() * i as f32 / steps, rect.bottom() - 2.0 - ((v - lo) / span) as f32 * (rect.height() - 4.0)))
        .collect()
}

/// Key/value line for inside a `Grid`: the key in `DIM`, the value as given (`TEXT` unless it says otherwise).
pub fn kv(ui: &mut Ui, key: &str, value: impl Into<RichText>) {
    ui.label(role::BODY.with_color(pal::DIM).text(key));
    ui.label(value.into());
    ui.end_row();
}

/// Key and value rows as docs/DESIGN.md draws them: the key in `DIM` on the left, the value on the right with tabular
/// figures, a hairline between rows.
pub fn kv_list<'a>(ui: &mut Ui, rows: impl IntoIterator<Item = (&'a str, RichText)>) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // Rows as tall as their text, not a control's height.
        ui.spacing_mut().interact_size.y = 0.0;
        for (i, (key, value)) in rows.into_iter().enumerate() {
            if i > 0 {
                let r = ui.available_rect_before_wrap();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, pal::CARD_HI));
            }
            ui.add_space(9.0);
            ui.horizontal(|ui| {
                ui.label(role::BODY.with_color(pal::DIM).text(key));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(value.font(role::BODY.semibold().tabular().font())).truncate());
                });
            });
            ui.add_space(9.0);
        }
    });
}

/// How fresh something is (a price, a scan): a dot and its age, "41 min ago", in `DIM`. The dot is `GOOD` under an hour
/// old, `GRAY` up to 12 hours, `WARN` when older. `age_secs` is its age in seconds. Its tooltip says what the dot's
/// colour means ([`freshness_says`]), so a page can close its legend.
pub fn freshness(ui: &mut Ui, age_secs: i64) -> Response {
    freshness_about(ui, age_secs, "")
}

/// [`freshness`] with `what` the age is of at the start of its tooltip ("When its market was last reported").
pub fn freshness_about(ui: &mut Ui, age_secs: i64, what: &str) -> Response {
    let dot = freshness_colour(age_secs);
    let says = freshness_says(age_secs);
    let tip = if what.is_empty() { says } else { format!("{what}: {says}") };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (r, _) = ui.allocate_exact_size(Vec2::new(7.0, role::SECONDARY.line), Sense::hover());
        ui.painter().circle_filled(r.center(), 3.5, dot);
        ui.label(role::SECONDARY.text(age_text(age_secs)))
    })
    .inner
    .on_hover_text(tip)
}

/// How old something is and what [`freshness`]'s dot colour for that age means: "28 h ago. Yellow: older than 12 h,
/// check before you fly."
pub fn freshness_says(age_secs: i64) -> String {
    let colour = if age_secs < 3600 {
        "Green: under 1 h old"
    } else if age_secs <= 43_200 {
        "Grey: 1 to 12 h old"
    } else {
        "Yellow: older than 12 h, check before you fly"
    };
    let age = age_text(age_secs);
    let mut age = age.chars();
    let age = age.next().map(|c| c.to_uppercase().chain(age).collect::<String>()).unwrap_or_default();
    format!("{age}. {colour}.")
}

/// [`freshness`]'s dot for an age: `GOOD` under an hour, `GRAY` up to 12 hours, `WARN` older.
fn freshness_colour(age_secs: i64) -> Color32 {
    if age_secs < 3600 {
        pal::GOOD
    } else if age_secs <= 43_200 {
        pal::GRAY
    } else {
        pal::WARN
    }
}

/// [`freshness`] as a tag, for a line of tags ([`facts_line`]): a neutral badge with the dot and the age.
pub fn freshness_tag(ui: &mut Ui, age_secs: i64) -> Response {
    badge_dot(ui, &age_text(age_secs), freshness_colour(age_secs)).on_hover_text(freshness_says(age_secs))
}

/// The facts under a place's name (a station, a carrier, a ship): its system with a copy button first, then each fact
/// as a neutral tag ("0.0 ly", "L pad", "1,684 ls"), then how fresh with [`freshness_tag`]; `more` adds tags of its own
/// after them. Each piece wraps whole onto the next line when the width runs out, never breaking inside, so a narrow
/// card shows the same line in two rows rather than cut at random. Returns the freshness tag's response.
pub fn facts_line(ui: &mut Ui, system: Option<&str>, facts: &[String], age_secs: Option<i64>, more: impl FnOnce(&mut Ui)) -> Option<Response> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(TAG_GAP);
        ui.spacing_mut().interact_size.y = 0.0;
        if let Some(system) = system.filter(|s| !s.is_empty()) {
            // The name and its button as one piece, so they wrap together.
            let text = ui.painter().layout_no_wrap(system.to_owned(), role::SECONDARY.font(), pal::DIM).size().x;
            let size = Vec2::new((text.ceil() + 2.0 + 26.0).min(ui.max_rect().width()), 26.0);
            // From the right, so a name too long for the line is cut short and its button stays.
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                copy_icon(ui, system);
                ui.add(egui::Label::new(role::SECONDARY.text(system)).truncate());
            });
        }
        for f in facts {
            badge(ui, f, pal::TEXT);
        }
        let fresh = age_secs.map(|a| freshness_tag(ui, a));
        more(ui);
        fresh
    })
    .inner
}

/// "just now", "41 min ago", "18 h ago", "3 d ago": an age in its largest whole unit, hours up to two days.
pub fn age_text(secs: i64) -> String {
    match secs.max(0) {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..172_800 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    }
}

/// The empty state: an icon in a circle, what's missing, and one line saying how to fill it.
pub fn empty(ui: &mut Ui, icon: &str, title: &str, hint: &str) {
    empty_with(ui, icon, title, hint, None);
}

/// [`empty`] with an action under it; true when it's clicked.
pub fn empty_with(ui: &mut Ui, icon: &str, title: &str, hint: &str, action: Option<&str>) -> bool {
    let mut clicked = false;
    // In a card it sits 32 below what's above it and leaves 24 under it; on the page itself it is a block like any other,
    // [`page_gap`] from its neighbours, which the page writes.
    let in_card = ui.stack().iter().any(|s| s.frame().fill == pal::CARD);
    if in_card {
        ui.add_space(space::S32);
    }
    let shown = ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 24.0, pal::CARD_HI);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(22.0), pal::DIM);
        ui.add_space(space::S4);
        ui.label(role::PANEL_TITLE.text(title));
        if !hint.is_empty() {
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(380.0));
                ui.add(egui::Label::new(role::SECONDARY.paragraph(hint)).wrap().halign(Align::Center));
            });
        }
        if let Some(a) = action {
            ui.add_space(space::S8);
            clicked = button(ui, a).clicked();
        }
    });
    crate::layout_dump::mark(ui, "empty", shown.response.rect);
    if in_card {
        ui.add_space(space::S24);
    }
    clicked
}

/// How a [`banner`] reads: information, a warning, or danger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warn,
    Danger,
}

/// The icon of a [`banner`], in points.
const BANNER_ICON: f32 = 18.0;

/// A banner, above a page's content or in a card: what happened (`title`, a sentence) and what it means or what to do
/// (`detail`), in one paragraph, on the tone's tint with its icon, so the colour isn't all that says it: information in
/// blue, a warning in yellow, danger in red. It can't be closed: a warning or danger stays while it applies, and so does
/// an information banner that says what to do now or states a fact about the result under it ("so the search was
/// widened to 250 ly"). Information the commander may close for good is an [`info_banner`].
pub fn banner(ui: &mut Ui, tone: Tone, title: &str, detail: &str) {
    banner_impl(ui, tone, title, detail, None::<fn(&mut Ui)>, None);
}

/// [`banner`] with buttons at its right. `actions` adds them right to left, so the first one added is the rightmost
/// (Close, say).
pub fn banner_with(ui: &mut Ui, tone: Tone, title: &str, detail: &str, actions: impl FnOnce(&mut Ui)) {
    banner_impl(ui, tone, title, detail, Some(actions), None);
}

/// How long a closed text takes to go, or to come back, in seconds.
const CLOSE_EASE: f32 = 0.15;

/// An information banner the commander may close for good, with an X at its top right: news or a promise worth
/// reading once ("Nothing leaves this PC unless you ask"), never what to do now. `key` names it for good (texts.rs,
/// "accounts.promise"; not its words, which may carry figures); a closed banner stays closed across starts until
/// Settings › Display › Show closed texts again. `gap`: the space under it, which goes with it.
pub fn info_banner(ui: &mut Ui, key: &str, title: &str, detail: &str, gap: f32) {
    closable_banner(ui, key, title, detail, gap, None);
}

/// [`info_banner`] held open or closed (the UI kit), whatever the commander closed.
pub fn info_banner_as(ui: &mut Ui, key: &str, title: &str, detail: &str, gap: f32, closed: bool) {
    closable_banner(ui, key, title, detail, gap, Some(closed));
}

fn closable_banner(ui: &mut Ui, key: &str, title: &str, detail: &str, gap: f32, force: Option<bool>) {
    let closed = force.unwrap_or_else(|| crate::texts::is_closed(ui.ctx(), key, crate::texts::Kind::Banner));
    let t = ease(ui, egui::Id::new(("banner", key)), !closed, force.is_some());
    if t <= 0.0 {
        return;
    }
    collapse(ui, egui::Id::new(("banner", key)), t, |ui| {
        if banner_impl(ui, Tone::Info, title, detail, None::<fn(&mut Ui)>, Some((egui::Id::new(("banner-close", key)), "Close for good. Settings › Display › Show closed texts again brings it back."))) {
            crate::texts::set_closed(ui.ctx(), key, true);
        }
        // The gap under it, `gap` in all: the banner's item spacing is in this scope, and the scope's own follows it.
        ui.add_space(gap - 2.0 * ui.spacing().item_spacing.y);
    });
}

/// An information banner about work in progress ("Preparing the price index"): the commander may close it, but while
/// the caller keeps showing it (the work runs) a small sign stays in its place, its words in full in a tooltip and a
/// click bringing the banner back; once the caller stops showing it, nothing is left. Closed stays closed across starts,
/// as [`info_banner`].
pub fn progress_banner(ui: &mut Ui, key: &str, title: &str, detail: &str) {
    progress_impl(ui, key, title, detail, None, Sign::Working);
}

/// [`progress_banner`] held open or closed (the UI kit).
pub fn progress_banner_as(ui: &mut Ui, key: &str, title: &str, detail: &str, closed: bool) {
    progress_impl(ui, key, title, detail, Some(closed), Sign::Working);
}

/// An information banner about a state that holds for now and changes what you see ("The game is running: these
/// colours show after a restart"): closes as a [`progress_banner`] does, to a small sign (an info icon and its title)
/// that stays while the caller shows it, since hiding it altogether would leave a page that seems not to work.
pub fn state_banner(ui: &mut Ui, key: &str, title: &str, detail: &str) {
    progress_impl(ui, key, title, detail, None, Sign::State);
}

/// What a closed [`progress_banner`] or [`state_banner`] leaves: an hourglass while work runs, an info icon for a state.
#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Working,
    State,
}

fn progress_impl(ui: &mut Ui, key: &str, title: &str, detail: &str, force: Option<bool>, sign: Sign) {
    use egui_phosphor::regular as icon;
    let (glyph, close_tip) = match sign {
        Sign::Working => (icon::HOURGLASS_MEDIUM, "Make it small: a sign stays here while this runs"),
        Sign::State => (icon::INFO, "Make it small: a sign stays here while this holds"),
    };
    let closed = force.unwrap_or_else(|| crate::texts::is_closed(ui.ctx(), key, crate::texts::Kind::Banner));
    let t = ease(ui, egui::Id::new(("progress", key)), !closed, force.is_some());
    if t > 0.0 {
        collapse(ui, egui::Id::new(("progress", key)), t, |ui| {
            if banner_impl(ui, Tone::Info, title, detail, None::<fn(&mut Ui)>, Some((egui::Id::new(("progress-close", key)), close_tip))) {
                crate::texts::set_closed(ui.ctx(), key, true);
            }
        });
    }
    if t < 1.0 {
        collapse(ui, egui::Id::new(("progress-sign", key)), 1.0 - t, |ui| {
            // Its icon and the title on one line, quiet; still (no spinner), so it costs no frames while it waits.
            let words = ui.painter().layout_no_wrap(title.trim_end_matches([':', '.']).to_owned(), role::SECONDARY.font(), pal::DIM);
            let size = Vec2::new(16.0 + space::S8 + words.size().x, role::SECONDARY.line.max(18.0));
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
            let ink = if resp.hovered() { pal::TEXT } else { pal::DIM };
            if ui.is_rect_visible(rect) {
                let p = ui.painter();
                p.text(Pos2::new(rect.left() + 8.0, rect.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), pal::BLUE_TEXT);
                p.galley(Pos2::new(rect.left() + 16.0 + space::S8, rect.center().y - words.size().y / 2.0), words, ink);
            }
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
                ui.set_max_width(360.0);
                let text = if detail.is_empty() { title.to_owned() } else { format!("{title} {detail}") };
                ui.add(egui::Label::new(role::BODY.paragraph(text)).wrap());
                ui.add(egui::Label::new(CAPTION.text("Click to show it in full again.")));
            });
            if resp.clicked() && force.is_none() {
                crate::texts::set_closed(ui.ctx(), key, false);
            }
        });
    }
}

/// How far open a closable text is, 0 closed to 1 open, easing over [`CLOSE_EASE`] when it changes (`still`: no ease,
/// for the kit). Asks for frames only while it moves.
fn ease(ui: &Ui, id: egui::Id, open: bool, still: bool) -> f32 {
    if still {
        return if open { 1.0 } else { 0.0 };
    }
    ui.ctx().animate_bool_with_time(id.with("ease"), open, CLOSE_EASE)
}

/// Draws `add` at `t` (0 to 1) of its height, faded as much, so what's under it moves up smoothly while it goes, the
/// item spacing after it too, down to nothing at 0; at 1 as it is. Its full height is remembered from the frames it was
/// drawn.
fn collapse(ui: &mut Ui, id: egui::Id, t: f32, add: impl FnOnce(&mut Ui)) {
    let hid = id.with("height");
    if t >= 1.0 {
        let h = ui.scope(add).response.rect.height();
        ui.data_mut(|d| d.insert_temp(hid, h));
        return;
    }
    let full = ui.data(|d| d.get_temp::<f32>(hid)).unwrap_or(0.0);
    // What it takes with the spacing after it, eased: (full + spacing) at 1, nothing at 0.
    let spacing = ui.spacing().item_spacing.y;
    let room = ((full + spacing) * t).round() - spacing;
    let shown = room.max(0.0);
    let at = ui.cursor().min;
    let w = ui.available_width();
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(hid).max_rect(Rect::from_min_size(at, Vec2::new(w, f32::INFINITY))).layout(*ui.layout()));
    child.set_clip_rect(ui.clip_rect().intersect(Rect::from_min_size(at, Vec2::new(w, shown))));
    child.multiply_opacity(t);
    add(&mut child);
    let h = child.min_rect().height();
    ui.data_mut(|d| d.insert_temp(hid, h));
    ui.allocate_exact_size(Vec2::new(w, shown), Sense::hover());
    if room < 0.0 {
        // Less than the spacing that follows: take that back too.
        ui.add_space(room);
    }
}

/// The banner's close button: an X, quiet until hovered, centred on the first line, taking no more height than it.
const BANNER_CLOSE: f32 = 26.0;

fn banner_close(ui: &mut Ui, id: egui::Id, lift: f32, tip: &str) -> Response {
    use egui_phosphor::regular as icon;
    let (r, _) = ui.allocate_exact_size(Vec2::new(BANNER_CLOSE, lift + role::BODY.line), Sense::hover());
    let square = Rect::from_center_size(Pos2::new(r.center().x, r.bottom() - role::BODY.line / 2.0), Vec2::splat(BANNER_CLOSE));
    let resp = ui.interact(square, id, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close"));
    if ui.is_rect_visible(square) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(square, corner::CONTROL, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        p.text(square.center(), Align2::CENTER_CENTER, icon::X, FontId::proportional(15.0), if resp.hovered() { pal::TEXT } else { pal::DIM });
        if resp.has_focus() {
            p.rect_stroke(square.expand(2.0), corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

/// Returns whether its close button (`close`: its id and tooltip) was clicked.
fn banner_impl(ui: &mut Ui, tone: Tone, title: &str, detail: &str, actions: Option<impl FnOnce(&mut Ui)>, close: Option<(egui::Id, &str)>) -> bool {
    use egui_phosphor::regular as icon;
    let (tint, strength, glyph, ink) = match tone {
        Tone::Info => (pal::BLUE, 0.13, icon::INFO, pal::BLUE_TEXT),
        Tone::Warn => (pal::WARN, 0.11, icon::WARNING, pal::WARN),
        Tone::Danger => (pal::BAD, 0.14, icon::WARNING_CIRCLE, pal::BAD_TEXT),
    };
    let line = |r: Role| egui::TextFormat { line_height: Some(r.line), ..r.format() };
    let mut job = egui::text::LayoutJob::default();
    job.append(title, 0.0, line(role::BODY.semibold()));
    if !detail.is_empty() {
        job.append(" ", 0.0, line(role::BODY));
        job.append(detail, 0.0, line(role::BODY.with_color(pal::DIM)));
    }
    // Beside buttons the text comes down to their middle (a one-line banner reads centred), and the padding is a
    // little less, as the buttons fill the height.
    let lift = if actions.is_some() { (CONTROL_H - role::BODY.line) / 2.0 } else { 0.0 };
    let margin = if actions.is_some() {
        Margin { left: 16, right: 12, top: 12, bottom: 12 }
    } else if close.is_some() {
        // The X's square reaches a little into the right padding.
        Margin { left: 16, right: 10, top: 14, bottom: 14 }
    } else {
        Margin::symmetric(16, 14)
    };
    let mut closed = false;
    let shown = egui::Frame::new().fill(tint.gamma_multiply(strength)).corner_radius(corner::CALLOUT).inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            // The icon on the first line's middle.
            let (r, _) = ui.allocate_exact_size(Vec2::new(BANNER_ICON, lift + role::BODY.line), Sense::hover());
            ui.painter().text(Pos2::new(r.center().x, r.bottom() - role::BODY.line / 2.0), Align2::CENTER_CENTER, glyph, FontId::proportional(BANNER_ICON), ink);
            let text = |ui: &mut Ui| {
                ui.vertical(|ui| {
                    ui.add_space(lift);
                    ui.add(egui::Label::new(job).wrap());
                });
            };
            if actions.is_none() && close.is_none() {
                text(ui);
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if let Some((id, tip)) = close {
                    closed = banner_close(ui, id, lift, tip).clicked();
                }
                if let Some(add) = actions {
                    add(ui);
                    ui.add_space(space::S4);
                }
                ui.with_layout(Layout::left_to_right(Align::Min), text);
            });
        });
    });
    crate::layout_dump::frame(ui, "banner", shown.response.rect, shown.response.rect - margin);
    closed
}

/// The toast on screen: what it says and when it was raised (`InputState::time`).
#[derive(Clone)]
struct Toast {
    text: String,
    at: f64,
    /// Something that didn't happen ([`toast_refused`]): a yellow mark, not the green check.
    refused: bool,
}

/// How long a toast stays, and how long of that it takes to fade, in seconds.
const TOAST_FOR: f64 = 2.5;
const TOAST_FADE: f64 = 0.3;

fn toast_id() -> egui::Id {
    egui::Id::new("nexus-toast")
}

/// Says briefly that something happened ("Copied Orrere"), at the bottom of the window, where it covers neither the
/// toolbar nor the alerts at the top right. A newer toast replaces the one showing. [`show_toast`] draws it.
pub fn toast(ctx: &egui::Context, text: impl Into<String>) {
    let at = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(toast_id(), Toast { text: text.into(), at, refused: false }));
    ctx.request_repaint();
}

/// A [`toast`] for a click that did nothing, and why ("No room for another pin"): a yellow warning mark in place of
/// the check.
pub fn toast_refused(ctx: &egui::Context, text: impl Into<String>) {
    let at = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(toast_id(), Toast { text: text.into(), at, refused: true }));
    ctx.request_repaint();
}

/// Draws the toast [`toast`] raised, for 2.5 seconds, fading at the end. Call it once a frame, from the main window
/// only.
pub fn show_toast(ctx: &egui::Context) {
    let Some(t) = ctx.data(|d| d.get_temp::<Toast>(toast_id())) else { return };
    let age = ctx.input(|i| i.time) - t.at;
    if age >= TOAST_FOR {
        ctx.data_mut(|d| d.remove::<Toast>(toast_id()));
        return;
    }
    let left = TOAST_FOR - age;
    egui::Area::new(toast_id()).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -space::S32)).interactable(false).show(ctx, |ui| {
        ui.multiply_opacity((left / TOAST_FADE).clamp(0.0, 1.0) as f32);
        toast_shape(ui, &t.text, t.refused);
    });
    // Repaint only for the fade and the end: nothing moves before then.
    if left > TOAST_FADE {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left - TOAST_FADE));
    } else {
        ctx.request_repaint();
    }
}

/// A toast as [`show_toast`] draws it, where it's put: a pill with a check in a green circle. The kit shows one.
pub fn toast_pill(ui: &mut Ui, text: &str) -> Response {
    toast_shape(ui, text, false)
}

fn toast_shape(ui: &mut Ui, text: &str, refused: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), BUTTON_LABEL.font(), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(12.0 + 22.0 + 10.0 + galley.size().x + 16.0, 40.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.add(Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(128) }.as_shape(rect, corner::ROUND));
        p.rect_filled(rect, corner::ROUND, pal::CARD_HI);
        let check = Pos2::new(rect.left() + 12.0 + 11.0, rect.center().y);
        let (fill, mark) = if refused { (pal::WARN, egui_phosphor::regular::EXCLAMATION_MARK) } else { (pal::GOOD, egui_phosphor::regular::CHECK) };
        p.circle_filled(check, 11.0, fill);
        p.text(check, Align2::CENTER_CENTER, mark, FontId::proportional(14.0), pal::WINDOW);
        p.galley(Pos2::new(rect.left() + 44.0, rect.center().y - galley.size().y / 2.0), galley, pal::TEXT);
    }
    resp
}

/// How long a [`loading`] bar takes to slide across, in seconds.
const LOAD_PERIOD: f64 = 1.5;

/// Work under way over results that stay put (docs/DESIGN.md: never blank the page): `title` with `note` at its right
/// ("Results so far stay put"; empty for none), a thin bar sliding across, and `add`'s content dimmed under it. When
/// not `busy`, only the content, as it is.
pub fn loading<R>(ui: &mut Ui, busy: bool, title: &str, note: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !busy {
        return add(ui);
    }
    ui.ctx().request_repaint();
    let phase = (ui.input(|i| i.time) / LOAD_PERIOD).fract() as f32;
    loading_at(ui, phase, title, note, add)
}

/// [`loading`], busy, with its bar held at `phase` (0 to 1) of its slide: the kit shows it so, still.
pub fn loading_at<R>(ui: &mut Ui, phase: f32, title: &str, note: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.label(role::BODY.semibold().text(title));
        if !note.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(role::LABEL.with_color(pal::DIM).text(note)));
        }
    });
    ui.add_space(space::S4);
    let (track, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(track, corner::ROUND, pal::CARD_HI);
    // A bar 38 % as wide, from just off the left to just off the right.
    let w = track.width() * 0.38;
    let left = track.left() - w + phase.clamp(0.0, 1.0) * (track.width() + w);
    let bar = Rect::from_x_y_ranges(left..=left + w, track.y_range()).intersect(track);
    if bar.width() > 0.0 {
        p.rect_filled(bar, corner::ROUND, pal::ACCENT);
    }
    ui.add_space(space::S4);
    ui.scope(|ui| {
        ui.multiply_opacity(0.45);
        add(ui)
    })
    .inner
}

/// How long a copy button says "Copied", in seconds.
const COPIED_FOR: f64 = 1.5;

/// A name you might paste into the game (a system, a station, a carrier's ID) in `look` (`role::PANEL_TITLE` up to
/// `role::HEADING`), with a visible [`copy_button`] beside it. Returns the button's response.
pub fn system_name(ui: &mut Ui, name: &str, look: Role) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        ui.label(look.text(name));
        copy_button(ui, name)
    })
    .inner
}

/// "Copy" with its icon: copies `text`, says "Copied" with a check for a moment and raises a toast.
pub fn copy_button(ui: &mut Ui, text: &str) -> Response {
    copy_impl(ui, text, false, None)
}

/// [`copy_button`] as an icon alone, for a board of names where words would crowd.
pub fn copy_icon(ui: &mut Ui, text: &str) -> Response {
    copy_impl(ui, text, true, None)
}

/// [`copy_button`] (or [`copy_icon`], `icon_only`) held at rest or copied: the kit shows both, still.
pub fn copy_still(ui: &mut Ui, text: &str, icon_only: bool, copied: bool) -> Response {
    copy_impl(ui, text, icon_only, Some(copied))
}

fn copy_impl(ui: &mut Ui, text: &str, icon_only: bool, still: Option<bool>) -> Response {
    copy_sized(ui, text, icon_only, still, 26.0, 14.0)
}

/// [`copy_impl`] with an icon-only button `side` points square and its glyph `glyph_size` points: smaller in a feed
/// (24) and under a name in a table (20).
fn copy_sized(ui: &mut Ui, text: &str, icon_only: bool, still: Option<bool>, side: f32, glyph_size: f32) -> Response {
    use egui_phosphor::regular as icon;
    // Under the id the button is about to get: when it was clicked.
    let id = ui.next_auto_id().with("copied");
    let now = ui.input(|i| i.time);
    let copied = still.unwrap_or_else(|| ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|at| now - at < COPIED_FOR));
    let galley = (!icon_only).then(|| ui.painter().layout_no_wrap(if copied { "Copied" } else { "Copy" }.into(), role::LABEL.semibold().font(), Color32::PLACEHOLDER));
    let size = galley.as_ref().map_or(Vec2::splat(side), |g| Vec2::new(7.0 + 14.0 + 5.0 + g.size().x + 7.0, 26.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered() && still.is_none();
    let (fill, ink) = match (copied, icon_only) {
        (true, _) => (pal::GOOD.gamma_multiply(0.16), pal::GOOD),
        (false, false) if hovered => (ui.visuals().widgets.hovered.weak_bg_fill, pal::TEXT),
        (false, false) => (pal::CARD_HI, pal::TEXT),
        (false, true) if hovered => (pal::CARD_HI, pal::TEXT),
        (false, true) => (Color32::TRANSPARENT, pal::DIM),
    };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner::CHIP, fill);
        let glyph = if copied { icon::CHECK } else { icon::COPY };
        match galley {
            Some(g) => {
                p.text(Pos2::new(rect.left() + 14.0, rect.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), ink);
                p.galley(Pos2::new(rect.left() + 26.0, rect.center().y - g.size().y / 2.0), g, ink);
            }
            None => {
                p.text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(glyph_size), ink);
            }
        }
        if resp.has_focus() {
            p.rect_stroke(rect.expand(2.0), corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        }
    }
    if still.is_none() {
        if resp.clicked() {
            ui.ctx().copy_text(text.to_owned());
            ui.data_mut(|d| d.insert_temp(id, now));
            toast(ui.ctx(), format!("Copied {text}"));
        } else if copied {
            // Back to "Copy" when the moment is over, without waiting for the pointer to move.
            let at = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(now);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((COPIED_FOR - (now - at)).max(0.0)));
        }
    }
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Copy {text}")));
    if icon_only { resp.on_hover_text(format!("Copy {text}")) } else { resp }
}

/// A table column heading: 12 pt SemiBold in `DIM`.
pub fn th(ui: &mut Ui, text: &str) {
    ui.label(TH.text(text));
}

const TH: Role = role::LABEL.semibold();

/// How wide [`th`] sets `text`: for a column sized to its heading.
pub fn th_width(ui: &Ui, text: &str) -> f32 {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, TH.format());
    ui.painter().layout_job(job).size().x
}

/// A cell's content against its right edge: a column of numbers, and its heading.
pub fn right<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::right_to_left(Align::Center), add).inner
}

/// A number in a table cell, right-aligned with tabular figures, so a column of them lines up.
pub fn td_num(ui: &mut Ui, text: impl Into<RichText>) -> Response {
    right(ui, |ui| ui.label(text.into().font(role::BODY.tabular().font())))
}

/// A table: hairlines between rows instead of stripes, cells centred, digits tabular, the columns as wide as the page
/// sets them. `id` keeps its scroll position apart from other tables': give every table its own, and a table that lays
/// out other columns in a narrow window one per layout.
///
/// Give it a [`flex_column`], or two that share the room equally: it takes the room the others leave, so the table
/// still fits the window, as long as the other columns add up to less than a 1,000-pixel window leaves. A last column
/// that is `Column::remainder()` does the same.
///
/// `build` gets a [`Table`], which takes egui_extras' `TableBuilder` calls; body rows come as a [`Row`], which takes
/// `TableRow`'s.
pub fn table<R>(ui: &mut Ui, id: &str, build: impl FnOnce(Table<'_>) -> R) -> R {
    // An id of its own, so the table doesn't depend on what the page shows above it.
    let shown = ui.scope_builder(egui::UiBuilder::new().id(egui::Id::new(("nexus-table", id))), |ui| {
        // Within the table: a selected row on the accent's tint with its text left `TEXT` (egui_extras would colour
        // it), a hovered row one step lighter than the card, and every digit tabular.
        let v = ui.visuals_mut();
        v.selection.bg_fill = pal::ACCENT_BG;
        v.selection.stroke.color = pal::TEXT;
        v.widgets.hovered.bg_fill = lerp_color(pal::CARD, pal::CARD_HI, 0.5);
        let tabular = role::BODY.tabular().font().family;
        for (style, size) in [(egui::TextStyle::Body, size::BODY), (egui::TextStyle::Button, size::CALLOUT), (egui::TextStyle::Small, size::FOOTNOTE)] {
            ui.style_mut().text_styles.insert(style, FontId::new(size, tabular.clone()));
        }
        // A table scrolls in whatever height is left (egui_extras would take at least 200 points, past what's below).
        let inner = egui_extras::TableBuilder::new(ui).id_salt(id).striped(false).min_scrolled_height(0.0).cell_layout(Layout::left_to_right(Align::Center));
        build(Table { inner, clicks: false })
    });
    crate::layout_dump::mark(ui, "table", shown.response.rect);
    shown.inner
}

/// A [`table`] being set up: egui_extras' `TableBuilder`, whose stripes give way to hairlines. It takes the
/// `TableBuilder` calls the pages make; another is a one-line addition here.
pub struct Table<'a> {
    inner: egui_extras::TableBuilder<'a>,
    /// Whether its rows take clicks (`sense`): then the words in them can't be selected, since a selectable label
    /// would take the click from its row (a click on a name would select it instead of opening the row).
    clicks: bool,
}

impl<'a> Table<'a> {
    fn map(self, f: impl FnOnce(egui_extras::TableBuilder<'a>) -> egui_extras::TableBuilder<'a>) -> Self {
        Table { inner: f(self.inner), clicks: self.clicks }
    }
    pub fn sense(self, sense: Sense) -> Self {
        Table { inner: self.inner.sense(sense), clicks: sense.senses_click() }
    }
    pub fn vscroll(self, vscroll: bool) -> Self {
        self.map(|t| t.vscroll(vscroll))
    }
    pub fn min_scrolled_height(self, height: f32) -> Self {
        self.map(|t| t.min_scrolled_height(height))
    }
    pub fn max_scroll_height(self, height: f32) -> Self {
        self.map(|t| t.max_scroll_height(height))
    }
    pub fn auto_shrink(self, auto_shrink: impl Into<egui::Vec2b>) -> Self {
        self.map(|t| t.auto_shrink(auto_shrink))
    }
    pub fn column(self, column: egui_extras::Column) -> Self {
        self.map(|t| t.column(column))
    }
    /// The heading row (egui_extras' own `TableRow`; put [`th`] or [`th_sort`] in its cells), with a hairline under
    /// it. The line is drawn here, outside the rows' scroll area, which would clip it.
    pub fn header(self, height: f32, add: impl FnOnce(egui_extras::TableRow<'_, '_>)) -> HeadedTable<'a> {
        let mut inner = self.inner.header(height, add);
        let ui = inner.ui_mut();
        let spacing = ui.spacing().item_spacing;
        // The table's own scope holds only the heading so far: its width is the row's.
        let x = ui.min_rect().x_range();
        let y = ui.cursor().top() - spacing.y / 2.0;
        ui.painter().hline(egui::Rangef::new(x.min - spacing.x / 2.0, x.max + spacing.x / 2.0), y, Stroke::new(1.0, pal::CARD_HI));
        HeadedTable { inner, clicks: self.clicks }
    }
    /// The rows, with no heading above them.
    pub fn body<F>(self, add: F) -> egui::scroll_area::ScrollAreaOutput<()>
    where
        F: for<'b> FnOnce(Body<'b>),
    {
        let clicks = self.clicks;
        self.inner.body(|b| add(Body::new(b, clicks)))
    }
}

/// A [`table`] with its heading row.
pub struct HeadedTable<'a> {
    inner: egui_extras::Table<'a>,
    clicks: bool,
}

impl HeadedTable<'_> {
    pub fn body<F>(self, add: F) -> egui::scroll_area::ScrollAreaOutput<()>
    where
        F: for<'b> FnOnce(Body<'b>),
    {
        let clicks = self.clicks;
        self.inner.body(|b| add(Body::new(b, clicks)))
    }
}

/// A [`table`]'s rows: egui_extras' `TableBody`, whose rows draw a hairline between them.
pub struct Body<'a> {
    inner: egui_extras::TableBody<'a>,
    line: Hairline,
}

/// Where a body's rows draw their hairlines.
#[derive(Clone)]
struct Hairline {
    painter: egui::Painter,
    /// The rows' left and right: the cells, and the half gap beside them that egui_extras fills too.
    x: egui::Rangef,
    gap: f32,
    /// Whether the row drawn last was selected: its ring is the line under it.
    above_selected: std::rc::Rc<std::cell::Cell<bool>>,
}

impl<'a> Body<'a> {
    fn new(mut inner: egui_extras::TableBody<'a>, clicks: bool) -> Self {
        if clicks {
            // Rows that open on a click: their words can't be selected (the cells inherit this from the body's Ui).
            inner.ui_mut().style_mut().interaction.selectable_labels = false;
        }
        // This frame's geometry, as egui_extras lays the cells out (a cell's Response holds last frame's rect).
        let left = inner.max_rect().left();
        let (columns, width) = (inner.widths().len(), inner.widths().iter().sum::<f32>());
        let ui = inner.ui_mut();
        let spacing = ui.spacing().item_spacing;
        let right = left + width + spacing.x * columns.saturating_sub(1) as f32;
        let line = Hairline {
            painter: ui.painter().clone(),
            x: egui::Rangef::new(left - spacing.x / 2.0, right + spacing.x / 2.0),
            gap: spacing.y,
            above_selected: Default::default(),
        };
        Body { inner, line }
    }

    /// One row `height` tall.
    pub fn row(&mut self, height: f32, add: impl FnOnce(Row<'a, '_>)) {
        let line = self.line.clone();
        self.inner.row(height, |r| add(Row::new(r, line)));
    }
    /// `total` rows `height` tall; only those in view are drawn.
    pub fn rows(self, height: f32, total: usize, mut add: impl FnMut(Row<'_, '_>)) {
        let line = self.line;
        self.inner.rows(height, total, |r| add(Row::new(r, line.clone())));
    }
    /// Rows of their own heights, one per row in order (rows of wrapped badges: [`badge_wrap_height`]); only those in
    /// view are drawn.
    pub fn heterogeneous_rows(self, heights: impl Iterator<Item = f32>, mut add: impl FnMut(Row<'_, '_>)) {
        let Body { mut inner, line } = self;
        let heights: Vec<f32> = heights.collect();
        // egui_extras skips the rows above the view and allocates their height, but once every row has scrolled above
        // it allocates none: the table, and the card around it, shrink to the heading, and everything under them on
        // the page jumps up while you scroll (Engineering › Synthesis). Then the rows' room is taken as one empty row.
        let ui = inner.ui_mut();
        let gap = ui.spacing().item_spacing.y;
        let above = ui.clip_rect().top() - ui.max_rect().top();
        let total: f32 = heights.iter().map(|h| h + gap).sum();
        if !heights.is_empty() && total < above {
            // One empty cell: a row with none takes no height.
            inner.row((total - gap).max(0.0), |mut r| {
                r.col(|_| {});
            });
            return;
        }
        inner.heterogeneous_rows(heights.into_iter(), |r| add(Row::new(r, line.clone())));
    }
    /// The columns' widths as laid out this frame, for sizing rows before they're drawn.
    pub fn widths(&self) -> &[f32] {
        self.inner.widths()
    }
}

/// A [`table`]'s row: egui_extras' `TableRow` (anything else it does is reached through it), with a hairline drawn
/// above it once its cells are in, and a ring around it when it's selected.
pub struct Row<'a, 'b> {
    inner: egui_extras::TableRow<'a, 'b>,
    line: Hairline,
    /// The first cell's rect: the row's top and bottom.
    cell: Option<Rect>,
    selected: bool,
}

impl<'a, 'b> Row<'a, 'b> {
    fn new(inner: egui_extras::TableRow<'a, 'b>, line: Hairline) -> Self {
        Row { inner, line, cell: None, selected: false }
    }
    /// The next cell. Its widgets get the app's own selection and hover look back: the table's are only for the row
    /// fills, which egui_extras paints before the cell exists.
    pub fn col(&mut self, add: impl FnOnce(&mut Ui)) -> (Rect, Response) {
        let mut cell = None;
        let out = self.inner.col(|ui| {
            cell = Some(ui.max_rect());
            let app = ui.ctx().global_style();
            let v = ui.visuals_mut();
            v.selection = app.visuals.selection;
            v.widgets.hovered.bg_fill = app.visuals.widgets.hovered.bg_fill;
            add(ui)
        });
        self.cell = self.cell.or(cell);
        out
    }
    /// Selects the cells added after this call (call it before the first): the accent's tint, and a ring.
    pub fn set_selected(&mut self, selected: bool) {
        self.selected = selected;
        self.inner.set_selected(selected);
    }
}

impl<'a, 'b> std::ops::Deref for Row<'a, 'b> {
    type Target = egui_extras::TableRow<'a, 'b>;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl std::ops::DerefMut for Row<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Drop for Row<'_, '_> {
    /// The hairline goes on last, over the row's own fill, halfway between it and the row above (the heading draws
    /// the first). A selected row gets a ring instead, which also stands for the line under it.
    fn drop(&mut self) {
        let above_selected = self.line.above_selected.replace(self.selected);
        let Some(cell) = self.cell else { return };
        let half = self.line.gap / 2.0;
        if self.selected {
            // The rect egui_extras fills, kept inside what's in view (the heading's line sits just above row 0).
            let mut ring = Rect::from_x_y_ranges(self.line.x, cell.top() - half..=cell.bottom() + half);
            if self.inner.index() == 0 {
                ring.min.y = ring.min.y.max(self.line.painter.clip_rect().top());
            }
            self.line.painter.rect_stroke(ring, 0.0, Stroke::new(1.0, pal::ACCENT.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        } else if self.inner.index() > 0 && !above_selected {
            self.line.painter.hline(self.line.x, cell.top() - half, Stroke::new(1.0, pal::CARD_HI));
        }
    }
}

/// The flexible column of a [`table`]: it takes the width the other columns leave (at least `min`; two of them share
/// it equally) and cuts what doesn't fit.
pub fn flex_column(min: f32) -> egui_extras::Column {
    egui_extras::Column::remainder().at_least(min).clip(true)
}


/// How a table is sorted: a column (the table's own numbering) and the direction; no column = the
/// order the rows came in. Remembered per table ([`TableSort::load`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TableSort {
    pub column: Option<u8>,
    pub descending: bool,
}

impl TableSort {
    pub fn load(ui: &Ui, table: &str) -> TableSort {
        ui.data_mut(|d| *d.get_persisted_mut_or_default::<TableSort>(egui::Id::new(("table-sort", table))))
    }

    fn store(self, ui: &Ui, table: &str) {
        ui.data_mut(|d| d.insert_persisted(egui::Id::new(("table-sort", table)), self));
    }

    /// After a click on `column`'s heading: sorted by it, then reversed, then back to the usual order.
    pub fn clicked(self, column: u8, desc_first: bool) -> TableSort {
        match (self.column == Some(column), self.descending == desc_first) {
            (false, _) => TableSort { column: Some(column), descending: desc_first },
            (true, true) => TableSort { column: Some(column), descending: !desc_first },
            (true, false) => TableSort::default(),
        }
    }

    /// The order to show `rows` in: `cmp` compares two rows by a column, smallest first.
    pub fn order<T>(self, rows: &[T], cmp: impl Fn(&T, &T, u8) -> std::cmp::Ordering) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..rows.len()).collect();
        if let Some(c) = self.column {
            idx.sort_by(|&a, &b| {
                let o = cmp(&rows[a], &rows[b], c);
                if self.descending { o.reverse() } else { o }
            });
        }
        idx
    }
}

/// A column heading that sorts its table: the first click sorts by it (`desc_first` for amounts and
/// times, so the biggest or newest comes first), the second reverses, the third goes back to the
/// table's own order. The sorted column shows an arrow. `table` names the table, for remembering.
pub fn th_sort(ui: &mut Ui, text: &str, column: u8, sort: &mut TableSort, table: &str, desc_first: bool) {
    let on = sort.column == Some(column);
    let arrow = match (on, sort.descending) {
        (true, true) => format!(" {}", egui_phosphor::regular::CARET_DOWN),
        (true, false) => format!(" {}", egui_phosphor::regular::CARET_UP),
        _ => String::new(),
    };
    let r = ui
        .add(egui::Label::new(TH.with_color(if on { pal::TEXT } else { pal::DIM }).text(format!("{text}{arrow}"))).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if on { "Click to reverse; a third click goes back to the usual order" } else { "Click to sort by this column" });
    if r.clicked() {
        *sort = sort.clicked(column, desc_first);
        sort.store(ui, table);
    }
}

/// Compares two optional numbers, smallest first; an unknown value counts as the largest.
pub fn cmp_opt(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    a.unwrap_or(f64::INFINITY).total_cmp(&b.unwrap_or(f64::INFINITY))
}

/// Case-insensitive text order.
pub fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

// ---------------------------------------------------------------------------------------------
// Meters and tags

/// A meter: a slim rounded bar, 4 to 6 pt whatever `height` asks for, on a `CARD_HI` track. Neutral ([`neutral`])
/// while all is well; `WARN` or `BAD` past a threshold, with a word that says so next to it. `text` (an amount) goes to
/// the right of the bar, in 12 pt.
pub fn bar(ui: &mut Ui, frac: f32, color: Color32, height: f32, text: Option<&str>) -> Response {
    let h = height.clamp(4.0, 6.0);
    let width = ui.available_width().max(40.0);
    let galley = text.map(|t| ui.painter().layout_no_wrap(t.to_owned(), role::LABEL.semibold().tabular().font(), pal::TEXT));
    let row_h = galley.as_ref().map_or(h, |g| g.size().y.max(h));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter();
    let track_w = galley.as_ref().map_or(rect.width(), |g| (rect.width() - g.size().x - space::S8).max(h));
    let track = Rect::from_center_size(Pos2::new(rect.left() + track_w / 2.0, rect.center().y), Vec2::new(track_w, h));
    p.rect_filled(track, corner::ROUND, pal::CARD_HI);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut fill = track;
        fill.set_width((track.width() * f).max(h));
        p.rect_filled(fill, corner::ROUND, color);
    }
    if let Some(g) = galley {
        p.galley(Pos2::new(rect.right() - g.size().x, rect.center().y - g.size().y / 2.0), g, pal::TEXT);
    }
    resp
}

/// A meter's fill while all is well: `TEXT` at 82 %, so it reads without a colour that would mean something.
pub fn neutral() -> Color32 {
    pal::TEXT.gamma_multiply(0.82)
}

/// Steps in order as dots: the `done` first ones filled green, the next one filled in `now` (the step being worked on),
/// the rest as grey rings. For a few steps (the way to an engineer: heard of, invited, unlocked).
pub fn step_dots(ui: &mut Ui, steps: usize, done: usize, now: Color32) -> Response {
    const GAP: f32 = 12.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(GAP * steps as f32, 12.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        for i in 0..steps {
            let c = Pos2::new(rect.left() + GAP * (i as f32 + 0.5), rect.center().y);
            match i.cmp(&done) {
                std::cmp::Ordering::Less => p.circle_filled(c, 4.0, pal::GOOD),
                std::cmp::Ordering::Equal => p.circle_filled(c, 4.0, now),
                std::cmp::Ordering::Greater => p.circle_stroke(c, 3.5, Stroke::new(1.2, pal::FAINT)),
            };
        }
    }
    resp
}

/// A small tinted pill (status, count, tag). Never wraps: in a wrapping row the whole pill moves to
/// the next line.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    // A state or a tag in 12 pt SemiBold on a small rounded tile, tinted only when the colour means something.
    let (fill, ink) = badge_colours(color);
    badge_impl(ui, text, BADGE_FONT.font(), fill, ink, None)
}

/// A neutral badge with a coloured dot before the word: a state ("Live", "Open play").
pub fn badge_dot(ui: &mut Ui, text: &str, dot: Color32) -> Response {
    badge_impl(ui, text, BADGE_FONT.font(), pal::CARD_HI, pal::TEXT, Some(dot))
}

/// A neutral badge in the mono face: an identifier (`KFK-L3V`).
pub fn badge_mono(ui: &mut Ui, text: &str) -> Response {
    badge_impl(ui, text, role::MONO.font(), pal::CARD_HI, pal::TEXT, None)
}

const BADGE_FONT: Role = role::LABEL.semibold();
const BADGE_PAD: Vec2 = Vec2::new(9.0, 4.0);
const BADGE_DOT: f32 = 6.0;

/// A badge's tile and text for `color`: neutral for the greys, the accent's tint for the accent, else the colour at
/// 16 % behind its text tone.
fn badge_colours(color: Color32) -> (Color32, Color32) {
    match color {
        c if c == pal::TEXT => (pal::CARD_HI, pal::TEXT),
        c if c == pal::DIM || c == pal::GRAY || c == pal::FAINT => (pal::CARD_HI, pal::DIM),
        c if c == pal::ACCENT => (pal::ACCENT_BG, pal::ACCENT),
        c if c == pal::BAD => (c.gamma_multiply(0.16), pal::BAD_TEXT),
        c if c == pal::BLUE => (c.gamma_multiply(0.16), pal::BLUE_TEXT),
        c => (c.gamma_multiply(0.16), c),
    }
}

fn badge_impl(ui: &mut Ui, text: &str, font: FontId, fill: Color32, ink: Color32, dot: Option<Color32>) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let lead = if dot.is_some() { BADGE_DOT + 6.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(galley.size() + BADGE_PAD * 2.0 + Vec2::new(lead, 0.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner::CHIP, fill);
        if let Some(d) = dot {
            p.circle_filled(Pos2::new(rect.left() + BADGE_PAD.x + BADGE_DOT / 2.0, rect.center().y), BADGE_DOT / 2.0, d);
        }
        p.galley(Pos2::new(rect.left() + BADGE_PAD.x + lead, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    resp
}

/// The size [`badge`] takes for `text`, for sizing a table column before its rows are drawn.
pub fn badge_size(ui: &Ui, text: &str) -> Vec2 {
    badge_text_size(ui.ctx(), text)
}

fn badge_text_size(ctx: &egui::Context, text: &str) -> Vec2 {
    ctx.fonts_mut(|f| f.layout(text.to_owned(), BADGE_FONT.font(), pal::TEXT, f32::INFINITY)).size() + BADGE_PAD * 2.0
}

/// Space between the badges of a [`badge_wrap`], across and down.
const TAG_GAP: f32 = 6.0;

/// Badges that wrap onto more lines when the width runs out, the row growing with them instead of cutting them off
/// (docs/DESIGN.md: tags on a body, say). Each is a badge's text and colour, as [`badge`] takes them. In a table, size
/// the row with [`badge_wrap_height`].
pub fn badge_wrap<'a>(ui: &mut Ui, tags: impl IntoIterator<Item = (&'a str, Color32)>) {
    let tags: Vec<(&str, Color32)> = tags.into_iter().collect();
    let sizes: Vec<Vec2> = tags.iter().map(|(t, _)| badge_size(ui, t)).collect();
    let widths: Vec<f32> = sizes.iter().map(|s| s.x).collect();
    let width = ui.available_width();
    let lines = wrap_lines(&widths, width, TAG_GAP);
    // As tall as `badge_wrap_height` says, so a table cell centres the block like any other content.
    let height = stacked_height(lines.len(), sizes.first().map_or(0.0, |s| s.y), TAG_GAP);
    ui.allocate_ui_with_layout(Vec2::new(width, height), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(TAG_GAP);
        // Lines as tall as the badges, not a control's height.
        ui.spacing_mut().interact_size.y = 0.0;
        for line in lines {
            ui.horizontal(|ui| {
                for i in line {
                    badge(ui, tags[i].0, tags[i].1);
                }
            });
        }
    });
}

/// The height [`badge_wrap`] takes for these badges' texts in `width`: a table row's height, worked out before the row
/// is drawn (`Body::widths` has the column's width; pass the row's least height on top with `max`).
pub fn badge_wrap_height<'a>(ctx: &egui::Context, tags: impl IntoIterator<Item = &'a str>, width: f32) -> f32 {
    let sizes: Vec<Vec2> = tags.into_iter().map(|t| badge_text_size(ctx, t)).collect();
    let widths: Vec<f32> = sizes.iter().map(|s| s.x).collect();
    stacked_height(wrap_lines(&widths, width, TAG_GAP).len(), sizes.first().map_or(0.0, |s| s.y), TAG_GAP)
}

/// [`badge_wrap`] with a tooltip on the badges that have one (an empty tip for none): what a predicted species pays and
/// how far apart its samples must be, say. Each is a badge's text, its colour and its tip. In a table, size the row with
/// [`badge_wrap_height`], as for [`badge_wrap`].
pub fn badge_wrap_tips<'a>(ui: &mut Ui, tags: impl IntoIterator<Item = (&'a str, Color32, &'a str)>) {
    let tags: Vec<(&str, Color32, &str)> = tags.into_iter().collect();
    let sizes: Vec<Vec2> = tags.iter().map(|(t, _, _)| badge_size(ui, t)).collect();
    let widths: Vec<f32> = sizes.iter().map(|s| s.x).collect();
    let width = ui.available_width();
    let lines = wrap_lines(&widths, width, TAG_GAP);
    let height = stacked_height(lines.len(), sizes.first().map_or(0.0, |s| s.y), TAG_GAP);
    ui.allocate_ui_with_layout(Vec2::new(width, height), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(TAG_GAP);
        ui.spacing_mut().interact_size.y = 0.0;
        for line in lines {
            ui.horizontal(|ui| {
                for i in line {
                    let (text, color, tip) = tags[i];
                    let r = badge(ui, text, color);
                    if !tip.is_empty() {
                        r.on_hover_text(tip);
                    }
                }
            });
        }
    });
}

/// `lines` lines `height` tall, `gap` apart.
fn stacked_height(lines: usize, height: f32, gap: f32) -> f32 {
    if lines == 0 { 0.0 } else { lines as f32 * height + (lines - 1) as f32 * gap }
}

// ---------------------------------------------------------------------------------------------
// Controls

/// A segmented control, for a few exclusive options (a period, a view): a `FIELD` track with the chosen segment in
/// `CONTROL`, sliding to the one clicked. Returns true when the value changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    match segments(ui, *value, options) {
        Some(v) if v != *value => {
            *value = v;
            true
        }
        _ => false,
    }
}

/// [`segmented`]'s control. Returns the segment clicked this frame. Too narrow for one control, the options wrap as
/// pills instead of overflowing.
fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: T, options: &[(T, &str)]) -> Option<T> {
    const INSET: f32 = 3.0;
    const H: f32 = 26.0;
    let sel_font = role::SECONDARY.semibold().font();
    let font = UNIT.font();
    // Width from the semibold face, so segments don't shift as the selection moves.
    let text_w: Vec<f32> = options.iter().map(|(_, l)| ui.painter().layout_no_wrap((*l).to_owned(), sel_font.clone(), pal::TEXT).size().x).collect();
    let n = options.len().max(1) as f32;
    let room = ui.available_width() - 2.0 * INSET - text_w.iter().sum::<f32>();
    if room < 2.0 * n * 6.0 {
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for (v, label) in options {
                if pill(ui, *v == value, label).clicked() {
                    clicked = Some(*v);
                }
            }
        });
        return clicked;
    }
    let pad = (room / (2.0 * n)).clamp(6.0, 13.0);
    let widths: Vec<f32> = text_w.iter().map(|w| w + 2.0 * pad).collect();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(widths.iter().sum::<f32>() + 2.0 * INSET, H + 2.0 * INSET), Sense::hover());
    let mut clicked = None;
    let mut segs = Vec::with_capacity(options.len());
    let mut x = rect.left() + INSET;
    for (i, w) in widths.iter().enumerate() {
        let seg = Rect::from_min_size(Pos2::new(x, rect.top() + INSET), Vec2::new(*w, H));
        // Full-height hit area (and outer edges for first/last) so the 3-pt capsule rim never drops clicks.
        let hit_left = if i == 0 { rect.left() } else { x };
        let hit_right = if i + 1 == widths.len() { rect.right() } else { x + *w };
        let hit = Rect::from_x_y_ranges(hit_left..=hit_right, rect.y_range());
        let r = ui.interact(hit, resp.id.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, options[i].0 == value, options[i].1));
        if r.clicked() {
            clicked = Some(options[i].0);
        }
        segs.push((seg, r.hovered()));
        x += w;
    }
    if !ui.is_rect_visible(rect) {
        return clicked;
    }
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), pal::FIELD);
    if let Some(i) = options.iter().position(|(v, _)| *v == value) {
        let target = segs[i].0;
        let ctx = ui.ctx();
        let x0 = ctx.animate_value_with_time(resp.id.with("x0"), target.left(), 0.16);
        let x1 = ctx.animate_value_with_time(resp.id.with("x1"), target.right(), 0.16);
        let pill = Rect::from_x_y_ranges(x0..=x1, target.y_range());
        p.add(Shadow { offset: [0, 1], blur: 2, spread: 0, color: Color32::from_black_alpha(90) }.as_shape(pill, CornerRadius::same(6)));
        p.rect_filled(pill, CornerRadius::same(6), pal::CONTROL);
    }
    for ((v, label), (seg, hovered)) in options.iter().zip(&segs) {
        let selected = *v == value;
        let col = if selected || *hovered { pal::TEXT } else { pal::DIM };
        p.text(seg.center(), Align2::CENTER_CENTER, *label, if selected { sel_font.clone() } else { font.clone() }, col);
    }
    clicked
}

/// Section tabs under a page's header: underline tabs, the selected one in `TEXT` with an accent bar under it, the
/// others in `DIM`, over a hairline. Returns the tab clicked this frame, including the one already selected (pages use
/// that to reset a drill-down). Tabs that don't fit the width first close up (less room inside each, down to
/// [`TAB_PAD_MIN`]), and only when that isn't enough wrap onto another row at their usual room. In a row of other
/// controls they take only their own width; on their own, the hairline runs the whole width.
///
/// On their own in a compact window ([`compact`]) they are [`tabs_compact`] instead: one row, 32 high, with the tabs
/// that don't fit in a More menu.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, value: T, options: &[(T, &str)]) -> Option<T> {
    const H: f32 = 40.0;
    let alone = !ui.layout().is_horizontal();
    if alone && compact(ui.ctx()) {
        return tabs_compact(ui, value, options);
    }
    let texts = tab_texts(ui, options);
    let avail = ui.available_width();
    let pad = tab_pad(&texts, avail, TAB_GAP);
    let widths: Vec<f32> = texts.iter().map(|t| t + 2.0 * pad).collect();
    let lines = wrap_lines(&widths, avail, TAB_GAP);
    let id = ui.id().with(("tabs", ui.next_auto_id()));
    let mut clicked = None;
    let shown = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for line in &lines {
            let used: f32 = line.iter().map(|i| widths[*i]).sum::<f32>() + TAB_GAP * line.len().saturating_sub(1) as f32;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(if alone { avail } else { used }, H), Sense::hover());
            let visible = ui.is_rect_visible(rect);
            if visible {
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, pal::SEPARATOR));
            }
            let mut x = rect.left();
            for &i in line {
                let (v, label) = options[i];
                let tab = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(widths[i], H));
                x += widths[i] + TAB_GAP;
                if tab_item(ui, tab, id.with(i), label, v == value, pad, visible, false).clicked() {
                    clicked = Some(v);
                }
            }
        }
    });
    crate::layout_dump::mark(ui, if alone { "tabs" } else { "tabs_inline" }, shown.response.rect);
    clicked
}

/// [`tabs`] in a compact window, on their own under a header: one row 32 high that never wraps. They close up first as
/// [`tabs`] do; the ones that still don't fit go into a menu opened by "More N" at the row's right end, in their order.
/// The selected tab always shows: if it would be in the menu, it takes the last place in the row. Choosing a tab in the
/// menu returns it as a click would. The Kit calls this directly to show the compact state in any window.
pub fn tabs_compact<T: PartialEq + Copy>(ui: &mut Ui, value: T, options: &[(T, &str)]) -> Option<T> {
    let id = ui.id().with(("tabs", ui.next_auto_id()));
    let avail = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, 32.0), Sense::hover());
    crate::layout_dump::mark(ui, "tabs", rect);
    if ui.is_rect_visible(rect) {
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, pal::SEPARATOR));
    }
    more_row(ui, id, rect, value, options, false)
}

/// One row of tabs in `rect` that never wraps, with a "More N" menu for the ones that don't fit ([`tabs_compact`]);
/// `pill`: drawn as the header bar's pills ([`bar_tab_row`]).
fn more_row<T: PartialEq + Copy>(ui: &Ui, id: egui::Id, rect: Rect, value: T, options: &[(T, &str)], pill: bool) -> Option<T> {
    let h = rect.height();
    let texts = tab_texts(ui, options);
    let avail = rect.width();
    let more_font = BUTTON_LABEL.font();
    let more_text = |n: usize| format!("More {n} {}", egui_phosphor::regular::CARET_DOWN);
    // Room for the most the menu could hold, so More doesn't change the row as its count changes.
    let more_w = ui.painter().layout_no_wrap(more_text(options.len()), more_font.clone(), pal::TEXT).size().x + 2.0 * TAB_PAD_MIN;
    let narrowest: Vec<f32> = texts.iter().map(|t| t + 2.0 * TAB_PAD_MIN).collect();
    let selected = options.iter().position(|(v, _)| *v == value);
    let (shown, hidden) = tab_overflow(&narrowest, selected, avail, TAB_GAP, more_w);
    let room = if hidden.is_empty() { avail } else { avail - more_w - TAB_GAP };
    // The tabs in the row open up again as far as the room lets them.
    let shown_texts: Vec<f32> = shown.iter().map(|&i| texts[i]).collect();
    let mut pad = tab_pad(&shown_texts, room, TAB_GAP);
    if shown_texts.iter().map(|t| t + 2.0 * pad).sum::<f32>() + TAB_GAP * shown.len().saturating_sub(1) as f32 > room {
        pad = TAB_PAD_MIN;
    }
    let visible = ui.is_rect_visible(rect);
    let mut clicked = None;
    let mut x = rect.left();
    for &i in &shown {
        let (v, label) = options[i];
        let w = texts[i] + 2.0 * pad;
        let tab = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, h));
        x += w + TAB_GAP;
        if tab_item(ui, tab, id.with(i), label, v == value, pad, visible, pill).clicked() {
            clicked = Some(v);
        }
    }
    if hidden.is_empty() {
        return clicked;
    }
    // More, at the right end of the row.
    let more = Rect::from_min_size(Pos2::new(rect.right() - more_w, rect.top()), Vec2::new(more_w, h));
    let resp = ui.interact(more, id.with("more"), Sense::click());
    let text = more_text(hidden.len());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, format!("{} more tabs", hidden.len())));
    let popup_id = egui::Popup::default_response_id(&resp);
    let ctx = ui.ctx().clone();
    if ctx.data_mut(|d| d.remove_temp::<bool>(open_more_id())).is_some() {
        egui::Popup::open_id(&ctx, popup_id);
    }
    let was_open = egui::Popup::is_id_open(&ctx, popup_id);
    // Opened with Enter or Space: the keyboard goes on into the menu.
    let by_key = resp.clicked() && !ui.input(|i| i.pointer.any_click());
    if visible {
        let p = ui.painter();
        let col = if resp.hovered() || was_open { pal::TEXT } else { pal::DIM };
        if pill && (resp.hovered() || was_open) {
            p.rect_filled(more, corner::CONTROL, row_hover());
        }
        p.text(more.center() - Vec2::new(0.0, 1.0), Align2::CENTER_CENTER, &text, more_font, col);
        if resp.has_focus() {
            p.rect_stroke(more.shrink(2.0), corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
        }
    }
    let menu = egui::Popup::menu(&resp).frame(popover_frame(ui.style()).inner_margin(Margin::same(space::S8 as i8))).align(egui::RectAlign::BOTTOM_END).gap(space::S4);
    let chosen = menu.show(|ui| {
        ui.set_min_width(more_w.max(160.0));
        let mut chosen = None;
        for (n, &i) in hidden.iter().enumerate() {
            let (v, label) = options[i];
            let item = ui.add(egui::Button::new(BUTTON_LABEL.text(label)).frame(false).min_size(Vec2::new(0.0, CONTROL_H)));
            if n == 0 && by_key {
                item.request_focus();
            }
            if item.clicked() {
                chosen = Some(v);
            }
        }
        chosen
    });
    if let Some(v) = chosen.and_then(|r| r.inner) {
        clicked = Some(v);
        egui::Popup::close_id(&ctx, popup_id);
    }
    // Escape closes the menu (egui does that) and gives the keyboard back to More.
    if was_open && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        resp.request_focus();
    }
    clicked
}

/// The space between two [`tabs`].
const TAB_GAP: f32 = 2.0;

/// Each [`tabs`] label's width, from the semibold face, so tabs don't shift as the selection moves.
fn tab_texts<T>(ui: &Ui, options: &[(T, &str)]) -> Vec<f32> {
    let sel_font = role::BODY.semibold().font();
    options.iter().map(|(_, l)| ui.painter().layout_no_wrap((*l).to_owned(), sel_font.clone(), pal::TEXT).size().x).collect()
}

/// One of [`tabs`] in `tab`: its label, `TEXT` when selected or hovered and `DIM` otherwise, the accent bar under the
/// selected one `pad` in from its sides, and the focus ring. Drawn only when `visible`. `pill`: the header bar's tabs
/// instead, marked as the sidebar marks its rows: the selected one on `CARD_HI`, a hovered one on [`row_hover`], no bar.
#[allow(clippy::too_many_arguments)]
fn tab_item(ui: &Ui, tab: Rect, id: egui::Id, label: &str, selected: bool, pad: f32, visible: bool, pill: bool) -> Response {
    let r = ui.interact(tab, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    if !visible {
        return r;
    }
    let p = ui.painter();
    let col = if selected || r.hovered() { pal::TEXT } else { pal::DIM };
    if pill {
        if selected {
            p.rect_filled(tab, corner::CONTROL, pal::CARD_HI);
        } else if r.hovered() {
            p.rect_filled(tab, corner::CONTROL, row_hover());
        }
        let font = if selected { role::BODY.semibold().font() } else { role::BODY.font() };
        p.text(tab.center(), Align2::CENTER_CENTER, label, font, col);
        if r.has_focus() {
            p.rect_stroke(tab, corner::CONTROL, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
        }
        return r;
    }
    let font = if selected { role::BODY.semibold().font() } else { BUTTON_LABEL.font() };
    p.text(tab.center() - Vec2::new(0.0, 1.0), Align2::CENTER_CENTER, label, font, col);
    if selected {
        let bar = Rect::from_min_max(Pos2::new(tab.left() + pad, tab.bottom() - 2.0), Pos2::new(tab.right() - pad, tab.bottom()));
        p.rect_filled(bar, CornerRadius::same(1), pal::ACCENT);
    }
    if r.has_focus() {
        p.rect_stroke(tab.shrink(2.0), corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
    }
    r
}

/// Which of a compact row's tabs show and which go into its More menu, as indices in their order: `widths` are the
/// tabs' (closed up as far as they go), `width` the row's, `gap` the space between two, `more` More's width. All of
/// them show when they fit, with no More. Otherwise as many as fit beside More show, in order; the `selected` one
/// always shows, taking the last place when it would be in the menu, and the ones it pushes out go into the menu. One
/// tab at least shows, however wide.
fn tab_overflow(widths: &[f32], selected: Option<usize>, width: f32, gap: f32, more: f32) -> (Vec<usize>, Vec<usize>) {
    let n = widths.len();
    if widths.iter().sum::<f32>() + gap * n.saturating_sub(1) as f32 <= width {
        return ((0..n).collect(), Vec::new());
    }
    let room = width - more - gap;
    let selected = selected.filter(|&s| s < n);
    // The selected tab's place is kept first; the others fill the rest in order, up to the first that doesn't fit.
    let mut used = selected.map_or(0.0, |s| widths[s]);
    let mut count = usize::from(selected.is_some());
    let mut shown = Vec::new();
    for (i, w) in widths.iter().enumerate() {
        if Some(i) == selected {
            continue;
        }
        let next = used + w + if count > 0 { gap } else { 0.0 };
        if next > room {
            break;
        }
        shown.push(i);
        used = next;
        count += 1;
    }
    shown.extend(selected);
    shown.sort_unstable();
    if shown.is_empty() {
        shown.push(0);
    }
    let hidden = (0..n).filter(|i| !shown.contains(i)).collect();
    (shown, hidden)
}

/// Whether the page header and its tabs are compact this frame: Settings › Display › Header and tabs, resolved against
/// the window's size by the app at the start of each frame ([`set_compact`]).
pub fn compact(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(compact_id())).unwrap_or(false)
}

/// Sets [`compact`] for this frame.
pub fn set_compact(ctx: &egui::Context, compact: bool) {
    ctx.data_mut(|d| d.insert_temp(compact_id(), compact));
}

fn compact_id() -> egui::Id {
    egui::Id::new("widgets-compact")
}

/// For a screenshot (`--tab more`): the first compact row of tabs with a More menu opens it.
pub fn open_more_menu(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(open_more_id(), true));
}

fn open_more_id() -> egui::Id {
    egui::Id::new("widgets-open-more")
}

/// A sidebar row or a header bar pill under the pointer: halfway from a card to `CARD_HI`.
pub fn row_hover() -> Color32 {
    pal::CARD.lerp_to_gamma(pal::CARD_HI, 0.5)
}

/// A page's own tabs as the header bar draws them (docs/DESIGN.md, Page anatomy): their labels, and which is selected.
/// Each page with tabs keeps them as a `TABS` constant, so the bar knows them, and its height, before the page draws.
pub struct BarTabs {
    pub labels: Vec<&'static str>,
    pub selected: usize,
}

/// [`BarTabs`] from a page's `TABS` and its current tab.
pub fn bar_tabs<T: PartialEq + Copy>(tabs: &[(T, &'static str)], value: T) -> BarTabs {
    BarTabs { labels: tabs.iter().map(|t| t.1).collect(), selected: tabs.iter().position(|t| t.0 == value).unwrap_or(0) }
}

/// One row of the bar's pills, and the room between two rows when they wrap.
pub const BAR_TAB_H: f32 = 32.0;
pub const BAR_TAB_ROW_GAP: f32 = 4.0;
/// Between two pills: none, as the sidebar's rows touch; only the selected and the hovered one have a fill.
const BAR_TAB_GAP: f32 = 0.0;

fn bar_options<'a>(labels: &[&'a str]) -> Vec<(usize, &'a str)> {
    labels.iter().copied().enumerate().collect()
}

/// The bar's tabs at their natural width: each label with [`TAB_PAD`] each side.
pub fn bar_tabs_width(ui: &Ui, labels: &[&str]) -> f32 {
    let texts = tab_texts(ui, &bar_options(labels));
    texts.iter().map(|t| t + 2.0 * TAB_PAD).sum::<f32>() + BAR_TAB_GAP * texts.len().saturating_sub(1) as f32
}

/// How many rows the bar's tabs take in `width`: compact, one (with a More menu); otherwise they close up as [`tabs`]
/// do, then wrap.
pub fn bar_tab_lines(ui: &Ui, labels: &[&str], width: f32, compact: bool) -> usize {
    if compact || labels.is_empty() {
        return 1;
    }
    let texts = tab_texts(ui, &bar_options(labels));
    let pad = tab_pad(&texts, width, BAR_TAB_GAP);
    let widths: Vec<f32> = texts.iter().map(|t| t + 2.0 * pad).collect();
    wrap_lines(&widths, width, BAR_TAB_GAP).len()
}

/// The bar's tabs as pills in `rect` (its height from [`bar_tab_lines`]): compact on one row with More, otherwise
/// closed up and wrapped. Returns the index of the one clicked, the selected one included.
pub fn bar_tab_row(ui: &Ui, id: egui::Id, rect: Rect, tabs: &BarTabs, compact: bool) -> Option<usize> {
    let options = bar_options(&tabs.labels);
    if compact {
        return more_row(ui, id, Rect::from_min_size(rect.min, Vec2::new(rect.width(), BAR_TAB_H)), tabs.selected, &options, true);
    }
    let texts = tab_texts(ui, &options);
    let pad = tab_pad(&texts, rect.width(), BAR_TAB_GAP);
    let widths: Vec<f32> = texts.iter().map(|t| t + 2.0 * pad).collect();
    let visible = ui.is_rect_visible(rect);
    let mut clicked = None;
    for (n, line) in wrap_lines(&widths, rect.width(), BAR_TAB_GAP).iter().enumerate() {
        let mut x = rect.left();
        let y = rect.top() + n as f32 * (BAR_TAB_H + BAR_TAB_ROW_GAP);
        for &i in line {
            let tab = Rect::from_min_size(Pos2::new(x, y), Vec2::new(widths[i], BAR_TAB_H));
            x += widths[i] + BAR_TAB_GAP;
            if tab_item(ui, tab, id.with(i), options[i].1, i == tabs.selected, pad, visible, true).clicked() {
                clicked = Some(i);
            }
        }
    }
    clicked
}

/// What the header bar did with the page's tabs this frame: it drew them, and this one was clicked.
#[derive(Clone, Copy)]
struct BarClick(Option<usize>);

fn bar_click_id() -> egui::Id {
    egui::Id::new("widgets-bar-click")
}

/// Called by the header bar each frame it draws the page's tabs, with the one clicked; [`page_tabs`] hands it on.
pub fn set_bar_click(ctx: &egui::Context, clicked: Option<usize>) {
    ctx.data_mut(|d| d.insert_temp(bar_click_id(), BarClick(clicked)));
}

/// Forgets what [`set_bar_click`] left, at the start of each frame's page.
pub fn clear_bar_click(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<BarClick>(bar_click_id()));
}

/// A page's own tabs, at the top of the page: the header bar has drawn them already this frame, so this only returns
/// the one clicked there (the selected one included, which pages use to reset a drill-down) and takes no room. Where no
/// bar drew them, they are [`tabs`] here, with the gap under them.
pub fn page_tabs<T: PartialEq + Copy>(ui: &mut Ui, value: T, options: &[(T, &str)]) -> Option<T> {
    let drawn = ui.ctx().data_mut(|d| {
        let drawn = d.get_temp::<BarClick>(bar_click_id());
        d.remove::<BarClick>(bar_click_id());
        drawn
    });
    match drawn {
        Some(BarClick(clicked)) => clicked.and_then(|i| options.get(i)).map(|o| o.0),
        None => {
            let clicked = tabs(ui, value, options);
            ui.add_space(GAP);
            clicked
        }
    }
}

/// How much more room than it needs a header bar on two rows wants before it goes back to one: the capsule's figures
/// and the line beside the title change width as the game goes on, and a window is dragged across the edge.
pub const BAR_ROW_HYSTERESIS: f32 = 24.0;

/// Whether the header bar's tabs sit on its first row: everything on it needs `need` of `room`. `was_one`: what the bar
/// did last frame on this page (`None` the first time). One row stays while it fits; two rows go back to one only with
/// [`BAR_ROW_HYSTERESIS`] to spare, so the bar doesn't flap at the edge.
pub fn bar_one_row(need: f32, room: f32, was_one: Option<bool>) -> bool {
    match was_one {
        Some(false) => need + BAR_ROW_HYSTERESIS <= room,
        Some(true) | None => need <= room,
    }
}

/// The room each side of a [`tabs`] label: [`TAB_PAD`], or less (not under [`TAB_PAD_MIN`], in half points) when that
/// keeps labels `texts` wide on one line of `width`; [`TAB_PAD`] again when even that wouldn't, and the tabs wrap.
fn tab_pad(texts: &[f32], width: f32, gap: f32) -> f32 {
    let n = texts.len() as f32;
    let fixed = texts.iter().sum::<f32>() + gap * (n - 1.0).max(0.0);
    if n == 0.0 || fixed + 2.0 * TAB_PAD * n <= width {
        return TAB_PAD;
    }
    // Half a point to spare, so rounding never pushes the last tab onto a line of its own.
    let pad = ((width - fixed - 0.5) / (2.0 * n) * 2.0).floor() / 2.0;
    if pad >= TAB_PAD_MIN { pad } else { TAB_PAD }
}

/// A [`tabs`] label's room each side, and the least it closes up to before the tabs wrap.
const TAB_PAD: f32 = 12.0;
const TAB_PAD_MIN: f32 = 7.0;

/// Which items go on each line (tabs, badges): as many as fit `width` with `gap` between them, in order (one at least,
/// however wide).
fn wrap_lines(widths: &[f32], width: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut x = 0.0;
    for (i, w) in widths.iter().enumerate() {
        match lines.last_mut() {
            Some(line) if x + gap + w <= width => {
                line.push(i);
                x += gap + w;
            }
            _ => {
                lines.push(vec![i]);
                x = *w;
            }
        }
    }
    lines
}

/// A bare switch (iOS/macOS style). The response reports `changed()` when flipped.
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, ""));
    paint_switch(ui, rect, resp.id, *on);
    resp
}

fn paint_switch(ui: &Ui, rect: Rect, id: egui::Id, on: bool) {
    let t = ui.ctx().animate_bool_responsive(id, on);
    let bg = lerp_color(Color32::from_rgb(72, 72, 76), pal::GOOD, t);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), bg);
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    p.circle_filled(Pos2::new(x, rect.center().y + 1.0), 9.5, Color32::from_black_alpha(50));
    p.circle_filled(Pos2::new(x, rect.center().y), 9.0, Color32::WHITE);
}

/// A switch with its label to the right (inline use). The response reports `changed()` when flipped.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
        let text = ui.add(egui::Label::new(RichText::new(label).color(pal::TEXT)).sense(Sense::click()));
        if resp.clicked() || text.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, label));
        paint_switch(ui, rect, resp.id, *on);
        resp
    })
    .inner
}

/// A count stepped one at a time (rolls, a grade): a [`whole_field`] stepping by 1, the one stepper of the kit. Returns
/// true when the value changed.
pub fn stepper(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>) -> bool {
    whole_field(ui, value, range, Steps::By(1.0), "").changed()
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// The main action of a view, one per view: an accent fill.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    action(ui, text, Action::Primary, None)
}

/// What a button is for, which sets how it looks (docs/DESIGN.md › Components › Buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// The one main action of a view: an accent fill.
    Primary,
    /// Any other action: a grey fill.
    Secondary,
    /// A quiet action beside others (Cancel): no fill until hovered.
    Ghost,
    /// An action that deletes or undoes something: red text with a red hairline.
    Destructive,
}

/// A state a button is drawn in, for the kit page, which shows every state at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Rest,
    Hovered,
    Pressed,
    Focused,
    Disabled,
}

/// A button for `kind`, drawn as `look` says, or as the pointer and keyboard leave it.
pub fn action(ui: &mut Ui, text: &str, kind: Action, look: Option<Look>) -> Response {
    let strong = matches!(kind, Action::Primary | Action::Destructive);
    let font = if strong { BUTTON_LABEL.semibold().font() } else { BUTTON_LABEL.font() };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let pad = if kind == Action::Primary { 18.0 } else { 14.0 };
    let width = (galley.size().x + 2.0 * pad).max(if kind == Action::Primary { 64.0 } else { 0.0 });
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CONTROL_H), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let look = look.unwrap_or(if !ui.is_enabled() {
        Look::Disabled
    } else if resp.is_pointer_button_down_on() {
        Look::Pressed
    } else if resp.has_focus() {
        Look::Focused
    } else if resp.hovered() {
        Look::Hovered
    } else {
        Look::Rest
    });
    let hover = ui.visuals().widgets.hovered.weak_bg_fill;
    let (fill, ink) = match (kind, look) {
        (_, Look::Disabled) => (pal::CARD_HI, pal::FAINT),
        (Action::Primary, Look::Hovered) => (pal::ACCENT_SOFT, pal::ON_ACCENT),
        (Action::Primary, Look::Pressed) => (lerp_color(pal::ACCENT, Color32::BLACK, 0.14), pal::ON_ACCENT),
        (Action::Primary, _) => (pal::ACCENT, pal::ON_ACCENT),
        (Action::Secondary, Look::Hovered) => (hover, pal::TEXT),
        (Action::Secondary, Look::Pressed) => (pal::CONTROL, pal::TEXT),
        (Action::Secondary, _) => (pal::CARD_HI, pal::TEXT),
        (Action::Ghost, Look::Hovered | Look::Pressed) => (hover, pal::TEXT),
        (Action::Ghost, _) => (Color32::TRANSPARENT, pal::TEXT),
        (Action::Destructive, Look::Hovered | Look::Pressed) => (hover, pal::BAD_TEXT),
        (Action::Destructive, _) => (Color32::TRANSPARENT, pal::BAD_TEXT),
    };
    let p = ui.painter();
    p.rect_filled(rect, corner::CONTROL, fill);
    if kind == Action::Destructive && look != Look::Disabled {
        p.rect_stroke(rect, corner::CONTROL, Stroke::new(1.0, pal::BAD.gamma_multiply(0.45)), egui::StrokeKind::Inside);
    }
    if look == Look::Focused {
        p.rect_stroke(rect.expand(3.0), CornerRadius::same(11), Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
    }
    p.galley(rect.center() - galley.size() / 2.0, galley, ink);
    resp
}

/// A button that waits on something (a route being plotted): a spinner and what it's doing, not clickable.
pub fn busy_button(ui: &mut Ui, text: &str) -> Response {
    busy_sized(ui, text, CONTROL_H)
}

/// [`busy_button`] as tall as a form's fields ([`FIELD_H`]): what an [`action_tall`] shows while it runs.
pub fn busy_tall(ui: &mut Ui, text: &str) -> Response {
    busy_sized(ui, text, FIELD_H)
}

/// The search at the end of a [`filter_card`] row of form fields: [`action_tall`] in the primary look, with a
/// magnifying glass before `text`, or [`busy_tall`] saying `busy_text` while it runs. True when clicked.
pub fn search_action(ui: &mut Ui, text: &str, busy: Option<&str>) -> bool {
    match busy {
        Some(b) => {
            busy_tall(ui, b);
            false
        }
        None => action_tall(ui, &format!("{} {text}", egui_phosphor::regular::MAGNIFYING_GLASS), Action::Primary).clicked(),
    }
}

fn busy_sized(ui: &mut Ui, text: &str, height: f32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), BUTTON_LABEL.font(), pal::DIM);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + 2.0 * 14.0 + 14.0 + space::S8, height), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, false, text));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner::CONTROL, pal::CARD_HI);
        spinner(ui, Pos2::new(rect.left() + 14.0 + 7.0, rect.center().y), 7.0);
        ui.painter().galley(Pos2::new(rect.left() + 14.0 + 14.0 + space::S8, rect.center().y - galley.size().y / 2.0), galley, pal::DIM);
    }
    resp
}

/// A small spinner turning about `center`: a `FAINT` ring with a `TEXT` arc.
pub fn spinner(ui: &Ui, center: Pos2, radius: f32) {
    let t = ui.input(|i| i.time) as f32;
    let p = ui.painter();
    p.circle_stroke(center, radius - 1.0, Stroke::new(2.0, pal::FAINT));
    let start = t * std::f32::consts::TAU * 0.8;
    let points: Vec<Pos2> = (0..=12).map(|i| start + i as f32 / 12.0 * std::f32::consts::FRAC_PI_2).map(|a| center + Vec2::angled(a) * (radius - 1.0)).collect();
    p.add(egui::Shape::line(points, Stroke::new(2.0, pal::TEXT)));
    ui.ctx().request_repaint();
}

/// A capsule in a colour of its own with its own text colour (the support buttons, in their brands' colours).
pub fn tinted_button(ui: &mut Ui, text: &str, fill: Color32, ink: Color32, min_size: Vec2) -> Response {
    ui.add(egui::Button::new(RichText::new(text).font(display(size::CALLOUT)).color(ink)).fill(fill).corner_radius(CornerRadius::same(255)).min_size(min_size))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A secondary action: a grey fill.
pub fn button(ui: &mut Ui, text: &str) -> Response {
    action(ui, text, Action::Secondary, None)
}

/// A quiet action beside others (Cancel): no fill until hovered.
pub fn ghost_button(ui: &mut Ui, text: &str) -> Response {
    action(ui, text, Action::Ghost, None)
}

/// An action that deletes or undoes something: red text with a red hairline.
pub fn destructive_button(ui: &mut Ui, text: &str) -> Response {
    action(ui, text, Action::Destructive, None)
}

/// A frameless icon button with a tooltip.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(CONTROL_H), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, corner::CONTROL, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let col = if resp.hovered() { pal::TEXT } else { pal::DIM };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), col);
    // Disabled too ("Undo: nothing changed yet"): only one of the two shows.
    resp.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// A selectable pill (filters): the accent's tint when selected.
pub fn pill(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let (fill, col, stroke) = if selected { (pal::ACCENT_BG, pal::ACCENT, pal::ACCENT.gamma_multiply(0.5)) } else { (pal::CARD_HI, pal::TEXT, pal::CARD_HI) };
    let font = if selected { role::SECONDARY.semibold().font() } else { UNIT.font() };
    ui.add(egui::Button::new(RichText::new(text).font(font).color(col)).fill(fill).stroke(Stroke::new(1.0, stroke)).corner_radius(corner::CONTROL).min_size(Vec2::new(0.0, CONTROL_H)))
}

/// A suggestion chip.
pub fn chip(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(BUTTON_LABEL.text(text)).fill(pal::CARD).corner_radius(corner::CONTROL).min_size(Vec2::new(0.0, 32.0)))
}

/// A count after its caption ("G3 4": the caption dim, the count bright), for a set of numbers that open to change on
/// a click.
pub fn count_chip(ui: &mut Ui, caption: &str, count: &str) -> Response {
    let mut job = egui::text::LayoutJob::default();
    let format = |font_id: FontId, color: Color32| egui::TextFormat { font_id, color, valign: Align::Center, ..Default::default() };
    job.append(caption, 0.0, format(role::SECONDARY.font(), pal::DIM));
    job.append(count, 6.0, format(BUTTON_LABEL.semibold().tabular().font(), pal::TEXT));
    ui.add(egui::Button::new(job).fill(pal::CARD_HI).corner_radius(corner::CONTROL).min_size(Vec2::new(0.0, 28.0)))
}

// ---------------------------------------------------------------------------------------------
// Filter chips

/// A filter chip that switches something on and off: "✓ Fleet carriers" in the accent's tint when on, "+ Fleet
/// carriers" on grey when off. The response reports `changed()` when flipped.
pub fn chip_toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (glyph, fill, col, stroke) = if *on {
        (egui_phosphor::regular::CHECK, pal::ACCENT_BG, pal::ACCENT, pal::ACCENT.gamma_multiply(0.5))
    } else {
        (egui_phosphor::regular::PLUS, pal::CARD_HI, pal::TEXT, pal::CARD_HI)
    };
    let mut r = ui.add(
        egui::Button::new(role::SECONDARY.semibold().with_color(col).text(format!("{glyph}  {label}")))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(corner::CONTROL)
            .min_size(Vec2::new(0.0, CONTROL_H)),
    );
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, label));
    r
}

/// Collapsible "› Options" disclosure; returns true while open.
pub fn disclosure(ui: &mut Ui, open: &mut bool, label: &str) -> bool {
    let caret = if *open { egui_phosphor::regular::CARET_DOWN } else { egui_phosphor::regular::CARET_RIGHT };
    if ui.add(egui::Button::new(RichText::new(format!("{caret}  {label}")).size(size::CALLOUT).color(pal::DIM)).frame(false)).clicked() {
        *open = !*open;
    }
    *open
}

/// How [`number_field`]'s − and + move its value.
#[derive(Debug, Clone, Copy)]
pub enum Steps<'a> {
    /// To the next multiple of this (1 ly, 5 %).
    By(f64),
    /// To the next of these round values, smallest first (25, 50, 100, 250 ly).
    Through(&'a [f64]),
}

impl Steps<'_> {
    /// The value one step up (or down) from `v`, kept within `lo..=hi`.
    pub fn step(self, v: f64, up: bool, lo: f64, hi: f64) -> f64 {
        let eps = 1e-9 * v.abs().max(1.0);
        let next = match self {
            Steps::By(d) if d > 0.0 => d * if up { ((v + eps) / d).floor() + 1.0 } else { ((v - eps) / d).ceil() - 1.0 },
            Steps::By(_) => v,
            Steps::Through(ladder) if up => ladder.iter().copied().find(|s| *s > v + eps).unwrap_or(hi),
            Steps::Through(ladder) => ladder.iter().rev().copied().find(|s| *s < v - eps).unwrap_or(lo),
        };
        next.clamp(lo, hi)
    }
}

/// The old name of [`number_field`], kept so callers still build: it draws the same 36-pt field. Use [`number_field`].
#[allow(dead_code)]
pub fn number(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, steps: Steps, decimals: usize, suffix: &str) -> Response {
    number_field(ui, value, range, steps, decimals, suffix)
}

/// The old name of [`whole_field`], kept so callers still build: it draws the same 36-pt field. Use [`whole_field`].
#[allow(dead_code)]
pub fn whole(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, steps: Steps, suffix: &str) -> Response {
    whole_field(ui, value, range, steps, suffix)
}

/// `v` with `decimals` places and its thousands grouped: 50,000 or 19.6.
pub fn grouped(v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = s.split_once('.').map_or((s.as_str(), None), |(i, f)| (i, Some(f)));
    let mut out = String::with_capacity(s.len() + int.len() / 3 + 1);
    if v < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') {
        out.push('-');
    }
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

/// A typed number: separators and spaces are ignored, and so is a unit after it ("50,000 ls" is 50000). One comma
/// before the last one or two digits, with no point, is a decimal comma ("19,6" is 19.6).
pub fn parse_number(s: &str) -> Option<f64> {
    let t: String = s.trim().replace('\u{2212}', "-").chars().filter(|c| !matches!(c, ' ' | '_' | '\u{a0}' | '\u{202f}')).collect();
    let decimals = |i: usize| t[i + 1..].chars().take_while(char::is_ascii_digit).count();
    let t = match (t.matches(',').count(), t.contains('.'), t.find(',')) {
        (1, false, Some(i)) if (1..=2).contains(&decimals(i)) => t.replacen(',', ".", 1),
        _ => t.replace(',', ""),
    };
    let end = t.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && matches!(c, '-' | '+')))).map_or(t.len(), |(i, _)| i);
    t[..end].parse().ok()
}

/// What's typed into a [`number`] with `unit` after it: as [`parse_number`] reads it, and a k, M or B right after the
/// figure counts thousands, millions or billions ("50k" is 50,000 and "1.5M Cr" 1,500,000; a price alert set to "50k"
/// must not mean 50 Cr). When the field's own unit is one of them, the figure is measured in it: "1.25M" in a field of
/// M Cr is 1.25, and "500k" there is 0.5.
pub fn parse_typed(s: &str, unit: &str) -> Option<f64> {
    let v = parse_number(s)?;
    let scale = |word: &str| match word.to_ascii_lowercase().as_str() {
        "k" => Some(1e3),
        "m" => Some(1e6),
        "b" => Some(1e9),
        _ => None,
    };
    // The word right after the figure ("50k", "1.5 M Cr", "19,6 ly"), and the first word of the field's own unit.
    let figure = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '_' | '\u{a0}' | '\u{202f}');
    let after = s.trim_start().trim_start_matches(['-', '+', '\u{2212}']).trim_start_matches(figure);
    let word: String = after.chars().take_while(char::is_ascii_alphabetic).collect();
    Some(match scale(&word) {
        Some(typed) => v * typed / unit.split_whitespace().next().and_then(scale).unwrap_or(1.0),
        None => v,
    })
}

/// One option of [`choices`]: its icon, its name, and when to pick it.
pub struct Choice<'a, T> {
    pub value: T,
    pub icon: &'a str,
    pub title: &'a str,
    pub detail: &'a str,
}

/// Options as cards that say what each one is for, so the choice is made knowing the difference (macOS's appearance
/// picker, with words): equal cards side by side, each at least `min_width` wide, wrapping onto more rows as the
/// window narrows; the one picked is ringed in the accent colour. Returns the option clicked this frame, the picked
/// one included.
pub fn choices<T: PartialEq + Copy>(ui: &mut Ui, value: T, options: &[Choice<'_, T>], min_width: f32) -> Option<T> {
    const PAD: f32 = 14.0;
    const ICON: f32 = 26.0;
    let base = ui.id().with(("choices", ui.next_auto_id()));
    let avail = ui.available_width();
    let cols = (((avail + GAP) / (min_width + GAP)).floor() as usize).clamp(1, options.len().max(1));
    let w = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    // Every card's text is laid out first: the cards of a row share the tallest one's height.
    let text: Vec<_> = options
        .iter()
        .map(|o| {
            let title = ui.painter().layout(o.title.to_owned(), role::BODY.semibold().font(), pal::TEXT, w - 2.0 * PAD - ICON);
            let detail = ui.painter().layout(o.detail.to_owned(), CAPTION.font(), pal::DIM, w - 2.0 * PAD);
            (title, detail)
        })
        .collect();
    let mut clicked = None;
    for (row, cells) in text.chunks(cols).enumerate() {
        let h = cells.iter().map(|(t, d)| 2.0 * PAD + t.size().y + 5.0 + d.size().y).fold(0.0, f32::max);
        let (band, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
        crate::layout_dump::mark(ui, "choices", band);
        for (j, (title, detail)) in cells.iter().enumerate() {
            let i = row * cols + j;
            let o = &options[i];
            let rect = Rect::from_min_size(Pos2::new(band.left() + j as f32 * (w + GAP), band.top()), Vec2::new(w, h));
            let resp = ui.interact(rect, base.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let picked = o.value == value;
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, picked, o.title));
            if resp.clicked() {
                clicked = Some(o.value);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let p = ui.painter();
            let round = corner::CALLOUT;
            p.rect_filled(rect, round, pal::FIELD);
            let ring = if picked {
                pal::ACCENT
            } else if resp.hovered() {
                pal::CONTROL
            } else {
                pal::CARD_HI
            };
            p.rect_stroke(rect, round, Stroke::new(1.5, ring), egui::StrokeKind::Inside);
            let top = rect.min + Vec2::splat(PAD);
            p.text(Pos2::new(top.x, top.y + title.size().y / 2.0), Align2::LEFT_CENTER, o.icon, FontId::proportional(17.0), if picked { pal::ACCENT } else { pal::DIM });
            p.galley(Pos2::new(top.x + ICON, top.y), title.clone(), pal::TEXT);
            p.galley(Pos2::new(top.x, top.y + title.size().y + 5.0), detail.clone(), pal::DIM);
        }
        if row + 1 < text.len().div_ceil(cols) {
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
    }
    clicked
}

/// One option of [`colour_choices`]: the colour it stands for, its name, what a hover over it says (empty for nothing),
/// and whether it's the one picked (none may be).
pub struct ColourChoice<'a> {
    pub colour: Color32,
    pub title: &'a str,
    pub tip: &'a str,
    pub picked: bool,
}

/// Options that are colours (a HUD theme): compact chips on `FIELD` with a hairline, each a dot in its colour and its
/// name, as wide as the name (at least `min_width`), 6 apart, wrapping whole onto more lines as the width runs out; the
/// one picked is ringed in the accent colour, as [`choices`] rings its card. Returns each chip's response, in the
/// options' order, for its click and its context menu.
pub fn colour_choices(ui: &mut Ui, options: &[ColourChoice<'_>], min_width: f32) -> Vec<Response> {
    const H: f32 = CONTROL_H + 4.0;
    const PAD: f32 = space::S12;
    const DOT: f32 = 6.0;
    let gap = TAG_GAP;
    let base = ui.id().with(("colour-choices", ui.next_auto_id()));
    let avail = ui.available_width();
    let left = PAD + 2.0 * DOT + space::S8;
    // Measured in the picked chip's SemiBold, so a chip keeps its width as the pick moves.
    let widths: Vec<f32> = options
        .iter()
        .map(|o| (left + ui.painter().layout_no_wrap(o.title.to_owned(), role::BODY.semibold().font(), pal::TEXT).size().x + PAD).max(min_width).min(avail))
        .collect();
    let lines = wrap_lines(&widths, avail, gap);
    let mut out = Vec::with_capacity(options.len());
    let rows = lines.len();
    for (row, line) in lines.into_iter().enumerate() {
        let (band, _) = ui.allocate_exact_size(Vec2::new(avail, H), Sense::hover());
        let mut x = band.left();
        for i in line {
            let o = &options[i];
            let w = widths[i];
            let rect = Rect::from_min_size(Pos2::new(x, band.top()), Vec2::new(w, H));
            x += w + gap;
            let resp = ui.interact(rect, base.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, o.picked, o.title));
            if ui.is_rect_visible(rect) {
                let p = ui.painter();
                p.rect_filled(rect, corner::CONTROL, pal::FIELD);
                let ring = if o.picked {
                    pal::ACCENT
                } else if resp.hovered() {
                    pal::CONTROL
                } else {
                    pal::CARD_HI
                };
                p.rect_stroke(rect, corner::CONTROL, Stroke::new(if o.picked { 1.5 } else { 1.0 }, ring), egui::StrokeKind::Inside);
                let dot = Pos2::new(rect.left() + PAD + DOT, rect.center().y);
                p.circle_filled(dot, DOT, o.colour);
                // A dark colour still shows its edge on the well.
                p.circle_stroke(dot, DOT, Stroke::new(1.0, pal::CARD_HI));
                let font = if o.picked { role::BODY.semibold().font() } else { BUTTON_LABEL.font() };
                let name = truncated(p, o.title, font, pal::TEXT, (w - left - PAD).max(0.0));
                p.galley(Pos2::new(rect.left() + left, rect.center().y - name.size().y / 2.0), name, pal::TEXT);
            }
            out.push(if o.tip.is_empty() { resp } else { resp.on_hover_text(o.tip) });
        }
        if row + 1 < rows {
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
    }
    out
}

/// A capsule search field with a magnifying-glass icon.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    search_capsule(ui, text, hint, width, None).inner
}

/// The search capsule: the text field's response inside the capsule's.
fn search_capsule(ui: &mut Ui, text: &mut String, hint: &str, width: f32, id: Option<egui::Id>) -> egui::InnerResponse<Response> {
    Frame::new()
        .fill(pal::FIELD)
        .stroke(Stroke::new(1.0, pal::SEPARATOR))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin { left: 12, right: 10, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(egui_phosphor::regular::MAGNIFYING_GLASS).size(14.0).color(pal::DIM));
                let mut edit = egui::TextEdit::singleline(text).frame(Frame::new().inner_margin(Margin::symmetric(0, 4))).hint_text(hint).vertical_align(Align::Center);
                if let Some(id) = id {
                    edit = edit.id(id);
                }
                ui.add_sized([width - 40.0, 28.0], edit)
            })
            .inner
        })
}

/// One entry of an [`autocomplete`] list: the text it puts in the field, and a dim detail on the right.
pub struct Suggestion {
    pub text: String,
    pub detail: String,
    /// Drawn in yellow behind a ★, as the game marks rare goods.
    pub starred: bool,
}

/// What an [`autocomplete`] field did this frame.
pub struct Completion {
    /// The suggestion taken this frame (a click, or Enter on the highlighted one); it is in the field now.
    pub picked: Option<String>,
    /// Enter pressed while no suggestion list was open.
    pub submitted: bool,
}

#[derive(Clone, Copy, Default)]
struct CompletionState {
    open: bool,
    sel: usize,
    /// Where the list was drawn last frame (a click on it must not close it).
    list: Option<Rect>,
    /// Opened with the ▾ button: the whole list, whatever the field holds.
    all: bool,
    /// Just opened: the list scrolls to the highlighted entry.
    scroll: bool,
}

/// One line of a [`combobox_grouped`] list: an entry to pick, or a heading over the entries under it.
pub enum ListRow {
    Item(Suggestion),
    /// A group's name. It can't be picked: the highlight and the arrow keys pass over it.
    Heading(String),
}

impl ListRow {
    fn item(&self) -> Option<&Suggestion> {
        match self {
            ListRow::Item(s) => Some(s),
            ListRow::Heading(_) => None,
        }
    }
}

/// The list's first entry that can be picked (0 when it has none).
fn first_entry(items: &[ListRow]) -> usize {
    items.iter().position(|r| r.item().is_some()).unwrap_or(0)
}

/// A combobox's list opens on what the field holds, or else on its first entry.
fn current_entry(items: &[ListRow], text: &str) -> usize {
    items.iter().position(|r| r.item().is_some_and(|it| it.text == text)).unwrap_or_else(|| first_entry(items))
}

/// The next entry down (or up) from `from` that can be picked, going round the list; `from` when there's none.
fn step_entry(items: &[ListRow], from: usize, down: bool) -> usize {
    let n = items.len();
    (1..=n).map(|k| if down { (from + k) % n } else { (from + n - k % n) % n }).find(|&i| items[i].item().is_some()).unwrap_or(from)
}

/// A capsule search field with a suggestion list underneath. The list opens as you type (or when you
/// click into the empty field), ↑/↓ move the highlight, Enter or a click takes a suggestion, Escape
/// or a click elsewhere closes it. `suggest` gets the text and returns suggestions, best first.
pub fn autocomplete(ui: &mut Ui, id_salt: &str, text: &mut String, hint: &str, width: f32, suggest: impl Fn(&str) -> Vec<Suggestion>) -> Completion {
    completion(ui, id_salt, text, hint, width, false, |t| suggest(t).into_iter().map(ListRow::Item).collect())
}

/// An [`autocomplete`] field with a ▾ button that opens the whole list (`suggest("")`): type to narrow it, or pick.
/// Unlike [`autocomplete`]: entering the field selects its text, the list opens on the entry the field holds, and
/// Tab takes the highlighted entry as Enter does.
pub fn combobox(ui: &mut Ui, id_salt: &str, text: &mut String, hint: &str, width: f32, suggest: impl Fn(&str) -> Vec<Suggestion>) -> Completion {
    completion(ui, id_salt, text, hint, width, true, |t| suggest(t).into_iter().map(ListRow::Item).collect())
}

/// A [`combobox`] whose list can group its entries under headings ([`ListRow::Heading`]), which can't be picked.
pub fn combobox_grouped(ui: &mut Ui, id_salt: &str, text: &mut String, hint: &str, width: f32, suggest: impl Fn(&str) -> Vec<ListRow>) -> Completion {
    completion(ui, id_salt, text, hint, width, true, suggest)
}

/// Opens a combobox's whole list, as its ▾ does, with the field focused. Call it just before the combobox, in the same
/// `ui`: screenshot runs show the list open.
pub fn open_combobox(ui: &Ui, id_salt: &str) {
    let id = ui.make_persistent_id(id_salt);
    let mut s: CompletionState = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    s.open = true;
    s.all = true;
    s.scroll = true;
    ui.data_mut(|d| d.insert_temp(id, s));
    ui.memory_mut(|m| m.request_focus(id.with("edit")));
}

fn completion(ui: &mut Ui, id_salt: &str, text: &mut String, hint: &str, width: f32, dropdown: bool, suggest: impl Fn(&str) -> Vec<ListRow>) -> Completion {
    let id = ui.make_persistent_id(id_salt);
    let edit_id = id.with("edit");
    let mut s: CompletionState = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut items = if s.open { suggest(if s.all { "" } else { text }) } else { Vec::new() };
    // The whole list, just opened (the ▾, or `open_combobox`): on the entry the field holds.
    if s.open && s.all && s.scroll {
        s.sel = current_entry(&items, text);
    }
    // Arrow keys move the highlight over the entries (not the headings); they are taken before the text field sees them.
    let mut moved = false;
    if s.open && items.iter().any(|r| r.item().is_some()) && ui.memory(|m| m.has_focus(edit_id)) {
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                s.sel = step_entry(&items, s.sel, true);
                moved = true;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                s.sel = step_entry(&items, s.sel, false);
                moved = true;
            }
        });
    }
    let capsule = search_capsule(ui, text, hint, width, Some(edit_id));
    let resp = capsule.inner;
    // Entering a combobox selects what's in it, so typing replaces it.
    if dropdown
        && resp.gained_focus()
        && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_id)
    {
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
        state.store(ui.ctx(), edit_id);
    }
    if resp.changed() || (resp.gained_focus() && text.trim().is_empty()) {
        s.open = true;
        s.all = false;
        items = suggest(text);
        s.sel = if dropdown && !resp.changed() { current_entry(&items, text) } else { first_entry(&items) };
    }
    let arrow = dropdown.then(|| {
        ui.add(egui::Button::new(RichText::new(egui_phosphor::regular::CARET_DOWN).size(15.0).color(pal::DIM)).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Show the list")
    });
    s.sel = s.sel.min(items.len().saturating_sub(1));
    // The highlight never rests on a heading.
    if items.get(s.sel).is_some_and(|r| r.item().is_none()) {
        s.sel = step_entry(&items, s.sel, true);
    }
    let pickable = items.get(s.sel).is_some_and(|r| r.item().is_some());
    let mut picked = None;
    let mut submitted = false;
    if resp.lost_focus() {
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let tab = dropdown && s.open && pickable && ui.input(|i| i.key_pressed(egui::Key::Tab));
        if enter || tab {
            if s.open && pickable {
                picked = Some(s.sel);
            } else {
                submitted = true;
            }
            s.open = false;
        } else if !s.list.zip(ui.ctx().pointer_latest_pos()).is_some_and(|(r, p)| r.contains(p)) {
            // Tab or a click elsewhere; a press on the list keeps it open until the click lands.
            s.open = false;
        }
    }
    // The ▾ click would count as a click outside the list: it shows from the next frame on, with the field focused.
    let opened = arrow.is_some_and(|r| r.clicked());
    if opened {
        s.open = true;
        s.all = true;
        items = suggest("");
        s.sel = current_entry(&items, text);
        s.scroll = true;
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    // A press on the list that picked nothing (its scroll bar) took the focus from the field, which kept the list open:
    // a click anywhere else closes it then, as it would have with the field focused.
    if s.open
        && !opened
        && !resp.has_focus()
        && ui.input(|i| i.pointer.any_click())
        && !s.list.zip(ui.ctx().pointer_latest_pos()).is_some_and(|(r, p)| r.contains(p))
        && !capsule.response.contains_pointer()
    {
        s.open = false;
    }
    s.list = None;
    let mut refocus = false;
    if s.open && !items.is_empty() && !opened {
        let mut open = true;
        let shown = egui::Popup::new(id.with("list"), ui.ctx().clone(), &capsule.response, ui.layer_id())
            .open_bool(&mut open)
            // A combobox closes by its own rule (the field loses the focus, not to the list): egui's would take the
            // release of the click that opened it for a click outside, and close it again at once.
            .close_behavior(if dropdown { egui::PopupCloseBehavior::IgnoreClicks } else { egui::PopupCloseBehavior::CloseOnClickOutside })
            .width(capsule.response.rect.width())
            .gap(4.0)
            .show(|ui| {
                ui.set_min_width(capsule.response.rect.width() - 16.0);
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, row) in items.iter().enumerate() {
                        let r = match row {
                            ListRow::Item(it) => suggestion_row(ui, it, i == s.sel),
                            ListRow::Heading(h) => heading_row(ui, h, i > 0),
                        };
                        if r.clicked() {
                            match row {
                                ListRow::Item(_) => picked = Some(i),
                                // Nothing to pick: the field keeps the keyboard, so typing and ↑/↓ go on working.
                                ListRow::Heading(_) => refocus = true,
                            }
                        }
                        if i == s.sel {
                            if s.scroll {
                                // Just opened: the entry in the middle, its heading and neighbours in view.
                                r.scroll_to_me(Some(Align::Center));
                            } else if moved {
                                r.scroll_to_me(None);
                            }
                        }
                    }
                });
            });
        s.list = shown.map(|r| r.response.rect);
        s.scroll = false;
        if !open {
            s.open = false;
        }
    }
    if refocus {
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    let picked = picked.and_then(|i| items.into_iter().nth(i)).and_then(|r| match r {
        ListRow::Item(it) => Some(it),
        ListRow::Heading(_) => None,
    });
    let picked = picked.map(|it| {
        text.clone_from(&it.text);
        s.open = false;
        it.text
    });
    ui.data_mut(|d| d.insert_temp(id, s));
    Completion { picked, submitted }
}

/// A group's heading in a suggestion list: small and dim, a hairline above it when entries come before. It senses a
/// click only to give the field its focus back.
fn heading_row(ui: &mut Ui, text: &str, after_entries: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if after_entries {
            p.hline(rect.x_range().shrink(8.0), rect.top() + 3.0, Stroke::new(1.0, Color32::from_white_alpha(18)));
        }
        let g = p.layout_no_wrap(text.to_owned(), display(size::FOOTNOTE), pal::DIM);
        p.galley(Pos2::new(rect.left() + 8.0, rect.bottom() - 5.0 - g.size().y), g, pal::DIM);
    }
    resp
}

fn suggestion_row(ui: &mut Ui, it: &Suggestion, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if selected || resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(6), if selected { pal::ACCENT_BG } else { Color32::from_white_alpha(14) });
        }
        let detail = p.layout_no_wrap(it.detail.clone(), FontId::proportional(size::CAPTION), pal::DIM);
        let room = (rect.width() - detail.size().x - 28.0).max(40.0);
        let (label, col) = if it.starred { (format!("★ {}", it.text), pal::GOLD) } else { (it.text.clone(), if selected { pal::ACCENT_SOFT } else { pal::TEXT }) };
        let mut job = egui::text::LayoutJob::simple_singleline(label, FontId::proportional(size::CALLOUT), col);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let main = p.layout_job(job);
        p.galley(Pos2::new(rect.left() + 8.0, rect.center().y - main.size().y / 2.0), main, pal::TEXT);
        p.galley(Pos2::new(rect.right() - 8.0 - detail.size().x, rect.center().y - detail.size().y / 2.0), detail, pal::DIM);
    }
    resp
}

// ---------------------------------------------------------------------------------------------
// Form fields: the canvas's fields (Components.dc.html › Fields; Navigation.dc.html's planner form), 36 high, each
// under its label (`labelled`).

/// How tall a form's fields are: text fields, steppers, selects, and the button at the end of the row.
pub const FIELD_H: f32 = 36.0;

/// The box of a form field: `FIELD` with a hairline (`CARD_HI`; `CONTROL` while hovered, the accent while in use).
fn field_box(rect: Rect, hovered: bool, active: bool) -> Vec<egui::Shape> {
    let rim = if active {
        pal::ACCENT
    } else if hovered {
        pal::CONTROL
    } else {
        pal::CARD_HI
    };
    vec![
        egui::Shape::rect_filled(rect, corner::CONTROL, pal::FIELD),
        egui::epaint::RectShape::stroke(rect, corner::CONTROL, Stroke::new(1.0, rim), egui::StrokeKind::Inside).into(),
    ]
}

/// A text field as the canvas draws one: a `FIELD` box with a hairline, corners of 8, [`FIELD_H`] high, the text 14 pt
/// with 12 inside each end and `hint` in `DIM` while it's empty; the hairline turns to the accent while typing. `width`
/// is the whole box's. Put its label over it with [`labelled`]. The response is the text's (`changed`, `lost_focus`).
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    text_edit_field(ui, egui::TextEdit::singleline(text), hint, width)
}

/// A [`text_field`] for a `TextEdit` set up as the caller needs (an `id` of its own, `password` for a key): the same
/// box, font and hint; `width` is the whole box's.
pub fn text_edit_field(ui: &mut Ui, edit: egui::TextEdit<'_>, hint: &str, width: f32) -> Response {
    let (rect, back) = ui.allocate_exact_size(Vec2::new(width, FIELD_H), Sense::click());
    let under = ui.painter().add(egui::Shape::Noop);
    let inner = rect.shrink2(Vec2::new(space::S12, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    let resp = child.add(
        edit.frame(Frame::NONE)
            .font(role::BODY.font())
            .text_color(pal::TEXT)
            .hint_text(role::BODY.with_color(pal::DIM).text(hint))
            .desired_width(inner.width())
            .vertical_align(Align::Center),
    );
    // A click on the box's padding types too.
    if back.clicked() {
        resp.request_focus();
    }
    let hovered = back.hovered() || resp.hovered();
    ui.painter().set(under, egui::Shape::Vec(field_box(rect, hovered, resp.has_focus())));
    resp
}

/// A number in a field, as the canvas's planner form and its Components › Fields have it: − and + at the ends of a
/// [`text_field`]'s box, the value between them in 14 pt SemiBold with tabular figures. As with [`number`], − and + move
/// it by `steps`, a click on the value types a new one (read by [`parse_typed`]: "50k" is 50,000), a drag across it
/// slides it; it's kept within `range`, written with `decimals` places, its thousands grouped, and `suffix` after it
/// (" ly"). The response is the value's and reports `changed()` whichever way it changed.
pub fn number_field(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, steps: Steps, decimals: usize, suffix: &str) -> Response {
    number_field_impl(ui, value, range, steps, decimals, suffix, None)
}

/// A [`number_field`] for a limit that may be left off: 0 means no limit and reads "Any" (typing "any" sets it), and
/// there's no upper bound. The box is as wide as `widest` (or the value, when it's wider) needs.
pub fn limit_field(ui: &mut Ui, value: &mut f64, widest: f64, steps: Steps, decimals: usize, suffix: &str) -> Response {
    let sized = 0.0..=widest.max(*value);
    number_field_impl(ui, value, 0.0..=f64::INFINITY, steps, decimals, suffix, Some(sized))
}

/// `any_at_zero`: a [`limit_field`], sized for that range instead of `range`.
fn number_field_impl(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, steps: Steps, decimals: usize, suffix: &str, any_at_zero: Option<std::ops::RangeInclusive<f64>>) -> Response {
    const PAD: f32 = NUMBER_FIELD_PAD;
    const BUTTON: f32 = NUMBER_FIELD_BUTTON;
    let (lo, hi) = (*range.start(), *range.end());
    let before = *value;
    let font = role::BODY.semibold().tabular().font();
    let width = number_field_width(ui, any_at_zero.as_ref().unwrap_or(&range), decimals, suffix);
    let any_at_zero = any_at_zero.is_some();
    let mid = width - 2.0 * (PAD + BUTTON + 2.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, FIELD_H), Sense::hover());
    let under = ui.painter().add(egui::Shape::Noop);
    let minus_rect = Rect::from_min_size(Pos2::new(rect.left() + PAD, rect.center().y - BUTTON / 2.0), Vec2::splat(BUTTON));
    let plus_rect = Rect::from_min_size(Pos2::new(rect.right() - PAD - BUTTON, rect.center().y - BUTTON / 2.0), Vec2::splat(BUTTON));
    let mid_rect = Rect::from_center_size(rect.center(), Vec2::new(mid, BUTTON));
    let id = ui.next_auto_id().with("number-field");
    let minus = field_step(ui, minus_rect, id.with("minus"), egui_phosphor::regular::MINUS, *value > lo);
    let plus = field_step(ui, plus_rect, id.with("plus"), egui_phosphor::regular::PLUS, *value < hi);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(mid_rect).layout(Layout::left_to_right(Align::Center)));
    let mut resp = {
        let s = child.style_mut();
        s.override_font_id = Some(font);
        s.spacing.interact_size = Vec2::new(mid, BUTTON);
        s.spacing.button_padding = Vec2::new(space::S4, 0.0);
        let w = &mut s.visuals.widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            v.bg_stroke = Stroke::NONE;
            v.expansion = 0.0;
            v.corner_radius = corner::CHIP;
            v.fg_stroke.color = pal::TEXT;
        }
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.hovered.weak_bg_fill = pal::CARD;
        w.active.weak_bg_fill = pal::CARD_HI;
        let speed = match steps {
            Steps::By(d) => d / 4.0,
            Steps::Through(_) => (hi - lo) / 600.0,
        };
        child.add_sized(
            mid_rect.size(),
            egui::DragValue::new(&mut *value)
                .range(range.clone())
                .speed(speed)
                .fixed_decimals(decimals)
                .suffix(if any_at_zero { "" } else { suffix })
                .custom_formatter(move |v, _| if any_at_zero { if v == 0.0 { "Any".to_owned() } else { format!("{}{suffix}", grouped(v, decimals)) } } else { grouped(v, decimals) })
                .custom_parser(move |s| if any_at_zero && s.trim().eq_ignore_ascii_case("any") { Some(0.0) } else { parse_typed(s, suffix) }),
        )
    };
    let round = |v: f64| {
        let k = 10f64.powi(decimals as i32);
        ((v * k).round() / k).clamp(lo, hi)
    };
    if minus.clicked() {
        *value = round(steps.step(*value, false, lo, hi));
    }
    if plus.clicked() {
        *value = round(steps.step(*value, true, lo, hi));
    }
    // A typed number too long for a float (hundreds of 9s) reads as infinity: it's no change, not "inf" stuck there.
    if !value.is_finite() {
        *value = before;
    }
    if *value != before {
        resp.mark_changed();
    }
    let hovered = ui.rect_contains_pointer(rect);
    ui.painter().set(under, egui::Shape::Vec(field_box(rect, hovered, resp.has_focus())));
    resp
}

/// Space inside a [`number_field`]'s box around its − and +, and their size.
const NUMBER_FIELD_PAD: f32 = 4.0;
const NUMBER_FIELD_BUTTON: f32 = 28.0;

/// How wide a [`number_field`] for `range` is (room for its widest value, so the box keeps its size as the value
/// changes), for laying out a row before it's drawn.
pub fn number_field_width(ui: &Ui, range: &std::ops::RangeInclusive<f64>, decimals: usize, suffix: &str) -> f32 {
    let font = role::BODY.semibold().tabular().font();
    let widest = [*range.start(), *range.end()].map(|v| ui.painter().layout_no_wrap(format!("{}{suffix}", grouped(v, decimals)), font.clone(), pal::TEXT).size().x);
    let mid = (widest[0].max(widest[1]) + space::S16).max(50.0);
    2.0 * (NUMBER_FIELD_PAD + NUMBER_FIELD_BUTTON + 2.0) + mid
}

/// A [`number_field`] of whole units (stops, light years, percent).
pub fn whole_field(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, steps: Steps, suffix: &str) -> Response {
    let mut v = f64::from(*value);
    let resp = number_field(ui, &mut v, f64::from(*range.start())..=f64::from(*range.end()), steps, 0, suffix);
    *value = (v.round().max(0.0) as u32).clamp(*range.start(), *range.end());
    resp
}

/// The − or + of a [`number_field`]: a quiet 28-pt button, its glyph `DIM` until hovered, `FAINT` at the end of the range.
fn field_step(ui: &mut Ui, rect: Rect, id: egui::Id, glyph: &str, enabled: bool) -> Response {
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, if glyph == egui_phosphor::regular::MINUS { "Less" } else { "More" }));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if enabled && resp.hovered() {
            let fill = if resp.is_pointer_button_down_on() { pal::CONTROL } else { ui.visuals().widgets.hovered.weak_bg_fill };
            p.rect_filled(rect, corner::CHIP, fill);
        }
        let ink = match (enabled, resp.hovered()) {
            (false, _) => pal::FAINT,
            (true, true) => pal::TEXT,
            (true, false) => pal::DIM,
        };
        p.text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(15.0), ink);
        if resp.has_focus() {
            p.rect_stroke(rect, corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
        }
    }
    resp
}

/// A select as the canvas draws one (Components › Fields, "Landing pad"): a [`text_field`]'s box with the choice in
/// 14 pt and a chevron at the right; its list opens under it. `add` fills the list (`ui.selectable_value`). `width` is
/// the whole box's. Returns what `add` returned while the list is open.
pub fn select<R>(ui: &mut Ui, id_salt: impl egui::AsIdSalt, selected: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    ui.scope(|ui| {
        let s = ui.style_mut();
        s.spacing.interact_size.y = FIELD_H;
        s.spacing.button_padding = Vec2::new(space::S12, 0.0);
        s.spacing.icon_spacing = space::S8;
        let w = &mut s.visuals.widgets;
        for (v, rim) in [(&mut w.inactive, pal::CARD_HI), (&mut w.hovered, pal::CONTROL), (&mut w.active, pal::CONTROL), (&mut w.open, pal::ACCENT)] {
            v.weak_bg_fill = pal::FIELD;
            v.bg_stroke = Stroke::new(1.0, rim);
            v.corner_radius = corner::CONTROL;
            v.expansion = 0.0;
            v.fg_stroke.color = pal::TEXT;
        }
        egui::ComboBox::from_id_salt(id_salt)
            .width(width)
            .selected_text(role::BODY.text(selected))
            .icon(|ui, rect, _, _| {
                // A chevron, as the canvas draws it.
                let c = rect.center();
                let points = vec![c + Vec2::new(-4.5, -2.0), c + Vec2::new(0.0, 2.5), c + Vec2::new(4.5, -2.0)];
                ui.painter().add(egui::Shape::line(points, Stroke::new(1.8, pal::DIM)));
            })
            .show_ui(ui, add)
            .inner
    })
    .inner
}

/// A button as tall as the fields beside it ([`FIELD_H`]), for the action at the end of a form's row ("Plot route"):
/// [`action`]'s look and states at 36 pt.
pub fn action_tall(ui: &mut Ui, text: &str, kind: Action) -> Response {
    let strong = matches!(kind, Action::Primary | Action::Destructive);
    let font = if strong { BUTTON_LABEL.semibold().font() } else { BUTTON_LABEL.font() };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let pad = if kind == Action::Primary { 18.0 } else { 14.0 };
    let width = (galley.size().x + 2.0 * pad).max(if kind == Action::Primary { 64.0 } else { 0.0 });
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, FIELD_H), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let look = if !ui.is_enabled() {
        Look::Disabled
    } else if resp.is_pointer_button_down_on() {
        Look::Pressed
    } else if resp.has_focus() {
        Look::Focused
    } else if resp.hovered() {
        Look::Hovered
    } else {
        Look::Rest
    };
    let hover = ui.visuals().widgets.hovered.weak_bg_fill;
    let (fill, ink) = match (kind, look) {
        (_, Look::Disabled) => (pal::CARD_HI, pal::FAINT),
        (Action::Primary, Look::Hovered) => (pal::ACCENT_SOFT, pal::ON_ACCENT),
        (Action::Primary, Look::Pressed) => (lerp_color(pal::ACCENT, Color32::BLACK, 0.14), pal::ON_ACCENT),
        (Action::Primary, _) => (pal::ACCENT, pal::ON_ACCENT),
        (Action::Secondary, Look::Hovered) => (hover, pal::TEXT),
        (Action::Secondary, Look::Pressed) => (pal::CONTROL, pal::TEXT),
        (Action::Secondary, _) => (pal::CARD_HI, pal::TEXT),
        (Action::Ghost, Look::Hovered | Look::Pressed) => (hover, pal::TEXT),
        (Action::Ghost, _) => (Color32::TRANSPARENT, pal::TEXT),
        (Action::Destructive, Look::Hovered | Look::Pressed) => (hover, pal::BAD_TEXT),
        (Action::Destructive, _) => (Color32::TRANSPARENT, pal::BAD_TEXT),
    };
    let p = ui.painter();
    p.rect_filled(rect, corner::CONTROL, fill);
    if kind == Action::Destructive && look != Look::Disabled {
        p.rect_stroke(rect, corner::CONTROL, Stroke::new(1.0, pal::BAD.gamma_multiply(0.45)), egui::StrokeKind::Inside);
    }
    if look == Look::Focused {
        p.rect_stroke(rect.expand(3.0), CornerRadius::same(11), Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
    }
    p.galley(rect.center() - galley.size() / 2.0, galley, ink);
    resp
}

// ---------------------------------------------------------------------------------------------
// Patterns: the redesign canvas's blocks that pages are built from (docs/DESIGN.md › Components; the Kit's Patterns
// tab shows each).

/// Puts what `add` draws at the bottom of its card, level with the bottoms of the cards beside it: in a row of
/// [`cards`] a card is as tall as the row's tallest, and its footer ([`card_footer`]), the chips or the totals that
/// close it sit at its bottom, as the canvas's cards end (`margin-top: auto`). Elsewhere, and on a card's first frame,
/// it simply comes next. Call it once per card, last, with the `ui` the card hands its content (not one nested inside
/// it): whatever closes the card goes in that one call.
pub fn card_bottom<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let key = ui.unique_id().with(CARD_BOTTOM);
    let height_key = key.with("height");
    let target = ui.data(|d| d.get_temp::<CardBottom>(key)).and_then(|b| b.y);
    // The block's height from the frame before: it must be known before the block is drawn.
    let last: Option<f32> = ui.data(|d| d.get_temp(height_key));
    if let (Some(bottom), Some(h)) = (target, last) {
        let space = bottom - h - ui.cursor().top();
        if space > 0.0 {
            let before = ui.cursor().top();
            ui.add_space(space);
            let added = ui.cursor().top() - before;
            ui.data_mut(|d| d.get_temp_mut_or_default::<CardBottom>(key).pushed += added);
        }
    }
    let start = ui.cursor().top();
    let inner = add(ui);
    let height = ui.min_rect().bottom() - start;
    if last.is_none_or(|l| (l - height).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(height_key, height));
        if target.is_some() {
            ui.ctx().request_repaint();
        }
    }
    inner
}

/// The height for a chart or a list that fills its card down to the bottom of its row of [`cards`]: `base`, its own
/// height, plus the room the card would otherwise leave empty under it and under the `below` points that follow it, up
/// to `most` in all. Ask just before drawing it, with the `ui` the card hands its content, as for [`card_bottom`]; the
/// room it takes is counted the same way, so the row still shrinks when the cards beside it do. Outside a row of
/// cards, and on a card's first frame, `base`.
pub fn card_fill(ui: &mut Ui, base: f32, below: f32, most: f32) -> f32 {
    let key = ui.unique_id().with(CARD_BOTTOM);
    let Some(bottom) = ui.data(|d| d.get_temp::<CardBottom>(key)).and_then(|b| b.y) else { return base };
    let extra = (bottom - below - ui.cursor().top() - base).min(most - base);
    if extra <= 0.0 {
        return base;
    }
    ui.data_mut(|d| d.get_temp_mut_or_default::<CardBottom>(key).pushed += extra);
    base + extra
}

/// A card's last line, at its bottom ([`card_bottom`]): `note` in `DIM` at the left (where its figures come from, how
/// fresh they are) and a [`link`] at the right to where there's more ("Engineering", "Fleet"); either may be empty.
/// True when the link is clicked.
pub fn card_footer(ui: &mut Ui, note: &str, link_text: &str) -> bool {
    card_bottom(ui, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                let clicked = !link_text.is_empty() && link(ui, link_text).clicked();
                if !note.is_empty() {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(role::SECONDARY.text(note)).truncate());
                    });
                }
                clicked
            })
            .inner
        })
        .inner
    })
}

/// A link to another page or tab ("Open the logbook", "Find valuable bodies"): SemiBold accent text, underlined while
/// hovered, with a pointing hand. An action that changes something is a button, not a link.
pub fn link(ui: &mut Ui, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), role::SECONDARY.semibold().font(), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Link, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let ink = if resp.hovered() { pal::ACCENT_SOFT } else { pal::ACCENT };
        let p = ui.painter();
        p.galley(rect.min, galley, ink);
        if resp.hovered() || resp.has_focus() {
            p.hline(rect.x_range(), rect.bottom() - 1.5, Stroke::new(1.0, ink));
        }
        if resp.has_focus() {
            p.rect_stroke(rect.expand(3.0), corner::CHIP, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An icon on a rounded `CARD_HI` tile, leading a row: 28 points in a table's name cell ([`NameCell`]), 30 in a feed
/// ([`FeedRow`]), 36 beside two lines (the carrier in the Dashboard's Holdings). `ink` is `TEXT`, `ACCENT` for
/// something of yours, or a colour that means something.
pub fn icon_tile(ui: &mut Ui, icon: &str, side: f32, ink: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_tile(ui.painter(), rect, icon, ink);
    }
    resp
}

/// An [`icon_tile`] in `rect`: corners of 8 up to 30 points, 10 above; the icon about half the tile.
fn paint_tile(p: &egui::Painter, rect: Rect, icon: &str, ink: Color32) {
    let large = rect.width() >= 34.0;
    p.rect_filled(rect, if large { corner::CALLOUT } else { corner::CONTROL }, pal::CARD_HI);
    let glyph = if large { 18.0 } else { rect.width() / 2.0 + 1.0 };
    p.text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(glyph), ink);
}

/// What a figure did over a named period, for the line under a [`hero`]: `amount` with its sign ("−115 Cr", "+64.3 M
/// Cr"), whether that's good for you, which sets its colour (`GOOD` or `BAD_TEXT`), and the period ("this session").
/// The sign is drawn as an arrow pointing the way it went.
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    pub amount: &'a str,
    pub good: bool,
    pub period: &'a str,
}

/// A [`hero`]'s unit: 18 pt Medium `DIM`.
const HERO_UNIT: Role = Role { size: 18.0, line: 24.0, weight: Weight::Medium, tracking: 0.0, color: pal::DIM, tabular_figures: false };

/// The one big figure of a view (docs/DESIGN.md: a hero figure, at most one per view): `value` as [`stat`] takes it
/// ("27.63 B Cr"), SemiBold with its unit 18 pt `DIM`, and a line under it in `role::SECONDARY`: `note` (the exact
/// value, "27,625,680,057 Cr"), then the `change` if there is one. The response is the figure's, for a tooltip.
pub fn hero(ui: &mut Ui, value: &str, note: &str, change: Option<Change<'_>>) -> Response {
    hero_colored(ui, value, pal::TEXT, note, change)
}

/// [`hero`] with a semantic colour on the figure (`pal::GOLD` for credits, `pal::ACCENT` for merits, etc.).
pub fn hero_colored(ui: &mut Ui, value: &str, color: Color32, note: &str, change: Option<Change<'_>>) -> Response {
    let (number, unit) = split_unit(value);
    let fig = role::FIGURE.with_color(color);
    let mut job = egui::text::LayoutJob::default();
    job.append(number, 0.0, fig.format());
    if !unit.is_empty() {
        job.append(unit, space::S8, unit_format(ui.ctx(), HERO_UNIT, fig));
    }
    let line = |r: Role| egui::TextFormat { line_height: Some(r.line), ..r.format() };
    let mut under = egui::text::LayoutJob::default();
    under.append(note, 0.0, line(role::SECONDARY));
    if let Some(c) = change {
        let gap = if note.is_empty() { 0.0 } else { space::S8 };
        if !note.is_empty() {
            // A separator dot, which docs/DESIGN.md lets be FAINT.
            under.append("·", gap, line(role::SECONDARY.with_color(pal::FAINT)));
        }
        // The arrow takes the sign's place.
        let shown = match c.amount.chars().next() {
            Some('+') => format!("{} {}", egui_phosphor::regular::ARROW_UP_RIGHT, &c.amount[1..]),
            Some(s @ ('-' | '\u{2212}')) => format!("{} {}", egui_phosphor::regular::ARROW_DOWN_RIGHT, &c.amount[s.len_utf8()..]),
            _ => c.amount.to_owned(),
        };
        let ink = if c.good { pal::GOOD } else { pal::BAD_TEXT };
        under.append(&shown, gap, line(role::SECONDARY.semibold().with_color(ink)));
        if !c.period.is_empty() {
            under.append(c.period, space::S4 + 2.0, line(role::SECONDARY));
        }
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        let figure = ui.add(egui::Label::new(job).selectable(false).sense(Sense::hover()));
        if !under.text.is_empty() {
            ui.add(egui::Label::new(under).wrap());
        }
        figure
    })
    .inner
}

/// One figure of a [`figure_row`]: its value as [`stat`] takes it ("19.6 ly", "35.5 M Cr") and what it is ("Max jump").
#[derive(Clone, Copy, Debug)]
pub struct Figure<'a> {
    value: &'a str,
    label: &'a str,
    color: Color32,
    tip: &'a str,
    /// A colour key before the label, in [`key_figures`].
    key: Option<Color32>,
}

impl<'a> Figure<'a> {
    pub fn new(value: &'a str, label: &'a str) -> Self {
        Figure { value, label, color: pal::TEXT, tip: "", key: None }
    }

    /// A colour key before the label in [`key_figures`]: the figure names a chart's series (In, Out), so the figures
    /// carry the chart's legend.
    pub fn key(self, key: Color32) -> Self {
        Figure { key: Some(key), ..self }
    }

    /// When `zero` holds: a zero, or nothing yet, in `DIM`, so the figures that matter stand out (docs/DESIGN.md ›
    /// Principles 4). The page says when, since only it knows: "0 / 0" is a zero, "0 / 12" isn't.
    pub fn zero(self, zero: bool) -> Self {
        if zero { Figure { color: pal::DIM, ..self } } else { self }
    }

    /// A change, in the colour that says which way it went (`pal::GOOD`, `pal::BAD_TEXT`), its sign in the value.
    pub fn color(self, color: Color32) -> Self {
        Figure { color, ..self }
    }

    /// What a hover over the figure says: its exact value, or how it's counted.
    pub fn tip(self, tip: &'a str) -> Self {
        Figure { tip, ..self }
    }
}

/// Space between the figures of a [`figure_row`], across and down.
const FIGURE_GAP: f32 = space::S12;

/// Two to four figures side by side (docs/DESIGN.md: a figure row; the canvas's Ship and This session cards): each 22 pt
/// SemiBold with its unit 13 pt `DIM` and its label 12 pt `DIM` under it, in equal columns 12 apart. When the widest
/// doesn't fit its column they take fewer columns, on more lines, so a figure is never cut short or run into the next.
pub fn figure_row(ui: &mut Ui, figures: &[Figure<'_>]) {
    if figures.is_empty() {
        return;
    }
    let avail = ui.available_width();
    let laid: Vec<_> = figures
        .iter()
        .map(|f| {
            let (v, c) = stat_galleys(ui, f.label, f.value, f.color);
            let size = stat_size(&v, &c);
            (v, c, size, f)
        })
        .collect();
    let widths: Vec<f32> = laid.iter().map(|(_, _, s, _)| s.x).collect();
    let cols = figure_columns(&widths, avail, FIGURE_GAP);
    let width = (avail - FIGURE_GAP * (cols as f32 - 1.0)) / cols as f32;
    let base = ui.id().with(("figures", ui.next_auto_id()));
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = FIGURE_GAP;
        for (r, line) in laid.chunks(cols).enumerate() {
            let h = line.iter().map(|(_, _, s, _)| s.y).fold(0.0, f32::max);
            let (row, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
            for (j, (v, c, _, f)) in line.iter().enumerate() {
                let cell = Rect::from_min_size(Pos2::new(row.left() + j as f32 * (width + FIGURE_GAP), row.top()), Vec2::new(width, h));
                if ui.is_rect_visible(cell) {
                    paint_stat(ui, cell.min, v.clone(), c.clone(), f.color);
                }
                if !f.tip.is_empty() {
                    ui.interact(cell, base.with((r, j)), Sense::hover()).on_hover_text(f.tip);
                }
            }
        }
    });
}

/// A [`key_figures`] colour key: an 8-point square, 6 before its label.
const KEY: f32 = 8.0;
const KEY_GAP: f32 = 6.0;

/// Figures with their labels over them, as the canvas heads Money in and out: each label 12 pt `DIM` after its colour
/// key if it has one ([`Figure::key`]), its figure under it as in a [`figure_row`]; equal columns 12 apart, and fewer of
/// them, on more lines, when the widest doesn't fit.
pub fn key_figures(ui: &mut Ui, figures: &[Figure<'_>]) {
    if figures.is_empty() {
        return;
    }
    let avail = ui.available_width();
    let laid: Vec<_> = figures
        .iter()
        .map(|f| {
            let (v, c) = stat_galleys(ui, f.label, f.value, f.color);
            let key = if f.key.is_some() { KEY + KEY_GAP } else { 0.0 };
            let size = Vec2::new(v.size().x.max(key + c.size().x), c.size().y + 2.0 + v.size().y);
            (v, c, size, f)
        })
        .collect();
    let widths: Vec<f32> = laid.iter().map(|(_, _, s, _)| s.x).collect();
    let cols = figure_columns(&widths, avail, FIGURE_GAP);
    let width = (avail - FIGURE_GAP * (cols as f32 - 1.0)) / cols as f32;
    let base = ui.id().with(("key-figures", ui.next_auto_id()));
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = FIGURE_GAP;
        for (r, line) in laid.chunks(cols).enumerate() {
            let h = line.iter().map(|(_, _, s, _)| s.y).fold(0.0, f32::max);
            let (row, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
            for (j, (v, c, _, f)) in line.iter().enumerate() {
                let cell = Rect::from_min_size(Pos2::new(row.left() + j as f32 * (width + FIGURE_GAP), row.top()), Vec2::new(width, h));
                if ui.is_rect_visible(cell) {
                    let p = ui.painter();
                    let label_h = c.size().y;
                    let mut x = cell.left();
                    if let Some(key) = f.key {
                        let square = Rect::from_center_size(Pos2::new(x + KEY / 2.0, cell.top() + label_h / 2.0), Vec2::splat(KEY));
                        p.rect_filled(square, CornerRadius::same(2), key);
                        x += KEY + KEY_GAP;
                    }
                    p.galley(Pos2::new(x, cell.top()), c.clone(), pal::DIM);
                    p.galley(Pos2::new(cell.left(), cell.top() + label_h + 2.0), v.clone(), f.color);
                }
                if !f.tip.is_empty() {
                    ui.interact(cell, base.with((r, j)), Sense::hover()).on_hover_text(f.tip);
                }
            }
        }
    });
}

/// How many equal columns, `gap` apart in `width`, hold figures this wide: all of them on one line when they fit,
/// else fewer (one at least).
fn figure_columns(widths: &[f32], width: f32, gap: f32) -> usize {
    (1..=widths.len()).rev().find(|&k| widths.iter().all(|w| *w <= (width - gap * (k as f32 - 1.0)) / k as f32)).unwrap_or(1)
}

/// A [`stat_strip`]'s figure: `role::PANEL_TITLE`, tabular, its unit as a [`stat`]'s.
const STRIP_VALUE: Role = role::PANEL_TITLE.tabular();
/// Between a strip's title, its figures and its note.
const STRIP_GAP: f32 = space::S32;
/// Up and down inside a strip: less than a card's, so the strip stays one slim row.
const STRIP_PAD_Y: f32 = space::S12;
/// The narrowest a strip's note may wrap to beside its figures; narrower, it goes behind an info icon.
const STRIP_NOTE_MIN: f32 = 240.0;

/// A slim card that heads a list with a few figures: what it's about (a title and its chips) at the left and the figures
/// beside it on the same row, each its value (15 pt SemiBold, `role::PANEL_TITLE`) over its caption, then a note in
/// `DIM` (what the figures leave out). Where the row is too narrow, the figures go on a second row under the title; a
/// note with no room beside them wraps no further than the strip's height, else it waits behind an info icon at the
/// strip's end. One row: 63 pt with its padding, where a [`card`] with a [`figure_row`] takes twice that.
pub struct StatStrip<'a> {
    title: &'a str,
    chips: Vec<(&'a str, &'a str)>,
    figures: &'a [Figure<'a>],
    note: &'a str,
}

impl<'a> StatStrip<'a> {
    pub fn new(title: &'a str, figures: &'a [Figure<'a>]) -> Self {
        StatStrip { title, chips: Vec::new(), figures, note: "" }
    }

    /// A neutral [`badge`] after the title (a category, "★ Rare"), with what a hover over it says ("" for nothing).
    pub fn chip(mut self, text: &'a str, tip: &'a str) -> Self {
        if !text.is_empty() {
            self.chips.push((text, tip));
        }
        self
    }

    /// What the figures leave out, in a sentence or two.
    pub fn note(self, note: &'a str) -> Self {
        StatStrip { note, ..self }
    }

    pub fn show(self, ui: &mut Ui) {
        stat_strip(ui, &self);
    }
}

/// Where a [`StatStrip`]'s parts go in `width`: whether the figures share the title's row, and how its note shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum StripNote {
    None,
    /// Beside the figures, wrapped to this width.
    Beside(f32),
    /// On the title's row, which the figures left (two rows).
    ByTitle,
    Icon,
}

/// A strip's layout: one row when the title, the figures and the info icon fit side by side; then the note beside the
/// figures if it wraps into the row's height in at least [`STRIP_NOTE_MIN`], else behind the icon. Two rows: the note on
/// the title's row when it fits there unwrapped, else behind the icon.
fn strip_layout(width: f32, lead: f32, figures: f32, note_w: f32, note_lines_at: impl Fn(f32) -> usize) -> (bool, StripNote) {
    let icon = NOTE_ICON.x + space::S12;
    let has_note = note_w > 0.0;
    let one_row = lead + STRIP_GAP + figures + if has_note { icon } else { 0.0 } <= width;
    if !has_note {
        return (one_row, StripNote::None);
    }
    if one_row {
        let room = width - lead - STRIP_GAP - figures - STRIP_GAP;
        let room = room.min(note_w);
        let note = if room >= STRIP_NOTE_MIN && note_lines_at(room) <= 2 { StripNote::Beside(room) } else { StripNote::Icon };
        return (true, note);
    }
    let note = if lead + STRIP_GAP + note_w <= width { StripNote::ByTitle } else { StripNote::Icon };
    (false, note)
}

fn stat_strip(ui: &mut Ui, s: &StatStrip<'_>) {
    let pad = Margin::symmetric(space::CARD_PAD as i8, STRIP_PAD_Y as i8);
    let shown = card_frame().inner_margin(pad).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let width = ui.available_width();
        let title = ui.painter().layout_no_wrap(s.title.to_owned(), role::HEADING.font(), pal::TEXT);
        let chip_sizes: Vec<Vec2> = s.chips.iter().map(|(t, _)| badge_size(ui, t)).collect();
        let lead_w = title.size().x + chip_sizes.iter().map(|c| space::S8 + c.x).sum::<f32>();
        let lead_h = chip_sizes.iter().map(|c| c.y).fold(title.size().y, f32::max);
        let laid: Vec<_> = s
            .figures
            .iter()
            .map(|f| {
                let (number, unit) = split_unit(f.value);
                let mut job = egui::text::LayoutJob::default();
                job.append(number, 0.0, STRIP_VALUE.with_color(f.color).format());
                if !unit.is_empty() {
                    job.append(unit, 4.0, unit_format(ui.ctx(), UNIT, STRIP_VALUE));
                }
                let v = ui.painter().layout_job(job);
                let c = ui.painter().layout_no_wrap(f.label.to_owned(), CAPTION.font(), pal::DIM);
                let size = stat_size(&v, &c);
                (v, c, size, f)
            })
            .collect();
        let fig_h = laid.iter().map(|l| l.2.y).fold(0.0, f32::max);
        let figs_w = laid.iter().map(|l| l.2.x).sum::<f32>() + STRIP_GAP * (laid.len().saturating_sub(1)) as f32;
        let note_font = role::SECONDARY.font();
        let note_w = if s.note.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(s.note.to_owned(), note_font.clone(), pal::DIM).size().x };
        let lines_at = |w: f32| ui.painter().layout(s.note.to_owned(), note_font.clone(), pal::DIM, w).rows.len();
        let (one_row, note) = strip_layout(width, lead_w, figs_w, note_w, lines_at);

        // The figures: in one line from `x` when they fit, else in equal columns over as many lines as they need.
        let base = ui.id().with(("strip", ui.next_auto_id()));
        let figure_lines = if one_row || figs_w <= width {
            1
        } else {
            let widths: Vec<f32> = laid.iter().map(|l| l.2.x).collect();
            laid.len().div_ceil(figure_columns(&widths, width, FIGURE_GAP))
        };
        let row1_h = if one_row { fig_h.max(lead_h) } else { lead_h };
        let figs_h = if one_row { 0.0 } else { fig_h * figure_lines as f32 + FIGURE_GAP * (figure_lines - 1) as f32 };
        let height = row1_h + if one_row { 0.0 } else { space::S12 + figs_h };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let row1 = Rect::from_min_size(rect.min, Vec2::new(width, row1_h));

        // The title and its chips, centred on the first row.
        let mut lead_ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(row1.min, Vec2::new(lead_w + 1.0, row1_h))).layout(Layout::left_to_right(Align::Center)));
        lead_ui.spacing_mut().item_spacing.x = space::S8;
        lead_ui.add(egui::Label::new(role::HEADING.text(s.title)).selectable(false));
        for (text, tip) in &s.chips {
            let r = badge(&mut lead_ui, text, pal::TEXT);
            if !tip.is_empty() {
                r.on_hover_text(*tip);
            }
        }

        let painter = ui.painter().clone();
        let paint = |ui: &Ui, cell: Rect, k: usize| {
            let (v, c, _, f) = &laid[k];
            if ui.is_rect_visible(cell) {
                paint_stat(ui, cell.min, v.clone(), c.clone(), f.color);
            }
            if !f.tip.is_empty() {
                ui.interact(cell, base.with(k), Sense::hover()).on_hover_text(f.tip);
            }
        };
        let figs_end = if one_row || figure_lines == 1 {
            let (mut x, top) = if one_row { (row1.left() + lead_w + STRIP_GAP, row1.center().y - fig_h / 2.0) } else { (rect.left(), row1.bottom() + space::S12) };
            for (k, l) in laid.iter().enumerate() {
                let w = l.2.x;
                paint(ui, Rect::from_min_size(Pos2::new(x, top), Vec2::new(w, fig_h)), k);
                x += w + STRIP_GAP;
            }
            x - STRIP_GAP
        } else {
            let widths: Vec<f32> = laid.iter().map(|l| l.2.x).collect();
            let cols = figure_columns(&widths, width, FIGURE_GAP);
            let col_w = (width - FIGURE_GAP * (cols as f32 - 1.0)) / cols as f32;
            for k in 0..laid.len() {
                let (r, j) = (k / cols, k % cols);
                let at = Pos2::new(rect.left() + j as f32 * (col_w + FIGURE_GAP), row1.bottom() + space::S12 + r as f32 * (fig_h + FIGURE_GAP));
                paint(ui, Rect::from_min_size(at, Vec2::new(col_w, fig_h)), k);
            }
            rect.right()
        };

        match note {
            StripNote::None => {}
            StripNote::Beside(w) => {
                let g = painter.layout(s.note.to_owned(), note_font, pal::DIM, w);
                painter.galley(Pos2::new(figs_end + STRIP_GAP, row1.center().y - g.size().y / 2.0), g, pal::DIM);
            }
            StripNote::ByTitle => {
                let g = painter.layout_no_wrap(s.note.to_owned(), note_font, pal::DIM);
                painter.galley(Pos2::new(row1.right() - g.size().x, row1.center().y - g.size().y / 2.0), g, pal::DIM);
            }
            StripNote::Icon => {
                let at = Rect::from_center_size(Pos2::new(row1.right() - NOTE_ICON.x / 2.0, row1.center().y), NOTE_ICON);
                let resp = ui.interact(at.expand(3.0), base.with("note"), Sense::hover());
                let ink = if resp.hovered() { pal::TEXT } else { pal::DIM };
                painter.text(at.center(), Align2::CENTER_CENTER, egui_phosphor::regular::INFO, FontId::proportional(16.0), ink);
                resp.on_hover_ui(|ui| {
                    ui.set_max_width(380.0);
                    ui.add(egui::Label::new(role::BODY.paragraph(s.note)).wrap());
                });
            }
        }
        rect
    });
    crate::layout_dump::frame(ui, "strip", shown.response.rect, shown.inner);
}

/// An [`instruments`] figure: between `PAGE_TITLE` and `FIGURE`, so six sit side by side; in a narrow strip, [`STAT_VALUE`].
const INSTRUMENT_VALUE: Role = Role { size: 34.0, line: 40.0, tracking: -0.03, ..role::FIGURE };
/// The tile width under which an [`instruments`] strip is compact: smaller figures, no last line.
const INSTRUMENT_COMPACT_BELOW: f32 = 170.0;

/// One figure of an [`instruments`] strip.
#[derive(Clone, Debug, Default)]
pub struct Instrument {
    /// What it is ("Jump range").
    pub label: String,
    /// The figure, counted up or down to when it changes, written with `decimals` places; `text` in its place when
    /// there's no number to show ("None", "Too heavy").
    pub value: f64,
    pub decimals: usize,
    pub text: Option<String>,
    /// After the figure, smaller and `DIM` ("ly", "/ 15.3 MW").
    pub unit: String,
    /// How it changed, with its sign ("+31.1"), and whether that's for the better; none: `same` in `DIM` ("no change").
    pub change: Option<(String, bool)>,
    /// After the change, in `DIM`: what it's against ("against your ship").
    pub change_note: String,
    pub same: String,
    /// A 4-pt meter under the change: how full, and its colour ([`neutral`] until a threshold).
    pub meter: Option<(f32, Color32)>,
    /// A last line in `DIM`, dropped in a compact strip ("full tank 38.6 · laden 38.6").
    pub more: String,
    /// The figure shows what a choice not made yet would do: in `ACCENT_SOFT`.
    pub preview: bool,
    /// Its detail is open: on `CARD_HI`.
    pub selected: bool,
    pub tip: String,
}

/// How tall an [`instruments`] strip of `width` with `n` figures is.
pub fn instruments_height(width: f32, n: usize) -> f32 {
    if width / n.max(1) as f32 >= INSTRUMENT_COMPACT_BELOW { 144.0 } else { 100.0 }
}

/// A strip of figures that stays in view while what they measure is changed (Fleet › Plan a loadout): one card, the
/// figures in equal columns with hairlines between, each its label, the figure (34 pt, its unit `DIM`) counting to a
/// new value, how it changed in the colour that says which way, an optional meter and a last line. A figure takes a
/// click (its detail) and is on `CARD_HI` while that is open; while a choice is pointed at, the figures it would change
/// are in `ACCENT_SOFT`. The one place a card holds more than one big figure: showing them together is its job.
/// Returns the figure clicked.
pub fn instruments(ui: &mut Ui, id: &str, items: &[Instrument]) -> Option<usize> {
    let n = items.len().max(1);
    let width = ui.available_width();
    let height = instruments_height(width, n);
    let compact = width / n as f32 > 0.0 && width / (n as f32) < INSTRUMENT_COMPACT_BELOW;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    crate::layout_dump::frame(ui, "strip", rect, rect.shrink(space::S16));
    let base = egui::Id::new(("instruments", id));
    let mut clicked = None;
    if !ui.is_rect_visible(rect) {
        return None;
    }
    ui.painter().rect_filled(rect, corner::CARD, pal::CARD);
    let tile_w = width / n as f32;
    let (pad_x, pad_y) = if compact { (space::S12, 10.0) } else { (18.0, space::S16) };
    let value_role = if compact { STAT_VALUE } else { INSTRUMENT_VALUE };
    for (i, it) in items.iter().enumerate() {
        let tile = Rect::from_min_size(Pos2::new(rect.left() + i as f32 * tile_w, rect.top()), Vec2::new(tile_w, height));
        let resp = ui.interact(tile, base.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, it.selected, &it.label));
        if resp.clicked() {
            clicked = Some(i);
        }
        let p = ui.painter_at(tile);
        if it.selected || resp.hovered() {
            let round = CornerRadius { nw: if i == 0 { 14 } else { 0 }, sw: if i == 0 { 14 } else { 0 }, ne: if i + 1 == n { 14 } else { 0 }, se: if i + 1 == n { 14 } else { 0 } };
            p.rect_filled(tile, round, if it.selected { pal::CARD_HI } else { pal::CARD_HI.gamma_multiply(0.4) });
        }
        if i > 0 {
            // On the card's own painter: a tile's clip would cut half the line away.
            ui.painter().vline(tile.left().round(), tile.y_range(), Stroke::new(1.0, pal::CARD_HI));
        }
        let room = tile_w - 2.0 * pad_x;
        let x = tile.left() + pad_x;
        let mut y = tile.top() + pad_y;
        let line = |p: &egui::Painter, y: f32, mut job: egui::text::LayoutJob| {
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let g = p.layout_job(job);
            let h = g.size().y;
            p.galley(Pos2::new(x, y), g, pal::TEXT);
            h
        };
        y += line(&p, y, egui::text::LayoutJob::single_section(it.label.clone(), role::LABEL.format())) + 2.0;
        // The figure counts to its new value.
        let ink = if it.preview { pal::ACCENT_SOFT } else { pal::TEXT };
        let mut job = egui::text::LayoutJob::default();
        match &it.text {
            Some(t) => job.append(t, 0.0, value_role.with_color(if it.preview { ink } else { pal::DIM }).format()),
            None => {
                // Keyed by the unit too: a figure that changes unit (950 k Cr to 1.2 M Cr) shows the new one at once
                // rather than counting between numbers of different units.
                let shown = ui.ctx().animate_value_with_time(base.with((i, "v", it.unit.as_str())), it.value as f32, 0.22);
                // Settled, the exact value: an f32 can't carry every figure's last digit.
                let v = if (f64::from(shown) - it.value).abs() < 0.5 * 10f64.powi(-(it.decimals as i32)) { it.value } else { f64::from(shown) };
                job.append(&grouped(v, it.decimals), 0.0, value_role.with_color(ink).format());
            }
        }
        if !it.unit.is_empty() {
            job.append(&it.unit, if compact { 4.0 } else { 5.0 }, unit_format(ui.ctx(), if compact { CAPTION } else { UNIT }, value_role));
        }
        y += line(&p, y, job) + 2.0;
        let mut job = egui::text::LayoutJob::default();
        let small = if compact { CAPTION } else { role::SECONDARY };
        match &it.change {
            Some((text, good)) => {
                job.append(text, 0.0, small.semibold().tabular().with_color(if *good { pal::GOOD } else { pal::BAD_TEXT }).format());
                // A narrow tile has room for the change alone.
                if !it.change_note.is_empty() && !compact {
                    job.append(&it.change_note, 5.0, small.format());
                }
            }
            None => job.append(&it.same, 0.0, small.format()),
        }
        y += line(&p, y, job);
        if let Some((frac, fill)) = it.meter {
            y += 6.0;
            let track = Rect::from_min_size(Pos2::new(x, y), Vec2::new(room, 4.0));
            p.rect_filled(track, CornerRadius::same(2), pal::CARD_HI);
            p.rect_filled(Rect::from_min_size(track.min, Vec2::new(room * frac.clamp(0.0, 1.0), 4.0)), CornerRadius::same(2), fill);
            y += 4.0;
        }
        if !compact && !it.more.is_empty() {
            line(&p, y + 4.0, egui::text::LayoutJob::single_section(it.more.clone(), CAPTION.format()));
        }
        if !it.tip.is_empty() {
            resp.on_hover_text(&it.tip);
        }
    }
    clicked
}

/// A choice as a tile, one of a few side by side (a module's ratings E to A): `title` large (20 pt), under it what
/// picking it gains or costs (`gain`, in the colour that says which way; `DIM` for "fitted") and a last line in `DIM`
/// (its price). `CARD_HI`, a step lighter under the pointer; the one picked on `ACCENT_BG` with the accent's ring.
pub fn choice_tile(ui: &mut Ui, size: Vec2, selected: bool, title: &str, gain: (&str, Color32), under: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, title));
    if ui.is_rect_visible(rect) {
        let p = ui.painter_at(rect);
        let fill = if selected { pal::ACCENT_BG } else if resp.hovered() { pal::CONTROL } else { pal::CARD_HI };
        p.rect_filled(rect, corner::CALLOUT, fill);
        if selected {
            p.rect_stroke(rect, corner::CALLOUT, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
        }
        let fit = |text: &str, r: Role| {
            let mut job = egui::text::LayoutJob::single_section(text.to_owned(), r.format());
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 6.0);
            p.layout_job(job)
        };
        let lines = [fit(title, role::HEADING), fit(gain.0, CAPTION.tabular().with_color(gain.1)), fit(under, CAPTION.tabular())];
        let total: f32 = lines.iter().filter(|g| !g.is_empty()).map(|g| g.size().y).sum();
        let mut y = rect.center().y - total / 2.0;
        for g in lines {
            if g.is_empty() {
                continue;
            }
            let h = g.size().y;
            p.galley(Pos2::new(rect.center().x - g.size().x / 2.0, y), g, pal::TEXT);
            y += h;
        }
    }
    resp
}

/// A choice as a row, one of a list (a blueprint, a kind of module): its `name` in 14 pt SemiBold at the left, `value`
/// at the right in the colour that says what it does ("+26.9 ly" in `GOOD`), a tick after it when picked. As a
/// [`choice_tile`]: `CARD_HI`, lighter under the pointer, `ACCENT_BG` with the accent's ring when picked.
pub fn choice_row(ui: &mut Ui, selected: bool, name: &str, value: (&str, Color32)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, name));
    if ui.is_rect_visible(rect) {
        let p = ui.painter_at(rect);
        let fill = if selected { pal::ACCENT_BG } else if resp.hovered() { pal::CONTROL } else { pal::CARD_HI };
        p.rect_filled(rect, corner::CALLOUT, fill);
        if selected {
            p.rect_stroke(rect, corner::CALLOUT, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
        }
        let mut right = rect.right() - space::S12;
        if selected {
            let g = p.layout_no_wrap(egui_phosphor::regular::CHECK.to_owned(), role::BODY.font(), pal::DIM);
            right -= g.size().x;
            p.galley(Pos2::new(right, rect.center().y - g.size().y / 2.0), g, pal::DIM);
            right -= space::S8;
        }
        if !value.0.is_empty() {
            let g = p.layout_no_wrap(value.0.to_owned(), role::SECONDARY.tabular().font(), value.1);
            right -= g.size().x;
            p.galley(Pos2::new(right, rect.center().y - g.size().y / 2.0), g, value.1);
            right -= space::S8;
        }
        let mut job = egui::text::LayoutJob::single_section(name.to_owned(), role::BODY.semibold().format());
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - rect.left() - space::S12).max(20.0));
        let g = p.layout_job(job);
        p.galley(Pos2::new(rect.left() + space::S12, rect.center().y - g.size().y / 2.0), g, pal::TEXT);
    }
    resp
}

/// A [`facts`] grid's value: 13 pt Medium.
const FACT_VALUE: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY };

/// Facts in two columns (docs/DESIGN.md: a facts grid; the canvas's Location card): each label (12 pt `DIM`) over its
/// value (13 pt Medium, `TEXT` unless the value is given a colour that means something), 14 apart down and 16 across. A
/// long value wraps in its column, and the fact beside it keeps its place.
pub fn facts<'a>(ui: &mut Ui, items: impl IntoIterator<Item = (&'a str, RichText)>) {
    let items: Vec<(&str, RichText)> = items.into_iter().collect();
    let avail = ui.available_width();
    let width = ((avail - space::S16) / 2.0).max(0.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 14.0;
        for pair in items.chunks(2) {
            let top = ui.cursor().min;
            let mut bottom = top.y;
            for (j, (label, value)) in pair.iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(top.x + j as f32 * (width + space::S16), top.y), Vec2::new(width, f32::INFINITY));
                let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
                cell.spacing_mut().item_spacing.y = 2.0;
                cell.add(egui::Label::new(CAPTION.text(*label)).truncate());
                cell.add(egui::Label::new(value.clone().font(FACT_VALUE.font())).wrap());
                bottom = bottom.max(cell.min_rect().bottom());
            }
            ui.advance_cursor_after_rect(Rect::from_min_max(top, Pos2::new(top.x + avail, bottom)));
        }
    });
}

/// Space between two blocks of a card (docs/DESIGN.md › Card: the canvas's cards space their blocks 18 apart).
pub const BLOCK: f32 = 18.0;

/// Moves down to where a card's next block starts: [`BLOCK`] below the last item, whatever the item spacing.
pub fn block_gap(ui: &mut Ui) {
    let top = ui.cursor().top();
    ui.add_space(BLOCK - ui.spacing().item_spacing.y);
    crate::layout_dump::mark(ui, "block_gap", Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top()));
}

/// A hairline across the room at the cursor (`CARD_HI`, as between [`kv_list`] rows), taking no room itself.
pub fn hairline(ui: &mut Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, pal::CARD_HI));
}

/// The line between two blocks of a card, as the canvas draws it under the Commander's balance and the Ship's figures:
/// [`BLOCK`] below the last item, a [`hairline`], and 16 before the next block.
pub fn divider(ui: &mut Ui) {
    block_gap(ui);
    hairline(ui);
    ui.add_space(space::S16);
}

/// One key and its value on a line as tall as its text: the key 13 pt `DIM` at the left (cut short if it must be), the
/// value at the right as given. A [`meter`]'s head, a total under a chart; for a list of them with hairlines between,
/// [`kv_list`].
pub fn kv_line(ui: &mut Ui, key: &str, value: impl Into<RichText>) {
    let value = value.into();
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(value);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(role::SECONDARY.text(key)).truncate());
                });
            });
        });
    });
}

/// A [`meter`]'s amount: 13 pt Medium with tabular figures.
const METER_VALUE: Role = FACT_VALUE.tabular();

/// A meter as the canvas draws one (the Dashboard's fuel, hull and cargo): what it measures and its amount on one line
/// ([`kv_line`], the amount 13 pt Medium), the 6-pt [`bar`] 7 under it. [`neutral`] while all is well; past a
/// threshold the page passes `alarm`, the colour that says so (`pal::BAD`, `pal::WARN`), and words the amount to say
/// why ("Low · 3.1 / 16 t"); a `BAD` alarm writes the amount in `BAD_TEXT`. The canvas stacks meters 14 apart: set
/// `item_spacing.y` to 14 around a stack.
pub fn meter(ui: &mut Ui, label: &str, value: &str, frac: f32, alarm: Option<Color32>) {
    let (fill, ink) = match alarm {
        Some(c) if c == pal::BAD => (pal::BAD, pal::BAD_TEXT),
        Some(c) => (c, c),
        None => (pal::GOOD, pal::TEXT),
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 7.0;
        kv_line(ui, label, METER_VALUE.with_color(ink).text(value));
        bar(ui, frac, fill, 6.0, None);
    });
}

/// A note inside a card on a `FIELD` well (docs/DESIGN.md: a callout; the canvas's Current system): `tone`'s icon in its
/// colour, `lead` in `TEXT` SemiBold and `detail` in `DIM` as one paragraph, and a [`link`] under it when `link_text`
/// isn't empty. True when the link is clicked. For what a card's figures mean here; news about the whole page is a
/// [`banner`].
pub fn callout(ui: &mut Ui, tone: Tone, lead: &str, detail: &str, link_text: &str) -> bool {
    use egui_phosphor::regular as icon;
    let (glyph, ink) = match tone {
        Tone::Info => (icon::INFO, pal::BLUE),
        Tone::Warn => (icon::WARNING, pal::WARN),
        Tone::Danger => (icon::WARNING_CIRCLE, pal::BAD),
    };
    // 13 pt, a line of 19.
    let para = |r: Role| egui::TextFormat { line_height: Some(r.line + 1.0), ..r.format() };
    let mut job = egui::text::LayoutJob::default();
    job.append(lead, 0.0, para(role::SECONDARY.semibold().with_color(pal::TEXT)));
    if !detail.is_empty() {
        job.append(" ", 0.0, para(role::SECONDARY));
        job.append(detail, 0.0, para(role::SECONDARY));
    }
    let mut clicked = false;
    let shown = Frame::new().fill(pal::FIELD).corner_radius(corner::CALLOUT).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, role::SECONDARY.line + 1.0), Sense::hover());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(18.0), ink);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.add(egui::Label::new(job).wrap());
                if !link_text.is_empty() {
                    clicked = link(ui, link_text).clicked();
                }
            });
        });
    });
    crate::layout_dump::frame(ui, "callout", shown.response.rect, shown.response.rect - Margin::same(14));
    clicked
}

/// A well of monospaced text inside a card, as the Logbook shows an event's JSON: `FIELD` with corners of 8 and 12
/// inside. Text in it is `role::MONO`, and so are the fields it holds (a pasted theme, a matrix's numbers): a text field
/// or number without a box of its own (give a `TextEdit` `.frame(Frame::NONE)`), one step lighter while hovered.
pub fn mono_well<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(pal::FIELD)
        .corner_radius(corner::CONTROL)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let s = ui.style_mut();
            s.override_font_id = Some(role::MONO.font());
            s.visuals.extreme_bg_color = Color32::TRANSPARENT;
            let w = &mut s.visuals.widgets;
            for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                v.bg_stroke = Stroke::NONE;
                v.expansion = 0.0;
                v.corner_radius = corner::CHIP;
                v.fg_stroke.color = pal::TEXT;
            }
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.hovered.weak_bg_fill = pal::CARD;
            w.active.weak_bg_fill = pal::CARD_HI;
            add(ui)
        })
        .inner
}

/// A row of an activity feed (docs/DESIGN.md: feed rows; the Dashboard's Activity): the time in mono `DIM`, the event's
/// icon on a 30-pt [`icon_tile`], what happened with the system it names after it in SemiBold with its copy button, and
/// a detail at the right in `DIM`. At least 52 pt high with a hairline on top, one step lighter while hovered; the text
/// wraps and the row grows with it. Build it, then [`FeedRow::show`].
pub struct FeedRow<'a> {
    time: &'a str,
    time_tip: &'a str,
    icon: &'a str,
    ink: Color32,
    text: &'a str,
    system: Option<&'a str>,
    meta: &'a str,
}

impl<'a> FeedRow<'a> {
    /// `time` as the feed writes it ("14:33"), the event's `icon`, and what happened.
    pub fn new(time: &'a str, icon: &'a str, text: &'a str) -> Self {
        FeedRow { time, time_tip: "", icon, ink: pal::TEXT, text, system: None, meta: "" }
    }

    /// What a hover over the time says: the whole date and time.
    pub fn time_tip(self, tip: &'a str) -> Self {
        FeedRow { time_tip: tip, ..self }
    }

    /// The icon in a colour that means something (`pal::BAD_TEXT` for a ship lost); `TEXT` otherwise.
    pub fn ink(self, ink: Color32) -> Self {
        FeedRow { ink, ..self }
    }

    /// The system the event names, after the text in SemiBold with its copy button.
    pub fn system(self, system: &'a str) -> Self {
        FeedRow { system: Some(system), ..self }
    }

    /// A detail at the right in `DIM` (a distance, an amount, a callsign); cut short past a third of the row.
    pub fn meta(self, meta: &'a str) -> Self {
        FeedRow { meta, ..self }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        const ROW: f32 = 52.0;
        const TIME_W: f32 = 44.0;
        const TILE: f32 = 30.0;
        const GAP: f32 = 14.0;
        const COPY: f32 = 24.0;
        // The hover fill and the hairline reach this far past the row, into the card's padding.
        const BLEED: f32 = 10.0;
        let avail = ui.available_width();
        let p = ui.painter().clone();
        let time = p.layout_no_wrap(self.time.to_owned(), role::MONO.font(), pal::DIM);
        let meta = (!self.meta.is_empty()).then(|| truncated(&p, self.meta, role::SECONDARY.tabular().font(), pal::DIM, avail * 0.35));
        let lead = TIME_W + GAP + TILE + GAP;
        let middle = (avail - lead - meta.as_ref().map_or(0.0, |m| m.size().x + GAP)).max(80.0);
        let text = p.layout(self.text.to_owned(), role::BODY.font(), pal::TEXT, middle);
        let name = self.system.map(|s| p.layout_no_wrap(s.to_owned(), role::BODY.semibold().font(), pal::TEXT));
        // Where the system's name goes: after the text's last line when it fits there, else on a line of its own.
        let (name_at, block_h) = match &name {
            None => (Vec2::ZERO, text.size().y),
            Some(n) => {
                let need = n.size().x + 2.0 + COPY;
                match text.rows.last().map(|r| r.rect()).filter(|_| !self.text.is_empty()) {
                    Some(last) if last.right() + space::S8 + need <= middle => (Vec2::new(last.right() + space::S8, last.top()), text.size().y.max(last.top() + n.size().y)),
                    Some(_) => (Vec2::new(0.0, text.size().y + 2.0), text.size().y + 2.0 + n.size().y),
                    None => (Vec2::ZERO, n.size().y),
                }
            }
        };
        let height = ROW.max(block_h + 2.0 * space::S12);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail, height), Sense::hover());
        let fill = rect.expand2(Vec2::new(BLEED, 0.0));
        let mid = rect.center().y;
        if ui.is_rect_visible(fill) {
            if ui.rect_contains_pointer(fill) {
                p.rect_filled(fill, corner::CONTROL, lerp_color(pal::CARD, pal::CARD_HI, 0.5));
            }
            p.hline(fill.x_range(), rect.top() + 0.5, Stroke::new(1.0, pal::CARD_HI));
            p.galley(Pos2::new(rect.left(), mid - time.size().y / 2.0), time, pal::DIM);
            paint_tile(&p, Rect::from_min_size(Pos2::new(rect.left() + TIME_W + GAP, mid - TILE / 2.0), Vec2::splat(TILE)), self.icon, self.ink);
            if let Some(m) = meta {
                p.galley(Pos2::new(rect.right() - m.size().x, mid - m.size().y / 2.0), m, pal::DIM);
            }
        }
        let origin = Pos2::new(rect.left() + lead, mid - block_h / 2.0);
        p.galley(origin, text, pal::TEXT);
        if let (Some(n), Some(system)) = (name, self.system) {
            let at = origin + name_at;
            let button = Rect::from_center_size(Pos2::new(at.x + n.size().x + 2.0 + COPY / 2.0, at.y + n.size().y / 2.0), Vec2::splat(COPY));
            p.galley(at, n, pal::TEXT);
            // Always added, seen or not, so the widgets after it keep their ids as the feed scrolls.
            copy_at(ui, button, system, 14.0);
        }
        if !self.time_tip.is_empty() {
            let at = Rect::from_min_size(Pos2::new(rect.left(), rect.top()), Vec2::new(TIME_W, height));
            ui.interact(at, resp.id.with("time"), Sense::hover()).on_hover_text(self.time_tip);
        }
        resp
    }
}

/// An icon-only copy button filling `rect`, inside a row already laid out: unlike a scope, it leaves the cursor where it
/// is (a scope would move it back up to the button).
fn copy_at(ui: &mut Ui, rect: Rect, text: &str, glyph_size: f32) -> Response {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    copy_sized(&mut child, text, true, None, rect.width(), glyph_size)
}

/// `text` on one line, cut short with "…" past `width`.
fn truncated(p: &egui::Painter, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}

/// The filters of a view, in one card above everything they scope (docs/DESIGN.md › Page anatomy 3; `Market.dc.html`):
/// each control under its label, in one row that wraps, 28 apart across and 16 down. Add them through the [`Filters`];
/// under the card, say what the view shows with [`results_line`].
pub fn filter_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Filters) -> R) -> R {
    let id = ui.id().with(("filters", ui.next_auto_id()));
    let shown = card_frame()
        .inner_margin(Margin::symmetric(space::S20 as i8, space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            let right = ui.max_rect().right();
            // Rows start one control high and grow to their tallest field (as `horizontal_wrapped` does).
            let first_row = Vec2::new(width, ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(first_row, Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(28.0, space::S16);
                let mut filters = Filters { ui, id, width, any: false, row_top: f32::NAN, label_right: f32::NEG_INFINITY };
                let r = add(&mut filters);
                let (row_top, label_right) = (filters.row_top, filters.label_right);
                // The last row's free end, measured now: after its last control (the cursor sits one spacing past it)
                // to the card's inner edge, as tall as the row; and its labels' line, from its last label on.
                let free = Rect::from_min_max(Pos2::new(ui.cursor().min.x - ui.spacing().item_spacing.x, ui.cursor().min.y), Pos2::new(right, ui.min_rect().bottom()));
                let label_h = ui.ctx().fonts_mut(|f| f.row_height(&role::LABEL.font()));
                // A row of actions alone has the whole line.
                let labels = if row_top.is_nan() {
                    Rect::NOTHING
                } else {
                    Rect::from_min_max(Pos2::new(label_right.max(ui.max_rect().left()).min(right), row_top), Pos2::new(right, row_top + label_h))
                };
                (r, free, labels)
            })
            .inner
        });
    let (r, free, labels) = shown.inner;
    crate::layout_dump::frame(ui, "filters", shown.response.rect, shown.response.rect - Margin::symmetric(space::S20 as i8, space::S16 as i8));
    let slot = CardSlot { free, labels, card_bottom: shown.response.rect.bottom(), pass: ui.ctx().cumulative_pass_nr(), layer: ui.layer_id() };
    ui.data_mut(|d| d.insert_temp(card_slot_id(), slot));
    r
}

/// The free end of the last [`filter_card`]'s last row, for a closed [`results_note`] right under it in the same pass to
/// put its info icon and count in (Station's slim row does the same), so the note's row goes altogether.
#[derive(Clone, Copy)]
struct CardSlot {
    /// After the last row's last control, level with the controls.
    free: Rect,
    /// The last row's labels' line, after its last label: where the icon and the count go when the controls fill their
    /// line (labels are short, so it nearly always has room).
    labels: Rect,
    card_bottom: f32,
    pass: u64,
    layer: egui::LayerId,
}

fn card_slot_id() -> egui::Id {
    egui::Id::new("filter-card-slot")
}

/// The most room between a filter card and the results line under it for that line to count as the card's: the spacing
/// a page puts there (12 to 16, with the item spacing), not a banner or anything else.
const SLOT_REACH: f32 = 40.0;
/// Room kept between the last control and the icon, and the extra a closed note needs before it moves into the card
/// (and keeps once there), so a window resized across the edge doesn't send the count back and forth.
const SLOT_GAP: f32 = space::S24;
const SLOT_HYSTERESIS: f32 = space::S16;

/// Builder for [`filter_card`].
pub struct Filters<'a> {
    pub ui: &'a mut Ui,
    id: egui::Id,
    /// The card's inner width: what a control may take.
    width: f32,
    /// A control is on the row already.
    any: bool,
    /// The current row's top, and where its labels end (the rightmost), for [`CardSlot::labels`].
    row_top: f32,
    label_right: f32,
}

impl Filters<'_> {
    /// One control under its label (`role::LABEL`); `tip`, over the label, says what it does and its limits (empty for
    /// none). A control that won't fit on the row moves to the next one whole.
    pub fn field<R>(&mut self, label: &str, tip: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
        self.place(label, |ui| {
            let r = ui.add(egui::Label::new(role::LABEL.text(label)).selectable(false));
            if !tip.is_empty() {
                r.on_hover_text(tip);
            }
        }, control)
    }

    /// The view's action at the end of the row ("Search", "Search again"): no label, level with the controls.
    pub fn action<R>(&mut self, control: impl FnOnce(&mut Ui) -> R) -> R {
        self.place("\u{1}action", |ui| {
            let label = ui.ctx().fonts_mut(|f| f.row_height(&role::LABEL.font()));
            ui.add_space(label + ui.spacing().item_spacing.y);
        }, control)
    }

    fn place<R>(&mut self, key: &str, head: impl FnOnce(&mut Ui), control: impl FnOnce(&mut Ui) -> R) -> R {
        let labelled = !key.starts_with('\u{1}');
        let key = self.id.with(key);
        let ui = &mut *self.ui;
        // The control's width from the frame before: a wrapping row places a child where the last one ended.
        let width: Option<f32> = ui.data(|d| d.get_temp(key));
        if self.any && width.is_some_and(|w| w > ui.available_size_before_wrap().x) {
            ui.end_row();
        }
        // Laid out with the card's whole width, so a control takes its own size, not what's left of the row.
        let room = Rect::from_min_size(ui.cursor().min, Vec2::new(self.width, f32::INFINITY));
        let r = ui.scope_builder(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            head(ui);
            // The label's right end; an action has none, so the line over it stays free.
            let label_right = if labelled { ui.min_rect().right() } else { f32::NEG_INFINITY };
            (control(ui), label_right)
        });
        let (inner, label_right) = r.inner;
        let top = r.response.rect.top();
        if (top - self.row_top).abs() > 0.5 || self.row_top.is_nan() {
            (self.row_top, self.label_right) = (top, label_right);
        } else {
            self.label_right = self.label_right.max(label_right);
        }
        let w = r.response.rect.width();
        if width.is_none_or(|old| (old - w).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(key, w));
            ui.ctx().request_repaint();
        }
        self.any = true;
        inner
    }
}

/// A control under its label (`role::LABEL`, 8 above it), for a form outside a [`filter_card`] (which lines its
/// controls up this way itself, and wraps them).
pub fn labelled<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        ui.add(egui::Label::new(role::LABEL.text(label)).selectable(false));
        add(ui)
    })
    .inner
}

/// Under a [`filter_card`]: a fact about this result in a `DIM` sentence at the left (wrapping, 820 wide at most: "Of
/// the 2,000 nearest, out to 162 ly"; "The first 100 are listed") with a small close mark after its last word, and how
/// many results it found and how fast at the right ([`results_count`]: "12 results in 160.3 ms"; empty for none).
/// Closed, it goes as a [`results_note`] does: the fact into the info icon's tooltip, the icon and the count into the
/// card. `key` names it for good ("bgs.counting"); Hide explanations starts it closed. A line the commander must read
/// before acting is a [`results_line_open`].
pub fn results_line(ui: &mut Ui, key: &str, fact: &str, count: &str) {
    results_row(ui, Some(key), "", fact, count, None);
}

/// [`results_line`] with no close mark, for the rare line that says what to do or answers a click ("Nothing ticked"):
/// it keeps its row.
pub fn results_line_open(ui: &mut Ui, fact: &str, count: &str) {
    results_row(ui, None, "", fact, count, None);
}

/// Under a [`filter_card`]: what the view shows or how to read it (`note`, an explanation), then a fact about this
/// result (`fact`, may be empty) on a line of its own, a small close mark after the last word, and the count at the
/// right as [`results_line`]. The mark closes both: a [`note_icon`] whose tooltip holds the note and then the fact, and
/// whose click brings them back, sits just left of the count, and both move into the right end of the filter card's
/// last row right above (measured in the same frame), so the row goes. Only with no room in that row, or no card right
/// above, does a row of the icon and the count stay. `key` names it for good ("market.find"), so it stays closed
/// across starts; Settings › Display › Hide explanations starts every one closed.
pub fn results_note(ui: &mut Ui, key: &str, note: &str, fact: &str, count: &str) {
    results_row(ui, Some(key), note, fact, count, None);
}

/// [`results_note`] held open or closed (the UI kit), whatever the commander closed.
pub fn results_note_as(ui: &mut Ui, key: &str, note: &str, fact: &str, count: &str, closed: bool) {
    results_row(ui, Some(key), note, fact, count, Some(closed));
}

/// The longest a results line's sentence runs before it wraps, for reading.
const NOTE_MAX_W: f32 = 820.0;
/// The info icon of a closed note: its box.
const NOTE_ICON: Vec2 = Vec2::new(18.0, 20.0);

fn results_row(ui: &mut Ui, key: Option<&str>, note: &str, fact: &str, count: &str, force: Option<bool>) {
    use egui_phosphor::regular as icon;
    // Nothing to close without a sentence (an export not made yet): the count alone, as a line.
    let key = key.filter(|_| !note.trim().is_empty() || !fact.trim().is_empty());
    if note.is_empty() && fact.is_empty() && count.is_empty() {
        return;
    }
    let closed = key.is_some_and(|k| force.unwrap_or_else(|| crate::texts::is_closed(ui.ctx(), k, crate::texts::Kind::Explanation)));
    let t = match key {
        Some(k) => ease(ui, egui::Id::new(("results-note", k)), !closed, force.is_some()),
        None => 1.0,
    };
    let w = ui.available_width();
    let para = |r: Role| egui::TextFormat { line_height: Some(r.line), ..r.format() };
    let body = para(role::BODY.with_color(pal::DIM));
    let wrapped = |job: egui::text::LayoutJob, width: f32| {
        let mut job = job;
        job.wrap.max_width = width.max(40.0);
        ui.painter().layout_job(job)
    };
    let count_g = (!count.is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::default();
        job.append(count, 0.0, role::SECONDARY.tabular().format());
        ui.painter().layout_job(job)
    });
    let count_w = count_g.as_ref().map_or(0.0, |g| g.size().x);
    let count_h = count_g.as_ref().map_or(0.0, |g| g.size().y);
    let beside = if count_w > 0.0 { count_w + space::S24 } else { 0.0 };
    // Open: the note, then a fact on a line of its own, with the close mark after the last word (drawn on its own, so it
    // can light up): it closes all of it.
    let mark = icon::X;
    let mark_font = FontId::proportional(13.0);
    let mut job = egui::text::LayoutJob::default();
    let mut mark_at = None;
    let note = note.trim_end();
    let fact = fact.trim_end();
    if !note.is_empty() {
        job.append(note, 0.0, body.clone());
    }
    if !fact.is_empty() {
        if !note.is_empty() {
            job.append("\n", 0.0, body.clone());
        }
        job.append(fact, 0.0, body.clone());
    }
    if key.is_some() {
        mark_at = Some(job.text.chars().count() + 1);
        // A no-break space: the mark wraps with the last word, never alone onto a line of its own.
        job.append("\u{a0}", 0.0, body.clone());
        job.append(mark, 0.0, egui::TextFormat { font_id: mark_font.clone(), color: Color32::TRANSPARENT, line_height: Some(role::BODY.line), valign: Align::Center, ..Default::default() });
    }
    let open_g = wrapped(job, (w - beside).min(NOTE_MAX_W));
    let open_h = open_g.size().y.max(count_h);
    // Closed: the icon and the count go into the filter card above, if its last row has room, and the row goes.
    let slot = key.and_then(|k| card_slot(ui, k, count_w));
    let (rect, count_at) = match slot {
        Some(s) => {
            // From the open row down to nothing, the spacing after it and the page's gap above it included, so what's
            // under it moves up smoothly and ends where the gap above the row started: closed, the row takes no room and
            // no gap, and the card above keeps only the page's one gap ([`page_gap`]) under it.
            let spacing = ui.spacing().item_spacing.y;
            let above = ui.data(|d| d.get_temp::<CardSlot>(card_slot_id())).map_or(0.0, |c| (ui.cursor().min.y - c.card_bottom - spacing).max(0.0));
            let room = ((open_h + spacing + above) * t).round() - spacing - above;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, room.max(0.0)), Sense::hover());
            if room < 0.0 {
                ui.add_space(room);
            }
            (rect, Some(s))
        }
        None => {
            // No room in a card right above: a row of the icon and the count alone.
            let closed_h = count_h.max(if key.is_some() { NOTE_ICON.y } else { 0.0 });
            let h = egui::lerp(closed_h..=open_h, t).round();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            if t < 1.0 && let Some(k) = key {
                let mut p = ui.painter_at(rect);
                p.multiply_opacity(1.0 - t);
                let line = if count_h > 0.0 { count_h } else { NOTE_ICON.y };
                let at = Rect::from_min_size(Pos2::new(rect.right() - count_w, rect.top()), Vec2::new(count_w, line));
                closed_icon(ui, &p, at, k, note, fact, t, force);
            }
            (rect, None)
        }
    };
    if rect.height() > 0.0 {
        crate::layout_dump::mark(ui, "results", rect);
    }
    // The count: at the open row's right, or fading over to the card while the note closes into it.
    if let Some(g) = count_g.clone() {
        let mut p = ui.painter().clone();
        if slot.is_some() {
            p.multiply_opacity(t);
        }
        p.galley(Pos2::new(rect.right() - count_w, rect.top()), g, pal::DIM);
    }
    if let (Some(s), Some(k)) = (count_at, key)
        && t < 1.0
    {
        let mut p = ui.painter().clone();
        p.multiply_opacity(1.0 - t);
        let at = Rect::from_min_size(Pos2::new(s.right() - count_w, s.center().y - count_h.max(NOTE_ICON.y) / 2.0), Vec2::new(count_w, count_h.max(NOTE_ICON.y)));
        if let Some(g) = count_g {
            p.galley(Pos2::new(at.left(), at.center().y - count_h / 2.0), g, pal::DIM);
        }
        closed_icon(ui, &p, at, k, note, fact, t, force);
    }
    if t > 0.0 && rect.height() > 0.0 {
        let mut p = ui.painter_at(rect);
        p.multiply_opacity(t);
        let at = rect.min;
        if let (Some(k), Some(i)) = (key, mark_at) {
            // The mark's place in the sentence, wherever it wrapped to.
            let c = open_g.pos_from_cursor(egui::text::CCursor { prefer_next_row: true, ..egui::text::CCursor::new(i) });
            let mark_w = close_mark_width(ui);
            let glyph = Rect::from_min_size(at + c.min.to_vec2(), Vec2::new(mark_w, c.height()));
            let tip = "Hide this text and give its row to the list. The info icon left by the count shows it in its tooltip, and a click on it brings it back; Settings › Display can hide them all.";
            if close_mark(ui, &p, glyph, egui::Id::new(("results-note-close", k)), t, "Hide this text", tip) && force.is_none() {
                crate::texts::set_closed(ui.ctx(), k, true);
            }
        }
        p.galley(at, open_g, pal::DIM);
    }
}

/// The small X that closes a text for good, a [`results_note`]'s or a legend's: 13 pt in `DIM`, lit with a chip under
/// the pointer, centred in `glyph` (as wide as [`close_mark_width`], a line tall) and painted with `p` (faded as the
/// text is). Clickable once the text is all the way open (`t` 1). `what` names it for screen readers, `tip` says what
/// closing does and how it comes back. True when clicked.
pub fn close_mark(ui: &Ui, p: &egui::Painter, glyph: Rect, id: egui::Id, t: f32, what: &str, tip: &str) -> bool {
    let target = glyph.expand2(Vec2::new(5.0, 2.0));
    let resp = ui.interact(target, id, if t >= 1.0 { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, what));
    let ink = if resp.hovered() { pal::TEXT } else { pal::DIM };
    if resp.hovered() {
        p.rect_filled(target, corner::CHIP, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    p.text(glyph.center(), Align2::CENTER_CENTER, egui_phosphor::regular::X, FontId::proportional(13.0), ink);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked()
}

/// [`close_mark`]'s glyph width.
pub fn close_mark_width(ui: &Ui) -> f32 {
    ui.painter().layout_no_wrap(egui_phosphor::regular::X.to_owned(), FontId::proportional(13.0), pal::DIM).size().x
}

/// How far open the closable text `key` is (an [`texts::Kind::Explanation`](crate::texts::Kind), so Hide explanations
/// closes it too), 0 closed to 1 open, easing as a note does; for a closable text a page draws itself (Market's
/// freshness legend). Asks for frames only while it moves.
pub fn closable(ui: &Ui, key: &str) -> f32 {
    let open = !crate::texts::is_closed(ui.ctx(), key, crate::texts::Kind::Explanation);
    ease(ui, egui::Id::new(("closable", key)), open, false)
}

/// The info icon of a closed note, just left of the count's box `count` (at its right end without a count), level with
/// it, its tooltip the note and then the fact; clickable once the note is all the way closed.
#[allow(clippy::too_many_arguments)]
fn closed_icon(ui: &Ui, p: &egui::Painter, count: Rect, key: &str, note: &str, fact: &str, t: f32, force: Option<bool>) {
    let right = if count.width() > 0.0 { count.left() - space::S8 } else { count.right() };
    let icon_rect = Rect::from_min_size(Pos2::new(right - NOTE_ICON.x, count.center().y - NOTE_ICON.y / 2.0), NOTE_ICON);
    let resp = note_icon_at(ui, p, icon_rect, egui::Id::new(("results-note-open", key)), note, fact, t <= 0.0);
    if resp.clicked() && force.is_none() {
        crate::texts::set_closed(ui.ctx(), key, false);
    }
}

/// Where a closed note's icon and count go in the [`filter_card`] right above it: the right end of its last row, level
/// with its controls, when the card was drawn this pass in this layer, the note's row comes right under it, and the row
/// has room for them past its last control. Once there they stay while they fit; they move in only with
/// [`SLOT_HYSTERESIS`] to spare, so a window resized across the edge doesn't move them back and forth.
fn card_slot(ui: &Ui, key: &str, count_w: f32) -> Option<Rect> {
    // Where it sat last frame: 0 under the card, 1 level with the last row's controls, 2 on that row's labels' line.
    let id = egui::Id::new(("results-note-in-card", key));
    let was = ui.data(|d| d.get_temp::<u8>(id)).unwrap_or(0);
    let need = NOTE_ICON.x + if count_w > 0.0 { space::S8 + count_w } else { 0.0 };
    let here = ui.cursor().min.y;
    // Any card right above counts, as wide as its own column or narrower than the row: its last row is measured, not
    // assumed. A place is kept while it fits and taken only with SLOT_HYSTERESIS to spare.
    let s = ui.data(|d| d.get_temp::<CardSlot>(card_slot_id())).filter(|s| {
        s.pass == ui.ctx().cumulative_pass_nr() && s.layer == ui.layer_id() && here >= s.card_bottom - 0.5 && here - s.card_bottom <= SLOT_REACH
    });
    let fits = |room: Rect, place: u8| room.is_positive() && room.width() - SLOT_GAP >= need + if was == place { 0.0 } else { SLOT_HYSTERESIS };
    let place = match s {
        Some(s) if fits(s.free, 1) => 1,
        Some(s) if fits(s.labels, 2) => 2,
        _ => 0,
    };
    if place != was {
        ui.data_mut(|d| d.insert_temp(id, place));
    }
    let s = s?;
    match place {
        1 => Some(Rect::from_min_max(Pos2::new(s.free.right() - need, s.free.bottom() - FIELD_H), s.free.max)),
        2 => Some(Rect::from_min_max(Pos2::new(s.labels.right() - need, s.labels.top()), s.labels.max)),
        _ => None,
    }
}

/// A closed explanation's info icon, as a [`results_note`] leaves it: `DIM`, `TEXT` when hovered, the explanation in its
/// tooltip, and a click on it opening the note `key` again. Takes [`NOTE_ICON`]'s room; another layout (a compact row)
/// draws exactly this.
pub fn note_icon(ui: &mut Ui, key: &str, note: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(NOTE_ICON, Sense::hover());
    let p = ui.painter().clone();
    let resp = note_icon_at(ui, &p, rect, egui::Id::new(("results-note-open", key)), note, "", true);
    if resp.clicked() {
        crate::texts::set_closed(ui.ctx(), key, false);
    }
    resp
}

fn note_icon_at(ui: &Ui, p: &egui::Painter, rect: Rect, id: egui::Id, note: &str, fact: &str, active: bool) -> Response {
    let resp = ui.interact(rect.expand(3.0), id, if active { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Show the explanation"));
    let ink = if resp.hovered() { pal::TEXT } else { pal::DIM };
    p.text(rect.center(), Align2::CENTER_CENTER, egui_phosphor::regular::INFO, FontId::proportional(16.0), ink);
    if !active {
        return resp;
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
        ui.set_max_width(380.0);
        for text in [note, fact].into_iter().filter(|t| !t.trim().is_empty()) {
            ui.add(egui::Label::new(role::BODY.paragraph(text)).wrap());
        }
        ui.add(egui::Label::new(CAPTION.text("Click to show it here again.")));
    })
}

/// "1 result", "12 results", "1,204 results", with the time it took when there's one: "12 results in 160.3 ms".
pub fn results_count(n: usize, took: Option<std::time::Duration>) -> String {
    let count = if n == 1 { "1 result".to_string() } else { format!("{} results", nexus_data::names::group_digits(n as i64)) };
    match took {
        Some(t) => format!("{count} in {:.1} ms", t.as_secs_f64() * 1000.0),
        None => count,
    }
}

/// A [`filter_card`]'s action as an icon (`Market.dc.html`'s Search again, for a search that runs by itself as the
/// filters change and only needs a way to run again): a `CARD_HI` square as tall as a [`segmented`] control, the icon
/// in `TEXT`, what it does in its tooltip. Put it in [`Filters::action`].
pub fn icon_action(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    const SIDE: f32 = 32.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SIDE), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
    if ui.is_rect_visible(rect) {
        let fill = if resp.is_pointer_button_down_on() {
            pal::CONTROL
        } else if resp.hovered() {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            pal::CARD_HI
        };
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(9), fill);
        p.text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), pal::TEXT);
        if resp.has_focus() {
            p.rect_stroke(rect.expand(2.0), CornerRadius::same(11), Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

/// A table's name in Medium (`Market.dc.html`'s station names are weight 550, Medium).
const NAME_TEXT: Role = Role { weight: Weight::Medium, ..role::BODY };
/// A carrier's callsign as a table's name: 13 pt mono.
const NAME_MONO: Role = Role { size: 13.0, line: 18.0, ..role::MONO };

/// A table's name cell on two lines (docs/DESIGN.md › Table; `Market.dc.html`'s Station): a 28-pt [`icon_tile`], the
/// name in Medium with a tag chip after it if there's one, and its system under it in 12 pt `DIM` with a small copy
/// button. Give its row at least 58 pt. Build it, then [`NameCell::show`].
pub struct NameCell<'a> {
    icon: &'a str,
    name: &'a str,
    mono: bool,
    tag: Option<(&'a str, Color32)>,
    system: Option<&'a str>,
    plain: bool,
}

impl<'a> NameCell<'a> {
    pub fn new(icon: &'a str, name: &'a str) -> Self {
        NameCell { icon, name, mono: false, tag: None, system: None, plain: false }
    }

    /// The name opens nothing (a planet in a list of places, an engineer's row whose click is the row's): no pointing
    /// hand and no underline on hover. It still says the whole name when it's cut short.
    pub fn plain(self) -> Self {
        NameCell { plain: true, ..self }
    }

    /// The name is an identifier (a carrier's callsign): 13 pt mono.
    pub fn mono(self) -> Self {
        NameCell { mono: true, ..self }
    }

    /// A tag after the name, tinted as [`badge`] tints ("Open" in `GOOD`, "Docking unknown" in `TEXT`).
    pub fn tag(self, text: &'a str, color: Color32) -> Self {
        NameCell { tag: Some((text, color)), ..self }
    }

    /// The system the name is in, under it, with a copy button.
    pub fn system(self, system: &'a str) -> Self {
        NameCell { system: Some(system), ..self }
    }

    /// Draws it. The response is the name's: it takes a click (open the station, say), underlined while hovered, unless
    /// it's [NameCell::plain], and says the whole name when it's cut short.
    pub fn show(self, ui: &mut Ui) -> Response {
        const TILE: f32 = 28.0;
        const COPY: f32 = 20.0;
        const TAG_PAD: Vec2 = Vec2::new(7.0, 2.0);
        let avail = ui.available_width();
        let left = TILE + 10.0;
        let p = ui.painter().clone();
        let font = if self.mono { NAME_MONO } else { NAME_TEXT }.font();
        let raw_tag_w = self.tag.map_or(0.0, |(t, c)| {
            let (_, ink) = badge_colours(c);
            p.layout_no_wrap(t.to_owned(), BADGE_FONT.font(), ink).size().x + 2.0 * TAG_PAD.x + space::S8
        });
        let min_name_w = (avail - left).min(if self.mono { 66.0 } else { 48.0 }).max(24.0);
        let name = truncated(&p, self.name, font, pal::TEXT, (avail - left - raw_tag_w).max(min_name_w));
        let tag = self.tag.and_then(|(t, c)| {
            let room = avail - left - name.size().x - space::S8 - 2.0 * TAG_PAD.x;
            (room >= 16.0).then(|| {
                let (fill, ink) = badge_colours(c);
                (truncated(&p, t, BADGE_FONT.font(), ink, room), fill, ink)
            })
        });
        let system = self.system.map(|s| truncated(&p, s, CAPTION.font(), pal::DIM, (avail - left - 2.0 - COPY).max(24.0)));
        let line2 = system.as_ref().map_or(0.0, |g| g.size().y);
        let block = name.size().y + line2;
        let id = ui.next_auto_id().with("name");
        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, TILE.max(block)), Sense::hover());
        let top = rect.center().y - block / 2.0;
        let name_rect = Rect::from_min_size(Pos2::new(rect.left() + left, top), name.size());
        let chip_rect = tag.as_ref().map(|(g, ..)| {
            Rect::from_min_size(Pos2::new(name_rect.right() + space::S8, name_rect.center().y - g.size().y / 2.0 - TAG_PAD.y), g.size() + 2.0 * TAG_PAD)
        });
        let mut resp = if self.plain { ui.interact(name_rect, id, Sense::hover()) } else { ui.interact(name_rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand) };
        let name_hovered = resp.hovered();
        if let Some(chip) = chip_rect {
            resp = resp.union(ui.interact(chip, id.with("tag"), Sense::hover()));
        }
        if ui.is_rect_visible(rect) {
            paint_tile(&p, Rect::from_center_size(Pos2::new(rect.left() + TILE / 2.0, rect.center().y), Vec2::splat(TILE)), self.icon, pal::TEXT);
            if name_hovered && !self.plain {
                p.hline(name_rect.x_range(), name_rect.bottom() - 1.5, Stroke::new(1.0, pal::TEXT));
            }
            if let (Some((g, fill, ink)), Some(chip)) = (tag, chip_rect) {
                p.rect_filled(chip, CornerRadius::same(5), fill);
                p.galley(chip.min + TAG_PAD, g, ink);
            }
        }
        let elided = name.elided;
        p.galley(name_rect.min, name, pal::TEXT);
        if let (Some(g), Some(s)) = (system, self.system) {
            let at = Pos2::new(rect.left() + left, name_rect.bottom());
            let button = Rect::from_center_size(Pos2::new(at.x + g.size().x + 2.0 + COPY / 2.0, at.y + g.size().y / 2.0), Vec2::splat(COPY));
            p.galley(at, g, pal::DIM);
            copy_at(ui, button, s, 12.0);
        }
        if elided { resp.on_hover_text(self.name) } else { resp }
    }
}

/// A small bar beside a ratio in a table cell (`38.5×`; docs/DESIGN.md › Table): 48 by 4 on a `CARD_HI` track, filled
/// to `frac` (0 to 1) in `color`, a data colour or [`neutral`]. The figure goes before it, and the cell is right-aligned
/// so the bars line up: `right(ui, |ui| { ratio_bar(ui, ..); ui.label(figure) })`. The bar only helps compare.
pub fn ratio_bar(ui: &mut Ui, frac: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(48.0, 4.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner::ROUND, pal::CARD_HI);
        let f = frac.clamp(0.0, 1.0);
        if f > 0.0 {
            let mut fill = rect;
            fill.set_width((rect.width() * f).max(4.0));
            p.rect_filled(fill, corner::ROUND, color);
        }
    }
    resp
}

/// A state in a table cell or a row: a 7-pt dot in the state's colour and the word that says it, 13 pt `DIM` ("Open",
/// "Next"). The word carries the meaning, the dot helps the eye; [`freshness`] is this for an age.
pub fn status_dot(ui: &mut Ui, dot: Color32, word: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let (r, _) = ui.allocate_exact_size(Vec2::new(7.0, role::SECONDARY.line), Sense::hover());
        ui.painter().circle_filled(r.center(), 3.5, dot);
        ui.label(role::SECONDARY.text(word))
    })
    .inner
}

// ---------------------------------------------------------------------------------------------
// The road: one thing on its way through stops (Community goals: out there, aboard, handed in, yours)

/// One stop of a [`road`]: its name ("Aboard"), what it is ("not counted yet") and how it stands.
#[derive(Clone, Copy, Debug)]
pub struct Stop<'a> {
    pub title: &'a str,
    pub caption: &'a str,
    /// Something waits here for the commander: the stop is drawn on `ACCENT_BG` with an accent rim, its dot filled
    /// orange. At most one stop of a road waits.
    pub waiting: bool,
    /// Something is at this stop (a dot filled `QUIET_MARK`; hollow when nothing is).
    pub holds: bool,
}

/// The stop on `ACCENT_BG` with its rim; the others on `FIELD`.
fn stop_frame(waiting: bool) -> Frame {
    let frame = Frame::new().corner_radius(corner::CALLOUT).inner_margin(Margin::same(space::S16 as i8));
    if waiting { frame.fill(pal::ACCENT_BG).stroke(Stroke::new(1.0, pal::ACCENT)) } else { frame.fill(pal::FIELD) }
}

/// A road: `stops` side by side in equal tiles as tall as the tallest (all in a row down to `min_width` each, then
/// two rows, then one under another), each headed by its dot, name and what it is, a hairline and an arrow to the next. `add` draws stop
/// `i`'s content; [`card_bottom`] puts a block at a tile's bottom. Inside a card.
pub fn road(ui: &mut Ui, stops: &[Stop<'_>], min_width: f32, mut add: impl FnMut(&mut Ui, usize)) {
    // All in a row, else half (two rows of two), else one under another: never three and one.
    let avail = ui.available_width();
    let n = stops.len().max(1);
    let fits = |cols: usize| (avail - GAP * (cols as f32 - 1.0)) / cols as f32 >= min_width;
    let cols = [n, n.div_ceil(2), 1].into_iter().find(|c| fits(*c)).unwrap_or(1);
    let width = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    let spans = (0..cols).map(|c| (c as f32 * (width + GAP), width)).collect();
    cards_in(ui, spans, |c| {
        for (i, s) in stops.iter().enumerate() {
            let last = i + 1 == stops.len();
            c.add(|ui| {
                framed(ui, stop_frame(s.waiting), |ui| {
                    stop_head(ui, s, !last);
                    ui.add_space(space::S12);
                    add(ui, i);
                });
            });
        }
    });
}

/// A stop's head: the dot, the name in `TEXT` SemiBold, what it is in `DIM`, then a hairline to an arrow when another
/// stop follows.
fn stop_head(ui: &mut Ui, s: &Stop<'_>, arrow: bool) {
    let r = role::SECONDARY;
    let h = r.line;
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    let c = Pos2::new(rect.left() + 4.5, rect.center().y);
    match (s.waiting, s.holds) {
        (true, _) => p.circle_filled(c, 4.5, pal::ACCENT),
        (false, true) => p.circle_filled(c, 4.5, pal::QUIET_MARK),
        (false, false) => p.circle_stroke(c, 4.0, Stroke::new(1.5, pal::QUIET_MARK)),
    };
    let mut x = rect.left() + 9.0 + space::S8;
    let title = p.layout_no_wrap(s.title.to_owned(), r.semibold().font(), pal::TEXT);
    let tw = title.size().x;
    p.galley(Pos2::new(x, rect.center().y - title.size().y / 2.0), title, pal::TEXT);
    x += tw + 6.0;
    let room = (rect.right() - x - if arrow { 40.0 } else { 0.0 }).max(0.0);
    let caption = truncated(p, s.caption, r.font(), pal::DIM, room);
    let cw = caption.size().x;
    p.galley(Pos2::new(x, rect.center().y - caption.size().y / 2.0), caption, pal::DIM);
    x += cw;
    if arrow {
        let ink = if s.waiting { pal::ACCENT } else { pal::QUIET_MARK };
        let end = rect.right() - 14.0;
        if end - x > 24.0 {
            p.hline((x + 10.0)..=(end - 4.0), rect.center().y, Stroke::new(1.0, if s.waiting { pal::ACCENT } else { pal::SEPARATOR }));
        }
        p.text(Pos2::new(rect.right(), rect.center().y), Align2::RIGHT_CENTER, egui_phosphor::regular::ARROW_RIGHT, FontId::proportional(14.0), ink);
    }
}

/// A call on a list of what could go wrong or what is coming (Community goals' pit wall): a 36-pt [`icon_tile`], a
/// title in `TEXT` SemiBold and a paragraph in `DIM` beside it. `ink` is `TEXT`, or `WARN` / `BAD` for a call that
/// needs the commander. Hairlines between calls are the caller's ([`hairline`]).
pub fn call(ui: &mut Ui, icon: &str, ink: Color32, title: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icon_tile(ui, icon, 36.0, ink);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(role::SECONDARY.semibold().with_color(pal::TEXT).paragraph(title)).wrap());
            if !text.is_empty() {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(text)).wrap());
            }
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Formatting

pub fn credits(v: i64) -> String {
    format!("{} Cr", nexus_data::names::group_digits(v))
}

pub fn short_credits(v: i64) -> String {
    format!("{} Cr", nexus_data::names::compact_credits(v))
}

/// An amount with its sign, "+245.4 M Cr" or "−786 k Cr" (a true minus), and "0 Cr" for none. Under 10,000 it keeps
/// every digit, grouped, as an exact amount reads ("−5,564 Cr").
pub fn signed_credits(v: i64) -> String {
    let size = |v: i64| if v < 10_000 { credits(v) } else { short_credits(v) };
    match v.signum() {
        1 => format!("+{}", size(v)),
        -1 => format!("\u{2212}{}", size(v.saturating_neg())),
        _ => short_credits(0),
    }
}

/// "3 m ago", "2 h ago" for a unix timestamp.
pub fn ago(ts: nexus_journal::Timestamp) -> String {
    if ts.is_zero() {
        return "never".into();
    }
    let s = (nexus_journal::Timestamp::now().0 - ts.0).max(0);
    match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86_399 => format!("{}h {}m ago", s / 3600, (s % 3600) / 60),
        _ => format!("{}d ago", s / 86_400),
    }
}

pub fn duration(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 3600 { format!("{}h {:02}m", s / 3600, (s % 3600) / 60) } else { format!("{}m {:02}s", s / 60, s % 60) }
}

// ---------------------------------------------------------------------------------------------
// The overlay's island

/// What the overlay's island is drawn with (overlay/draw.rs lays it out): its colours and type, text with tabular
/// figures, glyphs, a star, the radar dial and the ring of progress. Sizes are the island's points times `k`, the
/// overlay's own scale.
pub mod island {
    use crate::overlay::{Dial, DialKind, Glyph, StarTone, Style, Tint};
    use crate::theme::{bold, display, icon_fill, medium, pal};
    use egui::emath::Rot2;
    use egui::text::{LayoutJob, TextWrapping};
    use egui::{Align2, Color32, CornerRadius, FontId, Galley, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextFormat, Vec2};
    use std::sync::Arc;

    /// A tint's colour.
    pub fn tint(t: Tint) -> Color32 {
        match t {
            Tint::White => Color32::WHITE,
            Tint::Dim => pal::ISLAND_DIM,
            Tint::Mint => pal::MINT,
            Tint::Orange => pal::ACCENT,
            Tint::Blue => pal::BLUE,
            Tint::Cyan => pal::CYAN,
            Tint::Gold => pal::GOLD,
            Tint::Indigo => pal::INDIGO,
            Tint::Green => pal::GOOD,
            Tint::Yellow => pal::WARN,
            Tint::Red => pal::BAD,
        }
    }

    /// A style's font at scale `k`, never below `min` points (12; 14 in VR).
    pub fn font(style: Style, k: f32, min: f32) -> FontId {
        let (size, face): (f32, fn(f32) -> FontId) = match style {
            Style::Caption => (13.0, medium),
            Style::Label => (13.0, display),
            Style::Value => (15.0, display),
            Style::Title => (17.0, display),
            Style::Figure => (20.0, bold),
            Style::Hero => (34.0, bold),
        };
        face(size.max(min) * k)
    }

    /// One line of text, cut short with "…" past `max_width`. With `tabular`, every digit takes the width of the
    /// widest (tabular figures), so a value that changes doesn't make what's beside it jump.
    pub fn text(p: &Painter, text: &str, font: FontId, color: Color32, tabular: bool, max_width: f32) -> Arc<Galley> {
        let mut job = LayoutJob { wrap: TextWrapping::truncate_at_width(max_width), ..Default::default() };
        let format = TextFormat::simple(font.clone(), color);
        if tabular && text.contains(|c: char| c.is_ascii_digit()) {
            let advance = |d: char| p.layout_no_wrap(d.to_string(), font.clone(), color).size().x;
            let cell = ('0'..='9').map(advance).fold(0.0, f32::max);
            // Each digit is centred in its cell: half the slack before it, half before whatever follows.
            let (mut start, mut pending) = (0, 0.0);
            for (i, c) in text.char_indices().filter(|(_, c)| c.is_ascii_digit()) {
                if start < i {
                    job.append(&text[start..i], pending, format.clone());
                    pending = 0.0;
                }
                let pad = ((cell - advance(c)) / 2.0).max(0.0);
                job.append(&text[i..i + 1], pending + pad, format.clone());
                pending = pad;
                start = i + 1;
            }
            if start < text.len() {
                job.append(&text[start..], pending, format);
            }
        } else {
            job.append(text, 0.0, format);
        }
        let g = p.layout_job(job);
        // Cut just after a space, the ellipsis would stand apart ("c9-4321 …"): cut before the space instead.
        if g.elided {
            let shown = g.rows.iter().map(|r| r.glyphs.len()).sum::<usize>().saturating_sub(1);
            let kept: String = text.chars().take(shown).collect();
            if kept.ends_with(char::is_whitespace) && !kept.trim_end().is_empty() {
                return self::text(p, &format!("{}…", kept.trim_end()), font, color, tabular, max_width);
            }
        }
        g
    }

    /// A glyph's width (and height) at scale `k`.
    pub fn glyph_width(g: &Glyph, k: f32) -> f32 {
        k * match g {
            Glyph::Icon { size, .. } | Glyph::Star { size, .. } | Glyph::Arrow { size, .. } => f32::from(*size),
            Glyph::Dot { .. } => 8.0,
        }
    }

    /// Paints a glyph centred on `c`.
    pub fn glyph(p: &Painter, g: &Glyph, c: Pos2, k: f32) {
        match g {
            Glyph::Icon { icon, tint: t, size } => {
                p.text(c, Align2::CENTER_CENTER, *icon, icon_fill(f32::from(*size) * k), tint(*t));
            }
            Glyph::Star { class, size } => star(p, c, f32::from(*size) * k / 2.0, class, k),
            Glyph::Arrow { turn, tint: t, size } => arrow(p, c, f32::from(*size) * k, f32::from(*turn), tint(*t), pal::ISLAND),
            Glyph::Dot { tint: t, hollow: true } => {
                p.circle_stroke(c, 3.25 * k, Stroke::new(1.5 * k, tint(*t)));
            }
            Glyph::Dot { tint: t, hollow: false } => {
                p.circle_filled(c, 4.0 * k, tint(*t));
            }
        }
    }

    /// A star's colours: lit, middle, rim, and its letter's.
    fn star_colours(t: StarTone) -> [Color32; 4] {
        let c = Color32::from_rgb;
        match t {
            StarTone::Blue => [c(225, 236, 255), c(150, 185, 255), c(70, 110, 220), c(8, 18, 48)],
            StarTone::White => [c(255, 255, 255), c(222, 230, 255), c(160, 175, 225), c(18, 24, 44)],
            StarTone::YellowWhite => [c(255, 252, 235), c(255, 240, 200), c(222, 200, 140), c(44, 34, 10)],
            StarTone::Yellow => [c(255, 246, 205), c(255, 220, 120), c(218, 165, 45), c(44, 28, 0)],
            StarTone::Orange => [c(255, 226, 184), c(255, 180, 90), c(217, 115, 28), c(42, 20, 0)],
            StarTone::Red => [c(255, 205, 175), c(255, 128, 88), c(196, 66, 38), c(44, 10, 0)],
            StarTone::Brown => [c(232, 176, 146), c(168, 102, 80), c(104, 58, 48), c(255, 238, 228)],
            StarTone::Neutron => [c(225, 252, 255), c(120, 220, 255), c(36, 146, 218), c(0, 24, 44)],
            StarTone::Dwarf => [c(248, 251, 255), c(206, 220, 255), c(146, 166, 220), c(14, 20, 40)],
            StarTone::Black => [c(96, 92, 120), c(44, 42, 58), c(14, 14, 22), c(240, 240, 245)],
        }
    }

    /// A star of radius `r`: a disc shaded in its colour as if lit from the upper left, a soft glow, its class letter.
    fn star(p: &Painter, c: Pos2, r: f32, class: &str, k: f32) {
        const N: u32 = 40;
        let [lit, mid, rim, ink] = star_colours(StarTone::of(class));
        let disc = Rect::from_center_size(c, Vec2::splat(2.0 * r));
        let round = CornerRadius::same(r.ceil().min(255.0) as u8);
        p.add(egui::Shadow { offset: [0, 0], blur: r.min(255.0) as u8, spread: 0, color: mid.gamma_multiply(0.45) }.as_shape(disc, round));
        let hot = c + Vec2::new(-0.32 * r, -0.4 * r);
        let mut mesh = Mesh::default();
        mesh.colored_vertex(hot, lit);
        for i in 0..N {
            let edge = c + Vec2::angled(i as f32 / N as f32 * std::f32::consts::TAU) * r;
            mesh.colored_vertex(hot + (edge - hot) * 0.5, mid);
            mesh.colored_vertex(edge, rim);
        }
        for i in 0..N {
            let (m0, e0, m1, e1) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * ((i + 1) % N), 2 + 2 * ((i + 1) % N));
            mesh.add_triangle(0, m0, m1);
            mesh.add_triangle(m0, e0, e1);
            mesh.add_triangle(m0, e1, m1);
        }
        p.add(Shape::mesh(mesh));
        // The mesh has no anti-aliasing: a hairline smooths its edge.
        p.circle_stroke(c, r, Stroke::new(k, rim));
        let letter: String = class.chars().next().map(|l| l.to_ascii_uppercase()).into_iter().collect();
        p.text(c, Align2::CENTER_CENTER, letter, bold((r * 0.9).max(12.0 * k)), ink);
    }

    /// The navigation arrow, `size` wide, pointing `turn` degrees clockwise from up, on `background`.
    pub fn arrow(p: &Painter, c: Pos2, size: f32, turn: f32, color: Color32, background: Color32) {
        let rot = Rot2::from_angle(turn.to_radians());
        // In a 24-point box: the tip, the wings and the notch between them.
        let at = |x: f32, y: f32| c + rot * (Vec2::new(x - 12.0, y - 12.0) * (size / 24.0));
        let (tip, right, notch, left) = (at(12.0, 2.8), at(18.6, 20.2), at(12.0, 16.6), at(5.4, 20.2));
        p.add(Shape::convex_polygon(vec![tip, right, left], color, Stroke::NONE));
        p.add(Shape::convex_polygon(vec![right, notch, left], background, Stroke::NONE));
    }

    /// The fuel gauge in `rect`: red under a quarter, yellow under half.
    pub fn fuel(p: &Painter, rect: Rect, pct: u8) {
        let round = CornerRadius::same((rect.height() / 2.0).ceil().min(255.0) as u8);
        p.rect_filled(rect, round, pal::ISLAND_TRACK);
        let col = match pct {
            0..25 => pal::BAD,
            25..50 => pal::WARN,
            _ => pal::CYAN,
        };
        p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width() * f32::from(pct.min(100)) / 100.0, rect.height())), round, col);
    }

    /// The radar dial of radius `r`: rings, a tick where north is, the marks, and you in the middle facing up.
    pub fn dial(p: &Painter, c: Pos2, r: f32, d: &Dial, k: f32) {
        p.circle_filled(c, r, pal::ISLAND_DIAL);
        let p = p.with_clip_rect(Rect::from_center_size(c, Vec2::splat(2.0 * r)));
        let n = f32::from(d.rings) + 1.0;
        for i in 1..=d.rings {
            p.circle_stroke(c, r * f32::from(i) / n, Stroke::new(k, pal::ISLAND_LINE));
        }
        let north = Rot2::from_angle(f32::from(d.north).to_radians());
        p.line_segment([c + north * Vec2::new(0.0, 2.0 * k - r), c + north * Vec2::new(0.0, 8.0 * k - r)], Stroke::new(2.0 * k, pal::ISLAND_DIM));
        let inner = r - 4.0 * k;
        for m in &d.marks {
            let at = c + Vec2::new(f32::from(m.x), -f32::from(m.y)) / 100.0 * inner;
            match m.kind {
                DialKind::Sample { range, close } => {
                    let col = if close { pal::BAD } else { pal::GOOD };
                    let rr = f32::from(range) / 100.0 * inner;
                    p.circle_filled(at, rr, col.gamma_multiply(0.16));
                    p.circle_stroke(at, rr, Stroke::new(k, col.gamma_multiply(0.75)));
                    p.circle_filled(at, 2.6 * k, col);
                }
                DialKind::Deposit { nearest, number } => {
                    let col = if nearest { pal::ACCENT } else { pal::ACCENT.gamma_multiply(0.65) };
                    let s = 4.2 * k;
                    p.add(Shape::convex_polygon(vec![at + Vec2::new(0.0, -s), at + Vec2::new(s, 0.0), at + Vec2::new(0.0, s), at + Vec2::new(-s, 0.0)], col, Stroke::NONE));
                    if let Some(n) = number {
                        p.text(at - Vec2::new(s + 2.0 * k, 0.0), Align2::RIGHT_CENTER, n.to_string(), bold(12.0 * k), col);
                    }
                }
                DialKind::Ship => {
                    p.circle_filled(at, 3.4 * k, pal::CYAN);
                }
                DialKind::Landing => {
                    p.circle_stroke(at, 2.9 * k, Stroke::new(1.4 * k, pal::ISLAND_DIM));
                }
            }
        }
        arrow(&p, c, 12.0 * k, 0.0, Color32::WHITE, pal::ISLAND_DIAL);
    }

    /// A ring of progress of radius `r`, `done` of `of`, with the count inside.
    pub fn ring(p: &Painter, c: Pos2, r: f32, done: u8, of: u8, k: f32) {
        let w = 3.2 * k;
        p.circle_stroke(c, r, Stroke::new(w, pal::ISLAND_TRACK));
        let f = f32::from(done.min(of)) / f32::from(of.max(1));
        if f > 0.0 {
            let n = (48.0 * f).ceil().max(2.0) as usize;
            let arc = (0..=n).map(|i| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * f * i as f32 / n as f32) * r).collect();
            p.add(Shape::line(arc, Stroke::new(w, pal::MINT)));
        }
        p.text(c, Align2::CENTER_CENTER, format!("{done}/{of}"), bold(12.0 * k), Color32::WHITE);
    }

    /// A small capsule whose left edge is at `left` (vertically centred there): mint, or dimmed and struck through
    /// once done. With `paint` false it's only measured. Returns its width.
    pub fn chip(p: &Painter, left: Pos2, text: &str, done: bool, k: f32, min: f32, paint: bool) -> f32 {
        let (fill, col) = if done { (Color32::from_rgb(20, 20, 20), pal::ISLAND_DIM) } else { (Color32::from_rgb(16, 34, 33), pal::MINT) };
        let mut format = TextFormat::simple(display(12.0_f32.max(min) * k), col);
        if done {
            format.strikethrough = Stroke::new(k, col);
        }
        let mut job = LayoutJob::default();
        job.append(text, 0.0, format);
        let g = p.layout_job(job);
        let size = g.size() + Vec2::new(18.0 * k, 6.0 * k);
        if paint {
            let rect = Rect::from_min_size(Pos2::new(left.x, left.y - size.y / 2.0), size);
            p.rect_filled(rect, CornerRadius::same((size.y / 2.0).ceil().min(255.0) as u8), fill);
            p.galley(rect.min + Vec2::new(9.0 * k, 3.0 * k), g, col);
        }
        size.x
    }

    /// A step of the surface compass's trip, `left` its left edge (vertically centred there): done ones dimmed with a
    /// tick, the one now white with black words, the ones to come on the track's grey. With `paint` false it's only
    /// measured. Returns its width.
    pub fn step_chip(p: &Painter, left: Pos2, text: &str, state: StepLook, k: f32, min: f32, paint: bool) -> f32 {
        let (fill, col) = match state {
            StepLook::Done => (Color32::from_rgb(20, 20, 20), pal::ISLAND_DIM),
            StepLook::Now => (Color32::WHITE, Color32::BLACK),
            StepLook::Later => (pal::ISLAND_TRACK, Color32::WHITE),
        };
        let font = display(13.0_f32.max(min) * k);
        let g = p.layout_no_wrap(text.to_owned(), font.clone(), col);
        let tick = if state == StepLook::Done { 14.0 * k } else { 0.0 };
        let size = Vec2::new(g.size().x + tick + 22.0 * k, g.size().y + 6.0 * k);
        if paint {
            let rect = Rect::from_min_size(Pos2::new(left.x, left.y - size.y / 2.0), size);
            p.rect_filled(rect, CornerRadius::same((size.y / 2.0).ceil().min(255.0) as u8), fill);
            if state == StepLook::Done {
                let c = Pos2::new(rect.left() + 11.0 * k + 4.0 * k, rect.center().y);
                p.add(Shape::line(vec![c + Vec2::new(-4.0, 0.5) * k, c + Vec2::new(-1.2, 3.2) * k, c + Vec2::new(4.0, -3.0) * k], Stroke::new(1.5 * k, col)));
            }
            p.galley(Pos2::new(rect.left() + 11.0 * k + tick, rect.center().y - g.size().y / 2.0), g, col);
        }
        size.x
    }

    /// A countdown in a disc of radius `r`: the seconds left in the middle, an orange arc for what's left of `of`.
    pub fn countdown(p: &Painter, c: Pos2, r: f32, secs: u16, of: u16, k: f32) {
        let w = 3.4 * k;
        let ring = r - 4.0 * k;
        p.circle_stroke(c, ring, Stroke::new(w, pal::ISLAND_TRACK));
        let f = (f32::from(secs.min(of)) / f32::from(of.max(1))).clamp(0.0, 1.0);
        if f > 0.0 {
            let n = (48.0 * f).ceil().max(2.0) as usize;
            let arc = (0..=n).map(|i| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * f * i as f32 / n as f32) * ring).collect();
            p.add(Shape::line(arc, Stroke::new(w, pal::ACCENT)));
        }
        p.text(c, Align2::CENTER_CENTER, secs.to_string(), bold(15.0 * k), Color32::WHITE);
    }

    /// A step's look in the row of steps.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum StepLook {
        Done,
        Now,
        Later,
    }

    /// The island's black shape with its hairline; over the game, a soft shadow under it.
    pub fn shape(p: &Painter, rect: Rect, radius: f32, shadow: bool, k: f32) {
        let round = CornerRadius::same(radius.ceil().clamp(0.0, 255.0) as u8);
        if shadow {
            p.add(egui::Shadow { offset: [0, (6.0 * k).min(127.0) as i8], blur: (14.0 * k).min(255.0) as u8, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(rect, round));
        }
        p.rect_filled(rect, round, pal::ISLAND);
        p.rect_stroke(rect, round, Stroke::new(0.5 * k, pal::ISLAND_HAIR), egui::StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Audit 2026-12-09: VR's panel read "c9-4321 …", the ellipsis apart from the word it cuts. At no width does a cut
    /// leave a space before it.
    #[test]
    fn an_island_text_cut_short_never_ends_in_a_space_and_ellipsis() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let p = ui.painter();
            let font = egui::FontId::proportional(14.0);
            let mut cut = 0;
            for w in 20..400 {
                let g = island::text(p, "Eol Prou PC-K c9-4321 Sector Far Away", font.clone(), Color32::WHITE, false, w as f32);
                let shown: String = g.rows.iter().flat_map(|r| r.glyphs.iter().map(|gl| gl.chr)).collect();
                assert!(!shown.contains(" …"), "{w}: {shown}");
                cut += usize::from(g.elided);
            }
            assert!(cut > 100, "most widths cut it short");
        });
        out.textures_delta.clear();
    }

    /// How tall a page is that holds a table of rows of their own heights and 1,000 points under it, scrolled down by
    /// `offset`, after a few frames.
    fn page_height(offset: f32) -> f32 {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut height = 0.0;
        for _ in 0..4 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
            let mut frame = ctx.run_ui(input, |ui| {
                let out = egui::ScrollArea::vertical().vertical_scroll_offset(offset).show(ui, |ui| {
                    table(ui, "rows", |t| {
                        t.vscroll(false).column(egui_extras::Column::remainder()).body(|body| {
                            body.heterogeneous_rows([40.0, 60.0, 80.0, 50.0].into_iter(), |mut row| {
                                row.col(|ui| {
                                    ui.label("row");
                                });
                            });
                        });
                    });
                    ui.add_space(1000.0);
                });
                height = out.content_size.y;
            });
            // Nothing is painted here: the font atlas egui would upload is dropped.
            frame.textures_delta.clear();
        }
        height
    }

    /// The rows a list shows: those that reach into the view, from where the first starts; nothing past the end.
    #[test]
    fn virtual_list_shows_only_the_rows_in_view() {
        let h = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(rows_in_view(&h, 0.0, 25.0), (0..2, 0.0));
        assert_eq!(rows_in_view(&h, 10.0, 30.0), (1..2, 10.0), "a row that ends where the view starts isn't drawn");
        assert_eq!(rows_in_view(&h, 15.0, 61.0), (1..4, 10.0));
        assert_eq!(rows_in_view(&h, 60.0, 500.0), (3..4, 60.0));
        assert_eq!(rows_in_view(&h, 200.0, 300.0), (4..4, 100.0), "scrolled past the end: nothing");
        assert_eq!(rows_in_view(&[], 0.0, 100.0), (0..0, 0.0));
    }

    /// A list of 1,000 rows of two heights in a box 300 tall: each frame draws a screenful from the top, in order, not
    /// the thousand; the rows drawn are measured, so the next frame places them by their real heights.
    #[test]
    fn virtual_list_draws_a_screenful() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let items: Vec<usize> = (0..1000).collect();
        let tall = |i: usize| if i.is_multiple_of(3) { 70.0 } else { 40.0 };
        let mut drawn = Vec::new();
        for _ in 0..3 {
            drawn.clear();
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 800.0))), ..Default::default() };
            let mut frame = ctx.run_ui(input, |ui| {
                capped_virtual_list(ui, "test-list", 300.0, &items, |i| *i as u64, |_| 40.0, |ui, i, _| {
                    drawn.push(i);
                    ui.allocate_exact_size(egui::vec2(100.0, tall(i)), Sense::hover());
                });
            });
            frame.textures_delta.clear();
        }
        // 300 points of rows 70, 40, 40, 70, ... tall: rows 0 to 5 fill it (the 6th ends at 300).
        assert!(drawn.len() == 6 || drawn.len() == 7, "a screenful, not the list: {drawn:?}");
        for (n, i) in drawn.iter().enumerate() {
            assert_eq!(*i, n, "from the top, in order: {drawn:?}");
        }
    }

    /// One frame of a page 400 wide holding a results note: the room the row took (its top, its height), at `time`
    /// seconds with `events`.
    fn note_frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>, count: &str) -> (egui::Pos2, f32) {
        const LONG: &str = "A sentence long enough to wrap onto more than one line at 400 points wide, so the open row is taller than the count's one line.";
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), time: Some(time), events, ..Default::default() };
        let mut room = (egui::Pos2::ZERO, 0.0);
        let mut frame = ctx.run_ui(input, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let top = ui.cursor().min.y;
            results_note(ui, "test.note", LONG, "", count);
            room = (egui::pos2(ui.min_rect().right(), top), ui.cursor().min.y - top);
        });
        frame.textures_delta.clear();
        room
    }

    #[test]
    fn a_closed_note_takes_one_line_and_its_icon_opens_it() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::texts::install(&ctx, crate::texts::TextPrefs::default());
        let (_, open) = note_frame(&ctx, 0.0, vec![], "12 results");
        assert!(open > 2.0 * role::BODY.line - 1.0, "open: {open}");
        // Closed: it eases to the count's one line, then stays still.
        crate::texts::set_closed(&ctx, "test.note", true);
        let mut h = open;
        for i in 1..=6 {
            h = note_frame(&ctx, f64::from(i) * 0.05, vec![], "12 results").1;
        }
        assert!(h <= role::BODY.line.max(NOTE_ICON.y) + 0.5, "closed: {h}");
        // Hide explanations: closed from the first frame, with no count the icon's line alone.
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::texts::install(&ctx, crate::texts::TextPrefs { hide_explanations: true, ..Default::default() });
        let (top_right, h) = note_frame(&ctx, 0.0, vec![], "");
        assert!((h - NOTE_ICON.y).abs() < 0.5, "hidden: {h}");
        // A click on the icon (at the row's right end) opens it again, and that's a change to save.
        let at = top_right + egui::vec2(-NOTE_ICON.x / 2.0, NOTE_ICON.y / 2.0);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let mut seen = 0;
        crate::texts::changed(&ctx, &mut seen);
        note_frame(&ctx, 0.1, vec![egui::Event::PointerMoved(at)], "");
        note_frame(&ctx, 0.2, vec![press(true)], "");
        note_frame(&ctx, 0.3, vec![press(false)], "");
        assert!(!crate::texts::is_closed(&ctx, "test.note", crate::texts::Kind::Explanation));
        assert_eq!(crate::texts::changed(&ctx, &mut seen).and_then(|t| t.closed.get("test.note").copied()), Some(false));
    }

    /// Audit, 2026-12-09: 400 nines typed into a limit field read as infinity, shown as "inf" and stuck there. A number
    /// too long for a float is no change.
    #[test]
    fn a_number_too_long_for_a_float_is_no_change() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let value = std::cell::Cell::new(50.0);
        let id = std::cell::Cell::new(egui::Id::NULL);
        let frame = |ctx: &egui::Context, time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 200.0))), time: Some(time), events, ..Default::default() };
            let out = ctx.run_ui(input, |ui| {
                let mut v = value.get();
                id.set(limit_field(ui, &mut v, 1_000.0, Steps::By(10.0), 0, " ly").id);
                value.set(v);
            });
            out.drop_without_applying_deltas();
        };
        frame(&ctx, 0.0, Vec::new());
        // A click on the value types a new one.
        click(&ctx, id.get(), 0.1, frame);
        let enter = |pressed| egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
        frame(&ctx, 0.2, vec![egui::Event::Text("9".repeat(400))]);
        frame(&ctx, 0.3, vec![enter(true), enter(false)]);
        frame(&ctx, 0.4, Vec::new());
        assert_eq!(value.get(), 50.0);
        // A number that fits is taken, as before.
        click(&ctx, id.get(), 0.5, frame);
        frame(&ctx, 0.6, vec![egui::Event::Text("120".into())]);
        frame(&ctx, 0.7, vec![enter(true), enter(false)]);
        frame(&ctx, 0.8, Vec::new());
        assert_eq!(value.get(), 120.0, "the field took typing at all");
    }

    /// A press and release of the primary button at the centre of the widget `id` drew last frame, as three frames of
    /// `draw` (move, press, release), from `time` on.
    fn click(ctx: &egui::Context, id: egui::Id, time: f64, mut draw: impl FnMut(&egui::Context, f64, Vec<egui::Event>)) {
        let at = ctx.read_response(id).expect("the widget was drawn").rect.center();
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        draw(ctx, time, vec![egui::Event::PointerMoved(at)]);
        draw(ctx, time + 0.016, vec![press(true)]);
        draw(ctx, time + 0.032, vec![press(false)]);
    }

    /// One frame of a page `width` wide: a filter card with one control `control` wide, the page's gap under it a closed
    /// note (with `fact`) and its count, then a line, as the pages lay them out. Returns whether the note's icon sat in
    /// the card (the note then took no room and gave back the gap above it), where the line under the note started, and
    /// where the note started.
    fn slot_frame(ctx: &egui::Context, time: f64, width: f32, control: f32, fact: &str) -> (bool, f32, f32) {
        slot_frame_with(ctx, time, width, control, "Commodity", None, "Markets selling Gold within 100 ly, cheapest first.", fact)
    }

    /// [`slot_frame`] with the control's `label`, the card `card_w` wide (the row's width for `None`) and any note
    /// (empty: a [`results_line`]).
    #[allow(clippy::too_many_arguments)]
    fn slot_frame_with(ctx: &egui::Context, time: f64, width: f32, control: f32, label: &str, card_w: Option<f32>, note: &str, fact: &str) -> (bool, f32, f32) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0))), time: Some(time), ..Default::default() };
        let (mut under, mut bare, mut card_end) = (0.0, 0.0, 0.0);
        let mut out = ctx.run_ui(input, |ui| {
            let card = |ui: &mut Ui| {
                filter_card(ui, |f| {
                    f.field(label, "", |ui| ui.add_sized([control, FIELD_H], egui::Label::new("Gold")));
                });
            };
            match card_w {
                Some(w) => {
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), Layout::top_down(Align::Min), card);
                }
                None => card(ui),
            }
            card_end = ui.cursor().min.y;
            page_gap(ui);
            bare = ui.cursor().min.y;
            if note.is_empty() {
                results_line(ui, "test.slot", fact, "28 results in 1.1 ms");
            } else {
                results_note(ui, "test.slot", note, fact, "28 results in 1.1 ms");
            }
            under = ui.cursor().min.y;
            ui.label("under");
        });
        out.textures_delta.clear();
        // In the card when the note left no row and no gap: what follows is the page's one gap under the card (read from
        // this frame's layout: a widget's response is the pass before).
        ((under - card_end).abs() < 0.5, under, bare)
    }

    fn closed_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::texts::install(&ctx, crate::texts::TextPrefs { hide_explanations: true, ..Default::default() });
        ctx
    }

    #[test]
    fn a_closed_note_moves_into_the_card_and_its_row_goes() {
        let ctx = closed_ctx();
        let mut last = (false, 0.0, 0.0);
        for i in 0..4 {
            last = slot_frame(&ctx, f64::from(i) * 0.016, 900.0, 200.0, "");
        }
        // No row and no gap left: what follows the page's gap stands where it would with no note at all.
        let (in_card, under, bare) = last;
        assert!(in_card, "the note left a row or a gap: under {under}, the note started at {bare}");
        let bottom = bare - GAP;
        let icon = ctx.read_response(egui::Id::new(("results-note-open", "test.slot"))).expect("the icon").rect;
        assert!(icon.bottom() < bottom - space::S16 && icon.center().y > bottom - space::S16 - FIELD_H, "the icon in the card's last row: {icon:?}, card bottom {bottom}");
        // Controls filling their line: the icon and the count go up to the labels' line, past the last label.
        let ctx = closed_ctx();
        for i in 0..4 {
            last = slot_frame(&ctx, f64::from(i) * 0.016, 900.0, 820.0, "");
        }
        assert!(last.0, "the labels' line had room: {last:?}");
        let icon = ctx.read_response(egui::Id::new(("results-note-open", "test.slot"))).expect("the icon").rect;
        let bottom = last.2 - GAP;
        assert!(icon.center().y < bottom - space::S16 - FIELD_H, "on the labels' line, above the controls: {icon:?}, card bottom {bottom}");
        // Both lines full (a label as long as the control): the closed row of its own, as before.
        let ctx = closed_ctx();
        let long = "Commodity, station, system, carrier or anything else you could want to look up anywhere in the whole galaxy today ".repeat(3);
        for i in 0..4 {
            last = slot_frame_with(&ctx, f64::from(i) * 0.016, 900.0, 820.0, &long, None, "Markets selling Gold.", "");
        }
        assert!(!last.0, "no room in the card");
        assert!(last.1 > last.2 + NOTE_ICON.y - 0.5);
        // One mark closes a note and its fact together: no row either.
        let ctx = closed_ctx();
        for i in 0..4 {
            last = slot_frame(&ctx, f64::from(i) * 0.016, 900.0, 200.0, "The best 200 are listed.");
        }
        assert!(last.0, "a note with a fact left a row: {last:?}");
        // A line that is only a fact closes the same way.
        let ctx = closed_ctx();
        for i in 0..4 {
            last = slot_frame_with(&ctx, f64::from(i) * 0.016, 900.0, 200.0, "Commodity", None, "", "The latest 22 lines, back to 26 Oct 2026.");
        }
        assert!(last.0, "a closed fact line left a row: {last:?}");
        // A card narrower than the row (in a column of its own): its last row is measured, and the row goes too.
        let ctx = closed_ctx();
        for i in 0..4 {
            last = slot_frame_with(&ctx, f64::from(i) * 0.016, 1300.0, 200.0, "Commodity", Some(750.0), "Markets buying Tritium within 50 ly.", "");
        }
        assert!(last.0, "a narrower card left a row: {last:?}");
    }

    #[test]
    fn an_action_at_the_rows_end_leaves_the_labels_line_free() {
        // Find commodity's case: a field, then Back to the default filters (an action, no label) near the card's right
        // end, filling the controls' line. The line over the action is free, so the row still goes.
        let ctx = closed_ctx();
        let mut row = (false, 0.0, 0.0);
        for i in 0..4 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 400.0))), time: Some(f64::from(i) * 0.016), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                filter_card(ui, |f| {
                    f.field("Commodity", "", |ui| ui.add_sized([700.0, FIELD_H], egui::Label::new("Gold")));
                    f.action(|ui| ui.add_sized([120.0, FIELD_H], egui::Button::new("Reset")));
                });
                let card_end = ui.cursor().min.y;
                page_gap(ui);
                results_note(ui, "test.action", "Markets selling Gold.", "", "28 results in 1.1 ms");
                row = ((ui.cursor().min.y - card_end).abs() < 0.5, ui.cursor().min.y, card_end);
            });
            out.textures_delta.clear();
        }
        assert!(row.0, "the row stayed: {row:?}");
    }

    #[test]
    fn a_line_without_a_key_keeps_its_row_and_has_no_mark() {
        let ctx = closed_ctx();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 300.0))), ..Default::default() };
        let mut h = 0.0;
        let mut out = ctx.run_ui(input, |ui| {
            let top = ui.cursor().min.y;
            results_line_open(ui, "Nothing ticked to buy: tick what you need on the shopping list.", "");
            h = ui.cursor().min.y - top;
        });
        out.textures_delta.clear();
        assert!(h >= role::BODY.line - 0.5, "kept: {h}");
        assert!(ctx.read_response(egui::Id::new(("results-note-close", ""))).is_none());
    }

    #[test]
    fn a_resized_window_moves_the_count_once_and_never_back() {
        // Widened a point a frame from where the card has no room to where it has plenty, then narrowed back: the icon
        // changes place at most once each way, and at a still width it never moves.
        // Where it sits: 0 its own row, 1 level with the controls, 2 on the labels' line. A long label keeps the labels'
        // line short of room below about 600, so all three places come up.
        let ctx = closed_ctx();
        let label = "Commodity, station or system name";
        let place = |ctx: &egui::Context, time: f64, w: f32| -> u8 {
            let (in_card, ..) = slot_frame_with(ctx, time, w, 200.0, label, None, "Markets selling Gold.", "");
            let p = ctx.data(|d| d.get_temp::<u8>(egui::Id::new(("results-note-in-card", "test.slot")))).unwrap_or(0);
            assert_eq!(in_card, p != 0, "a row only when it's in neither line, at {w}");
            p
        };
        let mut time = 0.0;
        let mut places = Vec::new();
        for w in (300..=800).chain((300..=800).rev()) {
            time += 0.016;
            places.push(place(&ctx, time, w as f32));
        }
        let changes = places.windows(2).filter(|p| p[0] != p[1]).count();
        let seen: std::collections::BTreeSet<u8> = places.iter().copied().collect();
        assert!(seen.len() >= 2, "it went somewhere: {seen:?}");
        // Each edge crossed once each way: at most two places up and two back.
        assert!((2..=4).contains(&changes), "{changes} moves: {places:?}");
        assert_eq!(places[0], places[places.len() - 1]);
        for w in (300..=800).step_by(10) {
            let first = place(&ctx, time, w as f32);
            for _ in 0..5 {
                time += 0.016;
                assert_eq!(place(&ctx, time, w as f32), first, "moved at a still {w}");
            }
        }
    }

    #[test]
    fn the_x_after_a_note_closes_it() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::texts::install(&ctx, crate::texts::TextPrefs::default());
        note_frame(&ctx, 0.0, vec![], "12 results");
        click(&ctx, egui::Id::new(("results-note-close", "test.note")), 0.1, |ctx, t, e| {
            note_frame(ctx, t, e, "12 results");
        });
        assert!(crate::texts::is_closed(&ctx, "test.note", crate::texts::Kind::Explanation));
    }

    #[test]
    fn a_closed_banner_goes_smoothly_with_its_gap() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::texts::install(&ctx, crate::texts::TextPrefs::default());
        // Where the line under the banner starts, each frame.
        let frame = |ctx: &egui::Context, time: f64, events: Vec<egui::Event>| -> f32 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))), time: Some(time), events, ..Default::default() };
            let mut under = 0.0;
            let mut out = ctx.run_ui(input, |ui| {
                info_banner(ui, "test.banner", "Something worth reading once.", "It says more after its title, enough for a line or two.", space::S16);
                under = ui.cursor().min.y;
                ui.label("under");
            });
            out.textures_delta.clear();
            under
        };
        let open = frame(&ctx, 0.0, vec![]);
        frame(&ctx, 0.016, vec![]);
        click(&ctx, egui::Id::new(("banner-close", "test.banner")), 0.05, |ctx, t, e| {
            frame(ctx, t, e);
        });
        assert!(crate::texts::is_closed(&ctx, "test.banner", crate::texts::Kind::Banner));
        // Step through the ease: always up, never by more than a third of the way in one frame, ending where a page
        // without the banner starts.
        let mut last = open;
        let mut time = 0.1;
        for _ in 0..30 {
            time += 0.016;
            let y = frame(&ctx, time, vec![]);
            assert!(y <= last + 0.5, "moved down: {last} to {y}");
            assert!(last - y <= (open - 0.0) / 3.0, "jumped {last} to {y}");
            last = y;
        }
        let bare = egui::Context::default();
        crate::theme::install(&bare);
        let mut start = 0.0;
        let mut out = bare.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))), ..Default::default() }, |ui| {
            start = ui.cursor().min.y;
        });
        out.textures_delta.clear();
        assert!((last - start).abs() < 0.5, "closed: {last}, a page without it: {start}");
    }

    #[test]
    fn a_table_scrolled_out_of_view_above_keeps_its_height() {
        // Engineering › Synthesis: once all of a table's rows were above the view, egui_extras gave them no room, the
        // page got shorter and everything under the table jumped up.
        let top = page_height(0.0);
        assert!((page_height(150.0) - top).abs() < 0.5);
        assert!((page_height(600.0) - top).abs() < 0.5, "{} vs {top}", page_height(600.0));
    }

    #[test]
    fn a_heading_sorts_reverses_and_lets_go() {
        // Amounts start with the biggest; a second click reverses; a third gives the usual order back.
        let s = TableSort::default().clicked(2, true);
        assert_eq!(s, TableSort { column: Some(2), descending: true });
        let s = s.clicked(2, true);
        assert_eq!(s, TableSort { column: Some(2), descending: false });
        assert_eq!(s.clicked(2, true), TableSort::default());
        // Another column starts over.
        assert_eq!(s.clicked(0, false), TableSort { column: Some(0), descending: false });
    }

    #[test]
    fn numbers_step_through_round_values() {
        // By a fixed amount: to the next multiple, whatever was typed in between.
        assert_eq!(Steps::By(1.0).step(19.6, true, 10.0, 100.0), 20.0);
        assert_eq!(Steps::By(1.0).step(19.6, false, 10.0, 100.0), 19.0);
        assert_eq!(Steps::By(1.0).step(20.0, true, 10.0, 100.0), 21.0);
        assert_eq!(Steps::By(1.0).step(20.0, false, 10.0, 100.0), 19.0);
        assert_eq!(Steps::By(5.0).step(98.0, true, 1.0, 100.0), 100.0, "never past the end");
        // Through a ladder: to the next rung, the ends of the range past the last one.
        let ladder = [25.0, 50.0, 100.0, 250.0];
        assert_eq!(Steps::Through(&ladder).step(50.0, true, 1.0, 1000.0), 100.0);
        assert_eq!(Steps::Through(&ladder).step(60.0, false, 1.0, 1000.0), 50.0);
        assert_eq!(Steps::Through(&ladder).step(250.0, true, 1.0, 1000.0), 1000.0);
        assert_eq!(Steps::Through(&ladder).step(25.0, false, 1.0, 1000.0), 1.0);
    }

    /// A list's highlight passes over its headings, round the list either way, and opens on the entry the field holds
    /// or else on the first one that can be picked.
    #[test]
    fn list_headings_are_passed_over() {
        let item = |t: &str| ListRow::Item(Suggestion { text: t.into(), detail: String::new(), starred: false });
        let rows = vec![ListRow::Heading("Recent".into()), item("Gold"), ListRow::Heading("Metals".into()), item("Silver"), item("Gold")];
        assert_eq!(first_entry(&rows), 1);
        assert_eq!(current_entry(&rows, "Silver"), 3);
        assert_eq!(current_entry(&rows, "Gold"), 1, "the first of two");
        assert_eq!(current_entry(&rows, "typed"), 1, "not in the list: the first entry");
        assert_eq!(step_entry(&rows, 1, true), 3, "down, over the heading");
        assert_eq!(step_entry(&rows, 4, true), 1, "round to the top, over the first heading");
        assert_eq!(step_entry(&rows, 1, false), 4, "up, round to the bottom");
        assert_eq!(step_entry(&rows, 3, false), 1, "up, over the heading");
        assert_eq!(step_entry(&[ListRow::Heading("Only".into())], 0, true), 0, "nothing to pick: it stays");
        assert_eq!(first_entry(&[]), 0);
    }

    #[test]
    fn numbers_are_written_grouped_and_read_back() {
        assert_eq!(grouped(50_000.0, 0), "50,000");
        assert_eq!(grouped(1_234_567.891, 2), "1,234,567.89");
        assert_eq!(grouped(19.6, 1), "19.6");
        assert_eq!(grouped(999.0, 0), "999");
        assert_eq!(grouped(-1500.0, 0), "-1,500");
        assert_eq!(grouped(-0.01, 0), "0", "no minus on a zero");
        for (typed, value) in [("50,000", 50_000.0), ("50 000 ls", 50_000.0), ("19.6 ly", 19.6), ("−3", -3.0), (" 1.25M Cr", 1.25), ("19,6", 19.6), ("0,5 M Cr", 0.5), ("1,250", 1_250.0), ("1,234,567.5", 1_234_567.5)] {
            assert_eq!(parse_number(typed), Some(value), "{typed}");
        }
        assert_eq!(parse_number("ly"), None);
    }

    #[test]
    fn typed_figures_count_thousands_millions_and_billions() {
        for (typed, unit, value) in [
            ("50k", " Cr", 50_000.0),
            ("50 K", " Cr", 50_000.0),
            ("1.25M", " Cr", 1_250_000.0),
            ("1,5 M Cr", " Cr", 1_500_000.0),
            ("2b", " Cr", 2e9),
            ("-3k", "", -3_000.0),
            ("1.25M", " M Cr", 1.25),
            ("500k", " M Cr", 0.5),
            ("0,5 M Cr", " M Cr", 0.5),
            ("50,000", " Cr", 50_000.0),
            ("50 000 ls", " ls", 50_000.0),
            ("19,6 ly", " ly", 19.6),
            ("48 h", " h", 48.0),
            ("5 min", " min", 5.0),
            ("12 t", " t", 12.0),
        ] {
            assert_eq!(parse_typed(typed, unit), Some(value), "{typed} in a field of{unit}");
        }
        assert_eq!(parse_typed("k", " Cr"), None, "no figure");
    }

    #[test]
    fn rows_come_in_the_chosen_order() {
        let rows = [("b", Some(3.0)), ("A", None), ("c", Some(1.0))];
        let cmp = |a: &(&str, Option<f64>), b: &(&str, Option<f64>), c: u8| if c == 0 { cmp_text(a.0, b.0) } else { cmp_opt(a.1, b.1) };
        assert_eq!(TableSort::default().order(&rows, cmp), vec![0, 1, 2], "unsorted: as they came");
        assert_eq!(TableSort { column: Some(0), descending: false }.order(&rows, cmp), vec![1, 0, 2], "text ignores case");
        assert_eq!(TableSort { column: Some(1), descending: false }.order(&rows, cmp), vec![2, 0, 1], "unknown last");
        assert_eq!(TableSort { column: Some(1), descending: true }.order(&rows, cmp), vec![1, 0, 2]);
    }
}
