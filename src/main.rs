use nes_emulator::apu::SAMPLE_RATE;
use nes_emulator::cartridge::Cartridge;
use nes_emulator::demo_rom::build_demo_rom;
use nes_emulator::joypad::button;
use nes_emulator::nes::Nes;
use nes_emulator::ppu::{SCREEN_HEIGHT, SCREEN_WIDTH};

use sdl2::audio::AudioSpecDesired;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::PixelFormatEnum;
use std::env;
use std::time::{Duration, Instant};

const SCALE: u32 = 3;
const FRAME_DURATION: Duration = Duration::from_nanos(16_639_267); // ~60.0988 FPS (NTSC NES)

fn map_keycode(key: Keycode) -> Option<u8> {
    match key {
        Keycode::Z | Keycode::J => Some(button::A),
        Keycode::X | Keycode::K => Some(button::B),
        Keycode::RShift | Keycode::Space => Some(button::SELECT),
        Keycode::Return => Some(button::START),
        Keycode::Up | Keycode::W => Some(button::UP),
        Keycode::Down | Keycode::S => Some(button::DOWN),
        Keycode::Left | Keycode::A => Some(button::LEFT),
        Keycode::Right | Keycode::D => Some(button::RIGHT),
        _ => None,
    }
}

fn print_controls(rom_label: &str) {
    println!("==========================================");
    println!("  Rust NES Emulator — Running: {}", rom_label);
    println!("==========================================");
    println!("  D-Pad  : Arrow Keys or W / A / S / D");
    println!("  A      : Z or J");
    println!("  B      : X or K");
    println!("  Start  : Enter");
    println!("  Select : Right Shift or Space");
    println!("  Reset  : R");
    println!("  Pause  : P");
    println!("  Quit   : Esc");
    println!("==========================================");
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let (cart, title) = if let Some(rom_path) = args.get(1) {
        let cart = Cartridge::from_file(rom_path)?;
        let mapper = cart.mapper_id;
        (
            cart,
            format!("{} (Mapper {})", rom_path, mapper),
        )
    } else {
        println!("No .nes ROM path provided — launching built-in playable Demo ROM!");
        println!("Tip: Run `cargo run --release -- /path/to/game.nes` to play any iNES ROM.");
        (build_demo_rom(), "Built-in Playable Demo ROM".to_string())
    };

    print_controls(&title);

    let mut nes = Nes::new(cart);

    // Prefer Wayland on Wayland compositors (e.g. Niri/Sway/Hyprland) unless overridden by user,
    // avoiding XWayland immediate window-close issues while keeping X11 as fallback.
    if env::var_os("SDL_VIDEODRIVER").is_none() && env::var_os("WAYLAND_DISPLAY").is_some() {
        sdl2::hint::set("SDL_VIDEODRIVER", "wayland,x11");
    }

    // Initialize SDL2 Video + Audio
    let sdl = sdl2::init()?;
    let video = sdl.video()?;

    let win_title = format!("NES Emulator (Rust) — {}", title);
    let make_window = || {
        video
            .window(
                &win_title,
                SCREEN_WIDTH as u32 * SCALE,
                SCREEN_HEIGHT as u32 * SCALE,
            )
            .position_centered()
            .resizable()
            .build()
            .map_err(|e| e.to_string())
    };

    let mut canvas = match make_window()?.into_canvas().accelerated().present_vsync().build() {
        Ok(c) => c,
        Err(_) => match make_window()?.into_canvas().accelerated().build() {
            Ok(c) => c,
            Err(_) => make_window()?
                .into_canvas()
                .software()
                .build()
                .map_err(|e| e.to_string())?,
        },
    };

    canvas
        .set_logical_size(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32)
        .map_err(|e| e.to_string())?;

    let texture_creator = canvas.texture_creator();
    let mut texture = texture_creator
        .create_texture_streaming(
            PixelFormatEnum::RGB24,
            SCREEN_WIDTH as u32,
            SCREEN_HEIGHT as u32,
        )
        .map_err(|e| e.to_string())?;

    // Optional audio output (gracefully degrades if no audio device is available)
    let audio_queue = sdl.audio().ok().and_then(|audio_subsys| {
        let spec = AudioSpecDesired {
            freq: Some(SAMPLE_RATE as i32),
            channels: Some(1),
            samples: Some(1024),
        };
        match audio_subsys.open_queue::<f32, _>(None, &spec) {
            Ok(q) => {
                q.resume();
                Some(q)
            }
            Err(e) => {
                eprintln!("Warning: Audio unavailable ({}), running muted.", e);
                None
            }
        }
    });

    let mut event_pump = sdl.event_pump()?;
    let mut paused = false;

    'running: loop {
        let frame_start = Instant::now();

        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => break 'running,

                Event::KeyDown {
                    keycode: Some(Keycode::R),
                    repeat: false,
                    ..
                } => {
                    nes.reset();
                }

                Event::KeyDown {
                    keycode: Some(Keycode::P),
                    repeat: false,
                    ..
                } => {
                    paused = !paused;
                    if let Some(ref q) = audio_queue {
                        if paused {
                            q.pause();
                        } else {
                            q.resume();
                        }
                    }
                }

                Event::KeyDown {
                    keycode: Some(k), ..
                } => {
                    if let Some(btn) = map_keycode(k) {
                        nes.bus.joypad1.set_button(btn, true);
                    }
                }

                Event::KeyUp {
                    keycode: Some(k), ..
                } => {
                    if let Some(btn) = map_keycode(k) {
                        nes.bus.joypad1.set_button(btn, false);
                    }
                }

                _ => {}
            }
        }

        if !paused {
            nes.step_frame();

            // Push APU audio samples to SDL2 queue (cap queue latency to ~80ms)
            let samples = nes.drain_audio_samples();
            if let Some(ref q) = audio_queue {
                let max_queued_bytes = (SAMPLE_RATE as u32 * 4) / 12; // ~83ms
                if q.size() < max_queued_bytes {
                    let _ = q.queue_audio(&samples);
                }
            }
        }

        // Upload 256x240 RGB24 framebuffer to SDL2 texture and present
        texture
            .update(None, nes.framebuffer(), SCREEN_WIDTH * 3)
            .map_err(|e| e.to_string())?;
        canvas.clear();
        canvas.copy(&texture, None, None)?;
        canvas.present();

        // Pace to NTSC 60.0988 FPS if vsync isn't limiting
        let elapsed = frame_start.elapsed();
        if elapsed < FRAME_DURATION {
            std::thread::sleep(FRAME_DURATION - elapsed);
        }
    }

    Ok(())
}
