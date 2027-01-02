

use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use std::cmp::Ordering;
use std::rc::Rc;

use rune::{col, el, icon, row, text, Align, El, Key, KeyEvent, Tx};
use rune_kit::{SortDir, TableStyle};

use super::kit::kit;

type RowWrap = Box<dyn Fn(usize, &str, usize) -> Box<dyn FnOnce(El) -> El>>;
type RootWrap = Box<dyn Fn(&str, usize) -> Box<dyn FnOnce(El) -> El>>;
type ActivateWrap = Box<dyn Fn(usize) -> Box<dyn FnOnce(El) -> El>>;

struct SelectBinds {
    row: RowWrap,
    root: RootWrap,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub title: String,
    pub width: Option<f32>,
    pub align: Align,
}

impl Column {
    pub fn new(title: impl Into<String>) -> Column {
        Column {
            title: title.into(),
            width: None,
            align: Align::Start,
        }
    }

    pub fn width(mut self, width: f32) -> Column {
        self.width = Some(width);
        self
    }

    pub fn align(mut self, align: Align) -> Column {
        self.align = align;
        self
    }

    pub fn end(self) -> Column {
        self.align(Align::End)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellValue {
    key: Option<String>,
    pub text: String,
    pub mono: bool,
    pub muted: bool,
}

impl CellValue {
    pub fn new(text: impl Into<String>) -> CellValue {
        CellValue {
            key: None,
            text: text.into(),
            mono: false,
            muted: false,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into => Some;
    }

    pub fn mono(mut self) -> CellValue {
        self.mono = true;
        self
    }

    pub fn muted(mut self) -> CellValue {
        self.muted = true;
        self
    }
}

impl From<&str> for CellValue {
    fn from(text: &str) -> CellValue {
        CellValue::new(text)
    }
}

impl From<String> for CellValue {
    fn from(text: String) -> CellValue {
        CellValue::new(text)
    }
}

impl From<&String> for CellValue {
    fn from(text: &String) -> CellValue {
        CellValue::new(text.clone())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub key: Option<String>,
    pub cells: Vec<CellValue>,
}

impl Row {
    pub fn key(mut self, key: impl Into<String>) -> Row {
        self.key = Some(key.into());
        self
    }
}

impl From<Vec<CellValue>> for Row {
    fn from(cells: Vec<CellValue>) -> Row {
        Row { key: None, cells }
    }
}

impl From<Vec<String>> for Row {
    fn from(cells: Vec<String>) -> Row {
        Row {
            key: None,
            cells: cells.into_iter().map(CellValue::from).collect(),
        }
    }
}

impl From<Vec<&str>> for Row {
    fn from(cells: Vec<&str>) -> Row {
        Row {
            key: None,
            cells: cells.into_iter().map(CellValue::from).collect(),
        }
    }
}

pub struct DataTable<'a> {
    key: String,
    columns: &'a [Column],
    rows: Vec<Row>,
    sort: Option<(usize, SortDir)>,
    selected: Option<usize>,
    empty_text: Option<String>,
    height: Option<f32>,
    grow: bool,
    label: Option<String>,
    select: Option<SelectBinds>,
    activate: Option<ActivateWrap>,
}

impl<'a> DataTable<'a> {
    pub fn new(key: impl Into<String>, columns: &'a [Column]) -> DataTable<'a> {
        DataTable {
            key: key.into(),
            columns,
            rows: Vec::new(),
            sort: None,
            selected: None,
            empty_text: None,
            height: None,
            grow: false,
            label: None,
            select: None,
            activate: None,
        }
    }

    pub fn rows<R: Into<Row>>(mut self, rows: impl IntoIterator<Item = R>) -> DataTable<'a> {
        self.rows = rows.into_iter().map(Into::into).collect();
        self
    }

    pub fn sort(mut self, column: usize, dir: SortDir) -> DataTable<'a> {
        self.sort = Some((column, dir));
        self
    }

    pub fn selected(mut self, selected: Option<usize>) -> DataTable<'a> {
        self.selected = selected;
        self
    }

    crate::ui::setters! {
        pub empty_text: impl Into<String> => Into::into => Some;
        pub label: impl Into<String> => Into::into => Some;
    }

    pub fn height(mut self, height: f32) -> DataTable<'a> {
        self.height = Some(height);
        self
    }

