//! The PDF of a document, written on the server with no browser (ADR 0041). Two steps: `layout` turns a `Sheet` into pages of
//! positioned text, rectangles and images (testable without reading PDF bytes), `render` writes those with krilla.
//! One bundled font (Roboto, OFL) covers Latin, accents and the rupee sign; text it has no glyph for prints as "?".
use crate::docs::{Doc, StatementData};
use chrono::{DateTime, NaiveDate, Utc};
use krilla::{
    color::rgb,
    geom::{PathBuilder, Point, Rect, Size, Transform},
    image::Image,
    metadata::Metadata,
    num::NormalizedF32,
    page::PageSettings,
    paint::Fill,
    text::{Font, GlyphId, KrillaGlyph},
    Document,
};
use std::{collections::HashMap, sync::LazyLock};

/// The most a PDF may weigh, in bytes. The database refuses more too.
pub const MAX_PDF_BYTES: usize = 5 * 1024 * 1024;

const W: f32 = 595.28;
const H: f32 = 841.89;
const M: f32 = 40.0;
const BOTTOM: f32 = H - 54.0;
const GREY: [u8; 3] = [90, 90, 90];
const INK: [u8; 3] = [17, 17, 17];

static FONT: &[u8] = include_bytes!("../assets/Roboto-Regular.ttf");

struct Metrics {
    upem: f32,
    advances: Vec<u16>,
    cmap: HashMap<u32, u16>,
}

fn u16_at(d: &[u8], o: usize) -> usize {
    u16::from_be_bytes([d[o], d[o + 1]]) as usize
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

/// Reads just what layout needs from the bundled font: units per em, advance widths and the format 12 character map.
static METRICS: LazyLock<Metrics> = LazyLock::new(|| {
    let d = FONT;
    let table = |tag: &[u8; 4]| -> usize {
        (0..u16_at(d, 4))
            .map(|i| 12 + 16 * i)
            .find(|&r| &d[r..r + 4] == tag)
            .map(|r| u32_at(d, r + 8) as usize)
            .expect("font table")
    };
    let upem = u16_at(d, table(b"head") + 18) as f32;
    let (hhea, hmtx) = (table(b"hhea"), table(b"hmtx"));
    let n = u16_at(d, hhea + 34);
    let advances = (0..n).map(|g| u16_at(d, hmtx + 4 * g) as u16).collect();
    let cmap_at = table(b"cmap");
    let sub = (0..u16_at(d, cmap_at + 2))
        .map(|i| cmap_at + 4 + 8 * i)
        .find(|&r| u16_at(d, r) == 3 && u16_at(d, r + 2) == 10)
        .map(|r| cmap_at + u32_at(d, r + 4) as usize)
        .expect("format 12 cmap");
    let mut cmap = HashMap::new();
    for g in 0..u32_at(d, sub + 12) as usize {
        let o = sub + 16 + 12 * g;
        let (start, end, gid) = (u32_at(d, o), u32_at(d, o + 4), u32_at(d, o + 8));
        for c in start..=end {
            cmap.insert(c, (gid + c - start) as u16);
        }
    }
    Metrics {
        upem,
        advances,
        cmap,
    }
});

impl Metrics {
    /// `(glyph, advance in em)` for one character. Control characters are dropped, unknown ones become "?".
    fn glyph(&self, c: char) -> Option<(u16, f32)> {
        if c.is_control() {
            return None;
        }
        let g = *self
            .cmap
            .get(&(c as u32))
            .or_else(|| self.cmap.get(&('?' as u32)))?;
        let a = *self.advances.get(g as usize).or(self.advances.last())?;
        Some((g, f32::from(a) / self.upem))
    }
}

fn width(text: &str, size: f32) -> f32 {
    text.chars()
        .filter_map(|c| METRICS.glyph(c))
        .map(|(_, a)| a * size)
        .sum()
}

/// Greedy word wrap to `max` points; a word wider than the column is cut by characters.
fn wrap(text: &str, size: f32, max: f32) -> Vec<String> {
    let mut out = vec![];
    for para in text.lines() {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let mut word = word.to_string();
            loop {
                let joined = if cur.is_empty() {
                    word.clone()
                } else {
                    format!("{cur} {word}")
                };
                if width(&joined, size) <= max {
                    cur = joined;
                    break;
                }
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    continue;
                }
                // A single word too wide: take as many characters as fit (at least one).
                let mut cut = 0;
                for (i, c) in word.char_indices() {
                    if width(&word[..i + c.len_utf8()], size) > max && i > 0 {
                        break;
                    }
                    cut = i + c.len_utf8();
                }
                out.push(word[..cut].to_string());
                word = word[cut..].to_string();
                if word.is_empty() {
                    break;
                }
            }
        }
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// `1234567.5` as `12,34,567.50` (en-IN, like the screens). Works on the text, never through a float.
fn group(s: &str, min_decimals: usize) -> String {
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let mut frac = frac.to_string();
    while frac.len() < min_decimals {
        frac.push('0');
    }
    let n = int.len();
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        let left = n - i;
        if i > 0 && (left == 3 || (left > 3 && (left - 3) % 2 == 0)) {
            out.push(',');
        }
        out.push(ch);
    }
    format!(
        "{}{out}{}{frac}",
        if neg { "-" } else { "" },
        if frac.is_empty() { "" } else { "." }
    )
}

