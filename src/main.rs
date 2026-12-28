use std::time::Duration;

use retrotree::ui_scale;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::video::FullscreenType;

mod cache_diagnostic;
mod gui;
mod scan_diagnostic;

const REFERENCE_WIDTH: u32 = 640;
const REFERENCE_HEIGHT: u32 = 360;

fn main() -> Result<(), String> {
    retrotree::startup_trace::event("process_start", "");
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("retrotree {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let (scan_root, cache_dir, smoke_test, cache_smoke_test) = scan_diagnostic::parse_args()?;
    retrotree::startup_trace::event("arguments_parsed", "");
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    let scan_root = scan_root.or_else(|| Some(std::path::PathBuf::from("/roms")));
    if !smoke_test && !cache_smoke_test {
        let ui_smoke = std::env::args_os().any(|a| a == "--ui-smoke");
        retrotree::startup_trace::event("enter_gui", format_args!("ui_smoke={ui_smoke}"));
        return gui::run(scan_root, cache_dir, ui_smoke);
    }
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let joystick_subsystem = sdl.joystick()?;
    let _controller_subsystem = sdl.game_controller()?;
    let window = video
        .window(
            "RetroTree — SDL2 diagnostic",
            REFERENCE_WIDTH,
            REFERENCE_HEIGHT,
        )
        .position_centered()
        .resizable()
        .allow_highdpi()
        .build()
        .map_err(|error| error.to_string())?;
    let mut canvas = window
        .into_canvas()
        .accelerated()
        .present_vsync()
        .build()
        .map_err(|error| error.to_string())?;
    let mut event_pump = sdl.event_pump()?;
    let events = sdl.event()?;
    let mut cache_view = if !smoke_test {
        scan_root
            .clone()
            .map(|root| cache_diagnostic::CacheView::new(root, cache_dir))
    } else {
        None
    };
    let mut scan_view = if smoke_test {
        scan_root.map(scan_diagnostic::ScanView::new)
    } else {
        None
    };
    let mut smoke = smoke_test.then(scan_diagnostic::Smoke::default);
    let mut cache_smoke = cache_smoke_test.then(cache_diagnostic::CacheSmoke::default);
    let mut joysticks = Vec::new();
    let mut last_input = String::from("ESPERANDO ENTRADA");
    let mut running = true;

    for index in 0..joystick_subsystem.num_joysticks()? {
        if let Ok(device) = joystick_subsystem.open(index) {
            last_input = format!("MANDO DETECTADO: {}", device.name());
            joysticks.push(device);
        }
    }

    while running {
        if let Some(view) = &mut cache_view {
            view.poll();
            if let Some(smoke) = &mut cache_smoke {
                smoke.drive(view, &mut canvas, &events)?;
                if smoke.finished() {
                    return Ok(());
                }
            }
        }
        if let Some(view) = &mut scan_view {
            view.poll();
            if let Some(smoke) = &mut smoke {
                smoke.drive(view, &mut canvas, &events)?;
            }
        }
        for event in event_pump.poll_iter() {
            if let Some(smoke) = &mut cache_smoke {
                smoke.observe(&event);
            }
            if let Some(smoke) = &mut smoke {
                smoke.observe(&event);
            }
            match event {
                Event::Quit { .. } => running = false,
                Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    repeat: false,
                    ..
                } => {
                    if let Some(view) = cache_view.as_mut().filter(|view| view.is_running()) {
                        view.cancel();
                    } else if let Some(view) = scan_view.as_mut().filter(|view| view.is_running()) {
                        view.cancel();
                    } else {
                        running = false;
                    }
                }
                Event::KeyDown {
                    keycode: Some(key),
                    repeat: false,
                    ..
                } => {
                    if key == Keycode::F11 {
                        let mode = if canvas.window().fullscreen_state() == FullscreenType::Off {
                            FullscreenType::Desktop
                        } else {
                            FullscreenType::Off
                        };
                        if let Err(error) = canvas.window_mut().set_fullscreen(mode) {
                            last_input = format!("ERROR PANTALLA: {error}");
                        }
                    } else {
                        last_input = format!("TECLADO: {}", key_name(key));
                        if let Some(view) = &mut cache_view {
                            view.key(key);
                        }
                        if let Some(view) = &mut scan_view {
                            match key {
                                Keycode::C => view.cancel(),
                                Keycode::R if !view.is_running() => view.restart(),
                                _ => {}
                            }
                        }
                    }
                }
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Ok(device) = joystick_subsystem.open(which) {
                        last_input = format!("MANDO CONECTADO: {}", device.name());
                        joysticks.push(device);
                    }
                }
                Event::ControllerDeviceRemoved { which, .. }
                | Event::JoyDeviceRemoved { which, .. } => {
                    joysticks.retain(|device| device.instance_id() != which);
                    last_input = format!("MANDO DESCONECTADO ID {which}");
                }
                Event::ControllerButtonDown { which, button, .. } => {
                    last_input = format!("MANDO {which}: {button:?} PULSADO");
                    if let Some(view) = &mut cache_view {
                        view.button(button);
                    }
                    if button == sdl2::controller::Button::B
                        && let Some(view) = &mut scan_view
                    {
                        view.cancel();
                    }
                }
                Event::ControllerButtonUp { which, button, .. } => {
                    last_input = format!("MANDO {which}: {button:?} SOLTADO")
                }
                Event::JoyButtonDown {
                    which, button_idx, ..
                } => last_input = format!("JOYSTICK {which}: BOTON FISICO #{button_idx} PULSADO"),
                Event::JoyButtonUp {
                    which, button_idx, ..
                } => last_input = format!("JOYSTICK {which}: BOTON FISICO #{button_idx} SOLTADO"),
                Event::JoyHatMotion {
                    which,
                    hat_idx,
                    state,
                    ..
                } => last_input = format!("JOYSTICK {which}: CRUCETA #{hat_idx} {state:?}"),
                Event::JoyAxisMotion {
                    which,
                    axis_idx,
                    value,
                    ..
                } => {
                    let direction = retrotree::digital_axis(value);
                    if direction != 0 {
                        last_input = format!(
                            "JOYSTICK {which}: EJE #{axis_idx} {value} DIGITAL {direction}"
                        );
                    }
                }
                _ => {}
            }
        }
        if let Some(view) = &cache_view {
            view.render(&mut canvas, &last_input);
        } else if let Some(view) = &scan_view {
            view.render(&mut canvas, &last_input);
        } else {
            render(&mut canvas, &last_input, joysticks.len());
        }
        if let Some(smoke) = &mut smoke
            && let Some(view) = &scan_view
            && smoke.finish(view)?
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

fn render(canvas: &mut sdl2::render::Canvas<sdl2::video::Window>, last_input: &str, count: usize) {
    let (width, height) = canvas.window().size();
    let scale = ui_scale(width, height);
    let ox = (width as f32 - REFERENCE_WIDTH as f32 * scale) * 0.5;
    let oy = (height as f32 - REFERENCE_HEIGHT as f32 * scale) * 0.5;
    canvas.set_draw_color(Color::RGB(16, 20, 28));
    canvas.clear();
    draw_text(
        canvas,
        ox,
        oy,
        scale,
        16,
        12,
        "RETROTREE SDL2 DIAGNOSTIC",
        Color::RGB(240, 240, 240),
    );
    draw_text(
        canvas,
        ox,
        oy,
        scale,
        16,
        34,
        "VENTANA / RECTANGULOS / TEXTO / MANDOS",
        Color::RGB(165, 190, 210),
    );
    let blocks = [
        (16, 62, 250, 154, Color::RGB(46, 132, 190), "AZUL 250 X 154"),
        (274, 62, 150, 92, Color::RGB(220, 132, 54), "NARANJA"),
        (434, 62, 190, 92, Color::RGB(92, 164, 102), "VERDE"),
        (
            274,
            164,
            350,
            52,
            Color::RGB(142, 92, 176),
            "MORADO / BLOQUE ANCHO",
        ),
        (
            16,
            224,
            608,
            44,
            Color::RGB(38, 46, 58),
            "DATOS FICTICIOS - SIN ACCESO A ARCHIVOS",
        ),
    ];
    for (x, y, w, h, color, label) in blocks {
        rect(canvas, ox, oy, scale, x, y, w, h, color);
        draw_text(
            canvas,
            ox,
            oy,
            scale,
            x + 7,
            y + 7,
            label,
            Color::RGB(255, 255, 255),
        );
    }
    draw_text(
        canvas,
        ox,
        oy,
        scale,
        16,
        280,
        &format!("MANDOS DETECTADOS: {count}"),
        Color::RGB(110, 220, 160),
    );
    draw_text(
        canvas,
        ox,
        oy,
        scale,
        16,
        300,
        last_input,
        Color::RGB(255, 220, 120),
    );
    draw_text(
        canvas,
        ox,
        oy,
        scale,
        16,
        328,
        "FLECHAS/WASD MOVER  ENTER/SPACE A  X/B/Y  F11 FULL  ESC SALIR",
        Color::RGB(180, 190, 202),
    );
    canvas.present();
}

#[allow(clippy::too_many_arguments)] // Explicit canvas transform and rectangle dimensions keep this tiny renderer dependency-free.
fn rect(
    canvas: &mut sdl2::render::Canvas<sdl2::video::Window>,
    ox: f32,
    oy: f32,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: Color,
) {
    canvas.set_draw_color(color);
    let _ = canvas.fill_rect(Rect::new(
        (ox + x as f32 * scale).round() as i32,
        (oy + y as f32 * scale).round() as i32,
        (w as f32 * scale).round().max(1.0) as u32,
        (h as f32 * scale).round().max(1.0) as u32,
    ));
}

#[allow(clippy::too_many_arguments)] // Keeps call sites readable for a deliberately minimal bitmap font renderer.
fn draw_text(
    canvas: &mut sdl2::render::Canvas<sdl2::video::Window>,
    ox: f32,
    oy: f32,
    scale: f32,
    x: i32,
    y: i32,
    value: &str,
    color: Color,
) {
    let mut pixels = Vec::new();
    let mut cx = x;
    for ch in value.chars() {
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    let left = (ox + (cx + col) as f32 * scale).round() as i32;
                    let top = (oy + (y + row as i32) as f32 * scale).round() as i32;
                    let right = (ox + (cx + col + 1) as f32 * scale).round() as i32;
                    let bottom = (oy + (y + row as i32 + 1) as f32 * scale).round() as i32;
                    pixels.push(Rect::new(
                        left,
                        top,
                        (right - left).max(1) as u32,
                        (bottom - top).max(1) as u32,
                    ));
                }
            }
        }
        cx += 6;
    }
    canvas.set_draw_color(color);
    let _ = canvas.fill_rects(&pixels);
}

