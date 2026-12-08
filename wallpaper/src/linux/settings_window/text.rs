//! Text with `swash`, as close to the Windows window as the installed fonts allow. Windows uses
//! Segoe UI 9 pt; Ubuntu Sans (with a real semibold), slightly condensed, takes the same room.
//! Noto Sans and DejaVu Sans are the fallbacks, a little smaller because they are wider.

use std::collections::HashMap;
use std::path::PathBuf;

use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Format, Vector};
use swash::{FontRef, NormalizedCoord};

use super::canvas::Canvas;

/// The two fonts of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    /// Segoe UI 9 pt: everything.
    Normal,
    /// Segoe UI Semibold 15 pt: the heading.
    Title,
}

struct Face {
    data: std::rc::Rc<Vec<u8>>,
    variations: Vec<(&'static str, f32)>,
    coords: Vec<NormalizedCoord>,
    /// Pixels per em at scale 1.
    size: f32,
}

impl Face {
    fn new(data: std::rc::Rc<Vec<u8>>, variations: Vec<(&'static str, f32)>, size: f32) -> Option<Face> {
        let font = FontRef::from_index(&data, 0)?;
        let coords = font.variations().normalized_coords(variations.iter().copied()).collect();
        Some(Face { data, variations, coords, size })
    }

    fn font(&self) -> FontRef<'_> {
        // Checked in `new`.
        FontRef::from_index(&self.data, 0).expect("font")
    }
}

struct Glyph {
    left: i32,
    top: i32,
    w: i32,
    h: i32,
    mask: Vec<u8>,
}

pub struct Text {
    normal: Face,
    title: Face,
    scale: f32,
    context: ScaleContext,
    /// By font, glyph and quarter pixel.
    glyphs: HashMap<(Font, u16, u8), Glyph>,
    /// Coverage to alpha: GDI draws text heavier than linear coverage.
    gamma: [u8; 256],
}

/// Pairs of regular and heading font files with their settings, best first.
fn candidates() -> Vec<(PathBuf, PathBuf, bool, f32)> {
    let ubuntu = "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf";
    let noto = "/usr/share/fonts/truetype/noto/NotoSans";
    let dejavu = "/usr/share/fonts/truetype/dejavu/DejaVuSans";
    let mut out = vec![
        (PathBuf::from(ubuntu), PathBuf::from(ubuntu), true, 12.0),
        (PathBuf::from(format!("{noto}-Regular.ttf")), PathBuf::from(format!("{noto}-Bold.ttf")), false, 11.4),
        (PathBuf::from(format!("{dejavu}.ttf")), PathBuf::from(format!("{dejavu}-Bold.ttf")), false, 11.0),
    ];
    // Another distribution: ask fontconfig.
    let ask = |pattern: &str| {
        let o = std::process::Command::new("fc-match").args(["-f", "%{file}", pattern]).output().ok()?;
        Some(PathBuf::from(String::from_utf8(o.stdout).ok()?)).filter(|p| p.is_file())
    };
    if !out.iter().any(|c| c.0.is_file()) {
        if let (Some(a), Some(b)) = (ask("sans"), ask("sans:bold")) {
            out.push((a, b, false, 11.4));
        }
    }
    out
}

impl Text {
    pub fn load(scale: f32) -> Result<Text, String> {
        for (regular, heading, variable, size) in candidates() {
            let Ok(data) = std::fs::read(&regular) else { continue };
            let data = std::rc::Rc::new(data);
            let heading_data = if heading == regular { data.clone() } else { std::rc::Rc::new(std::fs::read(&heading).unwrap_or_else(|_| data.to_vec())) };
            let axes = |weight: f32| if variable { vec![("wght", weight), ("wdth", 96.0)] } else { Vec::new() };
            let normal = Face::new(data, axes(400.0), size);
            let title = Face::new(heading_data, axes(600.0), size * 20.0 / 12.0);
            if let (Some(normal), Some(title)) = (normal, title) {
                let mut gamma = [0u8; 256];
                for (i, g) in gamma.iter_mut().enumerate() {
                    *g = ((i as f32 / 255.0).powf(0.82) * 255.0).round() as u8;
                }
                return Ok(Text { normal, title, scale, context: ScaleContext::new(), glyphs: HashMap::new(), gamma });
            }
        }
        Err(crate::i18n::tr("Keine Schriftart gefunden", "No font found").to_string())
    }

    fn face(&self, font: Font) -> &Face {
        match font {
            Font::Normal => &self.normal,
            Font::Title => &self.title,
        }
    }