fn nice_date(s: &str) -> String {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map(|d| d.format("%d %b %Y").to_string())
        .unwrap_or_else(|_| s.to_string())
}

fn colour(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok());
    match (h.len(), p(0), p(2), p(4)) {
        (6, Some(r), Some(g), Some(b)) => [r, g, b],
        _ => [0x1f, 0x4e, 0x79],
    }
}

/// Who signed, and what they did (`prepared`, `approved`, `posted`), from the document's real trail.
pub struct Signer {
    pub action: String,
    pub name: String,
    pub roles: Vec<String>,
    pub at: DateTime<Utc>,
    /// PNG or JPEG bytes of their signature image, when they have one.
    pub image: Option<Vec<u8>>,
}

/// The organisation's letterhead, from Administration > Branding.
#[derive(Default)]
pub struct Letterhead {
    pub name: String,
    pub address: Vec<String>,
    pub tax_number: String,
    pub footer: String,
    /// `#rrggbb`.
    pub accent: String,
    /// The legal text for this kind of document.
    pub terms: Option<String>,
    /// The logo bytes; only PNG and JPEG are drawn.
    pub logo: Option<Vec<u8>>,
}

/// What the HTTP layer adds to the document: the letterhead and the signers (it reaches the crates that know them).
#[derive(Default)]
pub struct Extras {
    pub letterhead: Option<Letterhead>,
    pub signers: Vec<Signer>,
    /// Only for a supplier statement: the lines the finance crate computed.
    pub statement: Option<StatementData>,
}

