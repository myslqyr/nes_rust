#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Keywords
    Tile,
    Palette,
    Let,
    Const,
    Fn,
    If,
    Else,
    While,
    Return,
    Continue,
    Break,
    U8,
    At,

    // Literals & Identifiers
    Ident(String),
    Number(u16),
    StringLit(String),

    // Punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semi,

    // Operators
    Assign,   // =
    Plus,     // +
    Minus,    // -
    Amp,      // &
    Pipe,     // |
    Caret,    // ^
    Bang,     // !
    Eq,       // ==
    Ne,       // !=
    Lt,       // <
    Le,       // <=
    Gt,       // >
    Ge,       // >=
    AndAnd,   // &&
    OrOr,     // ||
    Shl,      // <<
    Shr,      // >>

    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut line = 1;
    let mut tokens = Vec::new();

    while i < len {
        let ch = bytes[i];

        // Whitespace
        if ch == b' ' || ch == b'\t' || ch == b'\r' {
            i += 1;
            continue;
        }
        if ch == b'\n' {
            line += 1;
            i += 1;
            continue;
        }

        // Line comments: // ...
        if ch == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // String literal
        if ch == b'"' {
            let start_line = line;
            i += 1;
            let mut s = String::new();
            while i < len && bytes[i] != b'"' {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 1;
                    match bytes[i] {
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        other => s.push(other as char),
                    }
                } else {
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    s.push(bytes[i] as char);
                }
                i += 1;
            }
            if i >= len {
                return Err(format!("Line {}: Unterminated string literal", start_line));
            }
            i += 1; // closing quote
            tokens.push(Token {
                kind: TokenKind::StringLit(s),
                line: start_line,
            });
            continue;
        }

        // Numbers (decimal or 0x hex)
        if ch.is_ascii_digit() {
            let start = i;
            if ch == b'0' && i + 1 < len && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                i += 2;
                let hex_start = i;
                while i < len && bytes[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let val = u16::from_str_radix(&src[hex_start..i], 16)
                    .map_err(|_| format!("Line {}: Invalid hex literal", line))?;
                tokens.push(Token {
                    kind: TokenKind::Number(val),
                    line,
                });
            } else {
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let val = src[start..i]
                    .parse::<u16>()
                    .map_err(|_| format!("Line {}: Invalid integer literal", line))?;
                tokens.push(Token {
                    kind: TokenKind::Number(val),
                    line,
                });
            }
            continue;
        }

        // Identifiers & Keywords
        if ch.is_ascii_alphabetic() || ch == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            let kind = match ident {
                "tile" => TokenKind::Tile,
                "palette" => TokenKind::Palette,
                "let" => TokenKind::Let,
                "const" => TokenKind::Const,
                "fn" => TokenKind::Fn,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "while" => TokenKind::While,
                "return" => TokenKind::Return,
                "continue" => TokenKind::Continue,
                "break" => TokenKind::Break,
                "u8" => TokenKind::U8,
                "at" => TokenKind::At,
                _ => TokenKind::Ident(ident.to_string()),
            };
            tokens.push(Token { kind, line });
            continue;
        }

        // Two-character operators
        if i + 1 < len {
            let two = (ch, bytes[i + 1]);
            let matched = match two {
                (b'=', b'=') => Some(TokenKind::Eq),
                (b'!', b'=') => Some(TokenKind::Ne),
                (b'<', b'=') => Some(TokenKind::Le),
                (b'>', b'=') => Some(TokenKind::Ge),
                (b'&', b'&') => Some(TokenKind::AndAnd),
                (b'|', b'|') => Some(TokenKind::OrOr),
                (b'<', b'<') => Some(TokenKind::Shl),
                (b'>', b'>') => Some(TokenKind::Shr),
                _ => None,
            };
            if let Some(kind) = matched {
                tokens.push(Token { kind, line });
                i += 2;
                continue;
            }
        }

        // Single-character punctuation/operators
        let kind = match ch {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b',' => TokenKind::Comma,
            b':' => TokenKind::Colon,
            b';' => TokenKind::Semi,
            b'=' => TokenKind::Assign,
            b'+' => TokenKind::Plus,
            b'-' => TokenKind::Minus,
            b'&' => TokenKind::Amp,
            b'|' => TokenKind::Pipe,
            b'^' => TokenKind::Caret,
            b'!' => TokenKind::Bang,
            b'<' => TokenKind::Lt,
            b'>' => TokenKind::Gt,
            _ => {
                return Err(format!(
                    "Line {}: Unexpected character '{}'",
                    line, ch as char
                ));
            }
        };
        tokens.push(Token { kind, line });
        i += 1;
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        line,
    });
    Ok(tokens)
}
