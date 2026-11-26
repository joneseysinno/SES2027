//! Invoice PDF, drawn with the PDF built-in fonts so nothing needs bundling.
//!
//! The text is limited to what those fonts hold (Latin-1 range); anything else
//! prints as `?`.

use std::io::BufWriter;

use printpdf::{
    BuiltinFont, Color, IndirectFontRef, Line, Mm, PdfDocument, PdfDocumentReference,
    PdfLayerReference, Point, Rgb,
};

use crate::dto::*;
use ses_ports::fmt::{fmt_money, hours_minutes};

/// Who is billing. Printed at the top of every invoice.
#[derive(Debug, Clone)]
pub struct Company {
    pub name: String,
    pub address: Vec<String>,
}

impl Default for Company {
    fn default() -> Self {
        Self {
            name: "SES Structural Engineering".into(),
            address: Vec::new(),
        }
    }
}

const PAGE_W: f32 = 210.0;
const PAGE_H: f32 = 297.0;
const LEFT: f32 = 18.0;
const RIGHT: f32 = 192.0;
const BOTTOM: f32 = 22.0;
const TOP: f32 = 278.0;

struct Canvas {
    doc: PdfDocumentReference,
    layer: PdfLayerReference,
    regular: IndirectFontRef,
    bold: IndirectFontRef,
    y: f32,
    page: u32,
}

impl Canvas {
    fn new(title: &str) -> Result<Self, String> {
        let (doc, page, layer) = PdfDocument::new(title, Mm(PAGE_W), Mm(PAGE_H), "page 1");
        let regular = doc
            .add_builtin_font(BuiltinFont::Helvetica)
            .map_err(|e| e.to_string())?;
        let bold = doc
            .add_builtin_font(BuiltinFont::HelveticaBold)
            .map_err(|e| e.to_string())?;
        let layer = doc.get_page(page).get_layer(layer);
        Ok(Self {
            doc,
            layer,
            regular,
            bold,
            y: TOP,
            page: 1,
        })
    }

    fn new_page(&mut self) {
        self.text_right(&format!("Page {}", self.page), 8.0, RIGHT, 12.0, false);
        self.page += 1;
        let (page, layer) =
            self.doc
                .add_page(Mm(PAGE_W), Mm(PAGE_H), format!("page {}", self.page));
        self.layer = self.doc.get_page(page).get_layer(layer);
        self.y = TOP;
    }

    fn text(&self, s: &str, size: f32, x: f32, y: f32, bold: bool) {
        let font = if bold { &self.bold } else { &self.regular };
        self.layer.use_text(clean(s), size, Mm(x), Mm(y), font);
    }

    fn text_right(&self, s: &str, size: f32, right: f32, y: f32, bold: bool) {
        let s = clean(s);
        self.text(&s, size, right - text_width(&s, size, bold), y, bold);
    }

    fn rule(&self, y: f32, from: f32, to: f32, grey: f32) {
        self.layer
            .set_outline_color(Color::Rgb(Rgb::new(grey, grey, grey, None)));
        self.layer.set_outline_thickness(0.4);
        self.layer.add_line(Line {
            points: vec![
                (Point::new(Mm(from), Mm(y)), false),
                (Point::new(Mm(to), Mm(y)), false),
            ],
            is_closed: false,
        });
    }

    /// Start a new page if fewer than `needed` mm remain.
    fn ensure(&mut self, needed: f32) -> bool {
        if self.y - needed < BOTTOM {
            self.new_page();
            true
        } else {
            false
        }
    }
}

/// Helvetica is proportional; this is close enough to right-align figures.
fn text_width(s: &str, size: f32, bold: bool) -> f32 {
    let em: f32 = s
        .chars()
        .map(|c| match c {
            '0'..='9' | '$' => 0.556,
            '.' | ',' | ':' | ' ' | '\'' => 0.278,
            '-' | '(' | ')' => 0.333,
            'i' | 'l' | 'j' | 't' | 'f' | 'I' => 0.25,
            'm' | 'w' | 'M' | 'W' => 0.85,
            c if c.is_ascii_uppercase() => 0.68,
            _ => 0.54,
        })
        .sum();
    em * size * 0.3528 * if bold { 1.05 } else { 1.0 }
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            ' '..='~' => c,
            '\u{2013}' | '\u{2014}' => '-',
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            _ => '?',
        })
        .collect()
}

