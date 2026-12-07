//! The Lua syntax tree. Names are resolved by `resolve` into `Var` slots before lowering.

/// A block: statements, then an optional `return`.
#[derive(Debug, Default)]
pub struct Block {
    pub stats: Vec<Stat>,
    /// The source line each statement starts on.
    pub lines: Vec<u32>,
    pub ret: Option<Vec<Expr>>,
    /// The source line the `return` starts on.
    pub ret_line: u32,
}

#[derive(Debug)]
pub enum Stat {
    Expr(Expr),
    Assign(Vec<Expr>, Vec<Expr>),
    Local(Vec<Var>, Vec<Expr>),
    LocalFunction(Var, Box<Function>),
    Do(Block),
    While(Expr, Block),
    Repeat(Block, Expr),
    If(Vec<(Expr, Block)>, Option<Block>),
    NumericFor(Var, Expr, Expr, Option<Expr>, Block),
    /// Loop variables, explist, body, and the line the explist starts on (where the iterator
    /// is called from).
    GenericFor(Vec<Var>, Vec<Expr>, Block, u32),
    Break,
    Goto(String),
    Label(String),
}

/// A local variable: its source name and, once resolved, a unique slot.
#[derive(Debug, Clone)]
pub struct Var {
    pub name: String,
    pub slot: u32,
}

#[derive(Debug)]
pub struct Function {
    pub params: Vec<Var>,
    pub vararg: bool,
    pub body: Block,
    /// The body calls out itself (a call or a generic `for`, outside nested functions): only
    /// such a function can be suspended inside a coroutine, so only it has a generator twin.
    pub calls: bool,
    /// The local `arg` of a vararg function (5.1 `LUA_COMPAT_VARARG`), once `resolve` finds
    /// it referenced.
    pub compat_arg: Option<CompatArg>,
    /// The lines of its header and its `end` (`linedefined`, `lastlinedefined`); 0 for a chunk.
    pub lines: (u32, u32),
    /// Set by `resolve`: its first local slot (every slot below it is an upvalue inside it) and
    /// the number of distinct outer locals it captures (`nups`).
    pub first_slot: u32,
    pub upvalues: u32,
}

/// A vararg function's local `arg`: a table of its extra arguments with their count as `n`
/// when its body never names `...`, nil otherwise.
#[derive(Debug)]
pub struct CompatArg {
    pub var: Var,
    pub packs: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul, Div, IDiv, Mod, Pow, Concat,
    Eq, Ne, Lt, Le, Gt, Ge, And, Or,
    BAnd, BOr, BXor, Shl, Shr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg, Not, Len, BNot,
}

#[derive(Debug)]
pub enum Expr {
    Nil,
    True,
    False,
    Num(f64),
    Str(Vec<u8>),
    Vararg,
    Function(Box<Function>),
    /// A name: `Local` once `resolve` binds it, `Global` otherwise.
    Name(String),
    Local(Var),
    Global(String),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Table(Vec<Field>),
    /// `(e)`: truncates a multi-value expression to one value.
    Paren(Box<Expr>),
}

#[derive(Debug)]
pub enum Field {
    Positional(Expr),
    Named(Expr, Expr),
}

impl Expr {
    /// Whether the expression can yield several values (a call or `...`).
    pub fn is_multi(&self) -> bool {
        matches!(self, Expr::Call(..) | Expr::Method(..) | Expr::Vararg)
    }
}
