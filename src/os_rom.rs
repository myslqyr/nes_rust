use crate::cartridge::Cartridge;
use crate::compiler::compile_os_source;

const OS_SOURCE: &str = include_str!("../os/nes_os.nl");

/// Build the 6502 NES-OS Cartridge by compiling `os/nes_os.nl` with our NesLang compiler
/// in `--os` microkernel mode (60Hz preemptive NMI scheduler + 8KB ASCII Font CHR ROM).
pub fn build_os_rom() -> Cartridge {
    let compiled = compile_os_source(OS_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to compile os/nes_os.nl: {}", e));
    Cartridge::from_bytes(&compiled.nes_bytes)
        .expect("Compiled NES-OS ROM must always be valid")
}
