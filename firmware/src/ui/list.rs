use super::font::{MonoFont, FONT_5X8, FONT_6X10};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::backdrop::draw_backdrop;
use super::{TextBuf, SCREEN_H, SCREEN_W};

const BG: Rgb565 = Rgb565::BLACK;
const FG: Rgb565 = Rgb565::WHITE;
// Black top bar with the screen's name on the left over a
// blue rule, solid blue selection, dim values and numbers, and a hint bar
// of keys at the bottom.
const SELECT_BG: Rgb565 = Rgb565::new(4, 36, 31);
const DIM: Rgb565 = Rgb565::new(13, 26, 13);
const HINT_BG: Rgb565 = Rgb565::new(2, 5, 3);

const ROW_HEIGHT: i32 = FONT_6X10.character_size.height as i32 + 4;
const TITLE_HEIGHT: i32 = ROW_HEIGHT;
const LIST_TOP: i32 = TITLE_HEIGHT;
const HINT_H: i32 = 11;
const VISIBLE_ROWS: usize = ((SCREEN_H - LIST_TOP - HINT_H) / ROW_HEIGHT) as usize;
const RIGHT_MARGIN: i32 = 4;

const ARROW_GAP: i32 = 6;

const TITLE_MAX: usize = 16;
const VALUE_MAX: usize = 18;

pub(crate) trait ListSource {
    fn row_count(&mut self) -> usize;
    fn label(&mut self, index: usize, w: &mut dyn crate::ui::Out);
    fn value(&mut self, _index: usize, _w: &mut dyn crate::ui::Out) -> bool {
        false
    }
    fn cursor(&mut self, _index: usize) -> Option<usize> {
        None
    }
    /// The row that is in use now: its name is drawn green.
    fn active(&mut self, _index: usize) -> bool {
        false
    }
    /// A line about the picked row for the bottom bar, in place of the key
    /// hints (the firmware's menus, a help box). Empty: hints.
    fn help(&mut self, _index: usize) -> &'static str {
        ""
    }
}

pub(crate) struct Cache {
    /// Row numbers: 0 none (apps' lists), 1 for 1-9, 0 (a digit picks the
    /// row), 2 for 1-16 (the app list: two digits open 10-16).
    pub numbered: u8,
    title: Option<TitleKey>,
    selected: Option<usize>,
    total: Option<usize>,
    scroll_top: Option<usize>,
    sel: Option<SelRender>,
}

#[derive(Clone, Copy, PartialEq)]
struct TitleKey {
    len: u8,
    buf: [u8; TITLE_MAX],
}

