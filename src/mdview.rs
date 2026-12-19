//! Kleiner Markdown-Renderer für die Projektbeschreibungen von Modrinth (Überschriften, Listen, Code, Links, Bilder, Tabellen).
use crate::theme::Palette;
use crate::ui::body;
use eframe::egui::{self, vec2, Color32, CursorIcon, RichText, Sense, Stroke};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use regex::Regex;

#[derive(Clone, Debug)]
pub enum Span {
    Text { text: String, bold: bool, italic: bool, strike: bool, code: bool, link: Option<String> },
    Break,
    Image { url: String, alt: String },
}

#[derive(Clone, Debug)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    Item { depth: usize, marker: String, spans: Vec<Span> },
    Code(String),
    Quote(Vec<Span>),
    Rule,
    Table(Vec<Vec<Vec<Span>>>),
}

fn https(u: &str) -> bool { u.starts_with("https://") || u.starts_with("http://") }

/// Alle Bild-URLs eines Dokuments (zum Vorladen).
pub fn image_urls(blocks: &[Block]) -> Vec<String> {
    fn spans(v: &[Span], out: &mut Vec<String>) { for s in v { if let Span::Image { url, .. } = s { out.push(url.clone()); } } }
    let mut out = vec![];
    for b in blocks {
        match b {
            Block::Heading(_, s) | Block::Para(s) | Block::Quote(s) | Block::Item { spans: s, .. } => spans(s, &mut out),
            Block::Table(rows) => for r in rows { for c in r { spans(c, &mut out); } },
            _ => {}
        }
    }
    out
}

