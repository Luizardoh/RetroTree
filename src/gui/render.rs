use fontdue::{Font, FontSettings};
use retrotree::treemap::Rect as BoxRect;
use sdl2::{
    pixels::{Color, PixelFormatEnum},
    rect::Rect,
    render::{BlendMode, Canvas, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use std::collections::HashMap;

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
        })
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
        let size = size.min(r.h as u16).max(8);
        let baseline = r.y + ((r.h as i32 - i32::from(size)) / 2) + i32::from(size) * 4 / 5;
        let mut x = r.x as f32;
        let right = r.x as f32 + r.w as f32;
        for ch in s.chars().filter(|c| !c.is_control()) {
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
            if width > 0
                && height > 0
                && left >= r.x
                && top >= r.y
                && left + width as i32 <= r.x + r.w as i32
                && top + height as i32 <= r.y + r.h as i32
                && let Some(tex) = self
                    .cache
                    .get_mut(&(key, size))
                    .and_then(|g| g.texture.as_mut())
            {
                tex.set_color_mod(color.r, color.g, color.b);
                c.copy(tex, None, Rect::new(left, top, width, height))?;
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