impl TitleKey {
    fn of(title: &str) -> Self {
        let b = title.as_bytes();
        let n = b.len().min(TITLE_MAX);
        let mut buf = [0u8; TITLE_MAX];
        buf[..n].copy_from_slice(&b[..n]);
        TitleKey { len: n as u8, buf }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct SelRender {
    show_arrows: bool,
    value: TextBuf<VALUE_MAX>,
    cursor: Option<usize>,
}

fn render_sel(
    source: &mut dyn ListSource,
    selected: usize,
    show_arrows: bool,
) -> SelRender {
    let mut value: TextBuf<VALUE_MAX> = TextBuf::new();
    let has_value = source.value(selected, &mut value);
    let cursor = if has_value {
        source.cursor(selected)
    } else {
        None
    };
    SelRender {
        show_arrows,
        value,
        cursor,
    }
}

impl Cache {
    pub fn new() -> Self {
        Cache {
            numbered: 0,
            title: None,
            selected: None,
            total: None,
            scroll_top: None,
            sel: None,
        }
    }

    fn matches_title(&self, title: &str) -> bool {
        match self.title {
            Some(k) => {
                let n = k.len as usize;
                title.len() == n && k.buf[..n] == title.as_bytes()[..n]
            }
            None => false,
        }
    }
}

pub(crate) fn draw_list<D>(
    lcd: &mut D,
    title: &str,
    source: &mut dyn ListSource,
    selected: usize,
    show_arrows: bool,
    cache: &mut Cache,
) where
    D: DrawTarget<Color = Rgb565>,
{
    let total = source.row_count();
    let top = scroll_top(total, selected);

    let title_changed = !cache.matches_title(title);
    let first = cache.selected.is_none() || title_changed;

    let mut drew = true;
    if first {
        draw_full(lcd, title, source, selected, show_arrows, total, top, cache.numbered);
    } else {
        let prev_selected = cache.selected.unwrap();
        let prev_top = cache.scroll_top.unwrap();
        let prev_total = cache.total.unwrap();

        if top != prev_top || total != prev_total {
            for slot in 0..VISIBLE_ROWS {
                draw_row(
                    lcd,
                    cache.numbered,
                    source,
                    top + slot,
                    selected,
                    show_arrows,
                    total,
                    slot,
                );
            }
        } else if selected != prev_selected {
            draw_row(
                lcd,
                cache.numbered,
                source,
                prev_selected,
                selected,
                show_arrows,
                total,
                slot_of(prev_selected, top),
            );
            draw_row(
                lcd,
                cache.numbered,
                source,
                selected,
                selected,
                show_arrows,
                total,
                slot_of(selected, top),
            );
        } else {
            drew = false;
            if cache.sel != Some(render_sel(source, selected, show_arrows)) {
                drew = true;
                draw_row(
                    lcd,
                    cache.numbered,
                    source,
                    selected,
                    selected,
                    show_arrows,
                    total,
                    slot_of(selected, top),
                );
            }
        }
    }

    if drew {
        draw_position(lcd, selected, top, total);
        draw_help(lcd, source, selected, total);
    }

    cache.title = Some(TitleKey::of(title));
    cache.selected = Some(selected);
    cache.total = Some(total);
    cache.scroll_top = Some(top);
    cache.sel = Some(render_sel(source, selected, show_arrows));
}

fn slot_of(index: usize, top: usize) -> usize {
    index - top
}

fn draw_full<D>(
    lcd: &mut D,
    title: &str,
    source: &mut dyn ListSource,
    selected: usize,
    show_arrows: bool,
    total: usize,
    top: usize,
    numbered: u8,
) where
    D: DrawTarget<Color = Rgb565>,
{
    draw_title(lcd, title);

    for slot in 0..VISIBLE_ROWS {
        draw_row(lcd, numbered, source, top + slot, selected, show_arrows, total, slot);
    }
    let bottom = LIST_TOP + VISIBLE_ROWS as i32 * ROW_HEIGHT;
    draw_backdrop(lcd, bottom, SCREEN_H - bottom);
    // Hint bar: keys white, what they do dim.
    hint(lcd, "^v      MENU    EXIT", "   Move      OK      Back");
}

/// A long list's place: "3/24" at the title's right and a
/// thin scroll bar down the right edge, its thumb the rows on screen.
#[inline(never)]
fn draw_position<D>(lcd: &mut D, selected: usize, top: usize, total: usize)
where
    D: DrawTarget<Color = Rgb565>,
{
    if total <= VISIBLE_ROWS {
        return;
    }
    use crate::ui::Out;
    let mut n: TextBuf<8> = TextBuf::new();
    let _ = (n.u(selected as u32 + 1), n.write_str("/"), n.u(total as u32));
    let w = n.as_str().len() as i32 * 5;
    fill(lcd, SCREEN_W - 41, 0, 41, TITLE_HEIGHT - 1, BG);
    t(lcd, n.as_str(), &FONT_5X8, SCREEN_W - 3 - w, FONT_5X8.baseline as i32 + 3, DIM);
    let area = VISIBLE_ROWS as i32 * ROW_HEIGHT;
    let h = (area * VISIBLE_ROWS as i32 / total as i32).max(6);
    let y = (area - h) * top as i32 / (total - VISIBLE_ROWS) as i32;
    fill(lcd, SCREEN_W - 2, LIST_TOP, 2, area, Rgb565::new(6, 12, 6));
    fill(lcd, SCREEN_W - 2, LIST_TOP + y, 2, h, Rgb565::new(20, 40, 20));
}

/// The bottom bar as a help line: what the picked row is, and one dot per
/// screenful of rows (the current one white).
#[inline(never)]
fn draw_help<D>(lcd: &mut D, source: &mut dyn ListSource, selected: usize, total: usize)
where
    D: DrawTarget<Color = Rgb565>,
{
    let h = source.help(selected);
    if h.is_empty() {
        return;
    }
    let y = SCREEN_H - HINT_H;
    fill(lcd, 0, y, SCREEN_W, HINT_H, HINT_BG);
    t(lcd, h, &FONT_5X8, 3, y + 8, Rgb565::new(20, 40, 20));
    let pages = total.div_ceil(VISIBLE_ROWS);
    if (2..=6).contains(&pages) {
        let page = selected / VISIBLE_ROWS;
        for p in 0..pages {
            let x = SCREEN_W - 3 - (pages - p) as i32 * 5;
            fill(lcd, x, y + 4, 3, 3, if p == page { FG } else { DIM });
        }
    }
}

/// The bottom bar: `keys` white over `words` dim, laid out by spaces.
pub(crate) fn hint<D>(lcd: &mut D, keys: &str, words: &str)
where
    D: DrawTarget<Color = Rgb565>,
{
    let y = SCREEN_H - HINT_H;
    fill(lcd, 0, y, SCREEN_W, HINT_H, HINT_BG);
    t(lcd, keys, &FONT_5X8, 3, y + 8, FG);
    t(lcd, words, &FONT_5X8, 3, y + 8, DIM);
}

/// All of the list's text goes through here: one copy of the drawing code.
#[inline(never)]
fn t<D>(lcd: &mut D, s: &str, font: &MonoFont, x: i32, y: i32, c: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    super::font::text(lcd, s, font, x, y, c);
}

pub(crate) fn fill<D>(lcd: &mut D, x: i32, y: i32, w: i32, h: i32, c: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    lcd.fill_solid(&Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32)), c).ok();
}