fn html_spans(h: &str, out: &mut Vec<Span>) {
    let img = Regex::new(r#"(?is)<img\b[^>]*?>"#).unwrap();
    let src = Regex::new(r#"(?is)\bsrc\s*=\s*["']([^"']+)["']"#).unwrap();
    let alt = Regex::new(r#"(?is)\balt\s*=\s*["']([^"']*)["']"#).unwrap();
    let br = Regex::new(r"(?i)<br\s*/?>").unwrap();
    let tag = Regex::new(r"(?s)<[^>]*>").unwrap();
    let mut rest = h.to_string();
    let mut parts: Vec<(usize, usize, Span)> = vec![];
    for m in img.find_iter(&rest) {
        let t = m.as_str();
        if let Some(c) = src.captures(t) {
            let u = c[1].to_string();
            if https(&u) { parts.push((m.start(), m.end(), Span::Image { url: u, alt: alt.captures(t).map(|a| a[1].to_string()).unwrap_or_default() })); }
            else { parts.push((m.start(), m.end(), Span::Break)); parts.pop(); }
        }
    }
    let mut pos = 0;
    let push_text = |s: &str, out: &mut Vec<Span>| {
        let s = br.replace_all(s, "\n");
        let s = tag.replace_all(&s, "");
        let s = s.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">");
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 { out.push(Span::Break); }
            let l = line.trim();
            if !l.is_empty() { out.push(Span::Text { text: format!("{l} "), bold: false, italic: false, strike: false, code: false, link: None }); }
        }
    };
    for (a, b, sp) in parts {
        push_text(&rest[pos..a], out);
        out.push(sp);
        pos = b;
    }
    rest = rest[pos..].to_string();
    push_text(&rest, out);
}

pub fn parse(md: &str) -> Vec<Block> {
    let md: String = md.chars().take(200_000).collect();
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let mut blocks: Vec<Block> = vec![];
    let mut cur: Vec<Span> = vec![];
    let (mut bold, mut italic, mut strike) = (0u32, 0u32, 0u32);
    let mut link: Option<String> = None;
    let mut lists: Vec<Option<u64>> = vec![];
    let mut item_marker: Option<String> = None;
    let mut quote = 0u32;
    let mut heading: Option<u8> = None;
    let mut code: Option<String> = None;
    let mut image: Option<(String, String)> = None;
    let mut table: Vec<Vec<Vec<Span>>> = vec![];
    let mut row: Vec<Vec<Span>> = vec![];
    let mut in_table = false;

    fn flush(cur: &mut Vec<Span>, blocks: &mut Vec<Block>, lists: &[Option<u64>], marker: &mut Option<String>, quote: u32, heading: Option<u8>) {
        if cur.is_empty() { return; }
        let spans = std::mem::take(cur);
        if let Some(h) = heading { blocks.push(Block::Heading(h, spans)); }
        else if !lists.is_empty() { blocks.push(Block::Item { depth: lists.len() - 1, marker: marker.take().unwrap_or_default(), spans }); }
        else if quote > 0 { blocks.push(Block::Quote(spans)); }
        else { blocks.push(Block::Para(spans)); }
    }

    for ev in Parser::new_ext(&md, opts) {
        if blocks.len() > 3000 { break; }
        match ev {
            Event::Start(t) => match t {
                Tag::Heading { level, .. } => { heading = Some(match level { HeadingLevel::H1 => 1, HeadingLevel::H2 => 2, HeadingLevel::H3 => 3, _ => 4 }); }
                Tag::Strong => bold += 1,
                Tag::Emphasis => italic += 1,
                Tag::Strikethrough => strike += 1,
                Tag::Link { dest_url, .. } => link = Some(dest_url.to_string()),
                Tag::Image { dest_url, .. } => image = Some((dest_url.to_string(), String::new())),
                Tag::List(start) => { flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, None); lists.push(start); }
                Tag::Item => {
                    flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, None);
                    let m = match lists.last_mut() { Some(Some(n)) => { let s = format!("{n}."); *n += 1; s } _ => "•".to_string() };
                    item_marker = Some(m);
                }
                Tag::BlockQuote(_) => quote += 1,
                Tag::CodeBlock(k) => { let _ = matches!(k, CodeBlockKind::Fenced(_)); code = Some(String::new()); }
                Tag::Table(_) => { in_table = true; table.clear(); }
                Tag::TableHead | Tag::TableRow => row.clear(),
                _ => {}
            },
            Event::End(t) => match t {
                TagEnd::Heading(_) => { flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, heading); heading = None; }
                TagEnd::Paragraph => flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, None),
                TagEnd::Strong => bold = bold.saturating_sub(1),
                TagEnd::Emphasis => italic = italic.saturating_sub(1),
                TagEnd::Strikethrough => strike = strike.saturating_sub(1),
                TagEnd::Link => link = None,
                TagEnd::Image => {
                    if let Some((u, a)) = image.take() { if https(&u) { cur.push(Span::Image { url: u, alt: a }); } }
                }
                TagEnd::Item => flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, None),
                TagEnd::List(_) => { lists.pop(); }
                TagEnd::BlockQuote(_) => { flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, None); quote = quote.saturating_sub(1); }
                TagEnd::CodeBlock => { if let Some(c) = code.take() { blocks.push(Block::Code(c.trim_end().to_string())); } }
                TagEnd::TableCell => row.push(std::mem::take(&mut cur)),
                TagEnd::TableHead | TagEnd::TableRow => table.push(std::mem::take(&mut row)),
                TagEnd::Table => { in_table = false; blocks.push(Block::Table(std::mem::take(&mut table))); }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(c) = code.as_mut() { c.push_str(&t); }
                else if let Some((_, alt)) = image.as_mut() { alt.push_str(&t); }
                else { cur.push(Span::Text { text: t.to_string(), bold: bold > 0 || heading.is_some() && false, italic: italic > 0, strike: strike > 0, code: false, link: link.clone() }); }
            }
            Event::Code(t) => cur.push(Span::Text { text: t.to_string(), bold: false, italic: false, strike: false, code: true, link: link.clone() }),
            Event::SoftBreak => cur.push(Span::Text { text: " ".into(), bold: false, italic: false, strike: false, code: false, link: None }),
            Event::HardBreak => cur.push(Span::Break),
            Event::Rule => blocks.push(Block::Rule),
            Event::TaskListMarker(done) => { item_marker = Some(if done { "☑".into() } else { "☐".into() }); }
            Event::Html(h) => {
                let mut sp = vec![];
                html_spans(&h, &mut sp);
                if in_table || !lists.is_empty() { cur.extend(sp); }
                else if !sp.is_empty() { blocks.push(Block::Para(sp)); }
            }
            Event::InlineHtml(h) => html_spans(&h, &mut cur),
            _ => {}
        }
    }
    flush(&mut cur, &mut blocks, &lists, &mut item_marker, quote, None);
    blocks
}

type Tex<'a> = &'a dyn Fn(&str) -> Option<(egui::TextureId, [usize; 2])>;

fn text_span(ui: &mut egui::Ui, pal: &Palette, size: f32, base: Color32, bold: bool, s: &Span) {
    let Span::Text { text, bold: b, italic, strike, code, link } = s else { return };
    let mut rt = RichText::new(text).font(body(size)).color(base);
    if *code { rt = rt.code().size(size - 2.0).color(pal.text); }
    if *b || bold { rt = rt.strong().color(pal.text); }
    if *italic { rt = rt.italics(); }
    if *strike { rt = rt.strikethrough(); }
    if let Some(u) = link {
        let rt = rt.color(pal.accent_text).underline();
        let r = ui.add(egui::Label::new(rt).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand);
        if r.clicked() && https(u) { crate::util::open_url(u); }
    } else {
        ui.add(egui::Label::new(rt));
    }
}