pub(crate) enum Op {
    Text {
        x: f32,
        y: f32,
        size: f32,
        rgb: [u8; 3],
        text: String,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: [u8; 3],
    },
    Image {
        idx: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
}

pub(crate) struct Layout {
    pub pages: Vec<Vec<Op>>,
    images: Vec<Image>,
}

impl Layout {
    /// Every text run of page `n` (0-based), in drawing order.
    #[cfg(test)]
    pub fn texts(&self, n: usize) -> Vec<&str> {
        self.pages[n]
            .iter()
            .filter_map(|o| match o {
                Op::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
}

struct Pen<'a> {
    pages: Vec<Vec<Op>>,
    y: f32,
    running: &'a str,
}

impl Pen<'_> {
    fn op(&mut self, o: Op) {
        self.pages.last_mut().expect("a page").push(o);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, rgb: [u8; 3], text: &str) {
        self.op(Op::Text {
            x,
            y,
            size,
            rgb,
            text: text.to_string(),
        });
    }
    /// Text whose right edge is at `x`.
    fn right(&mut self, x: f32, y: f32, size: f32, rgb: [u8; 3], text: &str) {
        self.text(x - width(text, size), y, size, rgb, text);
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3]) {
        self.op(Op::Rect { x, y, w, h, rgb });
    }
    fn page(&mut self) {
        self.pages.push(vec![]);
        self.y = M;
        if self.pages.len() > 1 {
            let r = self.running.to_string();
            self.text(M, M + 8.0, 8.0, GREY, &format!("{r} (continued)"));
            self.y = M + 22.0;
        }
    }
    /// Starts a new page unless `h` more points fit. True when it did.
    fn need(&mut self, h: f32) -> bool {
        let moved = self.y + h > BOTTOM;
        if moved {
            self.page();
        }
        moved
    }
}

/// What to print: all text already formatted.
pub(crate) struct Sheet {
    pub title: String,
    pub number: String,
    pub date: String,
    pub partner_label: String,
    pub partner: String,
    pub facts: Vec<(String, String)>,
    pub cols: [&'static str; 6],
    pub lines: Vec<[String; 6]>,
    pub totals: Vec<(String, String)>,
    /// `(label, people)`: a line nobody signed stays blank.
    pub signs: Vec<(String, Vec<SignPerson>)>,
    pub head: Letterhead,
}

/// One signer as laid out: wrapped text and (image index, width, height).
type Placed = (Vec<String>, Option<(usize, f32, f32)>);

pub(crate) struct SignPerson {
    pub text: String,
    pub image: Option<Vec<u8>>,
}

const COLS: [&str; 6] = [
    "Item code",
    "Description",
    "Quantity",
    "Unit",
    "Unit price",
    "Amount",
];

const STATEMENT_COLS: [&str; 6] = ["Date", "Document", "", "", "Amount", "Balance"];

impl Sheet {
    pub fn new(d: &Doc, x: Extras) -> Sheet {
        let head = x.letterhead.unwrap_or_default();
        let money = |s: &str| group(s, 2);
        let statement = d.spec.kind == "supplier_statement";
        let mut totals = vec![];
        if statement {
            totals.push(("Opening balance".to_string(), money(&d.net)));
            totals.push((
                format!("Closing balance {}", d.currency),
                money(d.total.as_deref().unwrap_or("")),
            ));
        } else if d.total.is_some() {
            totals.push(("Subtotal".to_string(), money(&d.net)));
            if let Some(t) = &d.tax {
                totals.push(("Tax".into(), money(t)));
            }
            totals.push((
                format!("Total {}", d.currency),
                money(d.total.as_deref().unwrap_or("")),
            ));
        } else {
            totals.push((format!("Total {}", d.currency), money(&d.net)));
        }
        let wanted: &[(&str, Option<&str>)] = match d.spec.kind {
            "supplier_statement" => &[],
            "customer_invoice" => &[
                ("Prepared by", Some("prepared")),
                ("Authorised by", Some("posted")),
            ],
            "purchase_order" => &[
                ("Prepared by", Some("prepared")),
                ("Authorised by", Some("approved")),
            ],
            _ => &[
                ("Prepared by", Some("prepared")),
                ("Authorised by", Some("approved")),
                ("Customer acceptance", None),
            ],
        };
        let signs = wanted
            .iter()
            .map(|(label, action)| {
                let people = x
                    .signers
                    .iter()
                    .filter(|s| Some(s.action.as_str()) == *action)
                    .map(|s| SignPerson {
                        text: format!(
                            "{}{}, {}",
                            s.name,
                            if s.roles.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", s.roles.join(", "))
                            },
                            s.at.format("%d %b %Y")
                        ),
                        image: s.image.clone(),
                    })
                    .collect();
                (label.to_string(), people)
            })
            .collect();
        let status = {
            let s = d.status.replace('_', " ");
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        };
        Sheet {
            title: d.spec.label.to_string(),
            number: d.number.clone(),
            date: nice_date(&d.date),
            partner_label: d.spec.partner.to_string(),
            partner: d.partner_name.clone(),
            facts: vec![
                if statement {
                    ("Period".into(), d.status.clone())
                } else {
                    ("Status".into(), status)
                },
                ("Currency".into(), d.currency.clone()),
            ],
            cols: if statement { STATEMENT_COLS } else { COLS },
            lines: d
                .lines
                .iter()
                .map(|l| {
                    [
                        l.sku.clone(),
                        l.name.clone(),
                        group(&l.qty, 0),
                        l.unit.clone(),
                        money(&l.price),
                        money(&l.amount),
                    ]
                })
                .collect(),
            totals,
            signs,
            head,
        }
    }
}

fn picture(bytes: &[u8]) -> Option<Image> {
    let data: krilla::Data = bytes.to_vec().into();
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Image::from_png(data, true).ok()
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Image::from_jpeg(data, true).ok()
    } else {
        None
    }
}