    pub fn grow(mut self) -> DataTable<'a> {
        self.grow = true;
        self
    }

    pub fn on_select<S: 'static>(mut self, f: impl Fn(&mut S, usize) + 'static) -> DataTable<'a> {
        let f: Rc<dyn Fn(&mut S, usize)> = Rc::new(f);
        let row_f = Rc::clone(&f);
        let root_f = Rc::clone(&f);
        self.select = Some(SelectBinds {
            row: Box::new(move |i, key, len| {
                let key = key.to_owned();
                let press_f = Rc::clone(&row_f);
                let nav_f = Rc::clone(&row_f);
                let row_key = format!("{key}-row-{i}");
                Box::new(move |el: El| {
                    let el = el.on_press(move |s: &mut S, tx: &mut Tx| {
                        tx.focus(row_key.clone(), false);
                        press_f(s, i);
                    });
                    let up = i.saturating_sub(1);
                    let down = (i + 1).min(len.saturating_sub(1));
                    col()
                        .w_full()
                        .on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
                            let target = match ev.key {
                                Key::Up => up,
                                Key::Down => down,
                                Key::Home => 0,
                                Key::End => len.saturating_sub(1),
                                _ => return false,
                            };
                            tx.focus(format!("{key}-row-{target}"), false);
                            nav_f(s, target);
                            true
                        })
                        .child(el)
                })
            }),
            root: Box::new(move |key, len| {
                let key = key.to_owned();
                let f = Rc::clone(&root_f);
                Box::new(move |el: El| {
                    el.on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
                        if len == 0 {
                            return false;
                        }
                        let target = match ev.key {
                            Key::Down => 0,
                            Key::Up => len - 1,
                            Key::Home => 0,
                            Key::End => len - 1,
                            _ => return false,
                        };
                        tx.focus(format!("{key}-row-{target}"), false);
                        f(s, target);
                        true
                    })
                })
            }),
        });
        self
    }

    pub fn on_activate<S: 'static>(mut self, f: impl Fn(&mut S, usize) + 'static) -> DataTable<'a> {
        let f: Rc<dyn Fn(&mut S, usize)> = Rc::new(f);
        self.activate = Some(Box::new(move |i| {
            let key_f = Rc::clone(&f);
            let double_f = Rc::clone(&f);
            Box::new(move |el: El| {
                el.on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let space = matches!(&ev.key, Key::Text(t) if t.as_str() == " ");
                    if ev.key == Key::Enter || space {
                        key_f(s, i);
                        true
                    } else {
                        false
                    }
                })
                .on_double_press(move |s: &mut S, _: &mut Tx| double_f(s, i))
            })
        }));
        self
    }

    pub fn row_key(&self, rendered: usize) -> Option<&str> {
        let source = order(&self.rows, self.sort).get(rendered).copied()?;
        self.rows.get(source)?.key.as_deref()
    }

    pub fn build(self, dark: bool) -> El {
        let DataTable {
            key,
            columns,
            rows,
            sort,
            selected,
            empty_text,
            height,
            grow,
            label,
            select,
            activate,
        } = self;
        let k = kit(dark);
        let style = TableStyle::from_kit(k);
        let order = order(&rows, sort);
        let len = rows.len();
        let body_h = if len == 0 {
            44.0
        } else {
            len as f32 * style.row_height
        };

        let head = header(&key, columns, sort, &style, k);
        let body = body(
            &key,
            columns,
            &rows,
            &order,
            selected,
            empty_text.as_deref(),
            &style,
            &select,
            &activate,
        );

        let mut root = col().key(key.clone()).role("grid").w_full().clip_soft(0.0);
        root = match height {
            Some(h) => root.h(h),
            None if grow => root.flex_height(),
            None => root.h(style.header_height + body_h),
        };
        if let Some(label) = label {
            root = root.label(label);
        }
        if let Some(select) = &select {
            root = root.focusable(true);
            root = (select.root)(&key, len)(root);
        }
        root.child(head).child(body)
    }
}

