use crate::compiler::ast::*;
use crate::compiler::lexer::{Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_next(&self) -> &Token {
        &self.tokens[(self.pos + 1).min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, expected: TokenKind) -> Result<Token, String> {
        let tok = self.peek().clone();
        if tok.kind == expected {
            self.advance();
            Ok(tok)
        } else {
            Err(format!(
                "Line {}: Expected {:?}, found {:?}",
                tok.line, expected, tok.kind
            ))
        }
    }

    fn expect_ident(&mut self) -> Result<String, String> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Ident(s) => Ok(s),
            other => Err(format!(
                "Line {}: Expected identifier, found {:?}",
                tok.line, other
            )),
        }
    }

    fn expect_number(&mut self) -> Result<u16, String> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Number(n) => Ok(n),
            other => Err(format!(
                "Line {}: Expected number, found {:?}",
                tok.line, other
            )),
        }
    }

    fn expect_string(&mut self) -> Result<String, String> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::StringLit(s) => Ok(s),
            other => Err(format!(
                "Line {}: Expected string literal, found {:?}",
                tok.line, other
            )),
        }
    }

    pub fn parse_program(&mut self) -> Result<Program, String> {
        let mut tiles = Vec::new();
        let mut palettes = Vec::new();
        let mut consts = Vec::new();
        let mut globals = Vec::new();
        let mut functions = Vec::new();

        while self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::Tile => tiles.push(self.parse_tile()?),
                TokenKind::Palette => palettes.push(self.parse_palette()?),
                TokenKind::Const => consts.push(self.parse_const()?),
                TokenKind::Let => globals.push(self.parse_global_var()?),
                TokenKind::Fn => functions.push(self.parse_fn()?),
                _ => {
                    let tok = self.peek();
                    return Err(format!(
                        "Line {}: Unexpected top-level token {:?}",
                        tok.line, tok.kind
                    ));
                }
            }
        }

        Ok(Program {
            tiles,
            palettes,
            consts,
            globals,
            functions,
        })
    }

    fn parse_tile(&mut self) -> Result<TileDef, String> {
        self.expect(TokenKind::Tile)?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Assign)?;
        let index = self.expect_number()? as u8;
        self.expect(TokenKind::LBrace)?;
        let mut rows_vec = Vec::with_capacity(8);
        for _ in 0..8 {
            let row = self.expect_string()?;
            if row.len() != 8 {
                return Err(format!(
                    "Line {}: Tile '{}' row must be exactly 8 chars, got '{}'",
                    self.peek().line,
                    name,
                    row
                ));
            }
            rows_vec.push(row);
        }
        self.expect(TokenKind::RBrace)?;
        let rows: [String; 8] = rows_vec.try_into().unwrap();
        Ok(TileDef { name, index, rows })
    }

    fn parse_palette(&mut self) -> Result<PaletteDef, String> {
        self.expect(TokenKind::Palette)?;
        let slot_name = self.expect_ident()?;
        let slot = match slot_name.to_ascii_uppercase().as_str() {
            "BG0" => 0,
            "BG1" => 1,
            "BG2" => 2,
            "BG3" => 3,
            "SP0" => 4,
            "SP1" => 5,
            "SP2" => 6,
            "SP3" => 7,
            _ => {
                return Err(format!(
                    "Line {}: Unknown palette slot '{}' (use BG0..BG3 or SP0..SP3)",
                    self.peek().line,
                    slot_name
                ));
            }
        };
        self.expect(TokenKind::Assign)?;
        self.expect(TokenKind::LBracket)?;
        let mut colors = [0u8; 4];
        for i in 0..4 {
            colors[i] = self.expect_number()? as u8;
            if i < 3 {
                self.expect(TokenKind::Comma)?;
            }
        }
        self.expect(TokenKind::RBracket)?;
        self.expect(TokenKind::Semi)?;
        Ok(PaletteDef { slot, colors })
    }

    fn parse_const(&mut self) -> Result<ConstDef, String> {
        self.expect(TokenKind::Const)?;
        let name = self.expect_ident()?;
        if self.peek().kind == TokenKind::Colon {
            self.advance();
            self.expect(TokenKind::U8)?;
        }
        self.expect(TokenKind::Assign)?;
        let value = self.expect_number()? as u8;
        self.expect(TokenKind::Semi)?;
        Ok(ConstDef { name, value })
    }

    fn parse_global_var(&mut self) -> Result<GlobalVar, String> {
        self.expect(TokenKind::Let)?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let ty = if self.peek().kind == TokenKind::LBracket {
            self.advance();
            self.expect(TokenKind::U8)?;
            self.expect(TokenKind::Semi)?;
            let count = self.expect_number()? as usize;
            self.expect(TokenKind::RBracket)?;
            VarType::ArrayU8(count)
        } else {
            self.expect(TokenKind::U8)?;
            VarType::U8
        };

        let addr = if self.peek().kind == TokenKind::At {
            self.advance();
            Some(self.expect_number()?)
        } else {
            None
        };

        let init = if self.peek().kind == TokenKind::Assign {
            self.advance();
            Some(self.expect_number()? as u8)
        } else {
            None
        };
        self.expect(TokenKind::Semi)?;
        Ok(GlobalVar {
            name,
            ty,
            addr,
            init,
        })
    }

    fn parse_fn(&mut self) -> Result<FnDef, String> {
        self.expect(TokenKind::Fn)?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        while self.peek().kind != TokenKind::RParen {
            let p = self.expect_ident()?;
            if self.peek().kind == TokenKind::Colon {
                self.advance();
                self.expect(TokenKind::U8)?;
            }
            params.push(p);
            if self.peek().kind == TokenKind::Comma {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen)?;
        let body = self.parse_block()?;
        Ok(FnDef { name, params, body })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(TokenKind::RBrace)?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        match self.peek().kind {
            TokenKind::Let => {
                self.advance();
                let name = self.expect_ident()?;
                if self.peek().kind == TokenKind::Colon {
                    self.advance();
                    self.expect(TokenKind::U8)?;
                }
                let init = if self.peek().kind == TokenKind::Assign {
                    self.advance();
                    Some(self.parse_expr()?)
                } else {
                    None
                };
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Let { name, init })
            }
            TokenKind::If => self.parse_if(),
            TokenKind::While => {
                self.advance();
                let cond = self.parse_expr()?;
                let body = self.parse_block()?;
                Ok(Stmt::While { cond, body })
            }
            TokenKind::Return => {
                self.advance();
                let val = if self.peek().kind == TokenKind::Semi {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Return(val))
            }
            TokenKind::Continue => {
                self.advance();
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Continue)
            }
            TokenKind::Break => {
                self.advance();
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Break)
            }
            TokenKind::Ident(_) => {
                // Assignment `x = expr;`, array assignment `arr[idx] = expr;`, or expr stmt
                if self.peek_next().kind == TokenKind::Assign {
                    let name = self.expect_ident()?;
                    self.expect(TokenKind::Assign)?;
                    let value = self.parse_expr()?;
                    self.expect(TokenKind::Semi)?;
                    Ok(Stmt::Assign { name, value })
                } else if self.peek_next().kind == TokenKind::LBracket {
                    let saved = self.pos;
                    let name = self.expect_ident()?;
                    self.expect(TokenKind::LBracket)?;
                    let index = self.parse_expr()?;
                    self.expect(TokenKind::RBracket)?;
                    if self.peek().kind == TokenKind::Assign {
                        self.advance();
                        let value = self.parse_expr()?;
                        self.expect(TokenKind::Semi)?;
                        Ok(Stmt::ArrayAssign { name, index, value })
                    } else {
                        // Backtrack and parse as expression statement
                        self.pos = saved;
                        let expr = self.parse_expr()?;
                        self.expect(TokenKind::Semi)?;
                        Ok(Stmt::ExprStmt(expr))
                    }
                } else {
                    let expr = self.parse_expr()?;
                    self.expect(TokenKind::Semi)?;
                    Ok(Stmt::ExprStmt(expr))
                }
            }
            _ => {
                let expr = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::ExprStmt(expr))
            }
        }
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        self.expect(TokenKind::If)?;
        let cond = self.parse_expr()?;
        let then_body = self.parse_block()?;
        let else_body = if self.peek().kind == TokenKind::Else {
            self.advance();
            if self.peek().kind == TokenKind::If {
                vec![self.parse_if()?]
            } else {
                self.parse_block()?
            }
        } else {
            Vec::new()
        };
        Ok(Stmt::If {
            cond,
            then_body,
            else_body,
        })
    }

    // ==================== Expressions (Precedence Climbing) ====================
    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_log_or()
    }

    fn parse_log_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_log_and()?;
        while self.peek().kind == TokenKind::OrOr {
            self.advance();
            let rhs = self.parse_log_and()?;
            lhs = Expr::Binary {
                op: BinOp::LogOr,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_log_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_bitor()?;
        while self.peek().kind == TokenKind::AndAnd {
            self.advance();
            let rhs = self.parse_bitor()?;
            lhs = Expr::Binary {
                op: BinOp::LogAnd,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_bitor(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_bitxor()?;
        while self.peek().kind == TokenKind::Pipe {
            self.advance();
            let rhs = self.parse_bitxor()?;
            lhs = Expr::Binary {
                op: BinOp::BitOr,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_bitand()?;
        while self.peek().kind == TokenKind::Caret {
            self.advance();
            let rhs = self.parse_bitand()?;
            lhs = Expr::Binary {
                op: BinOp::BitXor,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_bitand(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_equality()?;
        while self.peek().kind == TokenKind::Amp {
            self.advance();
            let rhs = self.parse_equality()?;
            lhs = Expr::Binary {
                op: BinOp::BitAnd,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_equality(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_relational()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Eq => BinOp::Eq,
                TokenKind::Ne => BinOp::Ne,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_relational()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_relational(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_shift()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_shift()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_additive()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Shl => BinOp::Shl,
                TokenKind::Shr => BinOp::Shr,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_additive()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_additive(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek().kind {
            TokenKind::Bang => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(expr),
                })
            }
            TokenKind::Minus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                })
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Number(n) => Ok(Expr::Number(n as u8)),
            TokenKind::StringLit(s) => Ok(Expr::StringLit(s)),
            TokenKind::LParen => {
                let e = self.parse_expr()?;
                self.expect(TokenKind::RParen)?;
                Ok(e)
            }
            TokenKind::Ident(name) => {
                if self.peek().kind == TokenKind::LParen {
                    self.advance();
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect(TokenKind::RParen)?;
                    Ok(Expr::Call { name, args })
                } else if self.peek().kind == TokenKind::LBracket {
                    self.advance();
                    let index = self.parse_expr()?;
                    self.expect(TokenKind::RBracket)?;
                    Ok(Expr::ArrayIndex {
                        name,
                        index: Box::new(index),
                    })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            other => Err(format!(
                "Line {}: Unexpected token in expression: {:?}",
                tok.line, other
            )),
        }
    }
}
