//! Programs from a seed. The tables below are the generator: every operator, literal and argument kind a tier
//! specializes on, chosen to cross the representation boundaries where tiers may disagree (int32 overflow, `-0`,
//! NaN, holes, strings, `null` receivers, shape changes after the code that assumed a shape was compiled).
use crate::model::{Driver, Expr, FIELDS, Function, LOCALS, PARAMS, Program, Shape, Slot, Stmt};
use quench_tier_corpus::Rng;

const BINARY: &[&str] = &[
    "+", "-", "*", "/", "%", "|", "&", "^", "<<", ">>", ">>>", "<", "<=", ">", "===", "==", "!==",
    "&&", "||", "??", "**",
];
const UNARY: &[&str] = &["-", "+", "!", "~", "typeof ", "void "];
const LITERALS: &[&str] = &[
    "0",
    "1",
    "-1",
    "2147483647",
    "-2147483648",
    "4294967295",
    "0.5",
    "-0",
    "NaN",
    "Infinity",
    "1e21",
    "\"\"",
    "\"7\"",
    "\"ab\"",
    "true",
    "false",
    "null",
    "undefined",
    "[]",
    "({})",
    "[1, , 3]",
];
/// Arguments a driver passes: the first ones while code warms up, then a different kind.
const EARLY: &[&str] = &[
    "i",
    "i | 0",
    "i * 0.5",
    "i - 100",
    "\"k\" + (i % 7)",
    "new C0(i)",
    "[i, i + 1]",
];
const LATE: &[&str] = &[
    "0.25",
    "-0",
    "NaN",
    "\"s\"",
    "undefined",
    "null",
    "2147483647",
    "new C1(i)",
    "({ f0: i })",
    "[]",
    "-2147483648",
];

/// The program's bounds: few functions, shallow loops and short trips keep a run under a second in the
/// interpreter while each driver still calls its function past every tier's threshold.
pub struct Limits {
    pub functions: usize,
    pub statements: usize,
    pub depth: u8,
    pub trip: u16,
    pub calls: u16,
}

pub const LIMITS: Limits = Limits {
    functions: 4,
    statements: 6,
    depth: 2,
    trip: 32,
    calls: 2500,
};
/// The deepest expression tree a generated operand nests.
const EXPRESSION_DEPTH: u8 = 3;
/// An expression ends at a leaf one time in this many draws, even before its depth is spent.
const LEAF_ODDS: usize = 4;
/// A throw or return is kept one time in this many draws of its kind; otherwise the draw is an assignment.
const EXIT_ODDS: usize = 3;
/// An array literal draws its length below this bound: up to three items.
const ARRAY_LENGTH_BOUND: usize = 4;
/// An integer literal draws its right shift below this bound: thirty-one shifts, zero to thirty.
const INT_SHIFT_BOUND: usize = 31;
/// A driver's switch starts at half its calls and spreads over up to a quarter of them.
const SWITCH_DIVISOR: u16 = 2;
const SWITCH_SPREAD_DIVISOR: u16 = 4;

/// What a statement draw picks: an assignment in four of the twelve slots, each other kind in one.
#[derive(Clone, Copy)]
enum StmtKind {
    Set,
    SetField,
    SetElement,
    Delete,
    Loop,
    If,
    Try,
    Throw,
    Return,
}

const STATEMENTS: &[StmtKind] = &[
    StmtKind::Set,
    StmtKind::Set,
    StmtKind::Set,
    StmtKind::Set,
    StmtKind::SetField,
    StmtKind::SetElement,
    StmtKind::Delete,
    StmtKind::Loop,
    StmtKind::If,
    StmtKind::Try,
    StmtKind::Throw,
    StmtKind::Return,
];

/// What an expression draw picks: a binary operator in four of the ten slots, each other kind in one.
#[derive(Clone, Copy)]
enum ExprKind {
    Binary,
    Unary,
    Field,
    Element,
    Call,
    Array,
    Choose,
}

const EXPRESSIONS: &[ExprKind] = &[
    ExprKind::Binary,
    ExprKind::Binary,
    ExprKind::Binary,
    ExprKind::Binary,
    ExprKind::Unary,
    ExprKind::Field,
    ExprKind::Element,
    ExprKind::Call,
    ExprKind::Array,
    ExprKind::Choose,
];

/// What a leaf draw picks: the last two slots are locals, and a counter outside every loop is one too.
#[derive(Clone, Copy)]
enum LeafKind {
    Literal,
    Int,
    Param,
    Counter,
    Local,
}

const LEAVES: &[LeafKind] = &[
    LeafKind::Literal,
    LeafKind::Int,
    LeafKind::Param,
    LeafKind::Counter,
    LeafKind::Local,
    LeafKind::Local,
];

/// Where an expression is generated: the function's index (it may call only those before it) and its open loops.
#[derive(Clone, Copy)]
struct Scope {
    function: u8,
    loops: u8,
    /// The statements this one nests in (loops, ifs and trys), bounded by `Limits::depth` like loops.
    nesting: u8,
}

pub fn program(seed: u64, limits: &Limits) -> Program {
    let mut rng = Rng::new(seed);
    let count = 1 + rng.below(limits.functions);
    let functions = (0..count)
        .map(|index| function(&mut rng, limits, index as u8))
        .collect();
    let drivers = (0..count)
        .map(|index| driver(&mut rng, limits, index as u8))
        .collect();
    Program { functions, drivers }
}

