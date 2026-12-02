#[derive(Debug, Clone)]
pub struct Program {
    pub tiles: Vec<TileDef>,
    pub palettes: Vec<PaletteDef>,
    pub consts: Vec<ConstDef>,
    pub globals: Vec<GlobalVar>,
    pub functions: Vec<FnDef>,
}

#[derive(Debug, Clone)]
pub struct TileDef {
    pub name: String,
    pub index: u8,
    pub rows: [String; 8],
}

#[derive(Debug, Clone)]
pub struct PaletteDef {
    pub slot: u8, // 0..=3 for BG0..BG3, 4..=7 for SP0..SP3
    pub colors: [u8; 4],
}

#[derive(Debug, Clone)]
pub struct ConstDef {
    pub name: String,
    pub value: u8,
}

#[derive(Debug, Clone)]
pub enum VarType {
    U8,
    ArrayU8(usize),
}

#[derive(Debug, Clone)]
pub struct GlobalVar {
    pub name: String,
    pub ty: VarType,
    pub addr: Option<u16>,
    pub init: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct FnDef {
    pub name: String,
    pub params: Vec<String>, // All u8 parameters
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        name: String,
        init: Option<Expr>,
    },
    Assign {
        name: String,
        value: Expr,
    },
    ArrayAssign {
        name: String,
        index: Expr,
        value: Expr,
    },
    If {
        cond: Expr,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Continue,
    Break,
    ExprStmt(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LogAnd,
    LogOr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Number(u8),
    StringLit(String),
    Ident(String),
    ArrayIndex {
        name: String,
        index: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
}