fn wrap(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in clean(text).split_whitespace() {
        let word: String = word.chars().take(max_chars).collect();
        if !current.is_empty() && current.len() + 1 + word.len() > max_chars {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(&word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub fn render(detail: &InvoiceDetail, company: &Company) -> Result<Vec<u8>, String> {
    let s = &detail.summary;
    let title = match &s.number {
        Some(n) => format!("Invoice {n}"),
        None => format!("Draft invoice {}", s.project_code),
    };
    let mut c = Canvas::new(&title)?;

    // --- header ---
    c.text(&company.name, 16.0, LEFT, c.y, true);
    let mut y = c.y - 6.0;
    for line in &company.address {
        c.text(line, 9.0, LEFT, y, false);
        y -= 4.2;
    }
    c.text_right("INVOICE", 22.0, RIGHT, TOP, true);
    c.text_right(
        s.number.as_deref().unwrap_or("DRAFT"),
        12.0,
        RIGHT,
        TOP - 8.0,
        false,
    );
    let stamp = match s.status {
        InvoiceStatus::Draft => Some("DRAFT - not yet issued"),
        InvoiceStatus::Void => Some("VOID"),
        InvoiceStatus::Paid => Some("PAID IN FULL"),
        _ => None,
    };
    if let Some(stamp) = stamp {
        c.text_right(stamp, 11.0, RIGHT, TOP - 14.0, true);
    }
    c.y = y.min(TOP - 20.0) - 6.0;

    // --- parties and dates ---
    let block_top = c.y;
    c.text("BILL TO", 8.0, LEFT, block_top, true);
    c.text(&s.client_name, 11.0, LEFT, block_top - 5.5, true);
    let mut by = block_top - 10.5;
    if !detail.client_email.is_empty() {
        c.text(&detail.client_email, 9.0, LEFT, by, false);
        by -= 4.5;
    }
    c.text(
        &format!("Project: {} - {}", s.project_code, s.project_name),
        9.0,
        LEFT,
        by,
        false,
    );
    by -= 4.5;

    let label_x = 128.0;
    let rows: Vec<(&str, String)> = vec![
        ("Issued", s.issue_date.clone().unwrap_or_else(|| "-".into())),
        ("Due", s.due_date.clone().unwrap_or_else(|| "-".into())),
        ("Terms", format!("Net {} days", detail.terms_days)),
    ];
    let mut dy = block_top;
    for (label, value) in rows {
        c.text(label, 9.0, label_x, dy, true);
        c.text_right(&value, 9.0, RIGHT, dy, false);
        dy -= 4.8;
    }
    c.y = by.min(dy) - 8.0;

    // --- line items ---
    let header = |c: &Canvas, y: f32| {
        c.text("Date", 8.5, LEFT, y, true);
        c.text("Who", 8.5, 40.0, y, true);
        c.text("Description", 8.5, 72.0, y, true);
        c.text_right("Hours", 8.5, 150.0, y, true);
        c.text_right("Rate", 8.5, 169.0, y, true);
        c.text_right("Amount", 8.5, RIGHT, y, true);
        c.rule(y - 1.8, LEFT, RIGHT, 0.2);
    };
    header(&c, c.y);
    c.y -= 6.5;

    let mut total_minutes = 0u32;
    for line in &detail.lines {
        let desc = wrap(&line.description, 46);
        let height = desc.len() as f32 * 4.1 + 1.6;
        if c.ensure(height + 4.0) {
            header(&c, c.y);
            c.y -= 6.5;
        }
        c.text(&line.date, 8.5, LEFT, c.y, false);
        c.text(
            &line.person_name.chars().take(16).collect::<String>(),
            8.5,
            40.0,
            c.y,
            false,
        );
        for (i, text) in desc.iter().enumerate() {
            c.text(text, 8.5, 72.0, c.y - i as f32 * 4.1, false);
        }
        c.text_right(&hours_minutes(line.minutes), 8.5, 150.0, c.y, false);
        c.text_right(&fmt_money(line.rate), 8.5, 169.0, c.y, false);
        c.text_right(&fmt_money(line.amount), 8.5, RIGHT, c.y, false);
        c.y -= height;
        total_minutes += line.minutes;
    }
    c.rule(c.y + 2.0, LEFT, RIGHT, 0.2);
    c.y -= 4.0;

    // --- totals ---
    c.ensure(34.0);
    c.text_right(
        &format!("{} hours", hours_minutes(total_minutes)),
        9.0,
        150.0,
        c.y,
        false,
    );
    let mut totals: Vec<(&str, String, bool)> = vec![("Total", fmt_money(s.total), true)];
    if !detail.payments.is_empty() || s.paid > rust_decimal::Decimal::ZERO {
        totals.push(("Paid", fmt_money(s.paid), false));
    }
    if matches!(
        s.status,
        InvoiceStatus::Issued | InvoiceStatus::Partial | InvoiceStatus::Paid
    ) {
        totals.push(("Balance due", fmt_money(s.balance), true));
    }
    for (label, value, bold) in totals {
        c.text(label, 10.0, 128.0, c.y, bold);
        c.text_right(&value, 10.0, RIGHT, c.y, bold);
        c.y -= 5.6;
    }
    c.y -= 4.0;

    // --- payments received ---
    if !detail.payments.is_empty() {
        c.ensure(10.0 + detail.payments.len() as f32 * 4.6);
        c.text("Payments received", 9.0, LEFT, c.y, true);
        c.y -= 5.0;
        for pay in &detail.payments {
            if c.ensure(8.0) {
                c.text("Payments received (continued)", 9.0, LEFT, c.y, true);
                c.y -= 5.0;
            }
            let method = PAYMENT_METHODS
                .iter()
                .find(|(id, _)| *id == pay.method)
                .map(|(_, l)| *l)
                .unwrap_or("Other");
            let reference = if pay.reference.is_empty() {
                String::new()
            } else {
                format!(" ({})", pay.reference)
            };
            c.text(
                &format!("{}  {method}{reference}", pay.date),
                8.5,
                LEFT,
                c.y,
                false,
            );
            c.text_right(&fmt_money(pay.amount), 8.5, RIGHT, c.y, false);
            c.y -= 4.6;
        }
        c.y -= 3.0;
    }

    // --- notes ---
    if !detail.notes.is_empty() {
        c.ensure(14.0);
        c.text("Notes", 9.0, LEFT, c.y, true);
        c.y -= 5.0;
        for line in wrap(&detail.notes, 100) {
            c.ensure(6.0);
            c.text(&line, 8.5, LEFT, c.y, false);
            c.y -= 4.2;
        }
    }
    if let Some(reason) = &detail.void_reason {
        c.ensure(10.0);
        c.text(&format!("Voided: {reason}"), 8.5, LEFT, c.y, true);
    }

    // Earlier pages were numbered as they filled; this numbers the last one.
    c.text_right(&format!("Page {}", c.page), 8.0, RIGHT, 12.0, false);

    let mut writer = BufWriter::new(Vec::new());
    c.doc.save(&mut writer).map_err(|e| e.to_string())?;
    writer.into_inner().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_on_words_and_never_returns_nothing() {
        assert_eq!(wrap("a b c", 3), vec!["a b", "c"]);
        assert_eq!(wrap("", 10), vec![String::new()]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd"]);
    }

    #[test]
    fn text_outside_latin1_is_replaced() {
        assert_eq!(clean("Caf\u{e9} \u{2014} ok"), "Caf? - ok");
    }
}
