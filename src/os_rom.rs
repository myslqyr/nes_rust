use crate::asm6502::Asm6502;
use crate::cartridge::Cartridge;
use crate::font8x8::build_ascii_chr_rom;

// Zero-page layout
const ZP_CUR_PID: u8 = 0x00;
const ZP_TMP0: u8 = 0x01;
const ZP_TMP1: u8 = 0x02;
const ZP_TMP2: u8 = 0x03;
const ZP_PTR_LO: u8 = 0x04;
const ZP_PTR_HI: u8 = 0x05;
const ZP_CUR_X: u8 = 0x06;
const ZP_CUR_Y: u8 = 0x07;
const ZP_UP_FRAMES: u8 = 0x08;
const ZP_UP_SECS: u8 = 0x09;
const ZP_UP_MINS: u8 = 0x0A;
const ZP_CMD_LEN: u8 = 0x0B;
const ZP_NMI_CNT: u8 = 0x0C;
const ZP_NMI_PTR_LO: u8 = 0x0E;
const ZP_NMI_PTR_HI: u8 = 0x0F;
const ZP_NMI_TMP: u8 = 0x10;
const ZP_ARG_OFF: u8 = 0x11;
const ZP_MEM_LO: u8 = 0x12;
const ZP_MEM_HI: u8 = 0x13;
const ZP_BEEP_LAST: u8 = 0x14;
const ZP_CLK_LAST: u8 = 0x15;
const ZP_SCHED_LOCK: u8 = 0x16;
const ZP_SCR_LO: u8 = 0x17;
const ZP_SCR_HI: u8 = 0x18;
const ZP_NMI_FLUSHED: u8 = 0x19;

// RAM & PRG-RAM addresses
const DIRTY_ROWS: u16 = 0x0300; // 30 bytes (0..29)
const CMD_BUF: u16 = 0x0340; // 32 bytes
const PCB_BASE: u16 = 0x6000; // 4 PCBs * 16 bytes (0x6000..0x603F)
const DEMO_COUNTER: u16 = 0x6100; // 2-byte live counter incremented by `counter` task
const SCREEN_MIRROR: u16 = 0x6400; // 30 * 32 = 960 bytes (0x6400..0x67BF)

// Hardware MMIO addresses
const KB_STATUS: u16 = 0x5000;
const KB_DATA: u16 = 0x5001;
const DISK_CMD: u16 = 0x5010;
const DISK_RESET: u16 = 0x5011;
const DISK_ARG: u16 = 0x5012;
const DISK_DATA: u16 = 0x5013;
const DISK_REM_LO: u16 = 0x5014;
const DISK_REM_HI: u16 = 0x5015;
const SLOT_CMD: u16 = 0x5020;
const SLOT_TARGET: u16 = 0x5021;
const SLOT_RESULT: u16 = 0x5022;
const SLOT_INFO: u16 = 0x5023;