pub(crate) fn draw_title<D>(lcd: &mut D, title: &str)
where
    D: DrawTarget<Color = Rgb565>,
{
    fill(lcd, 0, 0, SCREEN_W, TITLE_HEIGHT - 1, BG);
    fill(lcd, 0, TITLE_HEIGHT - 1, SCREEN_W, 1, SELECT_BG);
    t(lcd, title, &FONT_6X10, 4, FONT_6X10.baseline as i32 + 2, FG);
}

fn draw_row<D>(
    lcd: &mut D,
    numbered: u8,
    source: &mut dyn ListSource,
    index: usize,
    selected: usize,
    show_arrows: bool,
    total: usize,
    slot: usize,
) where
    D: DrawTarget<Color = Rgb565>,
{
    let row_top = LIST_TOP + slot as i32 * ROW_HEIGHT;
    let is_selected = index < total && index == selected;
    if !is_selected {
        draw_backdrop(lcd, row_top, ROW_HEIGHT);
    }

    if index >= total {
        return; // blank row below the end of a shorter list
    }

    if is_selected {
        lcd.fill_solid(&Rectangle::new(
            Point::new(0, row_top),
            Size::new(SCREEN_W as u32, ROW_HEIGHT as u32),
        ), SELECT_BG).ok();
    }
    let fg = FG;
    let name_fg = if source.active(index) { Rgb565::new(0, 55, 6) } else { FG };
    let baseline = row_top + FONT_6X10.baseline as i32 + 2;
    let mut lx = 4;
    let mut label: TextBuf<20> = TextBuf::new();
    let n = index as u32 + 1;
    if numbered == 2 || (numbered == 1 && n <= 10) {
        // 1-16 right-aligned in the app list; 1-9, 0 elsewhere.
        let _ = crate::ui::Out::u(&mut label, if numbered == 2 { n } else { n % 10 });
        let x = if numbered == 2 { 17 - label.as_str().len() as i32 * 6 } else { 4 };
        t(lcd, label.as_str(), &FONT_6X10, x, baseline, if is_selected { FG } else { DIM });
        label = TextBuf::new();
        lx = 10 + numbered as i32 * 6;
    }

    source.label(index, &mut label);
    let label_is_empty = label.as_str().is_empty();

    if !label_is_empty {
        t(lcd, label.as_str(), &FONT_6X10, lx, baseline, name_fg);
    }

    let mut value: TextBuf<18> = TextBuf::new();
    if source.value(index, &mut value) {
        if let Some(cursor) = source.cursor(index) {
            if label_is_empty {
                draw_value_with_cursor_left(
                    lcd,
                    value.as_str(),
                    cursor,
                    row_top,
                    baseline,
                    fg,
                );
            } else {
                draw_value_with_cursor(
                    lcd,
                    value.as_str(),
                    cursor,
                    row_top,
                    baseline,
                    fg,
                );
            }
        } else if is_selected && show_arrows {
            draw_editing_value(lcd, value.as_str(), row_top, fg);
        } else if label_is_empty {
            draw_value_left(lcd, value.as_str(), baseline, fg);
        } else {
            draw_value(lcd, value.as_str(), baseline, if is_selected { fg } else { DIM });
        }
    }
}

