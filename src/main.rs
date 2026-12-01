use nes_emulator::apu::SAMPLE_RATE;
use nes_emulator::joypad::button;
use nes_emulator::machine::Machine;
use nes_emulator::os_rom::build_os_rom;
use nes_emulator::ppu::{SCREEN_HEIGHT, SCREEN_WIDTH};

use sdl2::audio::AudioSpecDesired;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::PixelFormatEnum;
use std::env;
use std::time::{Duration, Instant};

const SCALE: u32 = 3;
const FRAME_DURATION: Duration = Duration::from_nanos(16_639_267); // ~60.0988 FPS (NTSC NES)

fn map_joypad_keycode(key: Keycode) -> Option<u8> {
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

fn print_banner(mode_label: &str) {
    println!("==================================================");
    println!("  Rust Retro-NES Computer — {}", mode_label);
    println!("==================================================");
    println!("  [OS Mode]   Type commands directly (help, ls, ps,");
    println!("              run mario.nes, spawn counter, etc.)");
    println!("  [Game Mode] D-Pad: Arrows/WASD | A: Z/J | B: X/K");
    println!("              Start: Enter | Select: RShift/Space");
    println!("  [Global]    F12: Suspend Game & Return to OS");
    println!("              Ctrl+R: Reset | Esc (in game): Quit");
    println!("==================================================");
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();

    let mut machine = Machine::new(build_os_rom());
    if let Some(rom_path) = args.get(1) {
        let slot = machine.launch_rom_path(rom_path)?;
        print_banner(&format!("Direct Launch: {} (Slot {})", rom_path, slot));
    } else {
        print_banner("Booting NES-OS v0.1");
    }

    // Prefer Wayland on Wayland compositors (e.g. Niri/Sway/Hyprland) unless overridden by user,
    // avoiding XWayland immediate window-close issues while keeping X11 as fallback.
    if env::var_os("SDL_VIDEODRIVER").is_none() && env::var_os("WAYLAND_DISPLAY").is_some() {
        sdl2::hint::set("SDL_VIDEODRIVER", "wayland,x11");
    }

    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    video.text_input().start();

    let initial_title = machine.active_title();
    let make_window = || {
        video
            .window(
                &initial_title,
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
    let mut last_slot = machine.active_slot;

    'running: loop {
        let frame_start = Instant::now();

        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => break 'running,

                // Global F12: Suspend active game slot and return to NES-OS
                Event::KeyDown {
                    keycode: Some(Keycode::F12),
                    repeat: false,
                    ..
                } => {
                    if machine.suspend_to_os() {
                        if let Some(ref q) = audio_queue {
                            q.clear();
                        }
                    }
                }

                // Esc quits when in OS or game
                Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    repeat: false,
                    ..
                } => break 'running,

                // OS Mode: TextInput feeds printable ASCII directly to Keyboard MMIO
                Event::TextInput { text, .. } if machine.is_os_active() => {
                    for b in text.bytes() {
                        if (0x20..=0x7E).contains(&b) {
                            machine.os.bus.peripherals.keyboard.push_char(b);
                        }
                    }
                }

                // OS Mode: Control keys (Enter, Backspace)
                Event::KeyDown {
                    keycode: Some(k), ..
                } if machine.is_os_active() => match k {
                    Keycode::Return | Keycode::KpEnter => {
                        machine.os.bus.peripherals.keyboard.push_char(0x0D);
                    }
                    Keycode::Backspace => {
                        machine.os.bus.peripherals.keyboard.push_char(0x08);
                    }
                    _ => {}
                },

                // Game Mode: Standard NES Joypad 1 input
                Event::KeyDown {
                    keycode: Some(k), ..
                } if !machine.is_os_active() => {
                    if k == Keycode::R {
                        machine.reset_active();
                    } else if let Some(btn) = map_joypad_keycode(k) {
                        machine.active_nes_mut().bus.joypad1.set_button(btn, true);
                    }
                }

                Event::KeyUp {
                    keycode: Some(k), ..
                } if !machine.is_os_active() => {
                    if let Some(btn) = map_joypad_keycode(k) {
                        machine.active_nes_mut().bus.joypad1.set_button(btn, false);
                    }
                }

                _ => {}
            }
        }

        machine.step_frame();

        // Update window title if active slot changed (e.g., `run mario.nes`, `fg 1`, or `F12`)
        if machine.active_slot != last_slot {
            last_slot = machine.active_slot;
            let _ = canvas.window_mut().set_title(&machine.active_title());
            if let Some(ref q) = audio_queue {
                q.clear();
            }
        }

        // Push APU audio samples
        let samples = machine.drain_audio_samples();
        if let Some(ref q) = audio_queue {
            let max_queued_bytes = (SAMPLE_RATE as u32 * 4) / 12;
            if q.size() < max_queued_bytes {
                let _ = q.queue_audio(&samples);
            }
        }

        // Present 256x240 RGB24 framebuffer
        texture
            .update(None, machine.framebuffer(), SCREEN_WIDTH * 3)
            .map_err(|e| e.to_string())?;
        canvas.clear();
        canvas.copy(&texture, None, None)?;
        canvas.present();

        let elapsed = frame_start.elapsed();
        if elapsed < FRAME_DURATION {
            std::thread::sleep(FRAME_DURATION - elapsed);
        }
    }

    Ok(())
}