/// Build the 6502 NES-OS Cartridge (Mapper 0, 16KB PRG ROM + 8KB ASCII Font CHR ROM).
pub fn build_os_rom() -> Cartridge {
    let mut prg = vec![0xEAu8; 16 * 1024];
    let chr = build_ascii_chr_rom();

    let mut a = Asm6502::new(0xC000);

    // =========================================================================
    // 1. RESET & KERNEL BOOT
    // =========================================================================
    a.label("reset");
    a.sei();
    a.cld();
    a.ldx_imm(0xFF);
    a.txs();

    // Disable PPU during init
    a.lda_imm(0x00);
    a.sta_abs(0x2000);
    a.sta_abs(0x2001);

    // Enable APU Pulse 1 & Pulse 2, and inhibit APU Frame Counter IRQ ($4017 = $40)
    a.lda_imm(0x03);
    a.sta_abs(0x4015);
    a.lda_imm(0x40);
    a.sta_abs(0x4017);

    // Wait 1st VBlank
    a.label("vb1");
    a.bit_abs(0x2002);
    a.bpl("vb1");

    // Clear Zero Page ($00..$3F)
    a.ldx_imm(0x00);
    a.lda_imm(0x00);
    a.label("clr_zp");
    a.sta_zpx(0x00);
    a.inx();
    a.cpx_imm(0x40);
    a.bne("clr_zp");

    // Clear PCB table ($6000..$603F) & DEMO_COUNTER
    a.ldx_imm(0x00);
    a.lda_imm(0x00);
    a.label("clr_pcb");
    a.sta_abx(PCB_BASE);
    a.inx();
    a.cpx_imm(0x40);
    a.bne("clr_pcb");
    a.sta_abs(DEMO_COUNTER);
    a.sta_abs(DEMO_COUNTER + 1);

    // Hide all OAM sprites ($0200..$02FF = $FF)
    a.ldx_imm(0x00);
    a.lda_imm(0xFF);
    a.label("clr_oam");
    a.sta_abx(0x0200);
    a.inx();
    a.bne("clr_oam");

    // Write Palettes ($3F00..$3F1F): retro phosphor green & cyan terminal theme
    a.bit_abs(0x2002);
    a.lda_imm(0x3F);
    a.sta_abs(0x2006);
    a.lda_imm(0x00);
    a.sta_abs(0x2006);
    let palettes: [u8; 32] = [
        0x0F, 0x2A, 0x11, 0x30, // BG0: black bg, bright green text, blue bar, white
        0x0F, 0x30, 0x11, 0x21, // BG1: white/cyan text
        0x0F, 0x28, 0x11, 0x30, // BG2: amber
        0x0F, 0x2A, 0x11, 0x30, // BG3
        0x0F, 0x2A, 0x1A, 0x30, // SP0: bright cursor
        0x0F, 0x2A, 0x1A, 0x30,
        0x0F, 0x2A, 0x1A, 0x30,
        0x0F, 0x2A, 0x1A, 0x30,
    ];
    for &c in &palettes {
        a.lda_imm(c);
        a.sta_abs(0x2007);
    }

    // Clear Nametable 0 ($2000..$23FF) to spaces (0x20) and attributes to 0
    a.bit_abs(0x2002);
    a.lda_imm(0x20);
    a.sta_abs(0x2006);
    a.lda_imm(0x00);
    a.sta_abs(0x2006);
    a.ldy_imm(0x00);
    a.label("clr_nt_outer");
    a.ldx_imm(0x00);
    a.lda_imm(b' ');
    a.label("clr_nt_inner");
    a.sta_abs(0x2007);
    a.inx();
    a.bne("clr_nt_inner");
    a.iny();
    a.cpy_imm(0x04);
    a.bne("clr_nt_outer");

    // Clear Attribute Table 0 ($23C0..$23FF) to 0x00 so all tiles use BG0
    a.bit_abs(0x2002);
    a.lda_imm(0x23);
    a.sta_abs(0x2006);
    a.lda_imm(0xC0);
    a.sta_abs(0x2006);
    a.ldx_imm(64);
    a.lda_imm(0x00);
    a.label("clr_attr_loop");
    a.sta_abs(0x2007);
    a.dex();
    a.bne("clr_attr_loop");

    // Clear Screen Mirror ($6400..$67BF) to spaces and mark all rows clean initially
    a.jsr("clear_screen_buf");

    // Initialize PCB 0 (`shell   `): state=1 (READY), running on current stack ($01FF..$01C0)
    a.lda_imm(0x01);
    a.sta_abs(PCB_BASE);
    a.lda_imm(0xFF);
    a.sta_abs(PCB_BASE + 1);
    emit_copy_name(&mut a, PCB_BASE + 4, b"shell   ");

    // Initialize PCB 1 (`clockd  `): state=1 (READY), stack $01BF..$0180
    emit_init_task(&mut a, 1, 0xBF, "task_clockd", b"clockd  ");

    // Start cursor at (0, 1)
    a.lda_imm(0);
    a.sta_zp(ZP_CUR_X);
    a.lda_imm(1);
    a.sta_zp(ZP_CUR_Y);
    a.lda_imm(0xFF);
    a.sta_zp(ZP_CLK_LAST);

    // Clear keyboard queue
    a.sta_abs(KB_STATUS);

    // Enable PPU (NMI + BG + Sprites)
    a.bit_abs(0x2002);
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.sta_abs(0x2005);
    a.lda_imm(0x80); // NMI enable
    a.sta_abs(0x2000);
    a.lda_imm(0x1E); // Show BG + Sprites
    a.sta_abs(0x2001);
    a.cli();

    // Jump into PID 0 (Shell)
    a.jmp("task_shell");

    // =========================================================================
    // 2. PREEMPTIVE 60Hz VBLANK NMI HANDLER & SCHEDULER
    // =========================================================================
    a.label("nmi_handler");
    a.pha();
    a.txa();
    a.pha();
    a.tya();
    a.pha();

    // Increment frame counter & uptime clock
    a.inc_zp(ZP_NMI_CNT);
    a.inc_zp(ZP_UP_FRAMES);
    a.lda_zp(ZP_UP_FRAMES);
    a.cmp_imm(60);
    a.bcc("nmi_clock_done");
    a.lda_imm(0);
    a.sta_zp(ZP_UP_FRAMES);
    a.inc_zp(ZP_UP_SECS);
    a.lda_zp(ZP_UP_SECS);
    a.cmp_imm(60);
    a.bcc("nmi_clock_done");
    a.lda_imm(0);
    a.sta_zp(ZP_UP_SECS);
    a.inc_zp(ZP_UP_MINS);
    a.lda_zp(ZP_UP_MINS);
    a.cmp_imm(100);
    a.bcc("nmi_clock_done");
    a.lda_imm(0);
    a.sta_zp(ZP_UP_MINS);
    a.label("nmi_clock_done");

    // Flush up to 2 dirty rows from SCREEN_MIRROR to PPU Nametable $2000
    // (safely within 2273-cycle NTSC VBlank budget including OAM DMA)
    a.lda_imm(0);
    a.sta_zp(ZP_NMI_FLUSHED);
    a.ldx_imm(0);
    a.label("nmi_row_loop");
    a.lda_abx(DIRTY_ROWS);
    a.beq("nmi_row_next");

    // Clear dirty flag for row X
    a.lda_imm(0);
    a.sta_abx(DIRTY_ROWS);

    // Set PPUADDR for row X
    a.bit_abs(0x2002);
    a.lda_abx_lbl("row_ppu_hi");
    a.sta_abs(0x2006);
    a.lda_abx_lbl("row_ppu_lo");
    a.sta_abs(0x2006);

    // Set NMI_PTR to SCREEN_MIRROR + row * 32
    a.lda_abx_lbl("row_ram_lo");
    a.sta_zp(ZP_NMI_PTR_LO);
    a.lda_abx_lbl("row_ram_hi");
    a.sta_zp(ZP_NMI_PTR_HI);

    // Copy 32 bytes to PPUDATA
    a.ldy_imm(0);
    a.label("nmi_col_loop");
    a.lda_izy(ZP_NMI_PTR_LO);
    a.sta_abs(0x2007);
    a.iny();
    a.cpy_imm(32);
    a.bne("nmi_col_loop");

    a.inc_zp(ZP_NMI_FLUSHED);
    a.lda_zp(ZP_NMI_FLUSHED);
    a.cmp_imm(2);
    a.bcs("nmi_flush_done");

    a.label("nmi_row_next");
    a.inx();
    a.cpx_imm(30);
    a.bne("nmi_row_loop");
    a.label("nmi_flush_done");

    // Reset PPU scroll to (0, 0)
    a.bit_abs(0x2002);
    a.lda_imm(0);
    a.sta_abs(0x2005);
    a.sta_abs(0x2005);

    // Update blinking cursor in OAM Sprite 0
    a.lda_zp(ZP_NMI_CNT);
    a.and_imm(0x10);
    a.bne("nmi_cursor_hide");
    // Y = CUR_Y * 8 - 1
    a.lda_zp(ZP_CUR_Y);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.sec();
    a.sbc_imm(1);
    a.sta_abs(0x0200);
    a.lda_imm(0x7F); // Block cursor tile
    a.sta_abs(0x0201);
    a.lda_imm(0x00); // Palette 0
    a.sta_abs(0x0202);
    // X = CUR_X * 8
    a.lda_zp(ZP_CUR_X);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.sta_abs(0x0203);
    a.jmp("nmi_oam_dma");

    a.label("nmi_cursor_hide");
    a.lda_imm(0xFF);
    a.sta_abs(0x0200);

    a.label("nmi_oam_dma");
    a.lda_imm(0x00);
    a.sta_abs(0x2003);
    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    // Increment current process CPU tick counter (16-bit)
    a.lda_zp(ZP_CUR_PID);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a(); // X = CUR_PID * 16
    a.tax();
    a.inc_abx(PCB_BASE + 2);
    a.bne("nmi_tick_hi_done");
    a.inc_abx(PCB_BASE + 3);
    a.label("nmi_tick_hi_done");

    // Check SCHED_LOCK before context switching
    a.lda_zp(ZP_SCHED_LOCK);
    a.bne("nmi_exit");

    // Save current SP into PCB[CUR_PID].saved_sp
    a.tsx();
    a.stx_zp(ZP_NMI_TMP);
    a.lda_zp(ZP_CUR_PID);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.tax();
    a.lda_zp(ZP_NMI_TMP);
    a.sta_abx(PCB_BASE + 1);

    // Round-robin pick next READY process (0..3)
    a.lda_zp(ZP_CUR_PID);
    a.sta_zp(ZP_NMI_TMP);
    a.ldy_imm(4);
    a.label("sched_loop");
    a.inc_zp(ZP_NMI_TMP);
    a.lda_zp(ZP_NMI_TMP);
    a.and_imm(0x03);
    a.sta_zp(ZP_NMI_TMP);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.tax();
    a.lda_abx(PCB_BASE);
    a.cmp_imm(0x01); // READY?
    a.beq("sched_found");
    a.dey();
    a.bne("sched_loop");
    // Fallback to PID 0
    a.lda_imm(0);
    a.sta_zp(ZP_NMI_TMP);
    a.ldx_imm(0);

    a.label("sched_found");
    a.lda_zp(ZP_NMI_TMP);
    a.sta_zp(ZP_CUR_PID);
    a.lda_abx(PCB_BASE + 1); // Restore saved_sp
    a.tax();
    a.txs();

    a.label("nmi_exit");
    a.pla();
    a.tay();
    a.pla();
    a.tax();
    a.pla();
    a.rti();

    a.label("irq_handler");
    a.rti();

    // =========================================================================
    // 3. PID 1: BACKGROUND STATUS BAR DAEMON (`clockd`)
    // =========================================================================
    // Writes "NES-OS v0.1 | UP:MM:SS | P:N    " into Row 0 ($6400..$641F)
    a.label("task_clockd");
    a.lda_zp(ZP_UP_SECS);
    a.cmp_zp(ZP_CLK_LAST);
    a.beq("task_clockd");
    a.sta_zp(ZP_CLK_LAST);

    // Copy static template "NES-OS v0.1 | UP:00:00 | P:0    " to $6400
    a.ldx_imm(0);
    a.label("clk_tpl_loop");
    a.lda_abx_lbl("str_status_bar");
    a.sta_abx(SCREEN_MIRROR);
    a.inx();
    a.cpx_imm(32);
    a.bne("clk_tpl_loop");

    // Format minutes (00..99) at $6400 + 17..18
    a.lda_zp(ZP_UP_MINS);
    a.ldx_imm(0);
    a.label("clk_min_div");
    a.cmp_imm(10);
    a.bcc("clk_min_done");
    a.sec();
    a.sbc_imm(10);
    a.inx();
    a.jmp("clk_min_div");
    a.label("clk_min_done");
    a.clc();
    a.adc_imm(b'0');
    a.sta_abs(SCREEN_MIRROR + 18);
    a.txa();
    a.clc();
    a.adc_imm(b'0');
    a.sta_abs(SCREEN_MIRROR + 17);

    // Format seconds (00..59) at $6400 + 20..21
    a.lda_zp(ZP_UP_SECS);
    a.ldx_imm(0);
    a.label("clk_sec_div");
    a.cmp_imm(10);
    a.bcc("clk_sec_done");
    a.sec();
    a.sbc_imm(10);
    a.inx();
    a.jmp("clk_sec_div");
    a.label("clk_sec_done");
    a.clc();
    a.adc_imm(b'0');
    a.sta_abs(SCREEN_MIRROR + 21);
    a.txa();
    a.clc();
    a.adc_imm(b'0');
    a.sta_abs(SCREEN_MIRROR + 20);

    // Count active 6502 processes (0..3) and write digit at $6400 + 27
    a.ldy_imm(0);
    a.ldx_imm(0);
    a.label("clk_cnt_proc");
    a.lda_abx(PCB_BASE);
    a.beq("clk_cnt_skip");
    a.iny();
    a.label("clk_cnt_skip");
    a.txa();
    a.clc();
    a.adc_imm(16);
    a.tax();
    a.cpx_imm(64);
    a.bne("clk_cnt_proc");
    a.tya();
    a.clc();
    a.adc_imm(b'0');
    a.sta_abs(SCREEN_MIRROR + 27);

    // Mark Row 0 dirty for VBlank NMI flush
    a.lda_imm(1);
    a.sta_abs(DIRTY_ROWS);
    a.jmp("task_clockd");

    // =========================================================================
    // 4. SPAWNABLE BACKGROUND TASKS (`counter` & `beeper`)
    // =========================================================================
    a.label("task_counter");
    a.inc_abs(DEMO_COUNTER);
    a.bne("task_counter");
    a.inc_abs(DEMO_COUNTER + 1);
    a.jmp("task_counter");

    a.label("task_beeper");
    a.lda_zp(ZP_UP_SECS);
    a.cmp_zp(ZP_BEEP_LAST);
    a.beq("task_beeper");
    a.sta_zp(ZP_BEEP_LAST);
    // Soft Pulse 2 tick every second
    a.lda_imm(0x83);
    a.sta_abs(0x4004);
    a.lda_imm(0x00);
    a.sta_abs(0x4005);
    a.lda_imm(0x70);
    a.sta_abs(0x4006);
    a.lda_imm(0x18);
    a.sta_abs(0x4007);
    a.jmp("task_beeper");

    // =========================================================================
    // 5. PID 0: INTERACTIVE SHELL (`shell`)
    // =========================================================================
    a.label("task_shell");
    emit_print_str(&mut a, "str_banner");

    a.label("shell_prompt");
    emit_print_str(&mut a, "str_prompt");
    a.lda_imm(0);
    a.sta_zp(ZP_CMD_LEN);

    a.label("shell_read_key");
    a.lda_abs(KB_STATUS);
    a.and_imm(0x01);
    a.beq("shell_read_key");
    a.lda_abs(KB_DATA);

    // Enter (0x0D or 0x0A)?
    a.cmp_imm(0x0D);
    a.beq("shell_exec");
    a.cmp_imm(0x0A);
    a.beq("shell_exec");

    // Backspace (0x08)?
    a.cmp_imm(0x08);
    a.beq("shell_bs");

    // Printable ASCII (0x20..0x7E)?
    a.cmp_imm(0x20);
    a.bcc("shell_read_key");
    a.cmp_imm(0x7F);
    a.bcs("shell_read_key");

    // Ignore if CMD_LEN >= 28
    a.ldx_zp(ZP_CMD_LEN);
    a.cpx_imm(28);
    a.bcs("shell_read_key");

    a.sta_abx(CMD_BUF);
    a.inc_zp(ZP_CMD_LEN);
    a.jsr("putc");
    a.jmp("shell_read_key");

    a.label("shell_bs");
    a.lda_zp(ZP_CMD_LEN);
    a.beq("shell_read_key");
    a.dec_zp(ZP_CMD_LEN);
    a.lda_zp(ZP_CUR_X);
    a.beq("shell_read_key");
    a.dec_zp(ZP_CUR_X);
    a.lda_imm(b' ');
    a.jsr("putc_at_cur");
    a.jmp("shell_read_key");

    // Null-terminate CMD_BUF and dispatch
    a.label("shell_exec");
    a.ldx_zp(ZP_CMD_LEN);
    a.lda_imm(0);
    a.sta_abx(CMD_BUF);
    a.jsr("newline");
    a.lda_zp(ZP_CMD_LEN);
    a.beq("shell_prompt");

    // Command dispatch table
    emit_cmd_check(&mut a, "cmd_str_help", "do_help", false);
    emit_cmd_check(&mut a, "cmd_str_clear", "do_clear", false);
    emit_cmd_check(&mut a, "cmd_str_ls", "do_ls", false);
    emit_cmd_check(&mut a, "cmd_str_ps", "do_ps", false);
    emit_cmd_check(&mut a, "cmd_str_beep", "do_beep", false);
    emit_cmd_check(&mut a, "cmd_str_reboot", "do_reboot", false);
    emit_cmd_check(&mut a, "cmd_str_run", "do_run", true);
    emit_cmd_check(&mut a, "cmd_str_cat", "do_cat", true);
    emit_cmd_check(&mut a, "cmd_str_write", "do_write", true);
    emit_cmd_check(&mut a, "cmd_str_spawn", "do_spawn", true);
    emit_cmd_check(&mut a, "cmd_str_kill", "do_kill", true);
    emit_cmd_check(&mut a, "cmd_str_fg", "do_fg", true);
    emit_cmd_check(&mut a, "cmd_str_mem", "do_mem", true);

    // Unknown command
    emit_print_str(&mut a, "str_unknown");
    a.jmp("shell_prompt");

    // --- Command: help ---
    a.label("do_help");
    emit_print_str(&mut a, "str_help");
    a.jmp("shell_prompt");

    // --- Command: clear ---
    a.label("do_clear");
    a.jsr("clear_console_rows");
    a.lda_imm(0);
    a.sta_zp(ZP_CUR_X);
    a.lda_imm(1);
    a.sta_zp(ZP_CUR_Y);
    a.jmp("shell_prompt");

    // --- Command: beep ---
    a.label("do_beep");
    a.lda_imm(0x8A);
    a.sta_abs(0x4000);
    a.lda_imm(0x00);
    a.sta_abs(0x4001);
    a.lda_imm(0xC0);
    a.sta_abs(0x4002);
    a.lda_imm(0x28);
    a.sta_abs(0x4003);
    emit_print_str(&mut a, "str_ok");
    a.jmp("shell_prompt");

    // --- Command: reboot ---
    a.label("do_reboot");
    a.jmp("reset");

    // --- Command: ls ---
    a.label("do_ls");
    a.lda_imm(1); // CMD_LIST_DIR
    a.sta_abs(DISK_CMD);
    a.jsr("print_disk_stream");
    a.jmp("shell_prompt");

    // --- Command: cat <file> ---
    a.label("do_cat");
    a.jsr("send_arg_to_disk");
    a.lda_imm(2); // CMD_OPEN_READ
    a.sta_abs(DISK_CMD);
    a.lda_abs(DISK_CMD);
    a.bne("cat_err");
    a.jsr("print_disk_stream");
    a.jsr("newline");
    a.jmp("shell_prompt");
    a.label("cat_err");
    emit_print_str(&mut a, "str_not_found");
    a.jmp("shell_prompt");

    // --- Command: write <file> <text> ---
    a.label("do_write");
    a.sta_abs(DISK_RESET);
    a.ldx_zp(ZP_ARG_OFF);
    // Copy filename until space or NUL
    a.label("wr_fname_loop");
    a.lda_abx(CMD_BUF);
    a.beq("wr_err");
    a.cmp_imm(b' ');
    a.beq("wr_text_start");
    a.sta_abs(DISK_ARG);
    a.inx();
    a.jmp("wr_fname_loop");
    a.label("wr_text_start");
    a.inx(); // skip space
    a.label("wr_text_loop");
    a.lda_abx(CMD_BUF);
    a.beq("wr_commit");
    a.sta_abs(DISK_DATA);
    a.inx();
    a.jmp("wr_text_loop");
    a.label("wr_commit");
    a.lda_imm(0x0A); // trailing newline
    a.sta_abs(DISK_DATA);
    a.lda_imm(3); // CMD_WRITE_FILE
    a.sta_abs(DISK_CMD);
    a.lda_abs(DISK_CMD);
    a.bne("wr_err");
    emit_print_str(&mut a, "str_saved");
    a.jmp("shell_prompt");
    a.label("wr_err");
    emit_print_str(&mut a, "str_err");
    a.jmp("shell_prompt");

    // --- Command: run <game.nes> ---
    a.label("do_run");
    a.jsr("send_arg_to_disk");
    a.lda_imm(1); // LAUNCH_ROM
    a.sta_abs(SLOT_CMD);
    a.lda_abs(SLOT_RESULT);
    a.bne("run_err");
    emit_print_str(&mut a, "str_resumed_os");
    a.jmp("shell_prompt");
    a.label("run_err");
    emit_print_str(&mut a, "str_not_found");
    a.jmp("shell_prompt");

    // --- Command: fg <1..255> ---
    a.label("do_fg");
    a.ldx_zp(ZP_ARG_OFF);
    a.jsr("parse_dec_u8");
    a.sta_abs(SLOT_TARGET);
    a.lda_imm(2); // RESUME_SLOT
    a.sta_abs(SLOT_CMD);
    a.lda_abs(SLOT_RESULT);
    a.bne("fg_err");
    emit_print_str(&mut a, "str_resumed_os");
    a.jmp("shell_prompt");
    a.label("fg_err");
    emit_print_str(&mut a, "str_no_slot");
    a.jmp("shell_prompt");

    // --- Command: ps ---
    a.label("do_ps");
    emit_print_str(&mut a, "str_ps_hdr");
    a.lda_imm(0);
    a.sta_zp(ZP_TMP0); // pid = 0..3
    a.label("ps_loop");
    a.lda_zp(ZP_TMP0);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.sta_zp(ZP_TMP1); // offset = pid * 16
    a.tax();
    a.lda_abx(PCB_BASE);
    a.beq("ps_next");

    // Print PID digit
    a.lda_zp(ZP_TMP0);
    a.clc();
    a.adc_imm(b'0');
    a.jsr("putc");
    a.lda_imm(b' ');
    a.jsr("putc");
    a.lda_imm(b' ');
    a.jsr("putc");

    // Print 8-char process name
    a.ldy_imm(0);
    a.label("ps_name_loop");
    a.lda_zp(ZP_TMP1);
    a.clc();
    a.adc_imm(4);
    a.sta_zp(ZP_TMP2);
    a.tya();
    a.clc();
    a.adc_zp(ZP_TMP2);
    a.tax();
    a.lda_abx(PCB_BASE);
    a.jsr("putc");
    a.iny();
    a.cpy_imm(8);
    a.bne("ps_name_loop");

    a.lda_imm(b' ');
    a.jsr("putc");
    // Print ticks hex (hi then lo)
    a.ldx_zp(ZP_TMP1);
    a.lda_abx(PCB_BASE + 3);
    a.jsr("print_hex");
    a.ldx_zp(ZP_TMP1);
    a.lda_abx(PCB_BASE + 2);
    a.jsr("print_hex");
    a.jsr("newline");

    a.label("ps_next");
    a.inc_zp(ZP_TMP0);
    a.lda_zp(ZP_TMP0);
    a.cmp_imm(4);
    a.bne("ps_loop");

    // Print Hardware Game Slots from SlotController ($5020=4, read $5023)
    emit_print_str(&mut a, "str_slots_hdr");
    a.lda_imm(4); // QUERY_SLOTS
    a.sta_abs(SLOT_CMD);
    a.label("ps_slot_loop");
    a.lda_abs(SLOT_INFO);
    a.beq("ps_done");
    a.jsr("putc");
    a.jmp("ps_slot_loop");
    a.label("ps_done");
    a.jmp("shell_prompt");

    // --- Command: spawn <counter|beeper> ---
    a.label("do_spawn");
    // Find free PID in 2..3
    a.lda_imm(1);
    a.sta_zp(ZP_SCHED_LOCK);

    a.lda_abs(PCB_BASE + 32); // PID 2 state
    a.beq("spawn_use_2");
    a.lda_abs(PCB_BASE + 48); // PID 3 state
    a.beq("spawn_use_3");
    a.lda_imm(0);
    a.sta_zp(ZP_SCHED_LOCK);
    emit_print_str(&mut a, "str_proc_full");
    a.jmp("shell_prompt");

    a.label("spawn_use_2");
    a.lda_imm(2);
    a.sta_zp(ZP_TMP0); // pid
    a.lda_imm(0x7F);
    a.sta_zp(ZP_TMP1); // stack top
    a.jmp("spawn_check_name");

    a.label("spawn_use_3");
    a.lda_imm(3);
    a.sta_zp(ZP_TMP0);
    a.lda_imm(0x3F);
    a.sta_zp(ZP_TMP1);

    a.label("spawn_check_name");
    a.ldx_zp(ZP_ARG_OFF);
    a.lda_abx(CMD_BUF);
    a.cmp_imm(b'c'); // "counter"
    a.beq("spawn_counter");
    a.cmp_imm(b'b'); // "beeper"
    a.beq("spawn_beeper");
    a.lda_imm(0);
    a.sta_zp(ZP_SCHED_LOCK);
    emit_print_str(&mut a, "str_spawn_usage");
    a.jmp("shell_prompt");

    a.label("spawn_counter");
    a.lda_lo("task_counter");
    a.sta_zp(ZP_MEM_LO);
    a.lda_hi("task_counter");
    a.sta_zp(ZP_MEM_HI);
    a.lda_lo("name_counter");
    a.sta_zp(ZP_PTR_LO);
    a.lda_hi("name_counter");
    a.sta_zp(ZP_PTR_HI);
    a.jmp("spawn_commit");

    a.label("spawn_beeper");
    a.lda_lo("task_beeper");
    a.sta_zp(ZP_MEM_LO);
    a.lda_hi("task_beeper");
    a.sta_zp(ZP_MEM_HI);
    a.lda_lo("name_beeper");
    a.sta_zp(ZP_PTR_LO);
    a.lda_hi("name_beeper");
    a.sta_zp(ZP_PTR_HI);

    a.label("spawn_commit");
    // Build initial interrupt stack frame at $0100 + TMP1 down to TMP1-5
    a.ldx_zp(ZP_TMP1);
    a.lda_zp(ZP_MEM_HI);
    a.sta_abx(0x0100);
    a.dex();
    a.lda_zp(ZP_MEM_LO);
    a.sta_abx(0x0100);
    a.dex();
    a.lda_imm(0x20); // P
    a.sta_abx(0x0100);
    a.dex();
    a.lda_imm(0x00); // A, X, Y
    a.sta_abx(0x0100);
    a.dex();
    a.sta_abx(0x0100);
    a.dex();
    a.sta_abx(0x0100);
    a.dex();
    a.stx_zp(ZP_TMP2); // saved_sp

    // Fill PCB[TMP0]
    a.lda_zp(ZP_TMP0);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.tax();
    a.lda_zp(ZP_TMP2);
    a.sta_abx(PCB_BASE + 1);
    a.lda_imm(0);
    a.sta_abx(PCB_BASE + 2);
    a.sta_abx(PCB_BASE + 3);

    // Copy 8-byte name from (PTR_LO) to PCB+4
    a.ldy_imm(0);
    a.label("spawn_nm_loop");
    a.lda_izy(ZP_PTR_LO);
    a.sta_abx(PCB_BASE + 4);
    a.inx();
    a.iny();
    a.cpy_imm(8);
    a.bne("spawn_nm_loop");

    // Mark READY
    a.lda_zp(ZP_TMP0);
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.tax();
    a.lda_imm(1);
    a.sta_abx(PCB_BASE);

    a.lda_imm(0);
    a.sta_zp(ZP_SCHED_LOCK);
    emit_print_str(&mut a, "str_spawned");
    a.lda_zp(ZP_TMP0);
    a.clc();
    a.adc_imm(b'0');
    a.jsr("putc");
    a.jsr("newline");
    a.jmp("shell_prompt");

    // --- Command: kill <pid | s1..s4> ---
    a.label("do_kill");
    a.ldx_zp(ZP_ARG_OFF);
    a.lda_abx(CMD_BUF);
    a.cmp_imm(b's');
    a.beq("kill_game_slot");
    a.cmp_imm(b'S');
    a.beq("kill_game_slot");

    // Kill 6502 PID (only allow 2 or 3)
    a.sec();
    a.sbc_imm(b'0');
    a.cmp_imm(2);
    a.bcc("kill_deny");
    a.cmp_imm(4);
    a.bcs("kill_deny");
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.tax();
    a.lda_imm(0);
    a.sta_abx(PCB_BASE);
    emit_print_str(&mut a, "str_killed");
    a.jmp("shell_prompt");

    a.label("kill_game_slot");
    a.inx();
    a.jsr("parse_dec_u8");
    a.sta_abs(SLOT_TARGET);
    a.lda_imm(3); // KILL_SLOT
    a.sta_abs(SLOT_CMD);
    a.lda_abs(SLOT_RESULT);
    a.bne("kill_deny");
    emit_print_str(&mut a, "str_killed");
    a.jmp("shell_prompt");

    a.label("kill_deny");
    emit_print_str(&mut a, "str_err");
    a.jmp("shell_prompt");

    // --- Command: mem <4-hex> ---
    a.label("do_mem");
    a.ldx_zp(ZP_ARG_OFF);
    a.jsr("parse_hex_byte");
    a.sta_zp(ZP_MEM_HI);
    a.jsr("parse_hex_byte");
    a.sta_zp(ZP_MEM_LO);

    // Print "XXXX: "
    a.lda_zp(ZP_MEM_HI);
    a.jsr("print_hex");
    a.lda_zp(ZP_MEM_LO);
    a.jsr("print_hex");
    a.lda_imm(b':');
    a.jsr("putc");

    // Dump 8 bytes
    a.ldy_imm(0);
    a.label("mem_loop");
    a.lda_imm(b' ');
    a.jsr("putc");
    a.lda_izy(ZP_MEM_LO);
    a.jsr("print_hex");
    a.iny();
    a.cpy_imm(8);
    a.bne("mem_loop");
    a.jsr("newline");
    a.jmp("shell_prompt");

    // =========================================================================
    // 6. KERNEL SUBROUTINES (Console, Hex, Disk Helpers)
    // =========================================================================

    // send_arg_to_disk: copies CMD_BUF[ARG_OFF..] into DISK_ARG
    a.label("send_arg_to_disk");
    a.sta_abs(DISK_RESET);
    a.ldx_zp(ZP_ARG_OFF);
    a.label("sad_loop");
    a.lda_abx(CMD_BUF);
    a.beq("sad_done");
    a.sta_abs(DISK_ARG);
    a.inx();
    a.jmp("sad_loop");
    a.label("sad_done");
    a.rts();

    // print_disk_stream: reads bytes from DISK_DATA until remaining == 0
    a.label("print_disk_stream");
    a.label("pds_loop");
    a.lda_abs(DISK_REM_LO);
    a.bne("pds_read");
    a.lda_abs(DISK_REM_HI);
    a.beq("pds_done");
    a.label("pds_read");
    a.lda_abs(DISK_DATA);
    a.jsr("putc");
    a.jmp("pds_loop");
    a.label("pds_done");
    a.rts();

    // parse_dec_u8: parses unsigned decimal number (0..255) at CMD_BUF[X..], returns in A
    a.label("parse_dec_u8");
    a.lda_imm(0);
    a.sta_zp(ZP_TMP0);
    a.label("pdec_loop");
    a.lda_abx(CMD_BUF);
    a.cmp_imm(b'0');
    a.bcc("pdec_done");
    a.cmp_imm(b'9' + 1);
    a.bcs("pdec_done");
    a.sec();
    a.sbc_imm(b'0');
    a.sta_zp(ZP_TMP1); // digit
    a.lda_zp(ZP_TMP0);
    a.asl_a(); // *2
    a.sta_zp(ZP_TMP2);
    a.asl_a(); // *4
    a.asl_a(); // *8
    a.clc();
    a.adc_zp(ZP_TMP2); // *10
    a.clc();
    a.adc_zp(ZP_TMP1); // + digit
    a.sta_zp(ZP_TMP0);
    a.inx();
    a.jmp("pdec_loop");
    a.label("pdec_done");
    a.lda_zp(ZP_TMP0);
    a.rts();

    // parse_hex_byte: parses 2 ASCII hex chars at CMD_BUF[X..X+2], returns byte in A, advances X by 2
    a.label("parse_hex_byte");
    a.lda_abx(CMD_BUF);
    a.jsr("hex_nibble");
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.asl_a();
    a.sta_zp(ZP_TMP0);
    a.inx();
    a.lda_abx(CMD_BUF);
    a.jsr("hex_nibble");
    a.ora_zp(ZP_TMP0);
    a.inx();
    a.rts();

    a.label("hex_nibble");
    a.cmp_imm(b'a');
    a.bcc("hn_not_lower");
    a.sec();
    a.sbc_imm(b'a' - 10);
    a.rts();
    a.label("hn_not_lower");
    a.cmp_imm(b'A');
    a.bcc("hn_digit");
    a.sec();
    a.sbc_imm(b'A' - 10);
    a.rts();
    a.label("hn_digit");
    a.sec();
    a.sbc_imm(b'0');
    a.and_imm(0x0F);
    a.rts();

    // print_hex: prints A as 2 uppercase hex digits (preserves Y)
    a.label("print_hex");
    a.pha();
    a.lsr_a();
    a.lsr_a();
    a.lsr_a();
    a.lsr_a();
    a.jsr("print_nibble");
    a.pla();
    a.and_imm(0x0F);
    a.jsr("print_nibble");
    a.rts();

    a.label("print_nibble");
    a.cmp_imm(10);
    a.bcc("pn_dig");
    a.clc();
    a.adc_imm(b'A' - 10);
    a.jmp("putc");
    a.label("pn_dig");
    a.clc();
    a.adc_imm(b'0');
    a.jmp("putc");

    // print_str: prints NUL-terminated string at (ZP_PTR_LO)
    a.label("print_str");
    a.ldy_imm(0);
    a.label("ps_str_loop");
    a.lda_izy(ZP_PTR_LO);
    a.beq("ps_str_done");
    a.jsr("putc");
    a.inc_zp(ZP_PTR_LO);
    a.bne("ps_str_loop");
    a.inc_zp(ZP_PTR_HI);
    a.jmp("ps_str_loop");
    a.label("ps_str_done");
    a.rts();

    // putc: prints ASCII char in A (handles '\n' = 0x0A), preserves Y
    a.label("putc");
    a.cmp_imm(0x0A);
    a.beq("newline");
    a.cmp_imm(0x0D);
    a.beq("putc_ret");
    a.jsr("putc_at_cur");
    a.inc_zp(ZP_CUR_X);
    a.lda_zp(ZP_CUR_X);
    a.cmp_imm(32);
    a.bcs("newline");
    a.label("putc_ret");
    a.rts();

    // putc_at_cur: writes A into SCREEN_MIRROR[CUR_Y][CUR_X] and marks row dirty (preserves Y)
    a.label("putc_at_cur");
    a.sta_zp(ZP_TMP2);
    a.tya();
    a.pha();
    a.ldx_zp(ZP_CUR_Y);
    a.lda_abx_lbl("row_ram_lo");
    a.sta_zp(ZP_SCR_LO);
    a.lda_abx_lbl("row_ram_hi");
    a.sta_zp(ZP_SCR_HI);
    a.lda_imm(1);
    a.sta_abx(DIRTY_ROWS);
    a.ldy_zp(ZP_CUR_X);
    a.lda_zp(ZP_TMP2);
    a.sta_izy(ZP_SCR_LO);
    a.pla();
    a.tay();
    a.rts();

    // newline: CUR_X = 0, CUR_Y++, scrolls rows 1..29 up if CUR_Y == 30 (preserves Y)
    a.label("newline");
    a.tya();
    a.pha();
    a.lda_imm(0);
    a.sta_zp(ZP_CUR_X);
    a.inc_zp(ZP_CUR_Y);
    a.lda_zp(ZP_CUR_Y);
    a.cmp_imm(30);
    a.bcc("nl_done");
    a.lda_imm(29);
    a.sta_zp(ZP_CUR_Y);
    a.jsr("scroll_up");
    a.label("nl_done");
    a.pla();
    a.tay();
    a.rts();

    // scroll_up: copies rows 2..29 -> 1..28 in SCREEN_MIRROR, clears row 29, marks 1..29 dirty
    a.label("scroll_up");
    a.ldx_imm(1);
    a.label("sc_row_loop");
    a.lda_abx_lbl("row_ram_lo");
    a.sta_zp(ZP_SCR_LO);
    a.lda_abx_lbl("row_ram_hi");
    a.sta_zp(ZP_SCR_HI);
    a.inx();
    a.lda_abx_lbl("row_ram_lo");
    a.sta_zp(ZP_MEM_LO);
    a.lda_abx_lbl("row_ram_hi");
    a.sta_zp(ZP_MEM_HI);
    a.dex();

    a.ldy_imm(0);
    a.label("sc_col_loop");
    a.lda_izy(ZP_MEM_LO);
    a.sta_izy(ZP_SCR_LO);
    a.iny();
    a.cpy_imm(32);
    a.bne("sc_col_loop");

    a.lda_imm(1);
    a.sta_abx(DIRTY_ROWS);
    a.inx();
    a.cpx_imm(29);
    a.bne("sc_row_loop");

    // Clear row 29 ($6400 + 29*32 = $67A0)
    a.lda_imm(b' ');
    a.ldx_imm(0);
    a.label("sc_clr_last");
    a.sta_abx(SCREEN_MIRROR + 29 * 32);
    a.inx();
    a.cpx_imm(32);
    a.bne("sc_clr_last");
    a.lda_imm(1);
    a.sta_abs(DIRTY_ROWS + 29);
    a.rts();

    // clear_screen_buf: fills all 30 rows with spaces
    a.label("clear_screen_buf");
    a.ldx_imm(0);
    a.jsr("clear_from_row_x");
    a.rts();

    // clear_console_rows: fills rows 1..29 with spaces
    a.label("clear_console_rows");
    a.ldx_imm(1);
    a.label("clear_from_row_x");
    a.label("cfr_row");
    a.lda_abx_lbl("row_ram_lo");
    a.sta_zp(ZP_SCR_LO);
    a.lda_abx_lbl("row_ram_hi");
    a.sta_zp(ZP_SCR_HI);
    a.lda_imm(b' ');
    a.ldy_imm(0);
    a.label("cfr_col");
    a.sta_izy(ZP_SCR_LO);
    a.iny();
    a.cpy_imm(32);
    a.bne("cfr_col");
    a.lda_imm(1);
    a.sta_abx(DIRTY_ROWS);
    a.inx();
    a.cpx_imm(30);
    a.bne("cfr_row");
    a.rts();

    // =========================================================================
    // 7. READ-ONLY TABLES & STRINGS
    // =========================================================================
    a.label("row_ram_lo");
    for r in 0..30u16 {
        a.byte(((SCREEN_MIRROR + r * 32) & 0xFF) as u8);
    }
    a.label("row_ram_hi");
    for r in 0..30u16 {
        a.byte(((SCREEN_MIRROR + r * 32) >> 8) as u8);
    }
    a.label("row_ppu_lo");
    for r in 0..30u16 {
        a.byte(((0x2000 + r * 32) & 0xFF) as u8);
    }
    a.label("row_ppu_hi");
    for r in 0..30u16 {
        a.byte(((0x2000 + r * 32) >> 8) as u8);
    }

    a.label("str_status_bar");
    a.bytes(b"NES-OS v0.1 | UP:00:00 | P:0    ");

    a.label("str_banner");
    a.ascii_z("NES-OS v0.1 (6502 Multitask)\nType 'help' for commands.\n");

    a.label("str_prompt");
    a.ascii_z("> ");

    a.label("str_help");
    a.ascii_z(
        "ls          list rom/disk\n\
         run <rom>   start .nes (F12=OS)\n\
         fg <n>      resume game slot\n\
         ps          list procs & games\n\
         spawn <c|b> start counter/beep\n\
         kill <id>   stop pid or s<n>\n\
         cat <f>     read file\n\
         write <f t> save to disk/\n\
         mem <xxxx>  dump 8 bytes\n\
         beep/clear/reboot\n",
    );

    a.label("str_ps_hdr");
    a.ascii_z("PID NAME     TICKS\n");
    a.label("str_slots_hdr");
    a.ascii_z("-- GAME SLOTS --\n");
    a.label("str_ok");
    a.ascii_z("OK\n");
    a.label("str_saved");
    a.ascii_z("Saved to disk/.\n");
    a.label("str_not_found");
    a.ascii_z("Not found.\n");
    a.label("str_no_slot");
    a.ascii_z("No such game slot.\n");
    a.label("str_unknown");
    a.ascii_z("Unknown cmd. Try 'help'.\n");
    a.label("str_err");
    a.ascii_z("Error.\n");
    a.label("str_proc_full");
    a.ascii_z("Max 4 6502 procs reached.\n");
    a.label("str_spawn_usage");
    a.ascii_z("Usage: spawn counter|beeper\n");
    a.label("str_spawned");
    a.ascii_z("Spawned PID ");
    a.label("str_killed");
    a.ascii_z("Killed.\n");
    a.label("str_resumed_os");
    a.ascii_z("Returned to NES-OS.\n");

    a.label("name_counter");
    a.bytes(b"counter ");
    a.label("name_beeper");
    a.bytes(b"beeper  ");

    a.label("cmd_str_help");
    a.ascii_z("help");
    a.label("cmd_str_clear");
    a.ascii_z("clear");
    a.label("cmd_str_ls");
    a.ascii_z("ls");
    a.label("cmd_str_ps");
    a.ascii_z("ps");
    a.label("cmd_str_beep");
    a.ascii_z("beep");
    a.label("cmd_str_reboot");
    a.ascii_z("reboot");
    a.label("cmd_str_run");
    a.ascii_z("run");
    a.label("cmd_str_cat");
    a.ascii_z("cat");
    a.label("cmd_str_write");
    a.ascii_z("write");
    a.label("cmd_str_spawn");
    a.ascii_z("spawn");
    a.label("cmd_str_kill");
    a.ascii_z("kill");
    a.label("cmd_str_fg");
    a.ascii_z("fg");
    a.label("cmd_str_mem");
    a.ascii_z("mem");

    // Assemble & pack into 16KB PRG ROM + iNES 1.0 header
    let code = a.finish();
    assert!(
        code.len() <= 0x3FF0,
        "OS ROM code too large: {} bytes",
        code.len()
    );
    prg[..code.len()].copy_from_slice(&code);

    let nmi_addr = a.label_addr("nmi_handler");
    let reset_addr = a.label_addr("reset");
    let irq_addr = a.label_addr("irq_handler");
    prg[0x3FFA] = (nmi_addr & 0xFF) as u8;
    prg[0x3FFB] = (nmi_addr >> 8) as u8;
    prg[0x3FFC] = (reset_addr & 0xFF) as u8;
    prg[0x3FFD] = (reset_addr >> 8) as u8;
    prg[0x3FFE] = (irq_addr & 0xFF) as u8;
    prg[0x3FFF] = (irq_addr >> 8) as u8;

    let mut ines = Vec::with_capacity(16 + prg.len() + chr.len());
    ines.extend_from_slice(b"NES\x1A");
    ines.push(1); // 1 x 16KB PRG
    ines.push(1); // 1 x 8KB CHR
    ines.push(0x01); // Vertical mirroring, Mapper 0
    ines.push(0x00);
    ines.extend_from_slice(&[0u8; 8]);
    ines.extend_from_slice(&prg);
    ines.extend_from_slice(&chr);

    Cartridge::from_bytes(&ines).expect("Built-in NES-OS ROM must always be valid")
}

