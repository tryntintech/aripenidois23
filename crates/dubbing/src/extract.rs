//! A wiki page read into [`Credits`]: its dubs (1st, 2nd… or by studio), each dub's studio,
//! directors, place and year, and each dub's cast (character, voice actors, samples, episodes).
//!
//! Where the page states them, the numbering and the studios come from its "technical data"
//! table (one column per dub) or the infobox's numbered fields ("1º Estúdio de Dublagem"…); the
//! cast tables say which voice belongs to which dub by their column headings ("Dubladores BKS
//! (Globo - 1986)") or by the tab or section the table is in ("2ª Dublagem").

use std::sync::LazyLock;

use regex::Regex;
use scraper::{ElementRef, Html, Node};
use serde::{Deserialize, Serialize};

use crate::audio::{Audio, audios_in};
use crate::html::{CELL, Cell, Grid, VALUE, ancestors, grid, has_class, image_in, image_url, inside, links, names, select, text};
use crate::text::{clean, clean_name, leading_ordinal, norm, not_available, unknown_voice};

/// A voice actor credited for a role, with their wiki page when it has one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// One role of a dub's cast.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Role {
    pub character: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_page: Option<String>,
    /// The character's picture on the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub voices: Vec<Person>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub audios: Vec<Audio>,
    /// Episodes or seasons the credit covers, as the page writes them ("1-2", "2ª").
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub episodes: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub seasons: String,
    /// The voice is not known yet ("Por Confirmar", "?").
    #[serde(default)]
    pub unknown: bool,
}

/// One dub of the work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dub {
    /// 1 for the first dub, 2 for the second…
    pub number: u32,
    /// The dub's name as the cast table gives it ("Double Sound (1997)", "2ª Dublagem"); empty on a
    /// page with one unnamed dub.
    pub name: String,
    pub studio: String,
    pub directors: Vec<String>,
    pub place: Vec<String>,
    pub year: String,
    pub cast: Vec<Role>,
}

impl Dub {
    /// The caption the art carries: `1ª DUBLAGEM - DOUBLE SOUND (1997)`, or `DUBLAGEM - ÁLAMO`
    /// when the work has one dub.
    pub fn caption(&self, dubs: usize) -> String {
        let who = if self.name.is_empty() || DUB_ORDINAL.as_ref().is_some_and(|r| r.is_match(&self.name)) { self.studio.clone() } else { self.name.clone() };
        let head = if dubs > 1 { format!("{}ª DUBLAGEM", self.number) } else { "DUBLAGEM".to_string() };
        if who.is_empty() { head } else { format!("{head} - {}", who.to_uppercase()) }
    }
}

/// Everything read from a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Credits {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    pub categories: Vec<String>,
    pub dubs: Vec<Dub>,
}

impl Credits {
    /// Every role of every dub.
    pub fn roles(&self) -> impl Iterator<Item = (&Dub, &Role)> {
        self.dubs.iter().flat_map(|d| d.cast.iter().map(move |r| (d, r)))
    }
}

/// A dub's facts from the technical-data table or the infobox.
#[derive(Clone, Debug, Default)]
struct Stage {
    studios: Vec<String>,
    directors: Vec<String>,
    place: Vec<String>,
    year: String,
}

static DUB_ORDINAL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)^\d+\s*[ªºa°]\s*dublage").ok());
static DUB_WORD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)dublage|redublage|vers[aã]o|\bdub\b").ok());
static ORDINAL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\d\s*[ªºa°]").ok());
static GENERIC: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(^|\s)(dublador(e?s|as?)?|dubladoras?|vozes?|voz|brasileir[ao]s?|elenco|atores|ator|atrizes|atriz|brasil|portugu[eê]s|pt|br)(\s|$|[(:\-–—])",
    )
    .ok()
});

fn re(r: &LazyLock<Option<Regex>>, s: &str) -> bool {
    r.as_ref().is_some_and(|r| r.is_match(s))
}

