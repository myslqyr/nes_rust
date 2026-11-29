pub const SAMPLE_RATE: f64 = 44100.0;
const CPU_CLOCK_HZ: f64 = 1_789_773.0;

#[rustfmt::skip]
const LENGTH_TABLE: [u8; 32] = [
    10, 254, 20,  2, 40,  4, 80,  6, 160,  8, 60, 10, 14, 12, 26, 14,
    12,  16, 24, 18, 48, 20, 96, 22, 192, 24, 72, 26, 16, 28, 32, 30,
];

const DUTY_TABLE: [[u8; 8]; 4] = [
    [0, 1, 0, 0, 0, 0, 0, 0], // 12.5%
    [0, 1, 1, 0, 0, 0, 0, 0], // 25%
    [0, 1, 1, 1, 1, 0, 0, 0], // 50%
    [1, 0, 0, 1, 1, 1, 1, 1], // 75% (25% inverted)
];

#[rustfmt::skip]
const TRIANGLE_TABLE: [u8; 32] = [
    15, 14, 13, 12, 11, 10,  9,  8,  7,  6,  5,  4,  3,  2,  1,  0,
     0,  1,  2,  3,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13, 14, 15,
];

#[rustfmt::skip]
const NOISE_PERIOD_TABLE: [u16; 16] = [
    4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068,
];

#[derive(Default)]
struct Envelope {
    start: bool,
    loop_flag: bool,
    constant_vol: bool,
    volume: u8,
    divider: u8,
    decay: u8,
}

impl Envelope {
    fn tick(&mut self) {
        if self.start {
            self.start = false;
            self.decay = 15;
            self.divider = self.volume;
        } else if self.divider == 0 {
            self.divider = self.volume;
            if self.decay > 0 {
                self.decay -= 1;
            } else if self.loop_flag {
                self.decay = 15;
            }
        } else {
            self.divider -= 1;
        }
    }

    fn output(&self) -> u8 {
        if self.constant_vol {
            self.volume
        } else {
            self.decay
        }
    }
}

#[derive(Default)]
struct PulseChannel {
    enabled: bool,
    is_channel_1: bool,
    duty_mode: usize,
    duty_step: usize,
    length_halt: bool,
    length_counter: u8,
    envelope: Envelope,
    timer_period: u16,
    timer_value: u16,

    // Sweep
    sweep_enabled: bool,
    sweep_period: u8,
    sweep_negate: bool,
    sweep_shift: u8,
    sweep_reload: bool,
    sweep_divider: u8,
}

impl PulseChannel {
    fn new(is_channel_1: bool) -> Self {
        Self {
            is_channel_1,
            ..Default::default()
        }
    }

    fn write_reg(&mut self, reg: u16, val: u8) {
        match reg {
            0 => {
                self.duty_mode = ((val >> 6) & 0x03) as usize;
                self.length_halt = (val & 0x20) != 0;
                self.envelope.loop_flag = self.length_halt;
                self.envelope.constant_vol = (val & 0x10) != 0;
                self.envelope.volume = val & 0x0F;
            }
            1 => {
                self.sweep_enabled = (val & 0x80) != 0;
                self.sweep_period = (val >> 4) & 0x07;
                self.sweep_negate = (val & 0x08) != 0;
                self.sweep_shift = val & 0x07;
                self.sweep_reload = true;
            }
            2 => {
                self.timer_period = (self.timer_period & 0xFF00) | (val as u16);
            }
            3 => {
                self.timer_period = (self.timer_period & 0x00FF) | (((val & 0x07) as u16) << 8);
                if self.enabled {
                    self.length_counter = LENGTH_TABLE[(val >> 3) as usize];
                }
                self.duty_step = 0;
                self.envelope.start = true;
            }
            _ => {}
        }
    }

    fn tick_timer(&mut self) {
        if self.timer_value == 0 {
            self.timer_value = self.timer_period;
            self.duty_step = (self.duty_step + 1) & 7;
        } else {
            self.timer_value -= 1;
        }
    }

    fn tick_length(&mut self) {
        if !self.length_halt && self.length_counter > 0 {
            self.length_counter -= 1;
        }
    }

    fn sweep_target_period(&self) -> u16 {
        let delta = self.timer_period >> self.sweep_shift;
        if self.sweep_negate {
            let sub = if self.is_channel_1 { delta + 1 } else { delta };
            self.timer_period.saturating_sub(sub)
        } else {
            self.timer_period.wrapping_add(delta)
        }
    }

    fn tick_sweep(&mut self) {
        let target = self.sweep_target_period();
        let muting = self.timer_period < 8 || target > 0x7FF;

        if self.sweep_divider == 0 && self.sweep_enabled && self.sweep_shift > 0 && !muting {
            self.timer_period = target;
        }
        if self.sweep_divider == 0 || self.sweep_reload {
            self.sweep_divider = self.sweep_period;
            self.sweep_reload = false;
        } else {
            self.sweep_divider -= 1;
        }
    }