/// Fits an image into `max_w` x `max_h` points, keeping its shape.
fn fit(img: &Image, max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = img.size();
    let s = (max_w / w as f32).min(max_h / h as f32);
    (w as f32 * s, h as f32 * s)
}

pub(crate) fn layout(s: &Sheet, with_images: bool) -> Layout {
    let accent = colour(&s.head.accent);
    let running = format!("{} {}", s.title, s.number);
    let mut p = Pen {
        pages: vec![],
        y: M,
        running: &running,
    };
    p.page();
    let mut images: Vec<Image> = vec![];
    let right = W - M;

    // Letterhead: logo and organisation on the left, the document on the right.
    let mut x = M;
    if let Some(img) = s
        .head
        .logo
        .as_deref()
        .filter(|_| with_images)
        .and_then(picture)
    {
        let (w, h) = fit(&img, 113.0, 51.0);
        images.push(img);
        p.op(Op::Image {
            idx: images.len() - 1,
            x,
            y: p.y,
            w,
            h,
        });
        x += w + 10.0;
    }
    let top = p.y;
    let mut ly = top + 12.0;
    let org_w = (right - x) * 0.55;
    for (i, l) in std::iter::once(s.head.name.as_str())
        .chain(s.head.address.iter().map(String::as_str))
        .chain(Some(s.head.tax_number.as_str()))
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        for row in wrap(l, if i == 0 { 12.0 } else { 9.0 }, org_w) {
            p.text(x, ly, if i == 0 { 12.0 } else { 9.0 }, INK, &row);
            ly += if i == 0 { 15.0 } else { 11.5 };
        }
    }
    p.right(right, top + 16.0, 18.0, accent, &s.title.to_uppercase());
    p.right(right, top + 33.0, 12.0, INK, &s.number);
    p.right(right, top + 46.0, 9.0, INK, &s.date);
    p.y = ly.max(top + 56.0).max(p.y + 0.0) + 4.0;
    p.rect(M, p.y, right - M, 2.0, accent);
    p.y += 18.0;

    // Party and facts.
    p.text(M, p.y, 7.5, GREY, &s.partner_label.to_uppercase());
    p.y += 12.0;
    for row in wrap(&s.partner, 10.5, right - M) {
        p.text(M, p.y, 10.5, INK, &row);
        p.y += 13.0;
    }
    p.y += 4.0;
    let mut fx = M;
    for (k, v) in s.facts.iter().filter(|(_, v)| !v.is_empty()) {
        p.text(fx, p.y, 7.5, GREY, &k.to_uppercase());
        p.text(fx, p.y + 11.0, 9.5, INK, v);
        fx += width(v, 9.5).max(width(k, 7.5)) + 28.0;
    }
    p.y += 30.0;

    // Lines table, header repeated on every page.
    let nums = [62.0, 62.0, 36.0, 88.0, 100.0];
    let widths = [
        nums[0],
        (right - M) - nums.iter().sum::<f32>(),
        nums[1],
        nums[2],
        nums[3],
        nums[4],
    ];
    let xs: Vec<f32> = widths
        .iter()
        .scan(M, |a, w| {
            let at = *a;
            *a += w;
            Some(at)
        })
        .collect();
    let right_aligned = |c: usize| matches!(c, 2 | 4 | 5);
    let header = |p: &mut Pen| {
        p.rect(M, p.y, right - M, 17.0, accent);
        for (c, name) in s.cols.iter().enumerate() {
            if right_aligned(c) {
                p.right(
                    xs[c] + widths[c] - 5.0,
                    p.y + 12.0,
                    8.0,
                    [255, 255, 255],
                    name,
                );
            } else {
                p.text(xs[c] + 5.0, p.y + 12.0, 8.0, [255, 255, 255], name);
            }
        }
        p.y += 17.0;
    };
    header(&mut p);
    for row in &s.lines {
        let cells: Vec<Vec<String>> = (0..6)
            .map(|c| {
                if c == 0 || c == 1 || c == 3 {
                    wrap(&row[c], 9.0, widths[c] - 10.0)
                } else {
                    vec![row[c].clone()]
                }
            })
            .collect();
        let h = cells.iter().map(Vec::len).max().unwrap_or(1) as f32 * 11.5 + 8.0;
        if p.need(h) {
            header(&mut p);
        }
        for (c, rows) in cells.iter().enumerate() {
            for (i, t) in rows.iter().enumerate() {
                let y = p.y + 13.0 + i as f32 * 11.5;
                if right_aligned(c) {
                    // A number wider than its column shrinks instead of running into the next one.
                    let size = (9.0_f32).min(9.0 * (widths[c] - 8.0) / width(t, 9.0).max(1.0));
                    p.right(xs[c] + widths[c] - 5.0, y, size, INK, t);
                } else {
                    p.text(xs[c] + 5.0, y, 9.0, INK, t);
                }
            }
        }
        p.y += h;
        p.rect(M, p.y - 0.5, right - M, 0.5, [204, 204, 204]);
    }

    // Totals, kept together.
    p.y += 6.0;
    p.need(s.totals.len() as f32 * 15.0 + 8.0);
    let (lx, rx) = (right - 190.0, right);
    for (i, (k, v)) in s.totals.iter().enumerate() {
        let last = i + 1 == s.totals.len();
        if last {
            p.rect(lx, p.y, rx - lx, 1.0, accent);
            p.y += 3.0;
        }
        let size = if last { 11.0 } else { 9.5 };
        p.y += 12.0;
        p.text(lx, p.y, size, if last { INK } else { GREY }, k);
        p.right(rx, p.y, size, INK, v);
        p.y += 3.0;
    }
    p.y += 10.0;

    if let Some(t) = s.head.terms.as_deref().filter(|t| !t.trim().is_empty()) {
        let rows = wrap(t, 8.5, right - M);
        p.need(24.0 + rows.len().min(3) as f32 * 11.0);
        p.text(M, p.y + 8.0, 7.5, GREY, "TERMS");
        p.y += 20.0;
        for row in rows {
            p.need(11.0);
            p.text(M, p.y, 8.5, INK, &row);
            p.y += 11.0;
        }
        p.y += 8.0;
    }

    // Signed by: one column per line; image, name, role and date above the rule.
    if !s.signs.is_empty() {
        let n = s.signs.len() as f32;
        let colw = ((right - M) - 24.0 * (n - 1.0)) / n;
        let people: Vec<Vec<Placed>> = s
            .signs
            .iter()
            .map(|(_, ps)| {
                ps.iter()
                    .map(|sp| {
                        let img = sp
                            .image
                            .as_deref()
                            .filter(|_| with_images)
                            .and_then(picture)
                            .map(|i| {
                                let (w, h) = fit(&i, colw, 36.0);
                                images.push(i);
                                (images.len() - 1, w, h)
                            });
                        (wrap(&sp.text, 8.0, colw), img)
                    })
                    .collect()
            })
            .collect();
        let col_h = |c: &Vec<Placed>| {
            c.iter()
                .map(|(t, i)| t.len() as f32 * 10.0 + i.map_or(0.0, |i| i.2 + 2.0) + 3.0)
                .sum::<f32>()
        };
        let tallest = people.iter().map(col_h).fold(0.0, f32::max);
        let need = tallest + 40.0;
        p.y += 14.0;
        p.need(need);
        let base = p.y;
        for (c, (label, _)) in s.signs.iter().enumerate() {
            let cx = M + c as f32 * (colw + 24.0);
            // Every column ends at the same rule, so short and tall columns line up.
            let mut y = base + tallest - col_h(&people[c]);
            for (t, img) in &people[c] {
                if let Some((idx, w, h)) = img {
                    p.op(Op::Image {
                        idx: *idx,
                        x: cx,
                        y,
                        w: *w,
                        h: *h,
                    });
                    y += h + 2.0;
                }
                for row in t {
                    y += 10.0;
                    p.text(cx, y, 8.0, INK, row);
                }
                y += 3.0;
            }
            let rule = base + tallest + 8.0;
            p.rect(cx, rule, colw, 0.75, INK);
            p.text(cx, rule + 11.0, 8.0, GREY, label);
        }
        p.y = base + need;
    }

    // Footer text and page numbers, now that the page count is known.
    let total = p.pages.len();
    let foot = s.head.footer.clone();
    for (i, page) in p.pages.iter_mut().enumerate() {
        let mut put = |x: f32, text: &str, right_edge: bool| {
            let x = if right_edge { x - width(text, 8.0) } else { x };
            page.push(Op::Text {
                x,
                y: H - 26.0,
                size: 8.0,
                rgb: GREY,
                text: text.to_string(),
            });
        };
        put(right, &format!("Page {} of {total}", i + 1), true);
        if let Some(f) = wrap(&foot, 8.0, right - M - 90.0)
            .first()
            .filter(|f| !f.is_empty())
        {
            put(M, f, false);
        }
    }
    Layout {
        pages: p.pages,
        images,
    }
}