fn key_name(key: Keycode) -> &'static str {
    match key {
        Keycode::Up | Keycode::W => "D-PAD ARRIBA",
        Keycode::Down | Keycode::S => "D-PAD ABAJO",
        Keycode::Left | Keycode::A => "D-PAD IZQUIERDA",
        Keycode::Right | Keycode::D => "D-PAD DERECHA",
        Keycode::Return | Keycode::Space => "A / CONFIRMAR",
        Keycode::X => "X / MARCAR",
        Keycode::B | Keycode::Backspace => "B / ATRAS",
        Keycode::Y => "Y / OPCIONES",
        Keycode::Q => "L1",
        Keycode::E => "R1",
        Keycode::Z => "L2 DIGITAL",
        Keycode::C => "R2 DIGITAL",
        Keycode::Tab => "SELECT",
        Keycode::M => "START / MENU",
        _ => "TECLA AUXILIAR",
    }
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '#' => [10, 31, 10, 10, 31, 10, 0],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        '\\' => [16, 8, 8, 4, 2, 2, 1],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        '*' => [0, 21, 14, 31, 14, 21, 0],
        '%' => [25, 25, 2, 4, 8, 19, 19],
        '?' => [14, 17, 1, 2, 4, 0, 4],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        _ => [0; 7],
    }
}