fn function(rng: &mut Rng, limits: &Limits, index: u8) -> Function {
    let scope = Scope {
        function: index,
        loops: 0,
        nesting: 0,
    };
    Function {
        body: block(rng, limits, scope),
        result: expr(rng, scope, EXPRESSION_DEPTH),
    }
}

fn driver(rng: &mut Rng, limits: &Limits, function: u8) -> Driver {
    let spread = usize::from(limits.calls / SWITCH_SPREAD_DIVISOR);
    let switch = limits.calls / SWITCH_DIVISOR + rng.below(spread) as u16;
    Driver {
        function,
        early: [*rng.pick(EARLY), *rng.pick(EARLY)],
        late: [*rng.pick(LATE), *rng.pick(EARLY)],
        calls: limits.calls,
        switch,
    }
}

fn block(rng: &mut Rng, limits: &Limits, scope: Scope) -> Vec<Stmt> {
    (0..1 + rng.below(limits.statements))
        .map(|_| stmt(rng, limits, scope))
        .collect()
}

fn stmt(rng: &mut Rng, limits: &Limits, scope: Scope) -> Stmt {
    let e = |rng: &mut Rng| expr(rng, scope, EXPRESSION_DEPTH);
    let nested = scope.nesting < limits.depth;
    let inner = Scope {
        nesting: scope.nesting + 1,
        ..scope
    };
    match *rng.pick(STATEMENTS) {
        StmtKind::SetField => {
            Stmt::SetField(local(rng), rng.below(usize::from(FIELDS)) as u8, e(rng))
        }
        StmtKind::SetElement => Stmt::SetElement(local(rng), e(rng), e(rng)),
        StmtKind::Delete => Stmt::Delete(local(rng), rng.below(usize::from(FIELDS)) as u8),
        StmtKind::Loop if nested => {
            let looped = Scope {
                loops: scope.loops + 1,
                ..inner
            };
            Stmt::Loop(
                1 + rng.below(usize::from(limits.trip)) as u16,
                block(rng, limits, looped),
            )
        }
        StmtKind::If if nested => {
            Stmt::If(e(rng), block(rng, limits, inner), block(rng, limits, inner))
        }
        StmtKind::Try if nested => Stmt::Try(block(rng, limits, inner)),
        StmtKind::Throw if rng.one_in(EXIT_ODDS) => Stmt::Throw(e(rng)),
        StmtKind::Return if rng.one_in(EXIT_ODDS) => Stmt::Return(e(rng)),
        _ => Stmt::Set(rng.below(usize::from(LOCALS)) as u8, e(rng)),
    }
}

fn local(rng: &mut Rng) -> Expr {
    Expr::Read(Slot::Local(rng.below(usize::from(LOCALS)) as u8))
}

fn expr(rng: &mut Rng, scope: Scope, depth: u8) -> Expr {
    if depth == 0 || rng.one_in(LEAF_ODDS) {
        return leaf(rng, scope);
    }
    let sub = |rng: &mut Rng| Box::new(expr(rng, scope, depth - 1));
    match *rng.pick(EXPRESSIONS) {
        ExprKind::Binary => Expr::Binary(rng.pick(BINARY), sub(rng), sub(rng)),
        ExprKind::Unary => Expr::Unary(rng.pick(UNARY), sub(rng)),
        ExprKind::Field => Expr::Field(sub(rng), rng.below(usize::from(FIELDS)) as u8),
        ExprKind::Element => Expr::Element(sub(rng), sub(rng)),
        ExprKind::Call => call_or_make(rng, scope, sub),
        ExprKind::Array => Expr::Array(
            (0..rng.below(ARRAY_LENGTH_BOUND))
                .map(|_| expr(rng, scope, depth - 1))
                .collect(),
        ),
        ExprKind::Choose => Expr::Choose(sub(rng), sub(rng), sub(rng)),
    }
}

/// A call of an earlier function, only outside loops so a program's work stays linear in its call graph's
/// size; otherwise an object.
fn call_or_make(rng: &mut Rng, scope: Scope, sub: impl Fn(&mut Rng) -> Box<Expr>) -> Expr {
    if scope.function > 0 && scope.loops == 0 {
        Expr::Call(
            rng.below(usize::from(scope.function)) as u8,
            sub(rng),
            sub(rng),
        )
    } else {
        Expr::Make(
            *rng.pick(&[Shape::First, Shape::Second, Shape::Literal]),
            sub(rng),
        )
    }
}

fn leaf(rng: &mut Rng, scope: Scope) -> Expr {
    match *rng.pick(LEAVES) {
        LeafKind::Literal => Expr::Lit(rng.pick(LITERALS)),
        LeafKind::Int => Expr::Int(rng.word() as i32 >> rng.below(INT_SHIFT_BOUND)),
        LeafKind::Param => Expr::Read(Slot::Param(rng.below(usize::from(PARAMS)) as u8)),
        LeafKind::Counter if scope.loops > 0 => {
            Expr::Read(Slot::Counter(rng.below(usize::from(scope.loops)) as u8))
        }
        LeafKind::Counter | LeafKind::Local => local(rng),
    }
}
