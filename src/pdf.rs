//! PDF export: the same drawing items the canvas paints, written as vector paths and real,
//! selectable text in the app's own font (Ubuntu Light, embedded as a subset).
//!
//! Text is laid out by egui's own text engine, exactly as on screen, and each glyph is placed
//! where egui would draw it, so wrapping, alignment and spacing match the canvas.

use crate::catalog::Catalog;
use crate::model::Diagram;
use crate::render::{self, Item, Palette};
use crate::shapes::Dash;
use eframe::egui::{
    self,
    epaint::text::{FontDefinitions, Fonts, LayoutJob, TextOptions},
    pos2, vec2, Align, Color32, FontFamily, FontId, Pos2, Rect, Vec2,
};
use pdf_writer::types::{CidFontType, FontFlags, LineCapStyle, LineJoinStyle, PageMode, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Ref, Str, TextStr};
use skrifa::{instance::LocationRef, instance::Size, FontRef, MetadataProvider};
use std::collections::BTreeMap;

/// The paper each diagram goes on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PageSize {
    /// A page just big enough for the diagram, one diagram unit to one point.
    #[default]
    Fit,
    A4,
    Letter,
}

impl PageSize {
    pub const ALL: [PageSize; 3] = [PageSize::Fit, PageSize::A4, PageSize::Letter];

    pub fn label(self) -> &'static str {
        match self {
            PageSize::Fit => "Fit to diagram",
            PageSize::A4 => "A4",
            PageSize::Letter => "Letter",
        }
    }

    /// Width and height in points, portrait.
    fn paper(self) -> Option<(f32, f32)> {
        match self {
            PageSize::Fit => None,
            PageSize::A4 => Some((595.28, 841.89)),
            PageSize::Letter => Some((612.0, 792.0)),
        }
    }
}

/// Space around the drawing on a page sized to fit it, in diagram units.
const FIT_MARGIN: f32 = 30.0;
/// Space around the drawing on A4 or Letter, in points.
const PAPER_MARGIN: f32 = 36.0;
/// How far egui slants italic glyphs: their top moves right by a quarter of their height.
const ITALIC_SLANT: f32 = 0.25;

/// Writes `diagrams` as one PDF, a page each, in order, with a bookmark per page named after its
/// diagram. `title` is the document's title.
pub fn export(diagrams: &[&Diagram], cat: &Catalog, page: PageSize, title: &str) -> Result<Vec<u8>, String> {
    if diagrams.is_empty() {
        return Err("No diagrams to export".into());
    }
    let mut w = Writer::new()?;
    let pal = Palette::light();
    let pages: Vec<PageOut> = diagrams.iter().map(|d| w.page(d, cat, &pal, page)).collect();
    w.finish(diagrams, pages, title)
}

/// One laid-out run of glyphs on a line of text.
struct Run {
    /// Text matrix: glyph size, direction and slant, and where the first glyph's baseline starts.
    matrix: [f32; 6],
    color: Color32,
    size: f32,
    /// Each glyph: its id in the original font, the text it stands for, and its offset along the
    /// line (none for the second and later glyphs of one character, which follow on).
    glyphs: Vec<(u16, String, Option<f32>)>,
}

enum Prepared<'a> {
    Poly(&'a Item),
    Text(Vec<Run>),
}

struct PageOut {
    width: f32,
    height: f32,
    content: Vec<u8>,
}

struct Font<'a> {
    face: FontRef<'a>,
    shaper: harfrust::Font,
    buffer: Option<harfrust::Buffer>,
    units_per_em: f32,
}

impl Font<'_> {
    /// The glyphs for a line of text, as egui's shaper picks them (so "fi" becomes one glyph):
    /// each with the byte offset of the first character it stands for.
    fn shape(&mut self, text: &str) -> Vec<(usize, u16)> {
        let mut buffer = self.buffer.take().unwrap_or_default();
        buffer.clear();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let shaper = harfrust::ShaperFont::new(&self.shaper);
        if harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::new()).is_err() {
            buffer.clear();
        }
        let out = buffer.glyph_infos().iter().map(|g| (g.cluster as usize, g.glyph_id as u16)).collect();
        self.buffer = Some(buffer);
        out
    }

    /// Advance width in thousandths of the font size, as PDF counts them.
    fn width(&self, gid: u16) -> f32 {
        let m = self.face.glyph_metrics(Size::unscaled(), LocationRef::default());
        m.advance_width(skrifa::GlyphId::new(gid as u32)).unwrap_or(0.0) * 1000.0 / self.units_per_em
    }
}

