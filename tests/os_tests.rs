use nes_emulator::machine::Machine;
use nes_emulator::os_rom::build_os_rom;
use std::path::PathBuf;

/// Read the 30x32 screen mirror directly from NES-OS PRG-RAM ($6400-$67BF -> prg_ram[0x0400..0x07C0]).
fn read_os_screen(machine: &Machine) -> String {
    let ram = &machine.os.bus.cart.prg_ram;
    let mut text = String::with_capacity(30 * 33);
    for row in 0..30 {
        let start = 0x0400 + row * 32;
        let line = String::from_utf8_lossy(&ram[start..start + 32]);
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

fn type_and_step(machine: &mut Machine, cmd: &str, frames: usize) {
    machine.os.bus.peripherals.keyboard.push_str(cmd);
    machine.os.bus.peripherals.keyboard.push_char(0x0D);
    for _ in 0..frames {
        machine.step_frame();
    }
}

#[test]
fn test_nes_os_multitasking_shell_and_game_slots() {
    let mut machine = Machine::new(build_os_rom());

    // Use a temporary directory for disk/ writes so the repo stays clean
    let tmp_disk = std::env::temp_dir().join("nes_os_test_disk");
    let _ = std::fs::remove_dir_all(&tmp_disk);
    machine.set_disk_dirs(PathBuf::from("rom"), tmp_disk.clone());

    // 1. Boot NES-OS for 20 frames (lets RESET, banner, and clockd + shell multitasking run)
    for _ in 0..20 {
        machine.step_frame();
    }

    let screen = read_os_screen(&machine);
    assert!(
        screen.contains("NES-OS v0.1"),
        "Expected NES-OS banner on screen, pc={:#06X} sp={:#04X} pid={} x={} y={} nmi={} clk_last={} pcb0={:02X?} pcb1={:02X?}\n{}",
        machine.os.cpu.pc,
        machine.os.cpu.sp,
        machine.os.bus.ram[0x00],
        machine.os.bus.ram[0x06],
        machine.os.bus.ram[0x07],
        machine.os.bus.ram[0x0C],
        machine.os.bus.ram[0x15],
        &machine.os.bus.cart.prg_ram[0..16],
        &machine.os.bus.cart.prg_ram[16..32],
        screen
    );

    // Verify preemptive 6502 multitasking: both PID 0 (shell) and PID 1 (clockd) got CPU ticks!
    let pid0_ticks = machine.os.bus.cart.prg_ram[0x02] as u16
        | ((machine.os.bus.cart.prg_ram[0x03] as u16) << 8);
    let pid1_ticks = machine.os.bus.cart.prg_ram[0x12] as u16
        | ((machine.os.bus.cart.prg_ram[0x13] as u16) << 8);
    assert!(
        pid0_ticks > 0 && pid1_ticks > 0,
        "Expected both PID 0 (shell) and PID 1 (clockd) to be scheduled: pid0={}, pid1={}",
        pid0_ticks,
        pid1_ticks
    );

    // 2. Test `spawn counter` and verify PID 2 runs and increments DEMO_COUNTER ($6100)
    type_and_step(&mut machine, "spawn counter", 20);
    let counter_val = machine.os.bus.cart.prg_ram[0x0100] as u16
        | ((machine.os.bus.cart.prg_ram[0x0101] as u16) << 8);
    assert!(
        counter_val > 0,
        "Expected spawned `counter` 6502 task to increment $6100, got {}",
        counter_val
    );

    // 3. Test `ps` shows shell, clockd, and counter
    type_and_step(&mut machine, "ps", 20);
    let screen_ps = read_os_screen(&machine);
    assert!(
        screen_ps.contains("shell") && screen_ps.contains("clockd") && screen_ps.contains("counter"),
        "Expected `ps` output to show shell, clockd, counter, got:\n{}",
        screen_ps
    );

    // 4. Test VirtualDisk `write` and `cat`
    type_and_step(&mut machine, "write note.txt hello6502", 20);
    type_and_step(&mut machine, "cat note.txt", 20);
    let screen_cat = read_os_screen(&machine);
    assert!(
        screen_cat.contains("hello6502"),
        "Expected `cat note.txt` to print 'hello6502', got:\n{}",
        screen_cat
    );

    // 5. Test `ls` lists rom/ and disk/
    type_and_step(&mut machine, "ls", 20);
    let screen_ls = read_os_screen(&machine);
    assert!(
        screen_ls.contains("note.txt"),
        "Expected `ls` to show note.txt, got:\n{}",
        screen_ls
    );

    // 6. If `rom/mario.nes` exists, test `run mario.nes` -> suspend (F12) -> `ps` -> `fg 1` -> `kill s1`
    if PathBuf::from("rom/mario.nes").is_file() {
        type_and_step(&mut machine, "run mario.nes", 5);
        assert_eq!(
            machine.active_slot, 1,
            "Expected `run mario.nes` to switch active_slot to 1"
        );

        // Run Mario for 5 frames
        for _ in 0..5 {
            machine.step_frame();
        }

        // Press F12 -> suspend Mario and return to OS
        assert!(machine.suspend_to_os());
        assert_eq!(machine.active_slot, 0);

        // Check `ps` shows suspended game slot S1
        type_and_step(&mut machine, "ps", 20);
        let screen_game = read_os_screen(&machine);
        assert!(
            screen_game.contains("S1") && screen_game.contains("mario.nes"),
            "Expected `ps` to show S1 mario.nes, got:\n{}",
            screen_game
        );

        // Resume via `fg 1`
        type_and_step(&mut machine, "fg 1", 5);
        assert_eq!(machine.active_slot, 1, "Expected `fg 1` to resume Slot 1");

        // Suspend again and `kill s1`
        assert!(machine.suspend_to_os());
        type_and_step(&mut machine, "kill s1", 15);
        assert!(
            machine.game_slots.is_empty(),
            "Expected `kill s1` to free Slot 1"
        );

        // 7. Dynamic unlimited slots test: launch 10 simultaneous games, verify `fg 10` and `kill s10`
        for expected_slot in 1..=10 {
            let slot = machine
                .launch_rom_path("rom/mario.nes")
                .expect("Should launch >4 simultaneous game slots");
            assert_eq!(slot, expected_slot);
            assert!(machine.suspend_to_os());
        }
        assert_eq!(machine.game_slots.len(), 10);

        type_and_step(&mut machine, "fg 10", 5);
        assert_eq!(
            machine.active_slot, 10,
            "Expected multi-digit `fg 10` to resume Slot 10"
        );
        assert!(machine.suspend_to_os());

        type_and_step(&mut machine, "kill s10", 15);
        assert_eq!(
            machine.game_slots.len(),
            9,
            "Expected multi-digit `kill s10` to free and trim Slot 10"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_disk);
}