    fn output(&self) -> u8 {
        if !self.enabled || self.length_counter == 0 || self.timer_period < 8 {
            return 0;
        }
        if !self.sweep_negate && self.sweep_target_period() > 0x7FF {
            return 0;
        }
        if DUTY_TABLE[self.duty_mode][self.duty_step] == 0 {
            return 0;
        }
        self.envelope.output()
    }
}

#[derive(Default)]
struct TriangleChannel {
    enabled: bool,
    control_flag: bool,
    linear_reload_val: u8,
    linear_reload_flag: bool,
    linear_counter: u8,
    length_counter: u8,
    timer_period: u16,
    timer_value: u16,
    seq_step: usize,
}

impl TriangleChannel {
    fn write_reg(&mut self, reg: u16, val: u8) {
        match reg {
            0 => {
                self.control_flag = (val & 0x80) != 0;
                self.linear_reload_val = val & 0x7F;
            }
            2 => {
                self.timer_period = (self.timer_period & 0xFF00) | (val as u16);
            }
            3 => {
                self.timer_period = (self.timer_period & 0x00FF) | (((val & 0x07) as u16) << 8);
                if self.enabled {
                    self.length_counter = LENGTH_TABLE[(val >> 3) as usize];
                }
                self.linear_reload_flag = true;
            }
            _ => {}
        }
    }

    fn tick_timer(&mut self) {
        if self.timer_value == 0 {
            self.timer_value = self.timer_period;
            if self.length_counter > 0 && self.linear_counter > 0 && self.timer_period >= 2 {
                self.seq_step = (self.seq_step + 1) & 31;
            }
        } else {
            self.timer_value -= 1;
        }
    }

    fn tick_linear(&mut self) {
        if self.linear_reload_flag {
            self.linear_counter = self.linear_reload_val;
        } else if self.linear_counter > 0 {
            self.linear_counter -= 1;
        }
        if !self.control_flag {
            self.linear_reload_flag = false;
        }
    }

    fn tick_length(&mut self) {
        if !self.control_flag && self.length_counter > 0 {
            self.length_counter -= 1;
        }
    }

    fn output(&self) -> u8 {
        if !self.enabled || self.length_counter == 0 || self.linear_counter == 0 {
            return 0;
        }
        TRIANGLE_TABLE[self.seq_step]
    }
}

struct NoiseChannel {
    enabled: bool,
    length_halt: bool,
    length_counter: u8,
    envelope: Envelope,
    mode: bool,
    timer_period: u16,
    timer_value: u16,
    shift_reg: u16,
}

impl Default for NoiseChannel {
    fn default() -> Self {
        Self {
            enabled: false,
            length_halt: false,
            length_counter: 0,
            envelope: Envelope::default(),
            mode: false,
            timer_period: NOISE_PERIOD_TABLE[0],
            timer_value: 0,
            shift_reg: 1,
        }
    }
}

impl NoiseChannel {
    fn write_reg(&mut self, reg: u16, val: u8) {
        match reg {
            0 => {
                self.length_halt = (val & 0x20) != 0;
                self.envelope.loop_flag = self.length_halt;
                self.envelope.constant_vol = (val & 0x10) != 0;
                self.envelope.volume = val & 0x0F;
            }
            2 => {
                self.mode = (val & 0x80) != 0;
                self.timer_period = NOISE_PERIOD_TABLE[(val & 0x0F) as usize];
            }
            3 => {
                if self.enabled {
                    self.length_counter = LENGTH_TABLE[(val >> 3) as usize];
                }
                self.envelope.start = true;
            }
            _ => {}
        }
    }

    fn tick_timer(&mut self) {
        if self.timer_value == 0 {
            self.timer_value = self.timer_period;
            let bit_other = if self.mode { 6 } else { 1 };
            let feedback = (self.shift_reg & 1) ^ ((self.shift_reg >> bit_other) & 1);
            self.shift_reg = (self.shift_reg >> 1) | (feedback << 14);
        } else {
            self.timer_value -= 1;
        }
    }

    fn tick_length(&mut self) {
        if !self.length_halt && self.length_counter > 0 {
            self.length_counter -= 1;
        }
    }

    fn output(&self) -> u8 {
        if !self.enabled || self.length_counter == 0 || (self.shift_reg & 1) != 0 {
            return 0;
        }
        self.envelope.output()
    }
}

pub struct Apu {
    pulse1: PulseChannel,
    pulse2: PulseChannel,
    triangle: TriangleChannel,
    noise: NoiseChannel,

    frame_mode_5: bool,
    irq_inhibit: bool,
    pub frame_irq: bool,

    cycle: u64,
    frame_cycle: u32,
    sample_accum: f64,
    cycles_per_sample: f64,
    pub sample_buffer: Vec<f32>,
}

impl Default for Apu {
    fn default() -> Self {
        Self::new()
    }
}

