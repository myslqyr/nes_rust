use crate::cartridge::Cartridge;

/// Builds a self-contained, playable iNES 1.0 ROM (Mapper 0 / NROM) written in genuine
/// 6502 machine code + 2-bitplane CHR tiles.
///
/// Controls in Demo ROM:
/// - D-Pad (Arrow keys / WASD): Move the character sprite around the tiled arena
/// - A (Z / J): Play an 8-bit Pulse beep & cycle sprite palette
/// - B (X / K): Play an 8-bit Triangle bass note
/// - Start (Enter): Reset sprite back to the center
pub fn build_demo_rom() -> Cartridge {
    let mut prg = vec![0xEAu8; 16 * 1024]; // 16KB PRG ROM filled with NOP
    let mut chr = vec![0x00u8; 8 * 1024]; // 8KB CHR ROM

    // ==================== 1. Build CHR Tiles ====================
    // Tile 0: Empty (transparent)
    // Tile 1: Brick wall tile (plane 0 & plane 1)
    let brick_lo: [u8; 8] = [0xFF, 0x81, 0x81, 0xFF, 0xFF, 0x18, 0x18, 0xFF];
    let brick_hi: [u8; 8] = [0x00, 0x7E, 0x7E, 0x00, 0x00, 0xE7, 0xE7, 0x00];
    write_tile(&mut chr, 1, &brick_lo, &brick_hi);

    // Tile 2: Subtle checkerboard floor tile
    let floor_lo: [u8; 8] = [0xCC, 0xCC, 0x33, 0x33, 0xCC, 0xCC, 0x33, 0x33];
    let floor_hi: [u8; 8] = [0x00; 8];
    write_tile(&mut chr, 2, &floor_lo, &floor_hi);

    // Tile 3: Player smiley / hero sprite
    let hero_lo: [u8; 8] = [
        0b00111100,
        0b01111110,
        0b11011011,
        0b11111111,
        0b11111111,
        0b11011011,
        0b01100110,
        0b00111100,
    ];
    let hero_hi: [u8; 8] = [
        0b00111100,
        0b01000010,
        0b10100101,
        0b10000001,
        0b10000001,
        0b10100101,
        0b01011010,
        0b00111100,
    ];
    write_tile(&mut chr, 3, &hero_lo, &hero_hi);

    // ==================== 2. Assemble 6502 Program ====================
    // Zero-page variables:
    // $00: Player X (default 124)
    // $01: Player Y (default 116)
    // $02: Sprite attributes (palette 0..3)
    // $03: Controller 1 state (bits: 7=A, 6=B, 5=Sel, 4=Start, 3=Up, 2=Down, 1=Left, 0=Right)
    // $04: Previous controller state (for edge detection on A/B)
    // $05: Row counter for nametable init
    // $06: Col counter for nametable init

    let mut asm = Asm::new(0xC000);

    // --- RESET routine at $C000 ---
    let reset_addr = asm.pc();
    asm.emit(&[
        0x78, // SEI
        0xD8, // CLD
        0xA2, 0xFF, // LDX #$FF
        0x9A, // TXS
        // Disable PPU rendering & NMI during setup
        0xA9, 0x00, // LDA #$00
        0x8D, 0x00, 0x20, // STA $2000
        0x8D, 0x01, 0x20, // STA $2001
        // Enable APU Pulse 1 + Triangle
        0xA9, 0x05, // LDA #$05
        0x8D, 0x15, 0x40, // STA $4015
    ]);

    // Wait 1st VBlank
    let vb1 = asm.pc();
    asm.emit(&[0x2C, 0x02, 0x20]); // BIT $2002
    asm.bpl(vb1);

    // Initialize player state in Zero Page
    asm.emit(&[
        0xA9, 124, 0x85, 0x00, // X = 124
        0xA9, 116, 0x85, 0x01, // Y = 116
        0xA9, 0x00, 0x85, 0x02, // Attr = 0
        0x85, 0x03, 0x85, 0x04, // Pad = 0, Prev = 0
    ]);

    // Write Palettes ($3F00..$3F1F)
    asm.emit(&[
        0x2C, 0x02, 0x20, // BIT $2002 (reset latch)
        0xA9, 0x3F, 0x8D, 0x06, 0x20, // PPUADDR = $3F00
        0xA9, 0x00, 0x8D, 0x06, 0x20,
    ]);
    // Palette data: BG0 (dark blue, brick red, orange, cream) + SP0..SP3 (4 hero colors)
    let palettes: [u8; 32] = [
        0x0F, 0x11, 0x26, 0x37, // BG0
        0x0F, 0x1A, 0x2A, 0x3A, // BG1
        0x0F, 0x12, 0x22, 0x32, // BG2
        0x0F, 0x16, 0x26, 0x36, // BG3
        0x0F, 0x28, 0x16, 0x30, // SP0 (yellow/red/white)
        0x0F, 0x2A, 0x1A, 0x30, // SP1 (green)
        0x0F, 0x21, 0x11, 0x30, // SP2 (cyan/blue)
        0x0F, 0x24, 0x14, 0x30, // SP3 (magenta)
    ];
    for &c in &palettes {
        asm.emit(&[0xA9, c, 0x8D, 0x07, 0x20]); // LDA #c; STA $2007
    }

    // Fill Nametable 0 ($2000..$23BF): 30 rows x 32 cols
    // Border (row 0, row 29, col 0, col 31) = Tile 1 (brick), inside = Tile 2 (floor)
    asm.emit(&[
        0x2C, 0x02, 0x20, // BIT $2002
        0xA9, 0x20, 0x8D, 0x06, 0x20, // PPUADDR = $2000
        0xA9, 0x00, 0x8D, 0x06, 0x20,
        0xA9, 0x00, 0x85, 0x05, // row = 0
    ]);

    let row_loop = asm.pc();
    asm.emit(&[0xA9, 0x00, 0x85, 0x06]); // col = 0
    let col_loop = asm.pc();
    // Default tile = 2 (floor)
    asm.emit(&[0xA2, 0x02]); // LDX #$02
    // Check if row == 0 or row == 29 or col == 0 or col == 31
    asm.emit(&[0xA5, 0x05, 0xF0, 0x0C]); // LDA row; BEQ is_border (+12)
    asm.emit(&[0xC9, 29, 0xF0, 0x08]); // CMP #29; BEQ is_border (+8)
    asm.emit(&[0xA5, 0x06, 0xF0, 0x04]); // LDA col; BEQ is_border (+4)
    asm.emit(&[0xC9, 31, 0xD0, 0x02]); // CMP #31; BNE write_tile (+2)
    // is_border:
    asm.emit(&[0xA2, 0x01]); // LDX #$01 (brick)
    // write_tile:
    asm.emit(&[0x8E, 0x07, 0x20]); // STX $2007
    asm.emit(&[0xE6, 0x06, 0xA5, 0x06, 0xC9, 32]); // INC col; LDA col; CMP #32
    asm.bne(col_loop);
    asm.emit(&[0xE6, 0x05, 0xA5, 0x05, 0xC9, 30]); // INC row; LDA row; CMP #30
    asm.bne(row_loop);

    // Clear attributes ($23C0..$23FF)
    asm.emit(&[0xA2, 64, 0xA9, 0x00]); // LDX #64; LDA #0
    let attr_loop = asm.pc();
    asm.emit(&[0x8D, 0x07, 0x20, 0xCA]); // STA $2007; DEX
    asm.bne(attr_loop);

    // Hide all sprites in OAM shadow page ($0200..$02FF) by setting Y = $FF
    asm.emit(&[0xA2, 0x00, 0xA9, 0xFF]);
    let oam_clear = asm.pc();
    asm.emit(&[0x9D, 0x00, 0x02, 0xE8]); // STA $0200,X; INX
    asm.bne(oam_clear);

    // Reset scroll & enable NMI + BG + Sprites
    asm.emit(&[
        0x2C, 0x02, 0x20, // BIT $2002
        0xA9, 0x00, 0x8D, 0x05, 0x20, // PPUSCROLL X = 0
        0x8D, 0x05, 0x20, // PPUSCROLL Y = 0
        0xA9, 0x80, 0x8D, 0x00, 0x20, // PPUCTRL = NMI enable
        0xA9, 0x1E, 0x8D, 0x01, 0x20, // PPUMASK = show BG & sprites (incl. left 8px)
    ]);

    // Infinite main loop (all game logic runs in NMI at 60 FPS)
    let forever = asm.pc();
    asm.jmp(forever);

    // --- NMI routine ---
    let nmi_addr = asm.pc();
    // Save previous pad state
    asm.emit(&[0xA5, 0x03, 0x85, 0x04]); // LDA $03; STA $04

    // Latch & read 8 buttons from Controller 1 ($4016)
    asm.emit(&[
        0xA9, 0x01, 0x8D, 0x16, 0x40, // STA $4016 (strobe=1)
        0xA9, 0x00, 0x8D, 0x16, 0x40, // STA $4016 (strobe=0)
        0x85, 0x03, // $03 = 0
        0xA2, 0x08, // LDX #8
    ]);
    let pad_loop = asm.pc();
    asm.emit(&[
        0xAD, 0x16, 0x40, // LDA $4016
        0x4A, // LSR A (bit 0 -> Carry)
        0x26, 0x03, // ROL $03
        0xCA, // DEX
    ]);
    asm.bne(pad_loop);

    // Now $03 bits:
    // bit 7 ($80) = A
    // bit 6 ($40) = B
    // bit 5 ($20) = Select
    // bit 4 ($10) = Start
    // bit 3 ($08) = Up
    // bit 2 ($04) = Down
    // bit 1 ($02) = Left
    // bit 0 ($01) = Right

    // Move Right (bit 0): if X < 240, X += 2
    asm.emit(&[0xA5, 0x03, 0x29, 0x01, 0xF0, 0x0A]); // BEQ skip_right
    asm.emit(&[0xA5, 0x00, 0xC9, 240, 0xB0, 0x04]); // CMP #240; BCS skip_right
    asm.emit(&[0xE6, 0x00, 0xE6, 0x00]); // INC X; INC X

    // Move Left (bit 1): if X > 8, X -= 2
    asm.emit(&[0xA5, 0x03, 0x29, 0x02, 0xF0, 0x0A]);
    asm.emit(&[0xA5, 0x00, 0xC9, 10, 0x90, 0x04]); // CMP #10; BCC skip_left
    asm.emit(&[0xC6, 0x00, 0xC6, 0x00]); // DEC X; DEC X

    // Move Down (bit 2): if Y < 222, Y += 2
    asm.emit(&[0xA5, 0x03, 0x29, 0x04, 0xF0, 0x0A]);
    asm.emit(&[0xA5, 0x01, 0xC9, 222, 0xB0, 0x04]);
    asm.emit(&[0xE6, 0x01, 0xE6, 0x01]);

    // Move Up (bit 3): if Y > 8, Y -= 2
    asm.emit(&[0xA5, 0x03, 0x29, 0x08, 0xF0, 0x0A]);
    asm.emit(&[0xA5, 0x01, 0xC9, 10, 0x90, 0x04]);
    asm.emit(&[0xC6, 0x01, 0xC6, 0x01]);

    // Start (bit 4): center sprite
    asm.emit(&[0xA5, 0x03, 0x29, 0x10, 0xF0, 0x08]);
    asm.emit(&[0xA9, 124, 0x85, 0x00, 0xA9, 116, 0x85, 0x01]);

    // A button newly pressed (bit 7): cycle palette & trigger Pulse 1 beep
    asm.emit(&[
        0xA5, 0x04, 0x49, 0xFF, // LDA prev; EOR #$FF
        0x25, 0x03, // AND curr (newly pressed)
        0x29, 0x80, // AND #$80 (A)
        0xF0, 26, // BEQ skip_a (+26 bytes)
        // Cycle sprite palette 0..3
        0xE6, 0x02, 0xA5, 0x02, 0x29, 0x03, 0x85, 0x02, // 8 bytes
        // Pulse 1: duty 50%, envelope decay, timer=$00D0, length=4
        0xA9, 0x88, 0x8D, 0x00, 0x40, // 5 bytes
        0xA9, 0x00, 0x8D, 0x01, 0x40, // 5 bytes
        0xA9, 0xD0, 0x8D, 0x02, 0x40, // 5 bytes
        0xA9, 0x28, 0x8D, 0x03, 0x40, // 5 bytes -> wait: 8+5+5+5+5 = 28 bytes! Let's fix offset
    ]);
    // Fix the BEQ offset we just emitted (28 bytes instead of 26)
    let fix_idx = asm.buf.len() - 29;
    asm.buf[fix_idx] = 28;

    // B button newly pressed (bit 6): trigger Triangle bass note
    asm.emit(&[
        0xA5, 0x04, 0x49, 0xFF, // LDA prev; EOR #$FF
        0x25, 0x03, // AND curr
        0x29, 0x40, // AND #$40 (B)
        0xF0, 15, // BEQ skip_b (+15 bytes)
        0xA9, 0x20, 0x8D, 0x08, 0x40, // 5 bytes: linear counter = 32
        0xA9, 0xAA, 0x8D, 0x0A, 0x40, // 5 bytes: timer lo
        0xA9, 0x29, 0x8D, 0x0B, 0x40, // 5 bytes: timer hi + length
    ]);

    // Update OAM shadow ($0200..$0203) for Sprite 0 (Hero)
    asm.emit(&[
        0xA5, 0x01, 0x8D, 0x00, 0x02, // Y -> $0200
        0xA9, 0x03, 0x8D, 0x01, 0x02, // Tile 3 -> $0201
        0xA5, 0x02, 0x8D, 0x02, 0x02, // Attr -> $0202
        0xA5, 0x00, 0x8D, 0x03, 0x02, // X -> $0203
        // Trigger OAM DMA from page $02
        0xA9, 0x00, 0x8D, 0x03, 0x20, // OAMADDR = 0
        0xA9, 0x02, 0x8D, 0x14, 0x40, // OAMDMA = $02
        0x40, // RTI
    ]);

    // Copy assembled code into PRG ROM
    prg[..asm.buf.len()].copy_from_slice(&asm.buf);

    // Interrupt vectors at $FFFA..$FFFF (offset $3FFA..$3FFF in 16KB PRG ROM)
    prg[0x3FFA] = (nmi_addr & 0xFF) as u8;
    prg[0x3FFB] = (nmi_addr >> 8) as u8;
    prg[0x3FFC] = (reset_addr & 0xFF) as u8;
    prg[0x3FFD] = (reset_addr >> 8) as u8;
    prg[0x3FFE] = (reset_addr & 0xFF) as u8;
    prg[0x3FFF] = (reset_addr >> 8) as u8;

    // ==================== 3. Pack iNES 1.0 ROM ====================
    let mut ines = Vec::with_capacity(16 + prg.len() + chr.len());
    ines.extend_from_slice(b"NES\x1A");
    ines.push(1); // 1 x 16KB PRG ROM
    ines.push(1); // 1 x 8KB CHR ROM
    ines.push(0x01); // Vertical mirroring, Mapper 0
    ines.push(0x00);
    ines.extend_from_slice(&[0u8; 8]); // Padding
    ines.extend_from_slice(&prg);
    ines.extend_from_slice(&chr);

    Cartridge::from_bytes(&ines).expect("Built-in demo ROM must always be valid")
}

fn write_tile(chr: &mut [u8], tile_index: usize, plane0: &[u8; 8], plane1: &[u8; 8]) {
    let base = tile_index * 16;
    chr[base..base + 8].copy_from_slice(plane0);
    chr[base + 8..base + 16].copy_from_slice(plane1);
}

struct Asm {
    origin: u16,
    buf: Vec<u8>,
}

impl Asm {
    fn new(origin: u16) -> Self {
        Self {
            origin,
            buf: Vec::new(),
        }
    }

    fn pc(&self) -> u16 {
        self.origin + self.buf.len() as u16
    }

    fn emit(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    fn branch(&mut self, opcode: u8, target: u16) {
        let next_pc = self.pc() + 2;
        let offset = (target as i32 - next_pc as i32) as i8 as u8;
        self.emit(&[opcode, offset]);
    }

    fn bpl(&mut self, target: u16) {
        self.branch(0x10, target);
    }

    fn bne(&mut self, target: u16) {
        self.branch(0xD0, target);
    }

    fn jmp(&mut self, target: u16) {
        self.emit(&[0x4C, (target & 0xFF) as u8, (target >> 8) as u8]);
    }
}
