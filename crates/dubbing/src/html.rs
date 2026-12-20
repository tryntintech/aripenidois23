//! Small helpers over `scraper`'s tree: ancestors, the text of a cell as the wiki means it, links,
//! images, and tables expanded into a grid that respects `rowspan` and `colspan`.

use std::sync::LazyLock;

use regex::Regex;
use scraper::{ElementRef, Node, Selector};

use crate::text::{clean, percent_decode};

/// A selector; an invalid one (a bug here, never input) selects nothing.
pub fn sel(s: &str) -> Option<Selector> {
    Selector::parse(s).ok()
}

/// The elements under `el` that `css` selects.
pub fn select<'a>(el: ElementRef<'a>, css: &str) -> Vec<ElementRef<'a>> {
    sel(css).map(|s| el.select(&s).collect()).unwrap_or_default()
}

/// Whether `el` has `class`.
pub fn has_class(el: ElementRef<'_>, class: &str) -> bool {
    el.value().classes().any(|c| c == class)
}

/// The element's ancestors, nearest first.
pub fn ancestors(el: ElementRef<'_>) -> impl Iterator<Item = ElementRef<'_>> {
    el.ancestors().filter_map(ElementRef::wrap)
}

/// Whether `el` sits inside an element with any of `classes`, or one of the `tags`.
pub fn inside(el: ElementRef<'_>, classes: &[&str], tags: &[&str]) -> bool {
    ancestors(el).any(|a| tags.contains(&a.value().name()) || classes.iter().any(|c| has_class(a, c)))
}

/// The nearest table around `el`.
pub fn table_of(el: ElementRef<'_>) -> Option<ElementRef<'_>> {
    ancestors(el).find(|a| a.value().name() == "table")
}

/// How [`text`] reads an element.
#[derive(Clone, Copy)]
pub struct TextMode {
    /// What a `<br>` becomes.
    pub br: &'static str,
    /// What ends each list item, paragraph and block (`None`: nothing).
    pub block: Option<&'static str>,
    /// Footnotes and `<small>` notes are left out.
    pub skip_notes: bool,
    /// Text in parentheses is left out (notes like "(1ª-4ª temps.)").
    pub drop_parens: bool,
}

/// A cell as one line: `<br>` as a space, footnotes out.
pub const CELL: TextMode = TextMode { br: " ", block: None, skip_notes: true, drop_parens: false };
/// A value with several items: `<br>` and list items as ` / `.
pub const VALUE: TextMode = TextMode { br: " / ", block: Some(" / "), skip_notes: true, drop_parens: false };

fn walk(el: ElementRef<'_>, mode: TextMode, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) => {
                let Some(c) = ElementRef::wrap(child) else { continue };
                let name = e.name();
                if mode.skip_notes && (name == "sup" || e.classes().any(|k| k == "reference") || (mode.drop_parens && (name == "small" || name == "img"))) {
                    continue;
                }
                if name == "br" || (mode.drop_parens && name == "hr") {
                    out.push_str(mode.br);
                    continue;
                }
                if matches!(name, "script" | "style") {
                    continue;
                }
                walk(c, mode, out);
                if let Some(b) = mode.block
                    && matches!(name, "li" | "p" | "div")
                {
                    out.push_str(b);
                }
            }
            _ => {}
        }
    }
}

/// The element's text read as `mode` says, cleaned.
pub fn text(el: ElementRef<'_>, mode: TextMode) -> String {
    let mut s = String::new();
    walk(el, mode, &mut s);
    if mode.drop_parens {
        s = drop_parens(&s);
    }
    let s = clean(&s);
    if let Some(b) = mode.block.or((mode.br != " ").then_some(mode.br)) {
        // separators at the end and doubled ones collapse
        let sep = b.trim();
        let parts: Vec<&str> = s.split(sep).map(str::trim).filter(|p| !p.is_empty()).collect();
        return parts.join(&format!(" {sep} "));
    }
    s
}

