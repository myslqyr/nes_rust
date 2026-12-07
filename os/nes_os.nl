// =============================================================================
// NES-OS v0.3 — 100% Self-Contained OS Written in NesLang (.nl)
// Compiles via `nesc --os os/nes_os.nl` to 6502 assembly + iNES 1.0 OS ROM!
//
// Compiler stub only provides bare-metal hardware reset + NMI context switch ABI.
// All OS policies live right here: PCB init, process creation, uptime clock,
// blinking cursor UI, Round-Robin scheduler, terminal driver, and Shell!
// =============================================================================

palette BG0 = [0x0F, 0x2A, 0x11, 0x30]; // Retro phosphor green terminal
palette SP0 = [0x0F, 0x2A, 0x1A, 0x30]; // Blinking block cursor

// OS kernel state (pure NesLang globals — compiler knows nothing about them!)
let up_frames: u8 = 0;
let up_secs: u8 = 0;
let up_mins: u8 = 0;
let nmi_cnt: u8 = 0;
let cur_x: u8 = 0;
let cur_y: u8 = 1;

// OS tables (only `pcb at 0x6000` is shared with the NMI stack-switch ABI)
let cmd_buf: [u8; 32];
let pcb: [u8; 64] at 0x6000;

// =============================================================================
// 0. Kernel Boot, Process Creation & 60Hz Preemptive Scheduler
// =============================================================================

fn set_pcb_name(pid: u8, c0: u8, c1: u8, c2: u8, c3: u8, c4: u8, c5: u8, c6: u8, c7: u8) {
    let b: u8 = (pid << 4) + 4;
    pcb[b] = c0;
    pcb[b + 1] = c1;
    pcb[b + 2] = c2;
    pcb[b + 3] = c3;
    pcb[b + 4] = c4;
    pcb[b + 5] = c5;
    pcb[b + 6] = c6;
    pcb[b + 7] = c7;
}

// Build a 16-byte 6502 NMI interrupt frame on the target PID's 64-byte stack slice
// so the next NMI context switch can RTI directly into (entry_hi:entry_lo).
fn init_task(pid: u8, stack_top: u8, entry_hi: u8, entry_lo: u8) {
    poke(0x01, stack_top, entry_hi);
    poke(0x01, stack_top - 1, entry_lo);
    poke(0x01, stack_top - 2, 0x20); // Status P (I=0, U=1)
    let k: u8 = 3;
    while k < 16 {
        poke(0x01, stack_top - k, 0); // A, X, Y + 10 compiler scratch ZP bytes
        k = k + 1;
    }
    let base: u8 = pid << 4;
    pcb[base + 1] = stack_top - 16; // saved_sp
    pcb[base + 2] = 0;              // ticks_lo
    pcb[base + 3] = 0;              // ticks_hi
    pcb[base] = 1;                  // READY
}

fn os_init() {
    // Clear PCB table & demo counter ($6100..$6101)
    let i: u8 = 0;
    while i < 64 {
        pcb[i] = 0;
        i = i + 1;
    }
    poke(0x61, 0x00, 0);
    poke(0x61, 0x01, 0);

    // Clear Keyboard MMIO queue ($5000) and reset cursor
    poke(0x50, 0x00, 0);
    cur_x = 0;
    cur_y = 1;

    // Register PID 0 (`shell   `) on current stack ($01FF..$01C0)
    pcb[0] = 1;
    pcb[1] = 0xFF;
    set_pcb_name(0, 115, 104, 101, 108, 108, 32, 32, 32); // "shell   "

    // Register PID 1 (`clockd  `) on stack slice ($01BF..$0180)
    set_pcb_name(1, 99, 108, 111, 99, 107, 100, 32, 32); // "clockd  "
    init_task(1, 0xBF, fn_hi(task_clockd), fn_lo(task_clockd));

    // Unlock 60Hz preemptive multitasking!
    sched_lock(0);
}

