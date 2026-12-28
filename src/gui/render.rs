use crate::treemap::Rect as BoxRect;
use fontdue::{Font, FontSettings};
use sdl2::{
    pixels::{Color, PixelFormatEnum},
    rect::Rect,
    render::{BlendMode, Canvas, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use std::collections::{HashMap, HashSet};

mod atlas {
    include!("../../assets/material-symbols/atlas.rs");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconName {
    Folder,
    FolderOpen,
    Description,
    FolderCopy,
    GridView,
    List,
    Storage,
    Refresh,
    Database,
    Settings,
    Info,
    CheckBox,
    CheckBoxOutlineBlank,
    Warning,
    ArrowBack,
    MoreVert,
    Close,
    Check,
    Search,
    Delete,
}

impl IconName {
    pub const ALL: [Self; 20] = [
        Self::Folder,
        Self::FolderOpen,
        Self::Description,
        Self::FolderCopy,
        Self::GridView,
        Self::List,
        Self::Storage,
        Self::Refresh,
        Self::Database,
        Self::Settings,
        Self::Info,
        Self::CheckBox,
        Self::CheckBoxOutlineBlank,
        Self::Warning,
        Self::ArrowBack,
        Self::MoreVert,
        Self::Close,
        Self::Check,
        Self::Search,
        Self::Delete,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::FolderOpen => "folder_open",
            Self::Description => "description",
            Self::FolderCopy => "folder_copy",
            Self::GridView => "grid_view",
            Self::List => "list",
            Self::Storage => "storage",
            Self::Refresh => "refresh",
            Self::Database => "database",
            Self::Settings => "settings",
            Self::Info => "info",
            Self::CheckBox => "check_box",
            Self::CheckBoxOutlineBlank => "check_box_outline_blank",
            Self::Warning => "warning",
            Self::ArrowBack => "arrow_back",
            Self::MoreVert => "more_vert",
            Self::Close => "close",
            Self::Check => "check",
            Self::Search => "search",
            Self::Delete => "delete",
        }
    }
}

fn atlas_index(name: &str) -> Option<usize> {
    atlas::NAMES.iter().position(|&candidate| candidate == name)
}

pub fn icon_is_available(icon: IconName) -> bool {
    atlas_index(icon.as_str()).is_some()
}

#[derive(Default)]
struct IconResolver {
    reported_missing: HashSet<String>,
}

impl IconResolver {
    fn resolve(&mut self, name: &str) -> Option<usize> {
        let icon = atlas_index(name);
        if icon.is_none() && self.reported_missing.insert(name.to_owned()) {
            eprintln!("Icono desconocido: {name}; se muestra el marcador de respaldo");
        }
        icon
    }
}

struct Icons<'a> {
    texture: Texture<'a>,
    resolver: IconResolver,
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
        Ok(Self {
            texture,
            resolver: IconResolver::default(),
        })
    }

    fn draw(
        &mut self,
        c: &mut Canvas<Window>,
        name: IconName,
        r: BoxRect,
        color: Color,
    ) -> Result<(), String> {
        let size = r.w.min(r.h);
        if size < 12 {
            return Ok(());
        }
        let Some(icon) = self.resolver.resolve(name.as_str()) else {
            c.set_draw_color(color);
            let fallback = centered_square(r);
            c.draw_rect(Rect::new(fallback.x, fallback.y, fallback.w, fallback.h))?;
            return Ok(());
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
fn centered_square(r: BoxRect) -> BoxRect {
    let diameter = r.w.min(r.h);
    BoxRect {
        x: r.x + ((r.w - diameter) / 2) as i32,
        y: r.y + ((r.h - diameter) / 2) as i32,
        w: diameter,
        h: diameter,
    }
}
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
        let font_started = std::time::Instant::now();
        let font = Font::from_bytes(
            include_bytes!("../../assets/DejaVuSans.ttf") as &[u8],
            FontSettings {
                scale: 16.0,
                load_substitutions: false,
                ..FontSettings::default()
            },
        )
        .map_err(|e| e.to_string())?;
        crate::startup_trace::event(
            "font_loaded",
            format_args!("duration_us={}", font_started.elapsed().as_micros()),
        );
        let icons_started = std::time::Instant::now();
        let icons = Icons::new(creator)?;
        crate::startup_trace::event(
            "icons_loaded",
            format_args!("duration_us={}", icons_started.elapsed().as_micros()),
        );
        Ok(Self {
            creator,
            font,
            cache: HashMap::new(),
            icons,
        })
    }
    pub fn icon(
        &mut self,
        c: &mut Canvas<Window>,
        name: IconName,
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
        let square = centered_square(r);
        let diameter = square.w as i32;
        let x = square.x;
        let y = square.y;
        let cx = x as f32 + diameter as f32 / 2.0;
        let cy = y as f32 + diameter as f32 / 2.0;
        let radius = diameter as f32 / 2.0;
        // Rasterize pixel coverage around the circle edge. The previous integer
        // scanline used an inclusive radius and made even diameters asymmetric.
        for py in y..y + diameter {
            let dy = py as f32 + 0.5 - cy;
            let extent = (radius * radius - dy * dy).max(0.0).sqrt();
            let left = (cx - extent - 0.5).floor() as i32;
            let right = (cx + extent + 0.5).ceil() as i32;
            for px in left..right {
                let dx = px as f32 + 0.5 - cx;
                let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    c.set_draw_color(Color::RGB(
                        (BG.r as f32 + (color.r as f32 - BG.r as f32) * coverage).round() as u8,
                        (BG.g as f32 + (color.g as f32 - BG.g as f32) * coverage).round() as u8,
                        (BG.b as f32 + (color.b as f32 - BG.b as f32) * coverage).round() as u8,
                    ));
                    c.draw_point((px, py))?;
                }
            }
        }
        self.draw_centered(
            c,
            label,
            BoxRect {
                x,
                y,
                w: diameter as u32,
                h: diameter as u32,
            },
            diameter as u16,
            BG,
        )
    }

    /// Draw a single line centered in its box, fitting the font to both axes.
    pub fn draw_centered(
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
        let mut display = s.to_owned();
        let mut size = size.min((r.h as f32 / 1.2) as u16).max(1);
        let (_, mut ink_left, mut ink_right, mut ink_top, mut ink_bottom) =
            self.ink_bounds(&display, size);
        while size > 1 && (ink_right - ink_left > r.w as f32 || ink_bottom - ink_top > r.h as f32) {
            size -= 1;
            (_, ink_left, ink_right, ink_top, ink_bottom) = self.ink_bounds(&display, size);
        }
        if ink_right - ink_left > r.w as f32 {
            let mut clipped = String::new();
            for ch in display.chars().filter(|ch| !ch.is_control()) {
                let mut candidate = clipped.clone();
                candidate.push(ch);
                candidate.push('…');
                if self.measure(&candidate, 1) > r.w as f32 {
                    break;
                }
                candidate.pop();
                clipped = candidate;
            }
            clipped.push('…');
            display = clipped;
            size = 1;
            (_, ink_left, ink_right, ink_top, ink_bottom) = self.ink_bounds(&display, size);
        }
        let origin_x = r.x as f32 + (r.w as f32 - (ink_right - ink_left)) / 2.0 - ink_left;
        let baseline = r.y as f32 + (r.h as f32 - (ink_bottom - ink_top)) / 2.0 - ink_top;
        let mut x = origin_x;
        for ch in display.chars().filter(|ch| !ch.is_control()) {
            let g = self.glyph(ch, size)?;
            let (advance, gw, gh, xmin, ymin) = (g.advance, g.width, g.height, g.xmin, g.ymin);
            let left = x.round() as i32 + xmin;
            let top = baseline.round() as i32 - ymin - gh as i32;
            let key = if self.font.lookup_glyph_index(ch) == 0 {
                '\u{fffd}'
            } else {
                ch
            };
            if left >= r.x
                && top >= r.y
                && left + gw as i32 <= r.x + r.w as i32
                && top + gh as i32 <= r.y + r.h as i32
                && let Some(tex) = self
                    .cache
                    .get_mut(&(key, size))
                    .and_then(|g| g.texture.as_mut())
            {
                tex.set_color_mod(color.r, color.g, color.b);
                c.copy(tex, None, Rect::new(left, top, gw, gh))?;
            }
            x += advance;
        }
        Ok(())
    }

    fn measure(&self, s: &str, size: u16) -> f32 {
        s.chars()
            .filter(|ch| !ch.is_control())
            .map(|ch| {
                let key = if self.font.lookup_glyph_index(ch) == 0 {
                    '\u{fffd}'
                } else {
                    ch
                };
                self.cache.get(&(key, size)).map_or_else(
                    || self.font.metrics(key, size as f32).advance_width,
                    |g| g.advance,
                )
            })
            .sum()
    }

    fn ink_bounds(&self, s: &str, size: u16) -> (f32, f32, f32, f32, f32) {
        let (mut advance, mut left, mut right, mut top, mut bottom) =
            (0.0f32, f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for ch in s.chars().filter(|ch| !ch.is_control()) {
            let key = if self.font.lookup_glyph_index(ch) == 0 {
                '\u{fffd}'
            } else {
                ch
            };
            let m = self.font.metrics(key, size as f32);
            if m.width > 0 && m.height > 0 {
                left = left.min(advance + m.xmin as f32);
                right = right.max(advance + m.xmin as f32 + m.width as f32);
                top = top.min(-m.ymin as f32 - m.height as f32);
                bottom = bottom.max(-m.ymin as f32);
            }
            advance += m.advance_width;
        }
        if left == f32::MAX {
            (0.0, 0.0, 0.0, 0.0, 0.0)
        } else {
            (advance, left, right, top, bottom)
        }
    }

    pub fn measured_width(&self, s: &str, size: u16) -> u32 {
        self.measure(s, size).ceil().max(0.0) as u32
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

#[cfg(test)]
mod tests {
    use super::{BoxRect, IconName, IconResolver, atlas_index, centered_square};

    #[test]
    fn controller_button_bounds_are_square_and_centered() {
        let square = centered_square(BoxRect {
            x: 7,
            y: 11,
            w: 28,
            h: 20,
        });
        assert_eq!(
            square,
            BoxRect {
                x: 11,
                y: 11,
                w: 20,
                h: 20
            }
        );
        let square = centered_square(BoxRect {
            x: 0,
            y: 0,
            w: 21,
            h: 20,
        });
        assert_eq!(
            square,
            BoxRect {
                x: 0,
                y: 0,
                w: 20,
                h: 20
            }
        );
    }

    #[test]
    fn every_declared_icon_is_present_in_the_generated_atlas() {
        for icon in IconName::ALL {
            assert!(
                atlas_index(icon.as_str()).is_some(),
                "missing icon {}",
                icon.as_str()
            );
        }
    }

    #[test]
    fn unknown_icon_uses_fallback_and_is_reported_once() {
        let mut resolver = IconResolver::default();
        assert_eq!(resolver.resolve("fixture_missing_icon"), None);
        assert_eq!(resolver.resolve("fixture_missing_icon"), None);
        assert_eq!(resolver.reported_missing.len(), 1);
    }
}