fn drop_parens(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0u32;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The names a field lists: one per line, block or ` / `, without notes in parentheses.
pub fn names(el: ElementRef<'_>) -> Vec<String> {
    let mode = TextMode { br: " / ", block: Some(" / "), skip_notes: true, drop_parens: true };
    text(el, mode).split(" / ").map(clean).filter(|v| v.chars().count() > 1).collect()
}

/// The wiki pages `el` links to, by title (red links and file, category, template pages left out).
pub fn links(el: ElementRef<'_>) -> Vec<String> {
    let mut out = Vec::new();
    for a in select(el, "a[href]") {
        if has_class(a, "new") {
            continue;
        }
        let Some(rest) = a.value().attr("href").and_then(|h| h.strip_prefix("/wiki/")) else { continue };
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let title = percent_decode(rest).replace('_', " ");
        let ns = title.split_once(':').map(|(n, _)| n.to_lowercase()).unwrap_or_default();
        if matches!(ns.as_str(), "arquivo" | "file" | "imagem" | "image" | "categoria" | "category" | "especial" | "special" | "predefinição" | "template") {
            continue;
        }
        out.push(title);
    }
    out
}

static SCALE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"/scale-to-(width|height)-down/\d+|/smart/width/\d+/height/\d+|/(zoom-crop|top-crop|fixed-aspect-ratio)[^?]*").ok());

/// An image's full-size URL (Fandom loads images lazily from `data-src`).
pub fn image_url(img: ElementRef<'_>) -> Option<String> {
    let v = img.value();
    let u = v.attr("data-src").or_else(|| v.attr("src"))?;
    if u.is_empty() || u.starts_with("data:") {
        return None;
    }
    let u = if let Some(r) = u.strip_prefix("//") { format!("https://{r}") } else { u.to_string() };
    Some(SCALE.as_ref().map_or(u.clone(), |re| re.replace_all(&u, "").into_owned()))
}

/// The first image in `el` that is not an icon or a flag.
pub fn image_in(el: ElementRef<'_>) -> Option<String> {
    for img in select(el, "img") {
        let w: u32 = img.value().attr("width").and_then(|w| w.parse().ok()).unwrap_or(0);
        if w != 0 && w < 25 {
            continue;
        }
        if let Some(u) = image_url(img) {
            return Some(u);
        }
    }
    None
}

/// One place of a table grid.
#[derive(Clone, Copy)]
pub struct Cell<'a> {
    pub el: ElementRef<'a>,
    pub th: bool,
    /// The cell's own top-left place (not a place its span covers).
    pub origin: bool,
}

impl Cell<'_> {
    pub fn same(&self, other: &Cell<'_>) -> bool {
        self.el.id() == other.el.id()
    }
}

/// A table's rows, each a list of places; spans fill every place they cover.
pub type Grid<'a> = Vec<Vec<Option<Cell<'a>>>>;

/// Expands `table` into a grid, respecting `rowspan` and `colspan` (both bounded, so a hostile
/// page can't ask for a huge grid).
pub fn grid(table: ElementRef<'_>) -> Grid<'_> {
    let rows: Vec<ElementRef<'_>> = select(table, "tr").into_iter().filter(|tr| table_of(*tr).is_some_and(|t| t.id() == table.id())).collect();
    let mut g: Grid<'_> = vec![Vec::new(); rows.len()];
    for (r, tr) in rows.iter().enumerate() {
        let mut c = 0usize;
        for cell in tr.children().filter_map(ElementRef::wrap).filter(|e| matches!(e.value().name(), "td" | "th")) {
            while g[r].get(c).is_some_and(Option::is_some) {
                c += 1;
            }
            let span = |name: &str| cell.value().attr(name).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 64);
            let (rs, cs) = (span("rowspan"), span("colspan"));
            for i in 0..rs {
                let Some(row) = g.get_mut(r + i) else { break };
                for j in 0..cs {
                    if row.len() <= c + j {
                        row.resize(c + j + 1, None);
                    }
                    row[c + j] = Some(Cell { el: cell, th: cell.value().name() == "th", origin: i == 0 && j == 0 });
                }
            }
            c += cs;
        }
    }
    g
}