fn is_char(h: &str) -> bool {
    ["personage", "papel", "papeis", "character"].iter().any(|k| h.contains(k))
}
fn is_orig(h: &str) -> bool {
    ["original", "japon", "ingl", "americ", "seiyu", "voz orig", "ator orig", "elenco orig"].iter().any(|k| h.contains(k))
}
fn is_dub(h: &str) -> bool {
    let words = h.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>();
    (["dublad", "dublagem", "brasil", "voz brasileira", "elenco brasileiro", "portugu", "redublagem"].iter().any(|k| h.contains(k))
        || words.iter().any(|w| *w == "pt" || w.ends_with("br")))
        && !is_orig(h)
}
fn is_audio_word(n: &str) -> bool {
    let n = n.trim();
    let exact = n.trim_end_matches('s');
    matches!(exact, "audio" | "amostra" | "amostras de voz" | "amostra de voz" | "som" | "fala" | "clipe" | "trecho" | "ouvir" | "ouca" | "escute" | "exemplo")
}
fn is_audio_head(h: &str) -> bool {
    is_audio_word(h) || h.contains("audio") || h.contains("amostra")
}

/// The dub a column heading names: `Dublador (1ª Dublagem)` → `1ª Dublagem`;
/// `Dubladores BKS (Globo - 1986)` → `BKS (Globo - 1986)`; `Dubladores` → empty.
pub fn dub_name_from(heading: &str) -> String {
    let t0 = clean(heading);
    if let (Some(a), Some(b)) = (t0.find('('), t0.rfind(')'))
        && a < b
    {
        let inner = &t0[a + 1..b];
        if re(&DUB_WORD, inner) || re(&ORDINAL, inner) {
            return clean(inner);
        }
    }
    // generic words out; each pass removes one match per word, a repeat may need a second
    let mut t = t0.clone();
    for _ in 0..3 {
        t = GENERIC.as_ref().map_or(t.clone(), |r| r.replace_all(&t, "$1 $4").into_owned());
    }
    let t = clean(&t.replace("()", " "));
    let t = t.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | '/')).to_string();
    let t = if let Some(rest) = t.strip_prefix("Dublagem ").or_else(|| t.strip_prefix("Dublagens ")) { rest.to_string() } else { t };
    if t.chars().count() > 1 { t } else { String::new() }
}

/// Reads a page's HTML (the `parse.text` of the wiki's API).
pub fn extract(title: &str, html: &str, categories: &[String]) -> Credits {
    let doc = Html::parse_fragment(html);
    let root = doc.root_element();
    let stages = tech_stages(root).unwrap_or_else(|| infobox_stages(root));
    let groups = cast_groups(root);
    let poster = select(root, ".pi-image img, .portable-infobox img, .infobox img").into_iter().find_map(image_url);
    Credits { title: title.to_string(), poster, categories: categories.to_vec(), dubs: assemble(groups, &stages) }
}

fn cell_text(c: &Cell<'_>) -> String {
    text(c.el, CELL)
}

fn studio_head(t: &str) -> bool {
    matches!(norm(t).as_str(), "estudio" | "estudios" | "estudio de dublagem" | "estudios de dublagem")
}

