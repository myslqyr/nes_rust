use crate::cartridge::{Cartridge, Mirroring};

pub const SCREEN_WIDTH: usize = 256;
pub const SCREEN_HEIGHT: usize = 240;

/// Standard NES 2C02 NTSC 64-color RGB palette.
#[rustfmt::skip]
pub const SYSTEM_PALETTE: [(u8, u8, u8); 64] = [
    (0x66, 0x66, 0x66), (0x00, 0x2A, 0x88), (0x14, 0x12, 0xA7), (0x3B, 0x00, 0xA4),
    (0x5C, 0x00, 0x7E), (0x6E, 0x00, 0x40), (0x6C, 0x06, 0x00), (0x56, 0x1D, 0x00),
    (0x33, 0x35, 0x00), (0x0B, 0x48, 0x00), (0x00, 0x52, 0x00), (0x00, 0x4F, 0x08),
    (0x00, 0x40, 0x4D), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),

    (0xAD, 0xAD, 0xAD), (0x15, 0x5F, 0xD9), (0x42, 0x40, 0xFF), (0x75, 0x27, 0xFE),
    (0xA0, 0x1A, 0xCC), (0xB7, 0x1E, 0x7B), (0xB5, 0x31, 0x20), (0x99, 0x4E, 0x00),
    (0x6B, 0x6D, 0x00), (0x38, 0x87, 0x00), (0x0C, 0x93, 0x00), (0x00, 0x8F, 0x32),
    (0x00, 0x7C, 0x8D), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),

    (0xFF, 0xFE, 0xFF), (0x64, 0xB0, 0xFF), (0x92, 0x90, 0xFF), (0xC6, 0x76, 0xFF),
    (0xF3, 0x6A, 0xFF), (0xFE, 0x6E, 0xCC), (0xFE, 0x81, 0x70), (0xEA, 0x9E, 0x22),
    (0xBC, 0xBE, 0x00), (0x88, 0xD8, 0x00), (0x5C, 0xE4, 0x30), (0x45, 0xE0, 0x82),
    (0x48, 0xCD, 0xDE), (0x4F, 0x4F, 0x4F), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),

    (0xFF, 0xFE, 0xFF), (0xC0, 0xDF, 0xFF), (0xD3, 0xD2, 0xFF), (0xE8, 0xC8, 0xFF),
    (0xFB, 0xC2, 0xFF), (0xFE, 0xC4, 0xEA), (0xFE, 0xCC, 0xC5), (0xF7, 0xD8, 0xA5),
    (0xE4, 0xE5, 0x94), (0xCF, 0xEF, 0x96), (0xBD, 0xF4, 0xAB), (0xB3, 0xF3, 0xCC),
    (0xB5, 0xEB, 0xF2), (0xB8, 0xB8, 0xB8), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),
];

#[derive(Clone, Copy, Default)]
struct SpriteLine {
    x: u8,
    attr: u8,
    pattern_lo: u8,
    pattern_hi: u8,
    is_sprite_zero: bool,
}

pub struct Ppu {
    // Memory
    pub nametable: [u8; 4096],
    pub palette: [u8; 32],
    pub oam: [u8; 256],

    // Registers
    pub ctrl: u8,     // $2000
    pub mask: u8,     // $2001
    pub status: u8,   // $2002
    pub oam_addr: u8, // $2003

    // Loopy scrolling registers
    pub v: u16,     // Current VRAM address (15 bits)
    pub t: u16,     // Temporary VRAM address (15 bits)
    pub fine_x: u8, // Fine X scroll (3 bits)
    pub w: bool,    // First/second write toggle
    data_buf: u8,   // PPUDATA read buffer

    // Timing
    pub scanline: i16, // 0..239 visible, 240 post, 241..260 vblank, 261 pre-render
    pub dot: u16,      // 0..340
    pub frame: u64,
    pub nmi_requested: bool,
    pub frame_complete: bool,

    // Active sprites on current scanline
    scanline_sprites: [SpriteLine; 8],
    scanline_sprite_count: usize,