struct Writer<'a> {
    fonts: Fonts,
    font: Font<'a>,
    remap: subsetter::GlyphRemapper,
    /// New glyph id → (old glyph id, the text it stands for), in new-id order.
    used: Vec<(u16, String)>,
    /// Graphics states for translucent colours: (fill alpha, stroke alpha) → name.
    alphas: BTreeMap<(u8, u8), String>,
}

impl<'a> Writer<'a> {
    fn new() -> Result<Self, String> {
        let face = FontRef::new(epaint_default_fonts::UBUNTU_LIGHT).map_err(|e| format!("Couldn't read the font: {e}"))?;
        let units_per_em = face.metrics(Size::unscaled(), LocationRef::default()).units_per_em as f32;
        let shaper = harfrust::Font::new(harfrust::font::Blob::from(epaint_default_fonts::UBUNTU_LIGHT), 0).ok_or("Couldn't read the font")?;
        Ok(Self {
            fonts: Fonts::new(TextOptions::default(), FontDefinitions::default()),
            font: Font { face, shaper, buffer: None, units_per_em },
            remap: subsetter::GlyphRemapper::new(),
            used: vec![(0, String::new())],
            alphas: BTreeMap::new(),
        })
    }

    /// Lays one text item out the way `render::paint` does at 100 %, as runs of glyphs.
    #[allow(clippy::too_many_arguments)]
    fn layout_text(&mut self, pos: Pos2, anchor: egui::Align2, text: &str, size: f32, color: Color32, italic: bool, wrap: Option<f32>, vertical: bool, bounds: &mut Option<Rect>) -> Vec<Run> {
        if text.is_empty() {
            return vec![];
        }
        let font = FontId::new(size, FontFamily::Proportional);
        let mut job = LayoutJob::simple(text.to_string(), font, color, wrap.unwrap_or(f32::INFINITY));
        job.halign = anchor.x();
        if italic {
            job.sections[0].format.italics = true;
        }
        let galley = self.fonts.with_pixels_per_point(1.0).layout_job(job);
        let sz = galley.size();
        // `origin` is where the galley's (0, 0) lands; `u` runs along a line, `down` down the lines.
        let (origin, u, down) = if vertical {
            (pos + vec2(-sz.y / 2.0, sz.x / 2.0), vec2(0.0, -1.0), vec2(1.0, 0.0))
        } else {
            let rect = anchor.anchor_size(pos, sz);
            let x = match anchor.x() {
                Align::Center => rect.center().x,
                Align::Max => rect.right(),
                Align::Min => rect.left(),
            };
            (pos2(x, rect.top()), vec2(1.0, 0.0), vec2(0.0, 1.0))
        };
        let at = |p: Pos2| origin + u * p.x + down * p.y;
        let r = galley.rect;
        let corners = [at(r.left_top()), at(r.right_bottom())];
        let area = Rect::from_two_pos(corners[0], corners[1]);
        *bounds = Some(bounds.map_or(area, |b| b.union(area)));

        let up = -down;
        let slant = if italic { ITALIC_SLANT } else { 0.0 };
        let mut runs = vec![];
        for row in &galley.rows {
            // egui keeps one glyph per character (a ligature's later characters get empty ones),
            // so the shaper's clusters line up with them by byte offset.
            let line: String = row.row.glyphs.iter().map(|g| g.chr).collect();
            let starts: Vec<usize> = line.char_indices().map(|(b, _)| b).collect();
            let shaped = self.font.shape(&line);
            let mut glyphs = vec![];
            let mut start: Option<Pos2> = None;
            for (k, &(cluster, gid)) in shaped.iter().enumerate() {
                let Ok(i) = starts.binary_search(&cluster) else { continue };
                let follows = k > 0 && shaped[k - 1].0 == cluster;
                let end = shaped.iter().map(|g| g.0).filter(|c| *c > cluster).min().unwrap_or(line.len());
                let chars = &line[cluster..end];
                if gid == 0 || chars.chars().all(|c| c == '\n' || c == '\r') {
                    continue;
                }
                let local = row.pos + row.row.glyphs[i].pos.to_vec2();
                let first = *start.get_or_insert(local);
                if follows {
                    glyphs.push((gid, String::new(), None));
                } else {
                    glyphs.push((gid, chars.to_string(), Some(local.x - first.x)));
                }
            }
            let Some(first) = start else { continue };
            let p = at(first);
            let side = up + u * slant;
            runs.push(Run { matrix: [size * u.x, size * u.y, size * side.x, size * side.y, p.x, p.y], color, size, glyphs });
        }
        runs
    }