fn emit_copy_name(a: &mut Asm6502, dest: u16, name: &[u8; 8]) {
    for (i, &ch) in name.iter().enumerate() {
        a.lda_imm(ch);
        a.sta_abs(dest + i as u16);
    }
}

fn emit_init_task(a: &mut Asm6502, pid: u8, stack_top: u8, entry_lbl: &str, name: &[u8; 8]) {
    let pcb = PCB_BASE + (pid as u16) * 16;
    // Build initial interrupt stack frame so NMI can RTI directly into entry_lbl
    a.lda_hi(entry_lbl);
    a.sta_abs(0x0100 + stack_top as u16);
    a.lda_lo(entry_lbl);
    a.sta_abs(0x0100 + (stack_top - 1) as u16);
    a.lda_imm(0x20); // P
    a.sta_abs(0x0100 + (stack_top - 2) as u16);
    a.lda_imm(0x00); // A, X, Y
    a.sta_abs(0x0100 + (stack_top - 3) as u16);
    a.sta_abs(0x0100 + (stack_top - 4) as u16);
    a.sta_abs(0x0100 + (stack_top - 5) as u16);

    a.lda_imm(stack_top - 6);
    a.sta_abs(pcb + 1);
    emit_copy_name(a, pcb + 4, name);
    a.lda_imm(0x01); // READY
    a.sta_abs(pcb);
}