    // RGB24 output framebuffer (256 * 240 * 3)
    pub framebuffer: Vec<u8>,
}

impl Default for Ppu {
    fn default() -> Self {
        Self::new()
    }
}

impl Ppu {
    pub fn new() -> Self {
        Self {
            nametable: [0; 4096],
            palette: [0; 32],
            oam: [0; 256],
            ctrl: 0,
            mask: 0,
            status: 0,
            oam_addr: 0,
            v: 0,
            t: 0,
            fine_x: 0,
            w: false,
            data_buf: 0,
            scanline: 0,
            dot: 0,
            frame: 0,
            nmi_requested: false,
            frame_complete: false,
            scanline_sprites: [SpriteLine::default(); 8],
            scanline_sprite_count: 0,
            framebuffer: vec![0; SCREEN_WIDTH * SCREEN_HEIGHT * 3],
        }
    }

    pub fn reset(&mut self) {
        self.ctrl = 0;
        self.mask = 0;
        self.status = 0;
        self.oam_addr = 0;
        self.v = 0;
        self.t = 0;
        self.fine_x = 0;
        self.w = false;
        self.data_buf = 0;
        self.scanline = 0;
        self.dot = 0;
        self.nmi_requested = false;
        self.frame_complete = false;
    }

    #[inline]
    fn rendering_enabled(&self) -> bool {
        (self.mask & 0x18) != 0
    }

    #[inline]
    fn show_bg(&self) -> bool {
        (self.mask & 0x08) != 0
    }

    #[inline]
    fn show_sprites(&self) -> bool {
        (self.mask & 0x10) != 0
    }

    fn mirror_nametable_addr(addr: u16, mirroring: Mirroring) -> usize {
        let offset = (addr - 0x2000) & 0x0FFF;
        let table = offset / 0x0400;
        let index = (offset % 0x0400) as usize;
        let mapped_table = match mirroring {
            Mirroring::Horizontal => match table {
                0 | 1 => 0,
                _ => 1,
            },
            Mirroring::Vertical => match table {
                0 | 2 => 0,
                _ => 1,
            },
            Mirroring::SingleScreenLower => 0,
            Mirroring::SingleScreenUpper => 1,
            Mirroring::FourScreen => table as usize,
        };
        mapped_table * 0x0400 + index
    }

    fn mirror_palette_addr(addr: u16) -> usize {
        let mut idx = (addr & 0x001F) as usize;
        if idx >= 16 && (idx % 4) == 0 {
            idx -= 16;
        }
        idx
    }

    pub fn ppu_read(&self, addr: u16, cart: &Cartridge) -> u8 {
        let addr = addr & 0x3FFF;
        match addr {
            0x0000..=0x1FFF => cart.ppu_read(addr),
            0x2000..=0x3EFF => {
                let nt_addr = 0x2000 | (addr & 0x0FFF);
                let idx = Self::mirror_nametable_addr(nt_addr, cart.mirroring());
                self.nametable[idx]
            }
            0x3F00..=0x3FFF => {
                let idx = Self::mirror_palette_addr(addr);
                let val = self.palette[idx] & 0x3F;
                if (self.mask & 0x01) != 0 {
                    val & 0x30 // Grayscale mode
                } else {
                    val
                }
            }
            _ => 0,
        }
    }

    pub fn ppu_write(&mut self, addr: u16, data: u8, cart: &mut Cartridge) {
        let addr = addr & 0x3FFF;
        match addr {
            0x0000..=0x1FFF => cart.ppu_write(addr, data),
            0x2000..=0x3EFF => {
                let nt_addr = 0x2000 | (addr & 0x0FFF);
                let idx = Self::mirror_nametable_addr(nt_addr, cart.mirroring());
                self.nametable[idx] = data;
            }
            0x3F00..=0x3FFF => {
                let idx = Self::mirror_palette_addr(addr);
                self.palette[idx] = data & 0x3F;
            }
            _ => {}
        }
    }

