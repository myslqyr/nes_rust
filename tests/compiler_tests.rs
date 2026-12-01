use nes_emulator::cartridge::Cartridge;
use nes_emulator::compiler::compile_source;
use nes_emulator::joypad::button;
use nes_emulator::nes::Nes;

fn read_screen_mirror(nes: &Nes) -> String {
    let ram = &nes.bus.cart.prg_ram;
    let mut out = String::with_capacity(30 * 33);
    for row in 0..30 {
        let start = 0x0400 + row * 32;
        let line = String::from_utf8_lossy(&ram[start..start + 32]);
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[test]
fn test_compile_and_run_snake_game() {
    let src = include_str!("../examples/snake.nl");
    let compiled = compile_source(src).expect("examples/snake.nl should compile cleanly");

    // 1. Check generated 6502 assembly text
    assert!(compiled.asm_text.contains("fn_main:"));
    assert!(compiled.asm_text.contains("fn_draw_arena:"));
    assert!(compiled.asm_text.contains("fn_spawn_apple:"));
    assert!(compiled.asm_text.contains("rt_nmi:"));

    // 2. Load compiled `.nes` bytes into our NES emulator
    let cart = Cartridge::from_bytes(&compiled.nes_bytes)
        .expect("Compiled snake.nes must be a valid iNES 1.0 ROM");
    let mut nes = Nes::new(cart);

    // Run 15 frames so CRT0 initializes, arena & apple are drawn, and VBlank flushes to PPU
    for _ in 0..15 {
        nes.step_frame();
    }

    let screen = read_screen_mirror(&nes);
    assert!(
        screen.contains("NESLANG SNAKE  SCORE:00"),
        "Expected Snake header on screen, got:\n{}",
        screen
    );

    // Verify WALL (0x80), BODY (0x81), HEAD (0x82), and APPLE (0x83) all exist in screen mirror
    let mirror = &nes.bus.cart.prg_ram[0x0400..0x0400 + 960];
    assert!(mirror.contains(&0x80), "Expected WALL tile 0x80 on screen");
    assert!(mirror.contains(&0x81), "Expected BODY tile 0x81 on screen");
    assert!(mirror.contains(&0x82), "Expected HEAD tile 0x82 on screen");
    assert!(mirror.contains(&0x83), "Expected APPLE tile 0x83 on screen");

    // Verify PPU rendered visible non-black pixels
    let non_black = nes.framebuffer().iter().filter(|&&b| b != 0).count();
    assert!(
        non_black > 2000,
        "Expected non-black rendered pixels in Snake framebuffer, got {}",
        non_black
    );

    // Hold DOWN for 12 frames and verify snake head moves downward
    let head_pos_before = mirror.iter().position(|&t| t == 0x82).unwrap();
    let row_before = head_pos_before / 32;

    nes.bus.joypad1.set_button(button::DOWN, true);
    for _ in 0..12 {
        nes.step_frame();
    }
    nes.bus.joypad1.set_button(button::DOWN, false);

    let mirror_after = &nes.bus.cart.prg_ram[0x0400..0x0400 + 960];
    let head_pos_after = mirror_after.iter().position(|&t| t == 0x82).unwrap();
    let row_after = head_pos_after / 32;
    assert!(
        row_after > row_before,
        "Expected snake head to move downward from row {} to >{}, got {}",
        row_before,
        row_before,
        row_after
    );
}