    /// The width of one line in device pixels.
    pub fn width(&self, text: &str, font: Font) -> f32 {
        let face = self.face(font);
        let f = face.font();
        let metrics = f.glyph_metrics(&face.coords).scale(face.size * self.scale);
        let map = f.charmap();
        text.chars().map(|c| metrics.advance_width(map.map(c))).sum()
    }

    /// Distance of the baseline below the top of a line, as GDI places Segoe UI.
    pub fn ascent(&self, font: Font) -> i32 {
        let a = match font {
            Font::Normal => 12.0,
            Font::Title => 21.0,
        };
        (a * self.scale).round() as i32
    }

    /// The height of a line.
    pub fn line_height(&self, font: Font) -> i32 {
        let h = match font {
            Font::Normal => 15.0,
            Font::Title => 27.0,
        };
        (h * self.scale).round() as i32
    }

    /// Draw one line with its baseline at `y`.
    pub fn draw(&mut self, canvas: &mut Canvas, x: i32, y: i32, text: &str, color: u32, font: Font) {
        let face = match font {
            Font::Normal => &self.normal,
            Font::Title => &self.title,
        };
        let f = face.font();
        let size = face.size * self.scale;
        let metrics = f.glyph_metrics(&face.coords).scale(size);
        let map = f.charmap();
        let mut pen = x as f32;
        for c in text.chars() {
            let id = map.map(c);
            let advance = metrics.advance_width(id);
            let quarter = ((pen.fract() * 4.0).floor() as u8).min(3);
            let gamma = &self.gamma;
            let context = &mut self.context;
            let glyph = self.glyphs.entry((font, id, quarter)).or_insert_with(|| {
                let mut scaler = context.builder(f).size(size).hint(true).variations(face.variations.iter().copied()).build();
                let image = Render::new(&[Source::Outline]).format(Format::Alpha).offset(Vector::new(f32::from(quarter) / 4.0, 0.0)).render(&mut scaler, id);
                match image {
                    Some(i) => Glyph { left: i.placement.left, top: i.placement.top, w: i.placement.width as i32, h: i.placement.height as i32, mask: i.data.iter().map(|&a| gamma[a as usize]).collect() },
                    None => Glyph { left: 0, top: 0, w: 0, h: 0, mask: Vec::new() },
                }
            });
            if glyph.w > 0 {
                canvas.mask(pen.floor() as i32 + glyph.left, y - glyph.top, glyph.w, glyph.h, &glyph.mask, color);
            }
            pen += advance;
        }
    }

    /// `text` cut to `max` pixels with "..." at the end if it is longer.
    pub fn ellipsis(&self, text: &str, max: i32, font: Font) -> String {
        if self.width(text, font) <= max as f32 {
            return text.to_string();
        }
        let mut cut: String = text.to_string();
        while !cut.is_empty() && self.width(&format!("{}…", cut.trim_end()), font) > max as f32 {
            cut.pop();
        }
        format!("{}…", cut.trim_end())
    }

    /// Break `text` into lines of at most `max` pixels (at spaces; a longer word is broken).
    pub fn wrap(&self, text: &str, max: i32, font: Font) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_inclusive(' ') {
                let candidate = format!("{line}{word}");
                if self.width(candidate.trim_end(), font) <= max as f32 {
                    line = candidate;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(line.trim_end().to_string());
                    line = String::new();
                }
                for c in word.chars() {
                    line.push(c);
                    if line.chars().count() > 1 && self.width(line.trim_end(), font) > max as f32 {
                        line.pop();
                        lines.push(std::mem::take(&mut line));
                        line.push(c);
                    }
                }
            }
            lines.push(line.trim_end().to_string());
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_wrap_and_long_ones_are_cut() {
        let Ok(mut t) = Text::load(1.0) else { return };
        let w = t.width("Fortschritt anzeigen", Font::Normal);
        assert!(w > 60.0 && w < 160.0, "{w}");
        let lines = t.wrap("eins zwei drei vier fünf sechs sieben acht", 80, Font::Normal);
        assert!(lines.len() > 1 && lines.iter().all(|l| t.width(l, Font::Normal) <= 80.0), "{lines:?}");
        assert_eq!(t.wrap("a\n\nb", 80, Font::Normal), ["a", "", "b"]);
        assert!(t.wrap(&"x".repeat(100), 50, Font::Normal).len() > 5);
        let cut = t.ellipsis("ein sehr langer Dateiname ohne Ende", 60, Font::Normal);
        assert!(cut.ends_with('…') && t.width(&cut, Font::Normal) <= 60.0, "{cut}");
        let mut c = Canvas::new(100, 20);
        t.draw(&mut c, 2, 14, "Ag", 0xFFFFFF, Font::Normal);
        assert!(c.px.iter().any(|&p| p != 0));
    }
}