/// The technical-data table: a heading row with "Estúdio" over one column per dub, a row of
/// studio names under it, then rows such as "Direção de dublagem" with one value per dub.
fn tech_stages(root: ElementRef<'_>) -> Option<Vec<Stage>> {
    for table in select(root, "table") {
        if inside(table, &["portable-infobox", "infobox", "navbox"], &[]) {
            continue;
        }
        let g = grid(table);
        if g.len() < 3 {
            continue;
        }
        let Some(hr) = g.iter().position(|r| r.iter().flatten().any(|c| c.th && studio_head(&cell_text(c)))) else { continue };
        let Some(head) = g[hr].iter().flatten().find(|c| c.th && studio_head(&cell_text(c))).copied() else { continue };
        let cols: Vec<usize> = g[hr].iter().enumerate().filter(|(_, c)| c.is_some_and(|c| c.same(&head))).map(|(j, _)| j).collect();
        if cols.len() < 2 {
            continue;
        }
        let Some(sub) = g.get(hr + 1) else { continue };
        if !cols.iter().all(|j| sub.get(*j).copied().flatten().is_some_and(|c| c.th)) {
            continue;
        }
        let mut out: Vec<Stage> = cols
            .iter()
            .map(|j| Stage { studios: sub[*j].map(|c| clean_name(&cell_text(&c))).into_iter().filter(|s| !s.is_empty()).collect(), ..Stage::default() })
            .collect();
        for row in g.iter().skip(hr + 2) {
            let Some(label) = row.iter().enumerate().find(|(j, c)| c.is_some_and(|c| c.th) && !cols.contains(j)).and_then(|(_, c)| *c) else { continue };
            let l = norm(&cell_text(&label));
            for (k, j) in cols.iter().enumerate() {
                let Some(cell) = row.get(*j).copied().flatten().filter(|c| !c.th) else { continue };
                let v = text(cell.el, VALUE);
                if not_available(&v) {
                    continue;
                }
                // exact labels: "Direção musical" is not the dub's director
                if matches!(l.as_str(), "direcao" | "direcao de dublagem") || l.starts_with("diretor") {
                    out[k].directors = names(cell.el).into_iter().filter(|x| !not_available(x)).collect();
                } else if matches!(l.as_str(), "lugar" | "local" | "cidade" | "lugar de dublagem" | "local de dublagem" | "cidade de dublagem") {
                    out[k].place = vec![v];
                } else if matches!(l.as_str(), "data" | "ano" | "data de gravacao" | "ano de gravacao" | "data da dublagem" | "ano da dublagem") {
                    out[k].year = v;
                }
            }
        }
        if out.iter().any(|s| !s.studios.is_empty()) {
            return Some(out);
        }
    }
    None
}

/// The infobox's fields, numbered by the ordinal in their labels ("2º Estúdio de Dublagem").
fn infobox_stages(root: ElementRef<'_>) -> Vec<Stage> {
    let mut stages: Vec<Stage> = Vec::new();
    for d in select(root, ".pi-data") {
        let label =
            select(d, ".pi-data-label").first().map(|l| text(*l, CELL)).or_else(|| d.value().attr("data-source").map(str::to_string)).unwrap_or_default();
        let Some(value) = select(d, ".pi-data-value").first().copied() else { continue };
        let n = leading_ordinal(&label).unwrap_or(1).clamp(1, 32) as usize;
        let key = norm(&label);
        let key = key.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, 'ª' | 'º' | '°' | '.' | ' ')).trim_start_matches(['a', 'o']).trim();
        if stages.len() < n {
            stages.resize(n, Stage::default());
        }
        let s = &mut stages[n - 1];
        if key.starts_with("estudio") {
            s.studios.extend(names(value).into_iter().filter(|v| !not_available(v)));
        } else if matches!(key, "direcao" | "direcao de dublagem") || key.starts_with("diretor") {
            s.directors.extend(names(value).into_iter().filter(|v| !not_available(v)));
        } else if key.starts_with("lugar de dublagem") || key.starts_with("local de dublagem") {
            s.place.push(text(value, VALUE));
        }
    }
    stages
}

/// One row of a cast table.
struct Row {
    character: String,
    character_page: Option<String>,
    image: Option<String>,
    /// One per dub column: the cell's text, its links, the dub it belongs to and its samples.
    voices: Vec<(String, Vec<String>, String, Vec<Audio>)>,
    episodes: String,
    seasons: String,
}

