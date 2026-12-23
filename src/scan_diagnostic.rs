//! Temporary SDL diagnostic. A scan starts only with an explicit --scan-root.
use retrotree::filesystem::scanner::{
    ScanHandle, ScanLimits, ScanProgress, ScanResult, ScanStatus, start_scan,
};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::{Keycode, Mod};
use sdl2::pixels::Color;
use sdl2::render::Canvas;
use sdl2::video::Window;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn parse_args() -> Result<(Option<PathBuf>, Option<PathBuf>, bool, bool), String> {
    let mut args = std::env::args_os().skip(1);
    let mut root = None;
    let mut cache_dir = None;
    let mut smoke = false;
    let mut cache_smoke = false;
    while let Some(arg) = args.next() {
        if arg == "--scan-root" && root.is_none() {
            let path = PathBuf::from(
                args.next()
                    .ok_or("--scan-root requiere una ruta absoluta")?,
            );
            if !path.is_absolute() {
                return Err("--scan-root requiere una ruta absoluta".into());
            }
            root = Some(path);
        } else if arg == "--cache-dir" && cache_dir.is_none() {
            let path = PathBuf::from(
                args.next()
                    .ok_or("--cache-dir requiere una ruta absoluta")?,
            );
            if !path.is_absolute() {
                return Err("--cache-dir requiere una ruta absoluta".into());
            }
            cache_dir = Some(path);
        } else if arg == "--ui-smoke" && !smoke {
            // The graphical smoke test uses the same explicit root and cache options.
        } else if arg == "--cache-smoke-test" && !cache_smoke {
            cache_smoke = true;
        } else if arg == "--smoke-test" && !smoke {
            smoke = true;
        } else {
            return Err("Uso: retrotree [--scan-root RUTA_ABSOLUTA] [--cache-dir RUTA_ABSOLUTA] [--smoke-test]".into());
        }
    }
    if smoke && root.is_none() {
        return Err("--smoke-test requiere --scan-root".into());
    }
    if cache_dir.is_some() && (root.is_none() || smoke) {
        return Err("--cache-dir requiere --scan-root sin --smoke-test".into());
    }
    if cache_smoke && (root.is_none() || cache_dir.is_none() || smoke) {
        return Err("--cache-smoke-test requiere raíz y caché de prueba explícitas".into());
    }
    Ok((root, cache_dir, smoke, cache_smoke))
}

pub struct ScanView {
    root: PathBuf,
    handle: Option<ScanHandle>,
    progress: ScanProgress,
    result: Option<ScanResult>,
    error: Option<String>,
    started: Instant,
    elapsed: Option<Duration>,
    cancelling: bool,
}

impl ScanView {
    pub fn new(root: PathBuf) -> Self {
        let mut view = Self {
            root,
            handle: None,
            progress: ScanProgress::default(),
            result: None,
            error: None,
            started: Instant::now(),
            elapsed: None,
            cancelling: false,
        };
        view.restart();
        view
    }

