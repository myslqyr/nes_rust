pub mod ast;
pub mod codegen;
pub mod lexer;
pub mod parser;

pub use codegen::{CompileMode, CompiledOutput};

/// Compile NesLang game source code into readable 6502 assembly (`.asm`)
/// and a ready-to-run iNES 1.0 cartridge binary (`.nes`).
pub fn compile_source(src: &str) -> Result<CompiledOutput, String> {
    compile_with_mode(src, CompileMode::Game)
}

/// Compile NesLang OS source code (`os/nes_os.nl`) with the 60Hz preemptive NMI microkernel stub.
pub fn compile_os_source(src: &str) -> Result<CompiledOutput, String> {
    compile_with_mode(src, CompileMode::Os)
}

pub fn compile_with_mode(src: &str, mode: CompileMode) -> Result<CompiledOutput, String> {
    let tokens = lexer::tokenize(src)?;
    let mut p = parser::Parser::new(tokens);
    let program = p.parse_program()?;
    codegen::generate_with_mode(&program, mode)
}