/// The tab of a tabbed box `el` is in, when the tab's name speaks of a dub.
fn tab_label(el: ElementRef<'_>) -> String {
    let Some(panel) = ancestors(el).find(|a| has_class(*a, "wds-tab__content") || has_class(*a, "tabbertab") || has_class(*a, "tabber__panel")) else {
        return String::new();
    };
    let mut t = panel.value().attr("title").or_else(|| panel.value().attr("data-title")).unwrap_or_default().to_string();
    if t.is_empty()
        && let Some(parent) = panel.parent().and_then(ElementRef::wrap)
    {
        let panels: Vec<_> =
            parent.children().filter_map(ElementRef::wrap).filter(|c| has_class(*c, "wds-tab__content") || has_class(*c, "tabber__panel")).collect();
        let i = panels.iter().position(|p| p.id() == panel.id());
        let box_ = ancestors(parent).find(|a| has_class(*a, "tabber") || has_class(*a, "wds-tabber")).unwrap_or(parent);
        let labels = select(box_, ".wds-tabs__tab-label, .tabber__tab");
        if let Some(l) = i.and_then(|i| labels.get(i)) {
            t = text(*l, CELL);
        }
    }
    let t = clean(&t);
    if re(&DUB_WORD, &t) { t } else { String::new() }
}

/// The section heading over `table` that speaks of a dub ("1ª Dublagem", "Redublagem (Netflix)").
fn dub_section(root: ElementRef<'_>, table: ElementRef<'_>) -> String {
    let mut stack: [String; 3] = Default::default();
    for node in root.descendants() {
        if node.id() == table.id() {
            break;
        }
        if let Node::Element(e) = node.value()
            && let Some(level) = match e.name() {
                "h2" => Some(0),
                "h3" => Some(1),
                "h4" => Some(2),
                _ => None,
            }
            && let Some(h) = ElementRef::wrap(node)
        {
            stack[level] = clean(&text(h, CELL).replace("[editar]", ""));
            for s in stack.iter_mut().skip(level + 1) {
                s.clear();
            }
        }
    }
    stack.iter().rev().find(|s| re(&DUB_WORD, s)).cloned().unwrap_or_default()
}

fn cast_groups(root: ElementRef<'_>) -> Vec<Row> {
    let mut rows = Vec::new();
    for table in select(root, "table") {
        if inside(table, &["portable-infobox", "infobox", "navbox"], &[]) {
            continue;
        }
        let g = grid(table);
        if g.len() < 2 {
            continue;
        }
        cast_table(root, table, &g, &mut rows);
    }
    rows
}