    fn page(&mut self, d: &Diagram, cat: &Catalog, pal: &Palette, page: PageSize) -> PageOut {
        let items = render::diagram_items(d, cat, pal);
        let mut bounds = d.bounds();
        let mut prepared = Vec::with_capacity(items.len());
        for it in &items {
            match it {
                Item::Poly { pts, .. } => {
                    for p in pts {
                        let r = Rect::from_min_max(*p, *p);
                        bounds = Some(bounds.map_or(r, |b| b.union(r)));
                    }
                    prepared.push(Prepared::Poly(it));
                }
                Item::Text { pos, anchor, text, size, color, italic, wrap, vertical } => {
                    let runs = self.layout_text(*pos, *anchor, text, *size, *color, *italic, *wrap, *vertical, &mut bounds);
                    prepared.push(Prepared::Text(runs));
                }
            }
        }

        // Page size, scale and where the drawing sits on it.
        let (width, height, scale, offset) = match bounds {
            None => {
                let (w, h) = page.paper().unwrap_or((595.28, 841.89));
                (w, h, 1.0, Vec2::ZERO)
            }
            Some(b) => match page.paper() {
                None => {
                    let b = b.expand(FIT_MARGIN);
                    (b.width(), b.height(), 1.0, -b.min.to_vec2())
                }
                Some((pw, ph)) => {
                    let (pw, ph) = if b.width() > b.height() { (ph, pw) } else { (pw, ph) };
                    let s = ((pw - 2.0 * PAPER_MARGIN) / b.width()).min((ph - 2.0 * PAPER_MARGIN) / b.height()).min(1.0);
                    let left = (pw - b.width() * s) / 2.0;
                    let top = (ph - b.height() * s) / 2.0;
                    (pw, ph, s, vec2(left / s, top / s) - b.min.to_vec2())
                }
            },
        };

        let mut c = Content::new();
        // Diagram coordinates run down the page; PDF's run up.
        c.transform([scale, 0.0, 0.0, -scale, offset.x * scale, height - offset.y * scale]);
        c.set_line_join(LineJoinStyle::RoundJoin);
        c.set_line_cap(LineCapStyle::ButtCap);
        for p in &prepared {
            match p {
                Prepared::Poly(Item::Poly { pts, closed, fill, stroke }) => self.poly(&mut c, pts, *closed, *fill, *stroke),
                Prepared::Poly(_) => {}
                Prepared::Text(runs) => self.text(&mut c, runs),
            }
        }
        PageOut { width, height, content: deflate(&c.finish()) }
    }

    fn alpha_state(&mut self, fill: u8, stroke: u8) -> String {
        let n = self.alphas.len();
        self.alphas.entry((fill, stroke)).or_insert_with(|| format!("A{n}")).clone()
    }

    fn poly(&mut self, c: &mut Content, pts: &[Pos2], closed: bool, fill: Option<Color32>, stroke: Option<(f32, Color32, Dash)>) {
        let fill = fill.filter(|f| closed && f.a() > 0 && pts.len() >= 3);
        let stroke = stroke.filter(|s| s.1.a() > 0 && pts.len() >= 2);
        if fill.is_none() && stroke.is_none() {
            return;
        }
        c.save_state();
        let fa = fill.map_or(255, |f| f.a());
        let sa = stroke.map_or(255, |s| s.1.a());
        if fa < 255 || sa < 255 {
            let name = self.alpha_state(fa, sa);
            c.set_parameters(Name(name.as_bytes()));
        }
        if let Some(f) = fill {
            let [r, g, b] = rgb(f);
            c.set_fill_rgb(r, g, b);
        }
        if let Some((w, col, dash)) = stroke {
            let [r, g, b] = rgb(col);
            c.set_stroke_rgb(r, g, b);
            c.set_line_width(w);
            match dash {
                Dash::Solid => {}
                Dash::Dashed => {
                    c.set_dash_pattern([7.0, 5.0], 0.0);
                }
                Dash::Dotted => {
                    c.set_dash_pattern([2.0, 3.0], 0.0);
                }
            }
        }
        c.move_to(pts[0].x, pts[0].y);
        for p in &pts[1..] {
            c.line_to(p.x, p.y);
        }
        match (fill.is_some(), stroke.is_some(), closed) {
            (true, true, _) => c.close_fill_nonzero_and_stroke(),
            (true, false, _) => c.close_path().fill_nonzero(),
            (false, true, true) => c.close_and_stroke(),
            (false, true, false) => c.stroke(),
            (false, false, _) => c,
        };
        c.restore_state();
    }

