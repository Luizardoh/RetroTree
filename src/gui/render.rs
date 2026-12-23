use fontdue::{Font, FontSettings};
use retrotree::treemap::Rect as BoxRect;
use sdl2::{
    pixels::{Color, PixelFormatEnum},
    rect::Rect,
    render::{BlendMode, Canvas, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use std::collections::HashMap;

mod atlas {
    include!("../../assets/material-symbols/atlas.rs");
}

struct Icons<'a> {
    texture: Texture<'a>,
}

impl<'a> Icons<'a> {
    fn new(creator: &'a TextureCreator<WindowContext>) -> Result<Self, String> {
        let alpha = include_bytes!("../../assets/material-symbols/atlas.alpha");
        let mut rgba = Vec::with_capacity(alpha.len() * 4);
        for &a in alpha {
            rgba.extend_from_slice(&[255, 255, 255, a]);
        }
        let mut texture = creator
            .create_texture_static(PixelFormatEnum::RGBA32, atlas::WIDTH, atlas::HEIGHT)
            .map_err(|e| e.to_string())?;
        texture
            .update(None, &rgba, atlas::WIDTH as usize * 4)
            .map_err(|e| e.to_string())?;
        texture.set_blend_mode(BlendMode::Blend);
        Ok(Self { texture })
    }

    fn draw(
        &mut self,
        c: &mut Canvas<Window>,
        name: &str,
        r: BoxRect,
        color: Color,
    ) -> Result<(), String> {
        let size = r.w.min(r.h);
        if size < 12 {
            return Ok(());
        }
        let Some(icon) = atlas::NAMES.iter().position(|&n| n == name) else {
            return Err(format!("Icono desconocido: {name}"));
        };
        let level = atlas::SIZES.iter().rposition(|&s| s <= size).unwrap_or(0);
        let (x, y, source_size) = atlas::CELLS[icon][level];
        self.texture.set_color_mod(color.r, color.g, color.b);
        c.copy(
            &self.texture,
            Rect::new(x, y, source_size, source_size),
            Rect::new(
                r.x + ((r.w - size) / 2) as i32,
                r.y + ((r.h - size) / 2) as i32,
                size,
                size,
            ),
        )
    }
}

pub const BG: Color = Color::RGB(16, 20, 29);
pub const PANEL: Color = Color::RGB(27, 34, 47);
pub const MUTED: Color = Color::RGB(162, 176, 194);
pub const WHITE: Color = Color::RGB(235, 241, 249);
pub const ACCENT: Color = Color::RGB(103, 220, 211);
pub const WARN: Color = Color::RGB(255, 197, 108);
pub fn fill(c: &mut Canvas<Window>, r: BoxRect, color: Color) -> Result<(), String> {
    if r.w == 0 || r.h == 0 {
        return Ok(());
    }
    c.set_draw_color(color);
    c.fill_rect(Rect::new(r.x, r.y, r.w, r.h))
}
pub fn outline(c: &mut Canvas<Window>, r: BoxRect, color: Color) -> Result<(), String> {
    if r.w == 0 || r.h == 0 {
        return Ok(());
    }
    c.set_draw_color(color);
    c.draw_rect(Rect::new(r.x, r.y, r.w, r.h))
}
struct Glyph<'a> {
    texture: Option<Texture<'a>>,
    width: u32,
    height: u32,
    xmin: i32,
    ymin: i32,
    advance: f32,
}
pub struct Text<'a> {
    creator: &'a TextureCreator<WindowContext>,
    font: Font,
    cache: HashMap<(char, u16), Glyph<'a>>,
    icons: Icons<'a>,
}
impl<'a> Text<'a> {
    pub fn new(creator: &'a TextureCreator<WindowContext>) -> Result<Self, String> {
        let font = Font::from_bytes(
            include_bytes!("../../assets/DejaVuSans.ttf") as &[u8],
            FontSettings {
                scale: 16.0,
                load_substitutions: false,
                ..FontSettings::default()
            },
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            creator,
            font,
            cache: HashMap::new(),
            icons: Icons::new(creator)?,
        })
    }
    pub fn icon(
        &mut self,
        c: &mut Canvas<Window>,
        name: &str,
        r: BoxRect,
        color: Color,
    ) -> Result<(), String> {
        self.icons.draw(c, name, r, color)
    }
    pub fn button(
        &mut self,
        c: &mut Canvas<Window>,
        label: &str,
        r: BoxRect,
        color: Color,
    ) -> Result<(), String> {
        if r.w < 12 || r.h < 12 {
            return Ok(());
        }
        let radius = r.w.min(r.h) as i32 / 2;
        let cx = r.x + radius;
        let cy = r.y + radius;
        for dy in -radius..=radius {
            let dx = ((radius * radius - dy * dy) as f64).sqrt() as i32;
            c.set_draw_color(color);
            c.draw_line((cx - dx, cy + dy), (cx + dx, cy + dy))?;
        }
        self.draw(
            c,
            label,
            BoxRect {
                x: r.x + 2,
                y: r.y + 1,
                w: r.w.min(r.h).saturating_sub(4),
                h: r.h.saturating_sub(2),
            },
            12,
            BG,
        )
    }
    fn glyph(&mut self, ch: char, size: u16) -> Result<&Glyph<'a>, String> {
        let ch = if self.font.lookup_glyph_index(ch) == 0 {
            '\u{fffd}'
        } else {
            ch
        };
        if !self.cache.contains_key(&(ch, size)) {
            if self.cache.len() >= 512 {
                self.cache.clear();
            }
            let (m, bits) = self.font.rasterize(ch, size as f32);
            let texture = if m.width > 0 && m.height > 0 {
                let mut rgba = Vec::with_capacity(bits.len() * 4);
                for a in bits {
                    rgba.extend_from_slice(&[255, 255, 255, a]);
                }
                let mut tex = self
                    .creator
                    .create_texture_static(PixelFormatEnum::RGBA32, m.width as u32, m.height as u32)
                    .map_err(|e| e.to_string())?;
                tex.update(None, &rgba, m.width * 4)
                    .map_err(|e| e.to_string())?;
                tex.set_blend_mode(BlendMode::Blend);
                Some(tex)
            } else {
                None
            };
            self.cache.insert(
                (ch, size),
                Glyph {
                    texture,
                    width: m.width as u32,
                    height: m.height as u32,
                    xmin: m.xmin,
                    ymin: m.ymin,
                    advance: m.advance_width,
                },
            );
        }
        Ok(&self.cache[&(ch, size)])
    }
    /// Draw within a single line. Native names remain in the index.
    pub fn draw(
        &mut self,
        c: &mut Canvas<Window>,
        s: &str,
        r: BoxRect,
        size: u16,
        color: Color,
    ) -> Result<(), String> {
        if r.w == 0 || r.h == 0 {
            return Ok(());
        }
        let size = size.min((r.h as f32 / 1.2) as u16).max(8);
        let line = self.font.horizontal_line_metrics(size as f32).unwrap();
        let baseline = r.y + ((r.h as f32 - line.new_line_size) / 2.0 + line.ascent).round() as i32;
        let mut x = r.x as f32;
        let right = r.x as f32 + r.w as f32;
        let measure = |ch: char| {
            self.cache.get(&(ch, size)).map_or_else(
                || self.font.metrics(ch, size as f32).advance_width,
                |g| g.advance,
            )
        };
        let width: f32 = s.chars().filter(|c| !c.is_control()).map(measure).sum();
        let mut clipped = String::new();
        let text = if width > r.w as f32 {
            let limit = r.w as f32 - measure('…');
            if limit < 0.0 {
                return Ok(());
            }
            let mut used = 0.0;
            for ch in s.chars().filter(|c| !c.is_control()) {
                used += measure(ch);
                if used > limit {
                    break;
                }
                clipped.push(ch);
            }
            clipped.push('…');
            clipped.as_str()
        } else {
            s
        };
        for ch in text.chars().filter(|c| !c.is_control()) {
            let g = self.glyph(ch, size)?;
            if x + g.advance > right {
                break;
            }
            let (advance, width, height, xmin, ymin) =
                (g.advance, g.width, g.height, g.xmin, g.ymin);
            let left = x as i32 + xmin;
            let top = baseline - ymin - height as i32;
            let key = if self.font.lookup_glyph_index(ch) == 0 {
                '\u{fffd}'
            } else {
                ch
            };
            let x0 = left.max(r.x);
            let y0 = top.max(r.y);
            let x1 = (left + width as i32).min(r.x + r.w as i32);
            let y1 = (top + height as i32).min(r.y + r.h as i32);
            if x1 > x0
                && y1 > y0
                && let Some(tex) = self
                    .cache
                    .get_mut(&(key, size))
                    .and_then(|g| g.texture.as_mut())
            {
                tex.set_color_mod(color.r, color.g, color.b);
                let w = (x1 - x0) as u32;
                let h = (y1 - y0) as u32;
                c.copy(
                    tex,
                    Rect::new(x0 - left, y0 - top, w, h),
                    Rect::new(x0, y0, w, h),
                )?;
            }
            x += advance;
        }
        Ok(())
    }
}
pub fn format_size(n: u128) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut unit = 0;
    let mut scale = 1u128;
    while n >= scale * 1024 && unit < 4 {
        scale *= 1024;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        format!("{}.{} {}", n / scale, (n % scale) * 10 / scale, UNITS[unit])
    }
}
pub fn palette(root: u32, level: u8) -> Color {
    const COLORS: [(u8, u8, u8); 8] = [
        (39, 102, 139),
        (83, 76, 148),
        (35, 115, 103),
        (135, 73, 91),
        (120, 91, 42),
        (62, 91, 145),
        (93, 104, 54),
        (119, 72, 132),
    ];
    let (r, g, b) = COLORS[root as usize % COLORS.len()];
    let k = level.saturating_mul(12);
    Color::RGB(
        r.saturating_add(k),
        g.saturating_add(k),
        b.saturating_add(k),
    )
}