fn header(
    key: &str,
    columns: &[Column],
    sort: Option<(usize, SortDir)>,
    style: &TableStyle,
    k: &rune_kit::Kit,
) -> El {
    let mut head = row()
        .key(format!("{key}-head"))
        .role("row")
        .w_full()
        .h(style.header_height)
        .child(
            el().key(format!("{key}-head-rule"))
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .fill(style.rule)
                .a11y_hidden(),
        );
    let last = columns.len().saturating_sub(1);
    for (i, c) in columns.iter().enumerate() {
        let sorted = sort.filter(|(col, _)| *col == i).map(|(_, dir)| dir);
        let title = text(c.title.clone())
            .key(format!("{key}-col-{i}-title"))
            .font(style.header_font)
            .color(if sorted.is_some() {
                style.text
            } else {
                style.header_text
            })
            .truncate()
            .shrink()
            .min_w(0.0)
            .help_when_truncated(c.title.clone());
        let mut inner = crate::ui::layout::control_group(format!("{key}-col-{i}-inner"), 2.0)
            .min_w(0.0)
            .shrink()
            .child(title)
            .a11y_hidden();
        if let Some(dir) = sorted {
            let glyph = if dir == SortDir::Ascending {
                k.glyph.chevron_up
            } else {
                k.glyph.chevron_down
            };
            inner = inner.child(
                icon(glyph, 14.0)
                    .key(format!("{key}-col-{i}-sort"))
                    .color(style.text),
            );
        }
        let cell = sized(
            row()
                .role("columnheader")
                .label(c.title.clone())
                .sorted(sorted.map(|dir| dir == SortDir::Ascending))
                .h_full()
                .px(style.cell_pad)
                .center_y(),
            c,
        )
        .key(format!("{key}-col-{i}"))
        .child(inner);
        let mut cell = justify(cell, c.align);
        if i != last {
            cell = cell.child(
                el().key(format!("{key}-col-{i}-rule"))
                    .pin(None, Some(8.0), Some(0.0), Some(8.0))
                    .w(1.0)
                    .fill(style.rule)
                    .a11y_hidden(),
            );
        }
        head = head.child(cell);
    }
    head
}

#[allow(clippy::too_many_arguments)]
fn body(
    key: &str,
    columns: &[Column],
    rows: &[Row],
    order: &[usize],
    selected: Option<usize>,
    empty_text: Option<&str>,
    style: &TableStyle,
    select: &Option<SelectBinds>,
    activate: &Option<ActivateWrap>,
) -> El {
    let mut body = crate::ui::layout::scroll_pane(format!("{key}-body"));
    if rows.is_empty() {
        let empty = empty_text.unwrap_or_else(|| crate::i18n::t("dataTable.empty"));
        return body.child(
            el().key(format!("{key}-empty"))
                .role("status")
                .label(empty)
                .w_full()
                .h(44.0)
                .px(style.cell_pad)
                .center_y()
                .child(styled_text(empty, style.font, style.muted)),
        );
    }
    let interactive = select.is_some() || activate.is_some();
    for (i, &source) in order.iter().enumerate() {
        let cells = &rows[source].cells;
        let is_selected = selected == Some(i);
        let mut r = row()
            .key(format!("{key}-row-{i}"))
            .role("row")
            .focusable(interactive)
            .tab_index(if select.is_some() { -1 } else { 0 })
            .focus_selected(is_selected)
            .w_full()
            .h(style.row_height)
            .center_y();
        r = if is_selected {
            r.fill(style.selected)
        } else {
            r.hover(style.stripe.mix(style.selected, 0.5))
        };
        for (j, c) in columns.iter().enumerate() {
            let value = cells.get(j).cloned().unwrap_or_default();
            r = r.child(cell(key, i, j, c, value, style));
        }
        if let Some(activate) = activate {
            r = (activate)(i)(r);
        }
        if let Some(select) = select {
            r = (select.row)(i, key, rows.len())(r);
        }
        body = body.child(r);
    }
    body
}

fn cell(key: &str, i: usize, j: usize, c: &Column, value: CellValue, style: &TableStyle) -> El {
    let color = if value.muted { style.muted } else { style.text };
    let inner = text(value.text.clone())
        .key(format!("{key}-cell-{i}-{j}-text"))
        .font(if value.mono { style.mono } else { style.font })
        .color(color)
        .align(c.align)
        .truncate()
        .shrink()
        .min_w(0.0)
        .help_when_truncated(value.text);
    justify(
        sized(
            row()
                .role("gridcell")
                .h_full()
                .px(style.cell_pad)
                .center_y()
                .clip_soft(0.0),
            c,
        )
        .key(value.key.unwrap_or_else(|| format!("{key}-cell-{i}-{j}")))
        .child(inner),
        c.align,
    )
}

fn sized(e: El, c: &Column) -> El {
    match c.width {
        Some(w) => e.w(w),
        None => e.w(0.0).grow(1.0).shrink(),
    }
}

fn justify(e: El, align: Align) -> El {
    match align {
        Align::Start => e,
        Align::Center => e.justify_center(),
        Align::End => e.justify_end(),
    }
}

fn order(rows: &[Row], sort: Option<(usize, SortDir)>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if let Some((column, dir)) = sort {
        order.sort_by(|&a, &b| {
            dir.apply(compare(
                cell_text(&rows[a], column),
                cell_text(&rows[b], column),
            ))
        });
    }
    order
}

fn cell_text(row: &Row, column: usize) -> &str {
    row.cells.get(column).map(|c| c.text.as_str()).unwrap_or("")
}

fn compare(a: &str, b: &str) -> Ordering {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        _ => a
            .to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b)),
    }
}