    /// CPU reads from PPU registers `$2000-$2007`.
    pub fn cpu_read(&mut self, reg: u16, cart: &Cartridge) -> u8 {
        match reg & 0x0007 {
            2 => {
                // PPUSTATUS
                let data = self.status & 0xE0;
                self.status &= !0x80; // Clear VBlank flag
                self.w = false; // Reset scroll/addr write latch
                data
            }
            4 => self.oam[self.oam_addr as usize], // OAMDATA
            7 => {
                // PPUDATA
                let addr = self.v & 0x3FFF;
                let result = if addr >= 0x3F00 {
                    // Palette reads are immediate; buffer gets underlying nametable byte
                    self.data_buf = self.ppu_read(addr - 0x1000, cart);
                    self.ppu_read(addr, cart)
                } else {
                    let prev = self.data_buf;
                    self.data_buf = self.ppu_read(addr, cart);
                    prev
                };
                let inc = if (self.ctrl & 0x04) != 0 { 32 } else { 1 };
                self.v = self.v.wrapping_add(inc) & 0x7FFF;
                result
            }
            _ => 0,
        }
    }

    /// CPU writes to PPU registers `$2000-$2007`.
    pub fn cpu_write(&mut self, reg: u16, data: u8, cart: &mut Cartridge) {
        match reg & 0x0007 {
            0 => {
                // PPUCTRL
                let prev_nmi = (self.ctrl & 0x80) != 0;
                self.ctrl = data;
                let now_nmi = (self.ctrl & 0x80) != 0;
                if !prev_nmi && now_nmi && (self.status & 0x80) != 0 {
                    self.nmi_requested = true;
                }
                // t: ...GH.. ........ <- d: ......GH
                self.t = (self.t & 0xF3FF) | (((data as u16) & 0x03) << 10);
            }
            1 => {
                // PPUMASK
                self.mask = data;
            }
            3 => {
                // OAMADDR
                self.oam_addr = data;
            }
            4 => {
                // OAMDATA
                self.oam[self.oam_addr as usize] = data;
                self.oam_addr = self.oam_addr.wrapping_add(1);
            }
            5 => {
                // PPUSCROLL
                if !self.w {
                    self.fine_x = data & 0x07;
                    self.t = (self.t & 0xFFE0) | ((data as u16) >> 3);
                    self.w = true;
                } else {
                    self.t = (self.t & 0x8FFF) | (((data as u16) & 0x07) << 12);
                    self.t = (self.t & 0xFC1F) | (((data as u16) & 0xF8) << 2);
                    self.w = false;
                }
            }
            6 => {
                // PPUADDR
                if !self.w {
                    self.t = (self.t & 0x00FF) | (((data as u16) & 0x3F) << 8);
                    self.w = true;
                } else {
                    self.t = (self.t & 0xFF00) | (data as u16);
                    self.v = self.t;
                    self.w = false;
                }
            }
            7 => {
                // PPUDATA
                let addr = self.v & 0x3FFF;
                self.ppu_write(addr, data, cart);
                let inc = if (self.ctrl & 0x04) != 0 { 32 } else { 1 };
                self.v = self.v.wrapping_add(inc) & 0x7FFF;
            }
            _ => {}
        }
    }

    fn increment_scroll_x(&mut self) {
        if (self.v & 0x001F) == 31 {
            self.v &= !0x001F;
            self.v ^= 0x0400; // Switch horizontal nametable
        } else {
            self.v += 1;
        }
    }

    fn increment_scroll_y(&mut self) {
        if (self.v & 0x7000) != 0x7000 {
            self.v += 0x1000;
        } else {
            self.v &= !0x7000;
            let mut y = (self.v & 0x03E0) >> 5;
            if y == 29 {
                y = 0;
                self.v ^= 0x0800; // Switch vertical nametable
            } else if y == 31 {
                y = 0;
            } else {
                y += 1;
            }
            self.v = (self.v & !0x03E0) | (y << 5);
        }
    }