impl Apu {
    pub fn new() -> Self {
        Self {
            pulse1: PulseChannel::new(true),
            pulse2: PulseChannel::new(false),
            triangle: TriangleChannel::default(),
            noise: NoiseChannel::default(),
            frame_mode_5: false,
            irq_inhibit: false,
            frame_irq: false,
            cycle: 0,
            frame_cycle: 0,
            sample_accum: 0.0,
            cycles_per_sample: CPU_CLOCK_HZ / SAMPLE_RATE,
            sample_buffer: Vec::with_capacity(2048),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn cpu_read(&mut self, addr: u16) -> u8 {
        if addr == 0x4015 {
            let mut status = 0u8;
            if self.pulse1.length_counter > 0 {
                status |= 0x01;
            }
            if self.pulse2.length_counter > 0 {
                status |= 0x02;
            }
            if self.triangle.length_counter > 0 {
                status |= 0x04;
            }
            if self.noise.length_counter > 0 {
                status |= 0x08;
            }
            if self.frame_irq {
                status |= 0x40;
            }
            self.frame_irq = false;
            status
        } else {
            0
        }
    }

    pub fn cpu_write(&mut self, addr: u16, val: u8) {
        match addr {
            0x4000..=0x4003 => self.pulse1.write_reg(addr - 0x4000, val),
            0x4004..=0x4007 => self.pulse2.write_reg(addr - 0x4004, val),
            0x4008..=0x400B => self.triangle.write_reg(addr - 0x4008, val),
            0x400C..=0x400F => self.noise.write_reg(addr - 0x400C, val),
            0x4015 => {
                self.pulse1.enabled = (val & 0x01) != 0;
                if !self.pulse1.enabled {
                    self.pulse1.length_counter = 0;
                }
                self.pulse2.enabled = (val & 0x02) != 0;
                if !self.pulse2.enabled {
                    self.pulse2.length_counter = 0;
                }
                self.triangle.enabled = (val & 0x04) != 0;
                if !self.triangle.enabled {
                    self.triangle.length_counter = 0;
                }
                self.noise.enabled = (val & 0x08) != 0;
                if !self.noise.enabled {
                    self.noise.length_counter = 0;
                }
            }
            0x4017 => {
                self.frame_mode_5 = (val & 0x80) != 0;
                self.irq_inhibit = (val & 0x40) != 0;
                if self.irq_inhibit {
                    self.frame_irq = false;
                }
                self.frame_cycle = 0;
                if self.frame_mode_5 {
                    self.clock_quarter_frame();
                    self.clock_half_frame();
                }
            }
            _ => {}
        }
    }

    fn clock_quarter_frame(&mut self) {
        self.pulse1.envelope.tick();
        self.pulse2.envelope.tick();
        self.triangle.tick_linear();
        self.noise.envelope.tick();
    }

    fn clock_half_frame(&mut self) {
        self.pulse1.tick_length();
        self.pulse1.tick_sweep();
        self.pulse2.tick_length();
        self.pulse2.tick_sweep();
        self.triangle.tick_length();
        self.noise.tick_length();
    }

    fn mix_sample(&self) -> f32 {
        let p1 = self.pulse1.output() as f32;
        let p2 = self.pulse2.output() as f32;
        let tri = self.triangle.output() as f32;
        let noise = self.noise.output() as f32;

        // Standard NES non-linear mixer approximation
        let pulse_out = if p1 + p2 > 0.0 {
            95.88 / ((8128.0 / (p1 + p2)) + 100.0)
        } else {
            0.0
        };
        let tnd_sum = (tri / 8227.0) + (noise / 12241.0);
        let tnd_out = if tnd_sum > 0.0 {
            159.79 / ((1.0 / tnd_sum) + 100.0)
        } else {
            0.0
        };

        (pulse_out + tnd_out) * 0.8
    }

    /// Advance APU by 1 CPU cycle.
    pub fn tick(&mut self) {
        self.cycle += 1;
        self.frame_cycle += 1;

        // Triangle ticks every CPU cycle; Pulse & Noise tick every 2 CPU cycles
        self.triangle.tick_timer();
        if (self.cycle & 1) == 0 {
            self.pulse1.tick_timer();
            self.pulse2.tick_timer();
            self.noise.tick_timer();
        }

        // Frame counter clocking
        if !self.frame_mode_5 {
            match self.frame_cycle {
                7457 => self.clock_quarter_frame(),
                14913 => {
                    self.clock_quarter_frame();
                    self.clock_half_frame();
                }
                22371 => self.clock_quarter_frame(),
                29829 => {
                    self.clock_quarter_frame();
                    self.clock_half_frame();
                    if !self.irq_inhibit {
                        self.frame_irq = true;
                    }
                    self.frame_cycle = 0;
                }
                _ => {}
            }
        } else {
            match self.frame_cycle {
                7457 => self.clock_quarter_frame(),
                14913 => {
                    self.clock_quarter_frame();
                    self.clock_half_frame();
                }
                22371 => self.clock_quarter_frame(),
                37281 => {
                    self.clock_quarter_frame();
                    self.clock_half_frame();
                    self.frame_cycle = 0;
                }
                _ => {}
            }
        }

        // Downsample to 44.1 kHz
        self.sample_accum += 1.0;
        if self.sample_accum >= self.cycles_per_sample {
            self.sample_accum -= self.cycles_per_sample;
            self.sample_buffer.push(self.mix_sample());
        }
    }

    pub fn drain_samples(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.sample_buffer)
    }
}