/// Zero-width, bidi, variation-selector and other format characters: named as `U+XXXX` in the warning, never put in the page raw.
fn invisible(c: char) -> bool {
    matches!(c as u32,
        0xAD | 0x61C | 0x180E | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF
        | 0xFFF9..=0xFFFB | 0xE0000..=0xE007F | 0xE0100..=0xE01EF)
}

/// The characters of the sheet's text that the bundled font cannot draw (they print as "?"), each once, in order: the first 20
/// and how many more there are. Invisible ones are named `U+XXXX`. Read from the real layout, so the letterhead, signers and every
/// line are covered.
pub(crate) fn unsupported(s: &Sheet) -> (Vec<String>, usize) {
    let mut found = std::collections::BTreeSet::new();
    for op in layout(s, false).pages.iter().flatten() {
        if let Op::Text { text, .. } = op {
            found.extend(
                text.chars()
                    .filter(|c| !c.is_control() && !METRICS.cmap.contains_key(&(*c as u32))),
            );
        }
    }
    let more = found.len().saturating_sub(20);
    let named = found
        .into_iter()
        .take(20)
        .map(|c| {
            if invisible(c) {
                format!("U+{:04X}", c as u32)
            } else {
                c.to_string()
            }
        })
        .collect();
    (named, more)
}

