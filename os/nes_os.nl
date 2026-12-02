// =============================================================================
// NES-OS v0.2 — Written in NesLang (.nl)
// Compiles via `nesc --os os/nes_os.nl` to 6502 assembly + iNES 1.0 OS ROM!
// =============================================================================

palette BG0 = [0x0F, 0x2A, 0x11, 0x30]; // Retro phosphor green terminal
palette SP0 = [0x0F, 0x2A, 0x1A, 0x30]; // Blinking block cursor

// Kernel zero-page variables shared with the 60Hz NMI microkernel stub
let up_secs: u8 at 0x02;
let up_mins: u8 at 0x03;
let cur_x: u8 at 0x06;
let cur_y: u8 at 0x07;

// Fixed-address OS tables
let cmd_buf: [u8; 32] at 0x0340;
let pcb: [u8; 64] at 0x6000;

// =============================================================================
// 1. Terminal Console Driver (32x30 via PRG-RAM Screen Mirror)
// =============================================================================

fn scroll_up() {
    scroll_screen();
}

fn newline() {
    cur_x = 0;
    cur_y = cur_y + 1;
    if cur_y >= 30 {
        cur_y = 29;
        scroll_up();
    }
}

fn putc(ch: u8) {
    if ch == 10 {
        newline();
        return;
    }
    if ch == 13 {
        return;
    }
    set_tile(cur_x, cur_y, ch);
    cur_x = cur_x + 1;
    if cur_x >= 32 {
        newline();
    }
}

fn clear_console() {
    let r: u8 = 1;
    while r < 30 {
        let c: u8 = 0;
        while c < 32 {
            set_tile(c, r, 0x20);
            c = c + 1;
        }
        r = r + 1;
    }
    cur_x = 0;
    cur_y = 1;
}

// =============================================================================
// 2. Formatting & Parsing Helpers (Hex, Decimal, VirtualDisk I/O)
// =============================================================================

fn print_nibble(n: u8) {
    let d: u8 = n & 0x0F;
    if d < 10 {
        putc(48 + d);
    } else {
        putc(55 + d); // 'A' (65) - 10 = 55
    }
}

fn print_hex(v: u8) {
    print_nibble(v >> 4);
    print_nibble(v & 0x0F);
}

fn hex_nibble(ch: u8) {
    if ch >= 97 {
        return ch - 87; // 'a'..'f'
    }
    if ch >= 65 {
        return ch - 55; // 'A'..'F'
    }
    return (ch - 48) & 0x0F;
}

fn parse_hex_byte(off: u8) {
    let hi: u8 = hex_nibble(cmd_buf[off]);
    let lo: u8 = hex_nibble(cmd_buf[off + 1]);
    return (hi << 4) | lo;
}

fn parse_dec(off: u8) {
    let acc: u8 = 0;
    let i: u8 = off;
    while 1 {
        let ch: u8 = cmd_buf[i];
        if ch < 48 || ch > 57 {
            return acc;
        }
        let d: u8 = ch - 48;
        acc = (acc << 1) + (acc << 3) + d;
        i = i + 1;
    }
}

fn send_arg_to_disk(off: u8) {
    poke(0x50, 0x11, 0); // DISK_RESET
    let i: u8 = off;
    while 1 {
        let ch: u8 = cmd_buf[i];
        if ch == 0 {
            return;
        }
        poke(0x50, 0x12, ch); // DISK_ARG
        i = i + 1;
    }
}

fn print_disk_stream() {
    while peek(0x50, 0x14) != 0 || peek(0x50, 0x15) != 0 {
        let b: u8 = peek(0x50, 0x13); // DISK_DATA
        putc(b);
    }
}

// =============================================================================
// 3. Background 6502 Processes (Preemptively Scheduled at 60Hz)
// =============================================================================

// PID 1: Status bar daemon — updates Row 0 ("NES-OS v0.1 | UP:MM:SS | P:N")
fn task_clockd() {
    let last_sec: u8 = 0xFF;
    while 1 {
        let s: u8 = up_secs;
        if s != last_sec {
            last_sec = s;
            print(0, 0, "NES-OS v0.1 | UP:00:00 | P:0    ");
            print_u8(17, 0, up_mins);
            print_u8(20, 0, s);

            let cnt: u8 = 0;
            let p: u8 = 0;
            while p < 4 {
                if pcb[p << 4] != 0 {
                    cnt = cnt + 1;
                }
                p = p + 1;
            }
            set_tile(27, 0, 48 + cnt);
        }
    }
}