fn cast_table(root: ElementRef<'_>, table: ElementRef<'_>, g: &Grid<'_>, rows: &mut Vec<Row>) {
    let at = |r: usize, c: usize| g.get(r).and_then(|row| row.get(c)).copied().flatten();
    let width = g.iter().map(Vec::len).max().unwrap_or(0);
    let found = g.iter().position(|row| {
        row.iter().flatten().any(|c| {
            let t = norm(&cell_text(c));
            is_char(&t) || is_dub(&t)
        })
    });
    let (hr, char_col, dub_cols, aud_cols, ep_col, sea_col, headers) = if let Some(mut hr) = found {
        let mut headers: Vec<String> = (0..width).map(|c| at(hr, c).map(|c| cell_text(&c)).unwrap_or_default()).collect();
        let mut sub_t = headers.clone();
        if let Some(sub) = g.get(hr + 1) {
            let cells: Vec<_> = sub.iter().flatten().collect();
            let distinct = cells.iter().enumerate().filter(|(i, c)| !cells[..*i].iter().any(|p| p.same(c))).count();
            if !cells.is_empty() && cells.iter().all(|c| c.th) && distinct > 1 {
                for (c, h) in headers.iter_mut().enumerate() {
                    if let (Some(s), top) = (at(hr + 1, c), at(hr, c)) {
                        if !top.is_some_and(|t| t.same(&s)) {
                            *h = clean(&format!("{h} {}", cell_text(&s)));
                        }
                        sub_t[c] = cell_text(&s);
                    }
                }
                hr += 1;
            }
        }
        let audio_head = |i: usize| {
            let t = clean(&sub_t[i]);
            let n = norm(&t);
            let h = norm(&headers[i]);
            (!t.is_empty() && !t.chars().any(char::is_alphanumeric)) || is_audio_word(&n) || (is_audio_head(&h) && !is_dub(&h))
        };
        let (mut char_col, mut dub_cols, mut aud_cols) = (None, Vec::new(), Vec::new());
        for (i, h) in headers.iter().enumerate() {
            let n = norm(h);
            if audio_head(i) {
                aud_cols.push(i);
            } else if char_col.is_none() && is_char(&n) {
                char_col = Some(i);
            } else if is_dub(&n) {
                dub_cols.push(i);
            }
        }
        let char_col = match char_col {
            Some(c) => c,
            None => {
                let data = [
                    "data",
                    "datas",
                    "classificacao",
                    "pais",
                    "paises",
                    "empresa",
                    "servico",
                    "servicos",
                    "canal",
                    "canais",
                    "emissora",
                    "formato",
                    "midia",
                    "estreia",
                    "lancamento",
                ];
                if headers.iter().any(|h| data.contains(&norm(h).as_str())) {
                    return;
                }
                0
            }
        };
        let ep_col = headers.iter().position(|h| matches!(norm(h).trim_end_matches('.'), "episodio" | "episodios" | "ep" | "eps" | "capitulo" | "capitulos"));
        let sea_col =
            headers.iter().position(|h| matches!(norm(h).trim_end_matches('.'), "temporada" | "temporadas" | "temp" | "temps" | "season" | "seasons"));
        if dub_cols.is_empty() {
            // no explicit voice column: the last column that isn't the original cast
            if let Some(c) = (0..headers.len()).rfind(|i| *i != char_col && !is_orig(&norm(&headers[*i])) && !aud_cols.contains(i)) {
                dub_cols.push(c);
            }
        }
        (Some(hr), char_col, dub_cols, aud_cols, ep_col, sea_col, headers)
    } else {
        // no heading: 2 columns are character | voice; 3 to 5 are character | original | voice
        if !(2..=5).contains(&width) || g[0].iter().flatten().all(|c| c.th) || !select(table, "td li").is_empty() {
            return;
        }
        (None, 0, vec![width - 1], Vec::new(), None, None, vec![String::new(); width])
    };
    let head_row = hr.unwrap_or(0);
    // columns a colspan heading covers twice count once
    let mut dub_cols: Vec<usize> = dub_cols;
    let mut seen: Vec<usize> = Vec::new();
    dub_cols.retain(|c| {
        let dup = seen.iter().any(|s| match (at(head_row, *s), at(head_row, *c)) {
            (Some(a), Some(b)) => a.same(&b),
            _ => false,
        });
        seen.push(*c);
        !dup
    });
    if dub_cols.is_empty() || dub_cols.contains(&char_col) {
        return;
    }
    let table_dub = {
        let t = tab_label(table);
        if t.is_empty() { dub_section(root, table) } else { t }
    };
    let col_dub: Vec<String> = dub_cols
        .iter()
        .map(|c| {
            let n = dub_name_from(&headers[*c]);
            if !n.is_empty() && (re(&DUB_WORD, &n) || re(&ORDINAL, &n) || dub_cols.len() > 1) { n } else { table_dub.clone() }
        })
        .collect();
    let first = hr.map_or(0, |h| h + 1);
    for r in first..g.len() {
        let row = &g[r];
        let Some(ch) = row.get(char_col).copied().flatten() else { continue };
        let cells: Vec<_> = row.iter().flatten().collect();
        if !cells.is_empty() && cells.iter().all(|c| c.th) && cells.iter().all(|c| c.same(cells[0])) {
            continue; // a subtitle row
        }
        let character = clean_name(&text(ch.el, VALUE));
        if character.is_empty() || norm(&character) == norm(&headers[char_col]) {
            continue;
        }
        let voices: Vec<(String, Vec<String>, String, Vec<Audio>)> = dub_cols
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let Some(cell) = row.get(*c).copied().flatten() else { return (String::new(), Vec::new(), col_dub[k].clone(), Vec::new()) };
                let next = dub_cols.get(k + 1).copied().unwrap_or(usize::MAX);
                // the sample cells: the columns the same heading covers, and audio columns before the next voice column
                let head = at(head_row, *c);
                let mut els: Vec<Cell<'_>> = Vec::new();
                for (j, x) in row.iter().enumerate() {
                    let Some(x) = x else { continue };
                    let same_head = head.is_some_and(|h| at(head_row, j).is_some_and(|hj| hj.same(&h)));
                    if (same_head || (aud_cols.contains(&j) && j > *c && j < next)) && !els.iter().any(|e| e.same(x)) {
                        els.push(*x);
                    }
                }
                if els.is_empty() {
                    els.push(cell);
                }
                let audios = els.iter().flat_map(|e| audios_in(e.el)).collect();
                (clean_name(&text(cell.el, VALUE)), links(cell.el), col_dub[k].clone(), audios)
            })
            .collect();
        if voices.iter().all(|v| v.0.is_empty()) {
            continue;
        }
        let mut image = image_in(ch.el);
        if image.is_none() {
            image = row
                .iter()
                .enumerate()
                .filter(|(c, x)| *c != char_col && !dub_cols.contains(c) && x.is_some() && !is_orig(&norm(&headers[*c])))
                .find_map(|(_, x)| x.and_then(|x| image_in(x.el)));
        }
        let other = |c: Cell<'_>| std::iter::once(char_col).chain(dub_cols.iter().copied()).any(|k| row.get(k).copied().flatten().is_some_and(|x| x.same(&c)));
        let episodes = ep_col
            .and_then(|e| row.get(e).copied().flatten())
            .filter(|c| !other(*c) && !sea_col.and_then(|s| row.get(s).copied().flatten()).is_some_and(|s| s.same(c)))
            .map(|c| text(c.el, VALUE))
            .unwrap_or_default();
        let seasons = sea_col.and_then(|s| row.get(s).copied().flatten()).filter(|c| !other(*c)).map(|c| text(c.el, VALUE)).unwrap_or_default();
        rows.push(Row { character, character_page: links(ch.el).into_iter().next(), image, voices, episodes, seasons });
    }
}

