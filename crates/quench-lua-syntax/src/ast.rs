//! Abstract syntax tree and source locations for Lua 5.4.

/// Zero-based byte offset and 1-based line/column source location.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub offset: u32,
    pub line: u32,
    pub col: u32,
}

/// Complete Lua chunk or block sequence.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub stmts: Vec<Stmt>,
}

/// Variable attribute declared on a `local` binding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocalAttr {
    #[default]
    None,
    Const,
    Close,
}

impl LocalAttr {
    /// The attribute Lua 5.4 names `name` in `<...>`, if it defines one.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "const" => Some(Self::Const),
            "close" => Some(Self::Close),
            _ => None,
        }
    }
}

/// Assignable target expression.
#[derive(Clone, Debug)]
pub enum LValue {
    Name { name: String, span: Span },
    Field { table: Expr, key: String, span: Span },
    Index { table: Expr, key: Expr, span: Span },
}

/// Function signature and body shared by definitions and expressions.
#[derive(Clone, Debug)]
pub struct FuncBody {
    pub params: Vec<String>,
    pub variadic: bool,
    pub body: Block,
    pub span: Span,
}

/// Function or method invocation node.
#[derive(Clone, Debug)]
pub struct CallExpr {
    pub callee: Box<Expr>,
    pub method: Option<String>,
    pub args: Vec<Expr>,
    pub span: Span,
}

/// Entry in a table constructor `{ ... }`.
#[derive(Clone, Debug)]
pub enum TableField {
    Positional(Expr),
    Named(String, Expr),
    Indexed(Expr, Expr),
}

/// Unary operator in Lua 5.4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Len,
    BitNot,
}

/// Binary operator in Lua 5.4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    IDiv,
    Mod,
    Pow,
    Concat,
    Band,
    Bor,
    Bxor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

/// Lua 5.4 statement AST node.
#[derive(Clone, Debug)]
pub enum Stmt {
    Do {
        body: Block,
    },
    Assign {
        targets: Vec<LValue>,
        values: Vec<Expr>,
        span: Span,
    },
    Local {
        names: Vec<(String, LocalAttr)>,
        values: Vec<Expr>,
        span: Span,
    },
    LocalFunc {
        name: String,
        func: FuncBody,
    },
    FuncDecl {
        path: Vec<String>,
        method: Option<String>,
        func: FuncBody,
    },
    Call(CallExpr),
    If {
        branches: Vec<(Expr, Block)>,
        else_block: Option<Block>,
    },
    While {
        cond: Expr,
        body: Block,
    },
    Repeat {
        body: Block,
        cond: Expr,
    },
    ForNum {
        var: String,
        start: Expr,
        stop: Expr,
        step: Option<Expr>,
        body: Block,
        span: Span,
    },
    ForIn {
        vars: Vec<String>,
        iters: Vec<Expr>,
        body: Block,
        span: Span,
    },
    Return {
        values: Vec<Expr>,
        span: Span,
    },
    Break(Span),
    Label {
        name: String,
        span: Span,
    },
    Goto {
        name: String,
        span: Span,
    },
}

/// Lua 5.4 expression AST node.
#[derive(Clone, Debug)]
pub enum Expr {
    Nil(Span),
    Bool(bool, Span),
    Int(i64, Span),
    Float(f64, Span),
    Str(Vec<u8>, Span),
    Vararg(Span),
    Name(String, Span),
    Paren(Box<Expr>, Span),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
        span: Span,
    },
    Table {
        fields: Vec<TableField>,
        span: Span,
    },
    Function(FuncBody),
    Call(CallExpr),
    Field {
        table: Box<Expr>,
        key: String,
        span: Span,
    },
    Index {
        table: Box<Expr>,
        key: Box<Expr>,
        span: Span,
    },
}

impl Expr {
    /// Returns whether evaluating this expression directly produces multival (vararg or unparenthesized call).
    pub fn is_multival(&self) -> bool {
        matches!(self, Self::Vararg(_) | Self::Call(_))
    }

    /// Returns the source span associated with the outermost node of this expression.
    pub fn span(&self) -> Span {
        match self {
            Self::Nil(s)
            | Self::Bool(_, s)
            | Self::Int(_, s)
            | Self::Float(_, s)
            | Self::Str(_, s)
            | Self::Vararg(s)
            | Self::Name(_, s)
            | Self::Paren(_, s) => *s,
            Self::Unary { span, .. }
            | Self::Binary { span, .. }
            | Self::Table { span, .. }
            | Self::Field { span, .. }
            | Self::Index { span, .. } => *span,
            Self::Function(f) => f.span,
            Self::Call(c) => c.span,
        }
    }
}