// Spawnable PID 2/3: Live 16-bit counter at $6100..$6101 (inspect via `mem 6100`)
fn task_counter() {
    while 1 {
        let lo: u8 = peek(0x61, 0x00) + 1;
        poke(0x61, 0x00, lo);
        if lo == 0 {
            let hi: u8 = peek(0x61, 0x01) + 1;
            poke(0x61, 0x01, hi);
        }
    }
}

// Spawnable PID 2/3: Soft retro tick every second on APU Pulse 2
fn task_beeper() {
    let last_s: u8 = 0xFF;
    while 1 {
        let s: u8 = up_secs;
        if s != last_s {
            last_s = s;
            poke(0x40, 0x04, 0x83);
            poke(0x40, 0x05, 0x00);
            poke(0x40, 0x06, 0x70);
            poke(0x40, 0x07, 0x18);
        }
    }
}

// =============================================================================
// 4. Shell Command Handlers
// =============================================================================

fn do_help() {
    puts("ls          list rom/disk\n");
    puts("run <rom>   start .nes (F12=OS)\n");
    puts("fg <n>      resume game slot\n");
    puts("ps          list procs & games\n");
    puts("spawn <c|b> start counter/beep\n");
    puts("kill <id>   stop pid or s<n>\n");
    puts("cat <f>     read file\n");
    puts("write <f t> save to disk/\n");
    puts("mem <xxxx>  dump 8 bytes\n");
    puts("beep/clear/reboot\n");
}

fn do_ls() {
    poke(0x50, 0x10, 1); // CMD_LIST_DIR
    print_disk_stream();
}

fn do_cat(off: u8) {
    send_arg_to_disk(off);
    poke(0x50, 0x10, 2); // CMD_OPEN_READ
    if peek(0x50, 0x10) != 0 {
        puts("Not found.\n");
        return;
    }
    print_disk_stream();
    newline();
}

fn do_write(off: u8) {
    poke(0x50, 0x11, 0); // DISK_RESET
    let i: u8 = off;
    while 1 {
        let ch: u8 = cmd_buf[i];
        if ch == 0 {
            puts("Error.\n");
            return;
        }
        if ch == 32 {
            break;
        }
        poke(0x50, 0x12, ch); // DISK_ARG
        i = i + 1;
    }
    i = i + 1; // skip space
    while 1 {
        let c: u8 = cmd_buf[i];
        if c == 0 {
            break;
        }
        poke(0x50, 0x13, c); // DISK_DATA
        i = i + 1;
    }
    poke(0x50, 0x13, 10); // trailing '\n'
    poke(0x50, 0x10, 3);  // CMD_WRITE_FILE
    if peek(0x50, 0x10) != 0 {
        puts("Error.\n");
    } else {
        puts("Saved to disk/.\n");
    }
}

fn do_run(off: u8) {
    send_arg_to_disk(off);
    poke(0x50, 0x20, 1); // LAUNCH_ROM
    if peek(0x50, 0x22) != 0 {
        puts("Not found.\n");
    } else {
        puts("Returned to NES-OS.\n");
    }
}

fn do_fg(off: u8) {
    let slot: u8 = parse_dec(off);
    poke(0x50, 0x21, slot); // SLOT_TARGET
    poke(0x50, 0x20, 2);    // RESUME_SLOT
    if peek(0x50, 0x22) != 0 {
        puts("No such game slot.\n");
    } else {
        puts("Returned to NES-OS.\n");
    }
}

fn do_ps() {
    puts("PID NAME     TICKS\n");
    let pid: u8 = 0;
    while pid < 4 {
        let base: u8 = pid << 4;
        if pcb[base] != 0 {
            putc(48 + pid);
            putc(32);
            putc(32);
            let k: u8 = 0;
            while k < 8 {
                putc(pcb[base + 4 + k]);
                k = k + 1;
            }
            putc(32);
            print_hex(pcb[base + 3]);
            print_hex(pcb[base + 2]);
            newline();
        }
        pid = pid + 1;
    }

    puts("-- GAME SLOTS --\n");
    poke(0x50, 0x20, 4); // QUERY_SLOTS
    while 1 {
        let ch: u8 = peek(0x50, 0x23); // SLOT_INFO
        if ch == 0 {
            return;
        }
        putc(ch);
    }
}