    fn text(&mut self, c: &mut Content, runs: &[Run]) {
        for run in runs {
            let mut alpha = false;
            if run.color.a() < 255 {
                let name = self.alpha_state(run.color.a(), 255);
                c.save_state();
                c.set_parameters(Name(name.as_bytes()));
                alpha = true;
            }
            let [r, g, b] = rgb(run.color);
            c.set_fill_rgb(r, g, b);
            c.begin_text();
            c.set_font(Name(b"F1"), 1.0);
            c.set_text_matrix(run.matrix);
            let mut show = c.show_positioned();
            let mut items = show.items();
            // Where the pen is after the glyphs shown so far, in thousandths of the size.
            let mut pen = 0.0;
            for (gid, chars, x) in &run.glyphs {
                if let Some(x) = x {
                    let gap = x * 1000.0 / run.size - pen;
                    if gap.abs() > 0.5 {
                        items.adjust(-gap);
                        pen += gap;
                    }
                }
                let gid = *gid;
                let new = self.remap.remap(gid);
                if new as usize == self.used.len() {
                    self.used.push((gid, chars.clone()));
                }
                items.show(Str(&new.to_be_bytes()));
                pen += self.font.width(gid);
            }
            items.finish();
            show.finish();
            c.end_text();
            if alpha {
                c.restore_state();
            }
        }
    }

    fn finish(self, diagrams: &[&Diagram], pages: Vec<PageOut>, title: &str) -> Result<Vec<u8>, String> {
        let mut next = 0;
        let mut alloc = || {
            next += 1;
            Ref::new(next)
        };
        let catalog = alloc();
        let tree = alloc();
        let outline = alloc();
        let info = alloc();
        let type0 = alloc();
        let cid = alloc();
        let descriptor = alloc();
        let font_file = alloc();
        let to_unicode = alloc();
        let alpha_refs: Vec<(String, Ref, u8, u8)> = self.alphas.iter().map(|((f, s), n)| (n.clone(), alloc(), *f, *s)).collect();
        let page_refs: Vec<(Ref, Ref, Ref)> = pages.iter().map(|_| (alloc(), alloc(), alloc())).collect();

        let mut pdf = Pdf::new();
        pdf.set_version(1, 7);
        pdf.catalog(catalog).pages(tree).outlines(outline).page_mode(PageMode::UseOutlines);
        pdf.document_info(info).title(TextStr(title)).producer(TextStr("VisualCraft"));
        pdf.pages(tree).kids(page_refs.iter().map(|p| p.0)).count(pages.len() as i32);

        for (page, (page_ref, content_ref, _)) in pages.iter().zip(&page_refs) {
            let mut p = pdf.page(*page_ref);
            p.media_box(pdf_writer::Rect::new(0.0, 0.0, page.width, page.height));
            p.parent(tree);
            p.contents(*content_ref);
            let mut res = p.resources();
            res.fonts().pair(Name(b"F1"), type0);
            if !alpha_refs.is_empty() {
                let mut gs = res.ext_g_states();
                for (name, r, _, _) in &alpha_refs {
                    gs.pair(Name(name.as_bytes()), *r);
                }
            }
            res.finish();
            p.finish();
            pdf.stream(*content_ref, &page.content).filter(Filter::FlateDecode);
        }

        // Bookmarks: one per page, named after its diagram.
        let n = page_refs.len();
        pdf.outline(outline).first(page_refs[0].2).last(page_refs[n - 1].2).count(n as i32);
        for (i, (d, (page_ref, _, item_ref))) in diagrams.iter().zip(&page_refs).enumerate() {
            let mut item = pdf.outline_item(*item_ref);
            let name = if d.name.trim().is_empty() { format!("Diagram {}", i + 1) } else { d.name.clone() };
            item.title(TextStr(&name)).parent(outline);
            if i > 0 {
                item.prev(page_refs[i - 1].2);
            }
            if i + 1 < n {
                item.next(page_refs[i + 1].2);
            }
            item.dest().page(*page_ref).xyz(0.0, pages[i].height, None);
        }

        for (_, r, f, s) in &alpha_refs {
            pdf.ext_graphics(*r).non_stroking_alpha(*f as f32 / 255.0).stroking_alpha(*s as f32 / 255.0);
        }

        // The font, cut down to the glyphs used.
        let subset = subsetter::subset(epaint_default_fonts::UBUNTU_LIGHT, 0, &self.remap).map_err(|e| format!("Couldn't embed the font: {e:?}"))?;
        let base = Name(b"VCRAFT+Ubuntu-Light");
        pdf.type0_font(type0).base_font(base).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(to_unicode);
        let system = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
        let mut cf = pdf.cid_font(cid);
        cf.subtype(CidFontType::Type2).base_font(base).system_info(system).font_descriptor(descriptor).default_width(0.0);
        cf.cid_to_gid_map_predefined(Name(b"Identity"));
        cf.widths().consecutive(0, self.used.iter().map(|(old, _)| self.font.width(*old)));
        cf.finish();

        let m = self.font.face.metrics(Size::unscaled(), LocationRef::default());
        let k = 1000.0 / self.font.units_per_em;
        let bbox = m.bounds.map_or(pdf_writer::Rect::new(-200.0, -250.0, 1200.0, 950.0), |b| pdf_writer::Rect::new(b.x_min * k, b.y_min * k, b.x_max * k, b.y_max * k));
        pdf.font_descriptor(descriptor)
            .name(base)
            .flags(FontFlags::SYMBOLIC)
            .bbox(bbox)
            .italic_angle(0.0)
            .ascent(m.ascent * k)
            .descent(m.descent * k)
            .cap_height(m.cap_height.unwrap_or(m.ascent) * k)
            .stem_v(70.0)
            .font_file2(font_file);
        let packed = deflate(&subset);
        pdf.stream(font_file, &packed).filter(Filter::FlateDecode).pair(Name(b"Length1"), subset.len() as i32);

        let mut cmap = UnicodeCmap::new(Name(b"VisualCraft-UTF16"), system);
        for (new, (_, text)) in self.used.iter().enumerate().skip(1) {
            if !text.is_empty() {
                cmap.pair_with_multiple(new as u16, text.chars());
            }
        }
        pdf.cmap(to_unicode, &cmap.finish());

        Ok(pdf.finish())
    }
}