fn spans_ui(ui: &mut egui::Ui, pal: &Palette, tex: Tex, spans: &[Span], size: f32, base: Color32, bold: bool) {
    let mut run: Vec<&Span> = vec![];
    let flush = |ui: &mut egui::Ui, run: &mut Vec<&Span>| {
        if run.is_empty() { return; }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
            for s in run.iter() {
                match s {
                    Span::Break => { ui.end_row(); }
                    other => text_span(ui, pal, size, base, bold, other),
                }
            }
        });
        run.clear();
    };
    for s in spans {
        if let Span::Image { url, alt } = s {
            flush(ui, &mut run);
            let key = format!("big:{url}");
            if let Some((id, [w, h])) = tex(&key) {
                let maxw = ui.available_width();
                let k = (maxw / w as f32).min(1.0).min(2.0);
                let sz = vec2(w as f32 * k, h as f32 * k);
                ui.add(egui::Image::new((id, sz)).rounding(egui::Rounding::same(6.0)));
            } else if !alt.is_empty() && false {
                ui.label(RichText::new(alt).color(pal.muted));
            }
        } else { run.push(s); }
    }
    flush(ui, &mut run);
}

pub fn render(ui: &mut egui::Ui, pal: &Palette, blocks: &[Block], tex: Tex) {
    ui.spacing_mut().item_spacing.y = 8.0;
    for b in blocks {
        match b {
            Block::Heading(l, s) => {
                let size = match l { 1 => 34.0, 2 => 28.0, 3 => 24.0, _ => 21.0 };
                ui.add_space(if *l <= 2 { 10.0 } else { 4.0 });
                spans_ui(ui, pal, tex, s, size, pal.text, true);
                if *l <= 2 { let y = ui.cursor().top(); ui.painter().line_segment([egui::pos2(ui.min_rect().left(), y), egui::pos2(ui.max_rect().right(), y)], Stroke::new(1.0_f32, pal.line())); ui.add_space(2.0); }
            }
            Block::Para(s) => spans_ui(ui, pal, tex, s, 19.0, pal.text2, false),
            Block::Item { depth, marker, spans } => {
                ui.horizontal_top(|ui| {
                    ui.add_space(8.0 + *depth as f32 * 24.0);
                    ui.allocate_ui(vec2(26.0, 20.0), |ui| { ui.label(RichText::new(marker).font(body(19.0)).color(pal.muted)); });
                    ui.vertical(|ui| spans_ui(ui, pal, tex, spans, 19.0, pal.text2, false));
                });
            }
            Block::Code(c) => {
                egui::Frame::none().fill(pal.ov(0.07)).rounding(egui::Rounding::same(8.0)).inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::horizontal().id_source(c.as_ptr() as usize).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(c).monospace().size(16.0).color(pal.text)).wrap(false));
                    });
                });
            }
            Block::Quote(s) => {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(4.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(r, egui::Rounding::same(2.0), pal.ov(0.25));
                    ui.vertical(|ui| spans_ui(ui, pal, tex, s, 19.0, pal.muted, false));
                });
            }
            Block::Rule => { let y = ui.cursor().top() + 4.0; ui.painter().line_segment([egui::pos2(ui.min_rect().left(), y), egui::pos2(ui.max_rect().right(), y)], Stroke::new(1.0_f32, pal.line())); ui.add_space(10.0); }
            Block::Table(rows) => {
                egui::Grid::new(("md-table", rows.len(), rows.first().map_or(0, |r| r.len()))).striped(false).spacing(vec2(24.0, 8.0)).show(ui, |ui| {
                    for (i, r) in rows.iter().enumerate() {
                        for c in r { ui.vertical(|ui| spans_ui(ui, pal, tex, c, 18.0, if i == 0 { pal.text } else { pal.text2 }, i == 0)); }
                        ui.end_row();
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_modrinth_style_markdown() {
        let md = "# Titel\n\nText mit **fett**, `code` und [Link](https://example.com).\n\n- eins\n- zwei\n  - innen\n\n1. a\n2. b\n\n<p align=\"center\"><img src=\"https://cdn.modrinth.com/x.png\" alt=\"x\"></p>\n\n![bild](https://example.com/b.png)\n\n```\nlet x = 1;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let b = parse(md);
        assert!(matches!(b[0], Block::Heading(1, _)));
        assert!(b.iter().any(|x| matches!(x, Block::Item { depth: 1, .. })));
        assert!(b.iter().any(|x| matches!(x, Block::Item { marker, .. } if marker == "2.")));
        assert!(b.iter().any(|x| matches!(x, Block::Code(c) if c == "let x = 1;")));
        assert!(b.iter().any(|x| matches!(x, Block::Table(r) if r.len() == 2)));
        let urls = image_urls(&b);
        assert_eq!(urls.len(), 2, "{urls:?}");
    }
}
