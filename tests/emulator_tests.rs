use nes_emulator::cpu::{flags, Cpu, CpuBus};
use nes_emulator::demo_rom::build_demo_rom;
use nes_emulator::joypad::{button, Joypad};
use nes_emulator::nes::Nes;

struct MockBus {
    mem: [u8; 65536],
}

impl MockBus {
    fn new() -> Self {
        Self { mem: [0; 65536] }
    }

    fn load(&mut self, start: u16, program: &[u8]) {
        for (i, &b) in program.iter().enumerate() {
            self.mem[start.wrapping_add(i as u16) as usize] = b;
        }
        self.mem[0xFFFC] = (start & 0xFF) as u8;
        self.mem[0xFFFD] = (start >> 8) as u8;
    }
}

impl CpuBus for MockBus {
    fn cpu_read(&mut self, addr: u16) -> u8 {
        self.mem[addr as usize]
    }
    fn cpu_write(&mut self, addr: u16, data: u8) {
        self.mem[addr as usize] = data;
    }
}

#[test]
fn test_cpu_arithmetic_and_flags() {
    let mut bus = MockBus::new();
    // LDA #$7F; ADC #$01 -> A=$80, V=1, N=1, C=0, Z=0
    // SBC #$01 -> A=$7E (since C=0, $80 - $01 - 1 = $7E)
    bus.load(0x8000, &[0xA9, 0x7F, 0x69, 0x01, 0xE9, 0x01]);
    let mut cpu = Cpu::new();
    cpu.reset(&mut bus);

    cpu.step(&mut bus); // LDA #$7F
    assert_eq!(cpu.a, 0x7F);

    cpu.step(&mut bus); // ADC #$01
    assert_eq!(cpu.a, 0x80);
    assert_ne!(cpu.status & flags::OVERFLOW, 0);
    assert_ne!(cpu.status & flags::NEGATIVE, 0);
    assert_eq!(cpu.status & flags::CARRY, 0);

    cpu.step(&mut bus); // SBC #$01
    assert_eq!(cpu.a, 0x7E);
    assert_ne!(cpu.status & flags::CARRY, 0);
}

#[test]
fn test_cpu_jmp_indirect_page_boundary_bug() {
    let mut bus = MockBus::new();
    // JMP ($02FF): hardware reads low byte from $02FF and high byte from $0200 (not $0300)
    bus.mem[0x02FF] = 0x34;
    bus.mem[0x0200] = 0x12;
    bus.mem[0x0300] = 0x99;
    bus.load(0x8000, &[0x6C, 0xFF, 0x02]);

    let mut cpu = Cpu::new();
    cpu.reset(&mut bus);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x1234);
}

#[test]
fn test_cpu_jsr_rts_and_stack() {
    let mut bus = MockBus::new();
    // $8000: JSR $8010; INX
    bus.load(0x8000, &[0x20, 0x10, 0x80, 0xE8]);
    // $8010: LDA #$42; RTS
    bus.mem[0x8010] = 0xA9;
    bus.mem[0x8011] = 0x42;
    bus.mem[0x8012] = 0x60;

    let mut cpu = Cpu::new();
    cpu.reset(&mut bus);
    cpu.step(&mut bus); // JSR
    assert_eq!(cpu.pc, 0x8010);
    cpu.step(&mut bus); // LDA #$42
    assert_eq!(cpu.a, 0x42);
    cpu.step(&mut bus); // RTS
    assert_eq!(cpu.pc, 0x8003);
    cpu.step(&mut bus); // INX
    assert_eq!(cpu.x, 1);
}

#[test]
fn test_joypad_shift_register() {
    let mut pad = Joypad::new();
    pad.set_button(button::A, true);
    pad.set_button(button::START, true);
    pad.set_button(button::RIGHT, true);

    // Strobe latch
    pad.write(1);
    pad.write(0);

    let bits: Vec<u8> = (0..8).map(|_| pad.read()).collect();
    assert_eq!(bits, vec![1, 0, 0, 1, 0, 0, 0, 1]); // A, B, Sel, Start, Up, Down, Left, Right
    assert_eq!(pad.read(), 1); // Subsequent reads return 1
}

#[test]
fn test_demo_rom_renders_and_responds_to_input() {
    let cart = build_demo_rom();
    let mut nes = Nes::new(cart);

    // Run 5 frames to let RESET complete and first NMI populate OAM + render screen
    for _ in 0..5 {
        nes.step_frame();
    }

    // Verify framebuffer has non-black pixels (tiles + sprite rendered)
    let non_black = nes.framebuffer().iter().filter(|&&b| b != 0).count();
    assert!(
        non_black > 1000,
        "Expected rendered pixels in framebuffer, got {}",
        non_black
    );

    // Initial player X at $00 should be 124
    let initial_x = nes.bus.ram[0x00];
    assert_eq!(initial_x, 124);

    // Hold RIGHT + A for 2 frames and verify sprite moves right & audio is generated
    nes.bus.joypad1.set_button(button::RIGHT, true);
    nes.bus.joypad1.set_button(button::A, true);
    nes.step_frame();
    nes.step_frame();

    let moved_x = nes.bus.ram[0x00];
    assert!(
        moved_x > initial_x,
        "Expected sprite to move right from {} to >{}, got {}",
        initial_x,
        initial_x,
        moved_x
    );

    let samples = nes.drain_audio_samples();
    assert!(!samples.is_empty(), "Expected APU to generate audio samples");
    let has_sound = samples.iter().any(|&s| s.abs() > 0.001);
    assert!(has_sound, "Expected non-silent Pulse 1 audio after pressing A");
}