fn rgb(c: Color32) -> [f32; 3] {
    // Colours are stored premultiplied; undo that so translucent fills keep their hue.
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

fn deflate(data: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How a bookmark title is written in the file: plain for ASCII, UTF-16 in hex otherwise.
    fn pdf_text(s: &str) -> String {
        if s.is_ascii() {
            format!("({s})")
        } else {
            let hex: String = s.encode_utf16().map(|u| format!("{u:04x}")).collect();
            format!("<feff{hex}>")
        }
    }

    fn page_count(pdf: &str) -> usize {
        pdf.matches("/type /page").count() - pdf.matches("/type /pages").count()
    }

    /// Every diagram of the sample project becomes a page, in order, each bookmarked by name,
    /// with the font embedded and the shapes and words as vectors and text.
    #[test]
    fn exports_the_sample_project_as_one_pdf() {
        let app = crate::app::App::new(None, None);
        let names = app.diagram_names();
        assert!(names.len() > 1);
        for page in PageSize::ALL {
            let bytes = app.pdf_bytes(true, page).expect("export");
            assert!(bytes.starts_with(b"%PDF-"));
            assert!(bytes.trim_ascii_end().ends_with(b"%%EOF"));
            let text = String::from_utf8_lossy(&bytes).to_lowercase();
            assert!(text.contains(&format!("/count {}", names.len())), "page tree and outline count every diagram");
            assert_eq!(page_count(&text), names.len());
            for name in &names {
                assert!(text.contains(&pdf_text(name).to_lowercase()), "bookmark for {name}");
            }
            assert!(text.contains("/fontfile2") && text.contains("/tounicode"), "embedded, searchable font");
        }
        let one = String::from_utf8_lossy(&app.pdf_bytes(false, PageSize::Fit).unwrap()).to_lowercase();
        assert_eq!(page_count(&one), 1);
        assert!(one.contains(&pdf_text(&names[0]).to_lowercase()));
    }

    #[test]
    fn page_sizes_have_labels() {
        assert_eq!(PageSize::default(), PageSize::Fit);
        assert!(PageSize::ALL.iter().all(|p| !p.label().is_empty()));
    }
}