fn scroll_top(total: usize, selected: usize) -> usize {
    if total <= VISIBLE_ROWS {
        return 0;
    }
    let half = VISIBLE_ROWS / 2;
    selected.saturating_sub(half).min(total - VISIBLE_ROWS)
}

fn draw_value<D>(lcd: &mut D, text: &str, baseline_y: i32, fg: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    let width =
        text.len() as i32 * FONT_6X10.character_size.width as i32;
    let x = SCREEN_W - RIGHT_MARGIN - width;
    t(lcd, text, &FONT_6X10, x, baseline_y, fg);
}

fn draw_value_left<D>(lcd: &mut D, text: &str, baseline_y: i32, fg: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    t(lcd, text, &FONT_6X10, 4, baseline_y, fg);
}

fn draw_value_with_cursor<D>(
    lcd: &mut D,
    text: &str,
    cursor_index: usize,
    row_top: i32,
    baseline_y: i32,
    fg: Rgb565,
) where
    D: DrawTarget<Color = Rgb565>,
{
    draw_value(lcd, text, baseline_y, fg);

    let char_w = FONT_6X10.character_size.width as i32;
    let width = text.len() as i32 * char_w;
    let x0 = SCREEN_W - RIGHT_MARGIN - width;

    draw_cursor_box(lcd, text, cursor_index, x0, row_top, baseline_y, fg);
}

fn draw_value_with_cursor_left<D>(
    lcd: &mut D,
    text: &str,
    cursor_index: usize,
    row_top: i32,
    baseline_y: i32,
    fg: Rgb565,
) where
    D: DrawTarget<Color = Rgb565>,
{
    draw_value_left(lcd, text, baseline_y, fg);
    draw_cursor_box(lcd, text, cursor_index, 4, row_top, baseline_y, fg);
}

fn draw_cursor_box<D>(
    lcd: &mut D,
    text: &str,
    cursor_index: usize,
    x0: i32,
    row_top: i32,
    baseline_y: i32,
    fg: Rgb565,
) where
    D: DrawTarget<Color = Rgb565>,
{
    let char_w = FONT_6X10.character_size.width as i32;

    let ch = text.chars().nth(cursor_index).unwrap_or(' ');
    let cursor_x = x0 + cursor_index as i32 * char_w;
    let inverted = if fg == FG { BG } else { FG };
    lcd.fill_solid(&Rectangle::new(
        Point::new(cursor_x, row_top),
        Size::new(char_w as u32, ROW_HEIGHT as u32),
    ), fg).ok();

    let mut ch_buf = [0u8; 4];
    t(lcd, ch.encode_utf8(&mut ch_buf), &FONT_6X10, cursor_x, baseline_y, inverted);
}

/// `'^'`/`'v'` glyphs stand in for up/down arrow triangles
fn draw_editing_value<D>(lcd: &mut D, text: &str, row_top: i32, fg: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    let char_w = FONT_6X10.character_size.width as i32;
    let value_width = text.len() as i32 * char_w;
    let total_width = char_w + ARROW_GAP + value_width + ARROW_GAP + char_w;
    let start_x = SCREEN_W - RIGHT_MARGIN - total_width;
    let baseline = row_top + FONT_6X10.baseline as i32 + 2;
    t(lcd, "^", &FONT_6X10, start_x, baseline, fg);
    let value_x = start_x + char_w + ARROW_GAP;
    t(lcd, text, &FONT_6X10, value_x, baseline, fg);
    t(lcd, "v", &FONT_6X10, value_x + value_width + ARROW_GAP, baseline, fg);
}