// Called once per frame (60Hz) by the bare-metal NMI context-switch stub.
// Owns: uptime clock, blinking Sprite 0 cursor, tick accounting, and scheduling policy!
fn schedule(cur: u8) {
    // 1. Update OS uptime clock (60 fps -> secs -> mins)
    nmi_cnt = nmi_cnt + 1;
    up_frames = up_frames + 1;
    if up_frames >= 60 {
        up_frames = 0;
        up_secs = up_secs + 1;
        if up_secs >= 60 {
            up_secs = 0;
            up_mins = up_mins + 1;
            if up_mins >= 100 {
                up_mins = 0;
            }
        }
    }

    // 2. Update blinking block cursor (Sprite 0 in OAM shadow $0200..$0203)
    if (nmi_cnt & 0x10) == 0 {
        poke(0x02, 0x00, (cur_y << 3) - 1);
        poke(0x02, 0x01, 0x7F);
        poke(0x02, 0x02, 0x00);
        poke(0x02, 0x03, cur_x << 3);
    } else {
        poke(0x02, 0x00, 0xFF);
    }

    // 3. Increment 16-bit CPU tick counter for current process
    let base: u8 = cur << 4;
    let tlo: u8 = pcb[base + 2] + 1;
    pcb[base + 2] = tlo;
    if tlo == 0 {
        pcb[base + 3] = pcb[base + 3] + 1;
    }

    // 4. Round-Robin policy: pick next READY process in PID 0..3
    let next: u8 = cur;
    let tries: u8 = 0;
    while tries < 4 {
        next = (next + 1) & 3;
        if pcb[next << 4] == 1 {
            return next;
        }
        tries = tries + 1;
    }
    return 0;
}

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
    let stack_top: u8 = 0;
    if pcb[32] == 0 {
        free_pid = 2;
        stack_top = 0x7F;
    } else if pcb[48] == 0 {
        free_pid = 3;
        stack_top = 0x3F;
    } else {
        puts("Max 4 6502 procs reached.\n");
        return;
    }

    let first: u8 = cmd_buf[off];
    if first == 99 { // 'c' -> counter
        sched_lock(1);
        set_pcb_name(free_pid, 99, 111, 117, 110, 116, 101, 114, 32); // "counter "
        init_task(free_pid, stack_top, fn_hi(task_counter), fn_lo(task_counter));
        sched_lock(0);
        puts("Spawned PID ");
        putc(48 + free_pid);
        newline();
    } else if first == 98 { // 'b' -> beeper
        sched_lock(1);
        set_pcb_name(free_pid, 98, 101, 101, 112, 101, 114, 32, 32); // "beeper  "
        init_task(free_pid, stack_top, fn_hi(task_beeper), fn_lo(task_beeper));
        sched_lock(0);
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
    os_init();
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

        if str_eq(cmd_buf, "help") {
            do_help();
        } else if str_eq(cmd_buf, "clear") {
            clear_console();
        } else if str_eq(cmd_buf, "ls") {
            do_ls();
        } else if str_eq(cmd_buf, "ps") {
            do_ps();
        } else if str_eq(cmd_buf, "beep") {
            beep(0xC0, 5);
            puts("OK\n");
        } else if str_eq(cmd_buf, "reboot") {
            reboot();
        } else if str_prefix(cmd_buf, "run ") {
            do_run(4);
        } else if str_prefix(cmd_buf, "cat ") {
            do_cat(4);
        } else if str_prefix(cmd_buf, "write ") {
            do_write(6);
        } else if str_prefix(cmd_buf, "spawn ") {
            do_spawn(6);
        } else if str_prefix(cmd_buf, "kill ") {
            do_kill(5);
        } else if str_prefix(cmd_buf, "fg ") {
            do_fg(3);
        } else if str_prefix(cmd_buf, "mem ") {
            do_mem(4);
        } else {
            puts("Unknown cmd. Try 'help'.\n");
        }
    }
}