fn render(l: &Layout, title: &str) -> Result<Vec<u8>, String> {
    let font = Font::new(FONT.into(), 0).ok_or("font")?;
    let mut doc = Document::new();
    doc.set_metadata(
        Metadata::new()
            .title(title.to_string())
            .creator("Atlas".into()),
    );
    let fill = |c: [u8; 3]| Fill {
        paint: rgb::Color::new(c[0], c[1], c[2]).into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    };
    for ops in &l.pages {
        let mut page = doc.start_page_with(PageSettings::from_wh(W, H).ok_or("page")?);
        let mut s = page.surface();
        for op in ops {
            match op {
                Op::Rect { x, y, w, h, rgb } => {
                    let r = Rect::from_xywh(*x, *y, *w, *h).ok_or("rect")?;
                    let mut b = PathBuilder::new();
                    b.push_rect(r);
                    s.set_fill(Some(fill(*rgb)));
                    s.draw_path(&b.finish().ok_or("path")?);
                }
                Op::Text {
                    x,
                    y,
                    size,
                    rgb,
                    text,
                } => {
                    let mut glyphs = vec![];
                    let mut at = 0;
                    for c in text.chars() {
                        let n = c.len_utf8();
                        if let Some((g, a)) = METRICS.glyph(c) {
                            glyphs.push(KrillaGlyph::new(
                                GlyphId::new(u32::from(g)),
                                a,
                                0.0,
                                0.0,
                                0.0,
                                at..at + n,
                                None,
                            ));
                        }
                        at += n;
                    }
                    s.set_fill(Some(fill(*rgb)));
                    s.draw_glyphs(
                        Point::from_xy(*x, *y),
                        &glyphs,
                        font.clone(),
                        text,
                        *size,
                        false,
                    );
                }
                Op::Image { idx, x, y, w, h } => {
                    s.push_transform(&Transform::from_translate(*x, *y));
                    s.draw_image(l.images[*idx].clone(), Size::from_wh(*w, *h).ok_or("size")?);
                    s.pop();
                }
            }
        }
        s.finish();
        page.finish();
    }
    doc.finish().map_err(|e| format!("{e:?}"))
}