    fn copy_horizontal_scroll(&mut self) {
        self.v = (self.v & !0x041F) | (self.t & 0x041F);
    }

    fn copy_vertical_scroll(&mut self) {
        self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
    }

    fn evaluate_sprites_for_scanline(&mut self, y: i16, cart: &Cartridge) {
        self.scanline_sprite_count = 0;
        let sprite_height: i16 = if (self.ctrl & 0x20) != 0 { 16 } else { 8 };
        let sprite_pattern_table: u16 = if (self.ctrl & 0x08) != 0 {
            0x1000
        } else {
            0x0000
        };

        for i in 0..64 {
            let oam_y = self.oam[i * 4] as i16 + 1;
            let diff = y - oam_y;
            if diff >= 0 && diff < sprite_height {
                if self.scanline_sprite_count < 8 {
                    let tile = self.oam[i * 4 + 1];
                    let attr = self.oam[i * 4 + 2];
                    let x = self.oam[i * 4 + 3];
                    let flip_v = (attr & 0x80) != 0;

                    let row = if flip_v {
                        (sprite_height - 1 - diff) as u16
                    } else {
                        diff as u16
                    };

                    let addr = if sprite_height == 8 {
                        sprite_pattern_table + (tile as u16) * 16 + row
                    } else {
                        let table = ((tile & 0x01) as u16) * 0x1000;
                        let base_tile = (tile & 0xFE) as u16;
                        if row < 8 {
                            table + base_tile * 16 + row
                        } else {
                            table + (base_tile + 1) * 16 + (row - 8)
                        }
                    };

                    let pattern_lo = self.ppu_read(addr, cart);
                    let pattern_hi = self.ppu_read(addr + 8, cart);

                    self.scanline_sprites[self.scanline_sprite_count] = SpriteLine {
                        x,
                        attr,
                        pattern_lo,
                        pattern_hi,
                        is_sprite_zero: i == 0,
                    };
                    self.scanline_sprite_count += 1;
                } else {
                    self.status |= 0x20; // Sprite overflow flag
                    break;
                }
            }
        }
    }