fn do_spawn(off: u8) {
    let free_pid: u8 = 0;
    if pcb[32] == 0 {
        free_pid = 2;
    } else if pcb[48] == 0 {
        free_pid = 3;
    } else {
        puts("Max 4 6502 procs reached.\n");
        return;
    }

    let first: u8 = cmd_buf[off];
    if first == 99 { // 'c' -> counter
        spawn_task(free_pid, 0);
        puts("Spawned PID ");
        putc(48 + free_pid);
        newline();
    } else if first == 98 { // 'b' -> beeper
        spawn_task(free_pid, 1);
        puts("Spawned PID ");
        putc(48 + free_pid);
        newline();
    } else {
        puts("Usage: spawn counter|beeper\n");
    }
}

fn do_kill(off: u8) {
    let first: u8 = cmd_buf[off];
    if first == 115 || first == 83 { // 's' or 'S' -> game slot
        let slot: u8 = parse_dec(off + 1);
        poke(0x50, 0x21, slot); // SLOT_TARGET
        poke(0x50, 0x20, 3);    // KILL_SLOT
        if peek(0x50, 0x22) != 0 {
            puts("Error.\n");
        } else {
            puts("Killed.\n");
        }
        return;
    }

    let pid: u8 = first - 48;
    if pid >= 2 && pid < 4 {
        pcb[pid << 4] = 0;
        puts("Killed.\n");
    } else {
        puts("Error.\n");
    }
}

fn do_mem(off: u8) {
    let hi: u8 = parse_hex_byte(off);
    let lo: u8 = parse_hex_byte(off + 2);
    print_hex(hi);
    print_hex(lo);
    putc(58); // ':'

    let i: u8 = 0;
    while i < 8 {
        putc(32);
        let cur_lo: u8 = lo + i;
        let cur_hi: u8 = hi;
        if cur_lo < lo {
            cur_hi = cur_hi + 1;
        }
        print_hex(peek(cur_hi, cur_lo));
        i = i + 1;
    }
    newline();
}

// =============================================================================
// 5. PID 0: Interactive Shell Entry Point (`fn main`)
// =============================================================================

fn main() {
    puts("NES-OS v0.1 (NesLang Kernel)\nType 'help' for commands.\n");

    while 1 {
        puts("> ");
        let cmd_len: u8 = 0;

        // Read line from Keyboard MMIO ($5000 status, $5001 data)
        while 1 {
            while (peek(0x50, 0x00) & 1) == 0 {
                // Spin waiting for keystroke (NMI preempts smoothly to clockd/etc.)
            }
            let ch: u8 = peek(0x50, 0x01);

            if ch == 13 || ch == 10 {
                break;
            }
            if ch == 8 {
                if cmd_len > 0 && cur_x > 0 {
                    cmd_len = cmd_len - 1;
                    cur_x = cur_x - 1;
                    set_tile(cur_x, cur_y, 0x20);
                }
                continue;
            }
            if ch >= 32 && ch < 127 && cmd_len < 28 {
                cmd_buf[cmd_len] = ch;
                cmd_len = cmd_len + 1;
                putc(ch);
            }
        }

        cmd_buf[cmd_len] = 0;
        newline();

        if cmd_len == 0 {
            continue;
        }

        if cmd_eq("help") {
            do_help();
        } else if cmd_eq("clear") {
            clear_console();
        } else if cmd_eq("ls") {
            do_ls();
        } else if cmd_eq("ps") {
            do_ps();
        } else if cmd_eq("beep") {
            beep(0xC0, 5);
            puts("OK\n");
        } else if cmd_eq("reboot") {
            reboot();
        } else if cmd_prefix("run ") {
            do_run(4);
        } else if cmd_prefix("cat ") {
            do_cat(4);
        } else if cmd_prefix("write ") {
            do_write(6);
        } else if cmd_prefix("spawn ") {
            do_spawn(6);
        } else if cmd_prefix("kill ") {
            do_kill(5);
        } else if cmd_prefix("fg ") {
            do_fg(3);
        } else if cmd_prefix("mem ") {
            do_mem(4);
        } else {
            puts("Unknown cmd. Try 'help'.\n");
        }
    }
}
