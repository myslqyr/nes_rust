pub mod ast;
pub mod codegen;
pub mod lexer;
pub mod parser;

pub use codegen::CompiledOutput;

/// Compile NesLang source code into both readable 6502 assembly text (`.asm`)
/// and a ready-to-run iNES 1.0 cartridge binary (`.nes`).
pub fn compile_source(src: &str) -> Result<CompiledOutput, String> {
    let tokens = lexer::tokenize(src)?;
    let mut p = parser::Parser::new(tokens);
    let program = p.parse_program()?;
    codegen::generate(&program)
}