    fn render_pixel(&mut self, x: usize, y: usize, cart: &Cartridge) {
        // 1. Background pixel
        let mut bg_pixel: u8 = 0;
        let mut bg_palette: u8 = 0;

        if self.show_bg() && (x >= 8 || (self.mask & 0x02) != 0) {
            let fine_x = (self.fine_x as usize + (x & 7)) & 7;
            // Compute effective v for this pixel (if fine_x + (x & 7) >= 8, advance coarse X by 1)
            let mut v_eff = self.v;
            if (self.fine_x as usize + (x & 7)) >= 8 {
                if (v_eff & 0x001F) == 31 {
                    v_eff &= !0x001F;
                    v_eff ^= 0x0400;
                } else {
                    v_eff += 1;
                }
            }

            let fine_y = (v_eff >> 12) & 0x07;
            let nt_addr = 0x2000 | (v_eff & 0x0FFF);
            let tile_id = self.ppu_read(nt_addr, cart) as u16;

            let attr_addr =
                0x23C0 | (v_eff & 0x0C00) | ((v_eff >> 4) & 0x38) | ((v_eff >> 2) & 0x07);
            let attr_byte = self.ppu_read(attr_addr, cart);
            let shift = ((v_eff >> 4) & 4) | (v_eff & 2);
            bg_palette = (attr_byte >> shift) & 0x03;

            let bg_table: u16 = if (self.ctrl & 0x10) != 0 {
                0x1000
            } else {
                0x0000
            };
            let tile_addr = bg_table + tile_id * 16 + fine_y;
            let lo = self.ppu_read(tile_addr, cart);
            let hi = self.ppu_read(tile_addr + 8, cart);

            let bit = 7 - fine_x;
            bg_pixel = (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1);
        }

        // 2. Sprite pixel
        let mut fg_pixel: u8 = 0;
        let mut fg_palette: u8 = 0;
        let mut fg_priority = false; // true = in front of background
        let mut is_sprite_zero = false;

        if self.show_sprites() && (x >= 8 || (self.mask & 0x04) != 0) {
            for i in 0..self.scanline_sprite_count {
                let sp = self.scanline_sprites[i];
                let sx = sp.x as usize;
                if x >= sx && x < sx + 8 {
                    let col = x - sx;
                    let bit = if (sp.attr & 0x40) != 0 { col } else { 7 - col };
                    let pix = (((sp.pattern_hi >> bit) & 1) << 1) | ((sp.pattern_lo >> bit) & 1);
                    if pix != 0 {
                        fg_pixel = pix;
                        fg_palette = (sp.attr & 0x03) + 4;
                        fg_priority = (sp.attr & 0x20) == 0;
                        is_sprite_zero = sp.is_sprite_zero;
                        break;
                    }
                }
            }
        }

        // 3. Priority multiplexer + Sprite 0 Hit
        let (final_palette, final_pixel) = match (bg_pixel, fg_pixel) {
            (0, 0) => (0, 0),
            (0, _) => (fg_palette, fg_pixel),
            (_, 0) => (bg_palette, bg_pixel),
            (_, _) => {
                if is_sprite_zero && x < 255 {
                    self.status |= 0x40; // Sprite 0 Hit!
                }
                if fg_priority {
                    (fg_palette, fg_pixel)
                } else {
                    (bg_palette, bg_pixel)
                }
            }
        };

        let palette_addr = if final_pixel == 0 {
            0x3F00
        } else {
            0x3F00 + (final_palette as u16) * 4 + (final_pixel as u16)
        };
        let color_idx = self.ppu_read(palette_addr, cart) as usize & 0x3F;
        let (r, g, b) = SYSTEM_PALETTE[color_idx];

        let fb_idx = (y * SCREEN_WIDTH + x) * 3;
        self.framebuffer[fb_idx] = r;
        self.framebuffer[fb_idx + 1] = g;
        self.framebuffer[fb_idx + 2] = b;
    }

    /// Advance the PPU by 1 dot (1/3 of a CPU cycle).
    pub fn tick(&mut self, cart: &mut Cartridge) {
        // Visible scanlines 0..239
        if self.scanline >= 0 && self.scanline < 240 {
            if self.dot == 0 {
                self.evaluate_sprites_for_scanline(self.scanline, cart);
            }

            if self.dot >= 1 && self.dot <= 256 {
                let x = (self.dot - 1) as usize;
                let y = self.scanline as usize;
                self.render_pixel(x, y, cart);

                if self.rendering_enabled() && (self.dot & 7) == 0 {
                    self.increment_scroll_x();
                }
            }

            if self.rendering_enabled() {
                if self.dot == 256 {
                    self.increment_scroll_y();
                } else if self.dot == 257 {
                    self.copy_horizontal_scroll();
                } else if self.dot == 260 {
                    cart.notify_scanline();
                }
            }
        }

        // VBlank start: scanline 241, dot 1
        if self.scanline == 241 && self.dot == 1 {
            self.status |= 0x80; // Set VBlank
            if (self.ctrl & 0x80) != 0 {
                self.nmi_requested = true;
            }
            self.frame_complete = true;
        }

        // Pre-render scanline 261
        if self.scanline == 261 {
            if self.dot == 1 {
                self.status &= !(0x80 | 0x40 | 0x20); // Clear VBlank, Sprite 0 Hit, Overflow
                self.nmi_requested = false;
            }
            if self.rendering_enabled() {
                if self.dot == 257 {
                    self.copy_horizontal_scroll();
                } else if self.dot == 260 {
                    cart.notify_scanline();
                } else if self.dot >= 280 && self.dot <= 304 {
                    self.copy_vertical_scroll();
                }
            }
        }

        // Advance dot & scanline
        self.dot += 1;
        if self.dot >= 341 {
            self.dot = 0;
            self.scanline += 1;
            if self.scanline >= 262 {
                self.scanline = 0;
                self.frame += 1;
            }
        }
    }
}