/// `Barsa (1ª, 3ª-4ª dublagem) / Bertha (2ª dublagem)` → the name for dub `ord`.
fn character_for(name: &str, ord: u32) -> String {
    let segs: Vec<&str> = name.split(" / ").collect();
    if segs.len() < 2 || !segs.iter().any(|s| norm(s).contains("dublage")) {
        return name.to_string();
    }
    for s in &segs {
        let (Some(a), Some(b)) = (s.find('('), s.rfind(')')) else { continue };
        if a >= b || !norm(&s[a..b]).contains("dublage") {
            continue;
        }
        let inner = &s[a + 1..b];
        let mut set = Vec::new();
        for part in inner.split(',') {
            let nums: Vec<u32> = part.split(['-', '–']).filter_map(|p| p.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()).collect();
            match nums.as_slice() {
                [x] => set.push(*x),
                [x, y] if x <= y && y - x < 50 => set.extend(*x..=*y),
                _ => {}
            }
        }
        if set.contains(&ord) {
            return clean(&s[..a]);
        }
    }
    name.to_string()
}

fn assemble(rows: Vec<Row>, stages: &[Stage]) -> Vec<Dub> {
    // dubs in the order the tables name them (left to right: oldest to newest)
    let mut order: Vec<String> = Vec::new();
    for r in &rows {
        for (_, _, d, _) in &r.voices {
            if !d.is_empty() && !order.iter().any(|o| norm(o) == norm(d)) {
                order.push(d.clone());
            }
        }
    }
    if order.is_empty() {
        order.push(String::new());
    }
    let index_of = |d: &str| order.iter().position(|o| norm(o) == norm(d)).unwrap_or(0);
    let mut dubs: Vec<Dub> = order
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let stage = stages.get(i).cloned().unwrap_or_default();
            let studio = stage.studios.join(" / ");
            let studio = if studio.is_empty() { name.split(" (").next().unwrap_or(name).trim().to_string() } else { studio };
            Dub { number: i as u32 + 1, name: name.clone(), studio, directors: stage.directors, place: stage.place, year: stage.year, cast: Vec::new() }
        })
        .collect();
    for r in rows {
        let named: Vec<&String> = r.voices.iter().filter(|v| !v.0.is_empty() && !v.2.is_empty()).map(|v| &v.2).collect();
        let split = named.iter().enumerate().filter(|(i, n)| !named[..*i].iter().any(|p| norm(p) == norm(n))).count() > 1;
        let picks: Vec<usize> = if split {
            (0..r.voices.len()).filter(|i| !r.voices[*i].0.is_empty()).collect()
        } else {
            // one dub for the row: all its voice columns together, under the first named dub
            vec![usize::MAX]
        };
        for pick in picks {
            let (voice_text, pages, dub_name, audios) = if pick == usize::MAX {
                let text = r.voices.iter().map(|v| v.0.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" / ");
                let pages = r.voices.iter().flat_map(|v| v.1.clone()).collect();
                let dub = r.voices.iter().find(|v| !v.0.is_empty() && !v.2.is_empty()).map(|v| v.2.clone()).unwrap_or_default();
                let audios = r.voices.iter().flat_map(|v| v.3.clone()).collect();
                (text, pages, dub, audios)
            } else {
                r.voices[pick].clone()
            };
            let di = index_of(&dub_name);
            let character = character_for(&r.character, di as u32 + 1);
            let people: Vec<&str> = voice_text.split(" / ").map(str::trim).filter(|s| !s.is_empty()).collect();
            let voices: Vec<Person> = people
                .iter()
                .enumerate()
                .map(|(j, n)| Person {
                    name: (*n).to_string(),
                    page: pages.get(j).cloned().or_else(|| (people.len() == 1).then(|| pages.first().cloned()).flatten()),
                })
                .collect();
            let unknown = voices.iter().all(|v| unknown_voice(&v.name));
            let dub = &mut dubs[di];
            if let Some(old) = dub.cast.iter_mut().find(|c| c.character == character && c.voices == voices) {
                // the same credit twice (two tables, two rows): episodes and samples add up
                for (field, v) in [(&mut old.episodes, &r.episodes), (&mut old.seasons, &r.seasons)] {
                    if !v.is_empty() && !field.split(", ").any(|x| x == v) {
                        *field = if field.is_empty() { v.clone() } else { format!("{field}, {v}") };
                    }
                }
                for a in audios {
                    if !old.audios.contains(&a) {
                        old.audios.push(a);
                    }
                }
                continue;
            }
            dub.cast.push(Role {
                character,
                character_page: r.character_page.clone(),
                image: r.image.clone(),
                voices,
                audios,
                episodes: r.episodes.clone(),
                seasons: r.seasons.clone(),
                unknown,
            });
        }
    }
    dubs.retain(|d| !d.cast.is_empty());
    for (i, d) in dubs.iter_mut().enumerate() {
        d.number = i as u32 + 1;
    }
    dubs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_names_its_dub() {
        assert_eq!(dub_name_from("Dublador (1ª Dublagem)"), "1ª Dublagem");
        assert_eq!(dub_name_from("Dubladores BKS (Globo - 1986)"), "BKS (Globo - 1986)");
        assert_eq!(dub_name_from("Dublador Double Sound (1997)"), "Double Sound (1997)");
        assert_eq!(dub_name_from("Dubladores"), "");
    }

    #[test]
    fn a_character_with_one_name_per_dub_gets_the_right_one() {
        let n = "Barsa (1ª, 3ª-4ª dublagem) / Bertha (2ª dublagem)";
        assert_eq!(character_for(n, 1), "Barsa");
        assert_eq!(character_for(n, 2), "Bertha");
        assert_eq!(character_for(n, 4), "Barsa");
        assert_eq!(character_for("Kiki", 3), "Kiki");
    }
}