/// The PDF bytes. A picture that cannot be decoded (a corrupt upload) is left out rather than blocking the mail.
pub(crate) fn build(s: &Sheet) -> Result<Vec<u8>, String> {
    let title = format!("{} {}", s.title, s.number);
    match render(&layout(s, true), &title) {
        Ok(b) => Ok(b),
        Err(e) => {
            tracing::warn!(error = %e, "PDF with pictures failed, retrying without them");
            render(&layout(s, false), &title)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(n: usize) -> Sheet {
        Sheet {
            title: "Purchase order".into(),
            number: "PO-000042".into(),
            date: "23 Dec 2026".into(),
            partner_label: "Supplier".into(),
            partner: "Zoë Müller & Søn, São Paulo ₹".into(),
            facts: vec![("Status".into(), "Approved".into()), ("Currency".into(), "INR".into())],
            cols: COLS,
            lines: (1..=n)
                .map(|i| {
                    [
                        format!("SKU-{i}"),
                        format!("Café table number {i} with a very long description that has to wrap onto a second line ₹"),
                        "10".into(),
                        "KG".into(),
                        "12.50".into(),
                        "125.00".into(),
                    ]
                })
                .collect(),
            totals: vec![("Subtotal".into(), "12,34,567.00".into()), ("Total INR".into(), "12,34,567.00".into())],
            signs: vec![("Prepared by".into(), vec![]), ("Customer acceptance".into(), vec![])],
            head: Letterhead { name: "Acme Ltd".into(), accent: "#1f4e79".into(), footer: "Acme, Chennai".into(), ..Default::default() },
        }
    }

    #[test]
    fn grouping_follows_en_in_and_never_uses_floats() {
        assert_eq!(group("1234567.5", 2), "12,34,567.50");
        assert_eq!(group("999", 0), "999");
        assert_eq!(group("1000", 0), "1,000");
        assert_eq!(group("-100000.00", 2), "-1,00,000.00");
        assert_eq!(group("0.1", 2), "0.10");
    }

    #[test]
    fn rupee_sign_and_accents_have_real_glyphs() {
        for c in ['₹', 'é', 'ü', 'ñ', 'ø', 'Ç'] {
            let q = METRICS.glyph('?').unwrap().0;
            assert_ne!(METRICS.glyph(c).unwrap().0, q, "{c}");
        }
        assert!(width("₹ 100", 10.0) > 0.0);
    }

    #[test]
    fn characters_the_font_cannot_draw_are_named_and_latin_text_is_not() {
        // The test sheet is Latin with accents and the rupee sign: nothing to warn about.
        assert!(unsupported(&sheet(2)).0.is_empty());
        let mut s = sheet(1);
        s.partner = "श्री राम Traders 日本".into();
        s.lines[0][1] = "Café ₹ मेज़".into();
        let got = unsupported(&s).0;
        for c in ["श", "र", "म", "日", "本", "ज"] {
            assert!(got.contains(&c.to_string()), "{c} in {got:?}");
        }
        assert!(
            !got.iter()
                .any(|c| matches!(c.as_str(), "é" | "₹" | "T" | " ")),
            "{got:?}"
        );
        // A letterhead name is covered too, and each character is named once.
        s.head.name = "अ अ".into();
        assert_eq!(unsupported(&s).0.iter().filter(|c| *c == "अ").count(), 1);
    }

    #[test]
    fn invisible_characters_are_named_by_code_and_a_long_list_says_how_many_more() {
        let mut s = sheet(1);
        // A bidi override and a variation selector are never put in the page raw.
        s.partner = "Acme \u{202e}evil\u{202c} \u{fe0f}".into();
        let (got, more) = unsupported(&s);
        assert!(
            got.iter()
                .all(|c| !c.contains('\u{202e}') && !c.contains('\u{fe0f}')),
            "{got:?}"
        );
        assert!(got.contains(&"U+202E".to_string()), "{got:?} {more}");
        // 30 distinct CJK characters: 20 are listed, 10 more are counted.
        s.partner = (0x4e00u32..0x4e00 + 30)
            .filter_map(char::from_u32)
            .collect();
        s.head.name = String::new();
        let (got, more) = unsupported(&s);
        assert_eq!((got.len(), more), (20, 10));
    }

    #[test]
    fn a_short_document_is_one_page_with_number_amount_and_page_count() {
        let l = layout(&sheet(2), true);
        assert_eq!(l.pages.len(), 1);
        let t = l.texts(0);
        for want in [
            "PO-000042",
            "12,34,567.00",
            "Page 1 of 1",
            "Item code",
            "Prepared by",
            "Customer acceptance",
        ] {
            assert!(t.contains(&want), "{want} in {t:?}");
        }
        let pdf = build(&sheet(2)).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(
            pdf.windows(9).any(|w| w == b"PO-000042"),
            "title in the info dictionary"
        );
    }

    #[test]
    fn a_long_document_paginates_with_the_header_repeated_and_page_numbers() {
        let s = sheet(120);
        let l = layout(&s, true);
        let n = l.pages.len();
        assert!(n >= 3, "{n}");
        for i in 0..n {
            let t = l.texts(i);
            assert!(t.contains(&"Item code"), "header on page {}", i + 1);
            assert!(t.iter().any(|x| *x == format!("Page {} of {n}", i + 1)));
        }
        let all: Vec<&str> = (0..n).flat_map(|i| l.texts(i)).collect();
        assert!(all.contains(&"SKU-1") && all.contains(&"SKU-120"));
        assert_eq!(
            all.iter().filter(|x| **x == "12,34,567.00").count(),
            2,
            "totals once"
        );
        let pdf = build(&s).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pdf.len() < MAX_PDF_BYTES);
    }

    #[test]
    fn a_long_unbroken_word_is_cut_and_a_bad_picture_does_not_block() {
        assert!(wrap(&"x".repeat(300), 9.0, 100.0).len() > 3);
        let mut s = sheet(1);
        s.head.logo = Some(b"\x89PNG\r\n\x1a\nnot really a png".to_vec());
        s.signs[0].1.push(SignPerson {
            text: "A B, 01 Jan 2026".into(),
            image: Some(vec![0xFF, 0xD8, 0xFF, 1, 2, 3]),
        });
        assert!(build(&s).unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn a_real_signature_image_is_embedded() {
        // A valid 1x1 PNG.
        let png = base64_png();
        let mut s = sheet(1);
        s.signs[0].1.push(SignPerson {
            text: "A B, 01 Jan 2026".into(),
            image: Some(png),
        });
        let l = layout(&s, true);
        assert_eq!(l.images.len(), 1);
        assert!(l.pages[0].iter().any(|o| matches!(o, Op::Image { .. })));
        let pdf = build(&s).unwrap();
        assert!(pdf.windows(6).any(|w| w == b"/Image"), "image object");
    }

    fn base64_png() -> Vec<u8> {
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x38, 0x21, 0x27, 0xF7, 0x1F, 0x00, 0x04, 0xBA, 0x02, 0x04, 0x3E, 0x57,
            0x1F, 0xC7, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ]
    }
}