fn emit_print_str(a: &mut Asm6502, str_lbl: &str) {
    a.lda_lo(str_lbl);
    a.sta_zp(ZP_PTR_LO);
    a.lda_hi(str_lbl);
    a.sta_zp(ZP_PTR_HI);
    a.jsr("print_str");
}

/// Emit command comparison against `CMD_BUF`. If `takes_arg`, matches `<cmd> <arg>` and sets `ZP_ARG_OFF`.
fn emit_cmd_check(a: &mut Asm6502, cmd_lbl: &str, handler_lbl: &str, takes_arg: bool) {
    let loop_lbl = format!("chk_lp_{}", cmd_lbl);
    let end_lbl = format!("chk_end_{}", cmd_lbl);
    let fail_lbl = format!("chk_no_{}", cmd_lbl);

    a.ldx_imm(0);
    a.label(&loop_lbl);
    a.lda_abx_lbl(cmd_lbl);
    a.beq(&end_lbl);
    a.cmp_abx(CMD_BUF);
    a.bne(&fail_lbl);
    a.inx();
    a.jmp(&loop_lbl);

    a.label(&end_lbl);
    a.lda_abx(CMD_BUF);
    if takes_arg {
        a.cmp_imm(b' ');
        a.bne(&fail_lbl);
        a.inx();
        a.stx_zp(ZP_ARG_OFF);
        a.jmp(handler_lbl);
    } else {
        a.bne(&fail_lbl);
        a.jmp(handler_lbl);
    }

    a.label(&fail_lbl);
}