    pub fn restart(&mut self) {
        if self.is_running() {
            return;
        }
        self.result = None;
        self.error = None;
        self.progress = ScanProgress::default();
        self.elapsed = None;
        self.cancelling = false;
        self.started = Instant::now();
        match start_scan(self.root.clone(), ScanLimits::default()) {
            Ok(handle) => self.handle = Some(handle),
            Err(error) => {
                self.error = Some(error.to_string());
                self.elapsed = Some(self.started.elapsed());
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.handle.is_some()
    }

    pub fn cancel(&mut self) {
        if let Some(handle) = &self.handle {
            handle.cancel();
            self.cancelling = true;
        }
    }

    pub fn poll(&mut self) {
        if let Some(handle) = &self.handle {
            self.progress = handle.progress();
            if let Some(result) = handle.try_result() {
                match result {
                    Ok(result) => {
                        self.progress = result.progress.clone();
                        self.result = Some(result);
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
                self.elapsed = Some(self.started.elapsed());
                self.handle = None;
            }
        }
    }

    fn status(&self) -> &str {
        if self.error.is_some() {
            "ERROR"
        } else if let Some(result) = &self.result {
            match result.status {
                ScanStatus::Complete => "COMPLETO",
                ScanStatus::Partial => "PARCIAL",
                ScanStatus::Cancelled => "CANCELADO",
            }
        } else if self.cancelling {
            "CANCELANDO"
        } else {
            "ESCANEANDO"
        }
    }

    pub fn render(&self, canvas: &mut Canvas<Window>, input: &str) {
        let (width, height) = canvas.window().size();
        let scale = retrotree::ui_scale(width, height);
        let ox = (width as f32 - 640.0 * scale) * 0.5;
        let oy = (height as f32 - 360.0 * scale) * 0.5;
        canvas.set_draw_color(Color::RGB(16, 20, 28));
        canvas.clear();
        let bright = Color::RGB(235, 240, 245);
        let muted = Color::RGB(165, 190, 210);
        let accent = Color::RGB(110, 220, 160);
        let mut line = |y: i32, text: &str, color| {
            let text = display_text(text, 100);
            super::draw_text(canvas, ox, oy, scale, 12, y, &text, color);
        };
        line(8, "RETROTREE / DIAGNOSTICO DE ESCANEO", bright);
        line(25, &format!("RAIZ: {}", self.root.display()), muted);
        line(
            40,
            &format!(
                "ACTUAL: {}",
                self.root.join(&self.progress.current_directory).display()
            ),
            muted,
        );
        line(57, &format!("ESTADO: {}", self.status()), accent);
        line(
            73,
            &format!(
                "ARCHIVOS: {}   DIRECTORIOS ABIERTOS: {}",
                self.progress.files, self.progress.directories
            ),
            bright,
        );
        line(
            89,
            &format!(
                "LOGICO: {}   FISICO: {}",
                bytes(Some(self.progress.logical_bytes_seen)),
                bytes(self.progress.allocated_bytes_seen)
            ),
            bright,
        );
        let elapsed = self
            .elapsed
            .unwrap_or_else(|| self.started.elapsed())
            .as_secs_f64();
        let rate = if elapsed > 0.0 {
            self.progress.files as f64 / elapsed
        } else {
            0.0
        };
        line(
            105,
            &format!("TIEMPO: {elapsed:.1} S   VELOCIDAD: {rate:.0} ARCH/S"),
            bright,
        );
        line(121, &format!("ERRORES: {}", self.progress.errors), bright);
        let issue = self
            .error
            .as_deref()
            .or_else(|| {
                self.result
                    .as_ref()
                    .and_then(|r| r.issues.first())
                    .map(|i| i.message.as_str())
            })
            .unwrap_or("-");
        line(137, &format!("DETALLE: {issue}"), muted);
        line(158, "DIRECTORIOS DE PRIMER NIVEL / LOGICO", accent);
        if let Some(result) = &self.result {
            for (i, dir) in result.top_directories.iter().enumerate() {
                let name = display_text(&dir.name.to_string_lossy(), 65);
                let flag = if dir.complete { "" } else { " *" };
                line(
                    175 + i as i32 * 17,
                    &format!("{}  {}{}", bytes(Some(dir.logical)), name, flag),
                    bright,
                );
            }
        } else {
            line(175, "DISPONIBLES AL TERMINAR EL ESCANEO", muted);
        }
        if self
            .result
            .as_ref()
            .is_some_and(|r| !r.hardlink_deduplication)
        {
            line(279, "AVISO: HARDLINKS CONTADOS POR ENTRADA", muted);
        }
        line(296, &format!("ENTRADA: {input}"), muted);
        line(
            320,
            "C / ESC CANCELAR   R REPETIR   F11 PANTALLA   ESC SALIR",
            accent,
        );
        canvas.present();
    }
}

fn bytes(value: Option<u64>) -> String {
    match value {
        Some(n) if n >= 1 << 30 => format!("{:.2} GIB", n as f64 / (1u64 << 30) as f64),
        Some(n) if n >= 1 << 20 => format!("{:.2} MIB", n as f64 / (1u64 << 20) as f64),
        Some(n) if n >= 1 << 10 => format!("{:.2} KIB", n as f64 / 1024.0),
        Some(n) => format!("{n} B"),
        None => "NO DISPONIBLE".into(),
    }
}

pub(super) fn display_text(text: &str, max: usize) -> String {
    // The diagnostic bitmap font is ASCII. Preserve actual paths in the backend.
    let mut chars: Vec<char> = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " :/\\-#._*%?()".contains(c) {
                c.to_ascii_uppercase()
            } else {
                '?'
            }
        })
        .collect();
    if chars.len() > max {
        chars = std::iter::once('?')
            .chain(chars[chars.len() - (max - 1)..].iter().copied())
            .collect();
    }
    chars.into_iter().collect()
}

#[derive(Default)]
pub struct Smoke {
    stage: u8,
    resized: bool,
    key_seen: bool,
    cancel_seen: bool,
}

impl Smoke {
    pub fn drive(
        &mut self,
        view: &mut ScanView,
        canvas: &mut Canvas<Window>,
        events: &sdl2::EventSubsystem,
    ) -> Result<(), String> {
        if view.started.elapsed() > Duration::from_secs(30) {
            return Err("Tiempo agotado en smoke SDL".into());
        }
        if self.stage == 0 && view.progress.entries > 0 && view.is_running() {
            canvas
                .window_mut()
                .set_size(800, 450)
                .map_err(|e| e.to_string())?;
            Self::push_key(events, canvas.window().id(), Keycode::A)?;
            self.stage = 1;
        } else if self.stage == 1 && self.key_seen {
            Self::push_key(events, canvas.window().id(), Keycode::C)?;
            self.stage = 2;
        }
        Ok(())
    }

    pub(super) fn push_key(
        events: &sdl2::EventSubsystem,
        window_id: u32,
        key: Keycode,
    ) -> Result<(), String> {
        events.push_event(Event::KeyDown {
            timestamp: 0,
            window_id,
            keycode: Some(key),
            scancode: None,
            keymod: Mod::NOMOD,
            repeat: false,
        })
    }

    pub fn observe(&mut self, event: &Event) {
        match event {
            Event::Window {
                win_event: WindowEvent::SizeChanged(800, 450) | WindowEvent::Resized(800, 450),
                ..
            } => self.resized = true,
            Event::KeyDown {
                keycode: Some(Keycode::A),
                ..
            } if self.stage == 1 => self.key_seen = true,
            Event::KeyDown {
                keycode: Some(Keycode::C),
                ..
            } if self.stage == 2 => self.cancel_seen = true,
            _ => {}
        }
    }

    pub fn finish(&self, view: &ScanView) -> Result<bool, String> {
        if view.is_running() {
            return Ok(false);
        }
        let cancelled = view
            .result
            .as_ref()
            .is_some_and(|r| r.status == ScanStatus::Cancelled);
        if self.resized && self.key_seen && self.cancel_seen && cancelled {
            println!("SMOKE OK: SDL resize, keyboard, progress and cancellation");
            Ok(true)
        } else {
            Err(format!(
                "Smoke incompleto: resize={} tecla={} cancel_tecla={} estado={}",
                self.resized,
                self.key_seen,
                self.cancel_seen,
                view.status()
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{bytes, display_text};

    #[test]
    fn unknown_sizes_and_long_paths_are_explicit() {
        assert_eq!(bytes(None), "NO DISPONIBLE");
        assert_eq!(bytes(Some(1024)), "1.00 KIB");
        assert_eq!(display_text("abc/ñxyz", 5), "??XYZ");
    }
}
