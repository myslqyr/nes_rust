/// Standard NES Controller buttons bitmask.
pub mod button {
    pub const A: u8 = 1 << 0;
    pub const B: u8 = 1 << 1;
    pub const SELECT: u8 = 1 << 2;
    pub const START: u8 = 1 << 3;
    pub const UP: u8 = 1 << 4;
    pub const DOWN: u8 = 1 << 5;
    pub const LEFT: u8 = 1 << 6;
    pub const RIGHT: u8 = 1 << 7;
}

#[derive(Default)]
pub struct Joypad {
    strobe: bool,
    button_index: u8,
    pub button_status: u8,
}

impl Joypad {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_button(&mut self, btn: u8, pressed: bool) {
        if pressed {
            self.button_status |= btn;
        } else {
            self.button_status &= !btn;
        }
    }

    pub fn write(&mut self, data: u8) {
        self.strobe = (data & 0x01) != 0;
        if self.strobe {
            self.button_index = 0;
        }
    }

    pub fn read(&mut self) -> u8 {
        if self.button_index > 7 {
            return 1;
        }
        let response = (self.button_status >> self.button_index) & 1;
        if !self.strobe && self.button_index <= 7 {
            self.button_index += 1;
        }
        response
    }
}
