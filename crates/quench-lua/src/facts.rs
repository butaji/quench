//! Static facts the lowering reads: which locals are reassigned, which hold only numbers
//! (a greatest fixpoint over their assignments), and whether any value can carry several
//! results (so truncating call sites must close the multi-value window).

use crate::ast::{BinOp, Block, Expr, Field, Function, Stat, UnOp, Var};
use crate::bitset::BitSet;
use crate::modes::Modes;

/// Library members that return a number of values other than one.
const MULTI_RESULT_NAMES: [&str; 15] = [
    "pcall", "xpcall", "next", "select", "unpack", "find", "match", "gsub", "byte", "modf",
    "frexp", "resume", "yield", "load", "loadstring",
];

/// The global that names the coroutine library: a chunk that mentions it may suspend Lua
/// functions (`Modes::TWINS`).
const COROUTINE_LIBRARY: &str = "coroutine";

pub struct Facts {
    /// Per slot: assigned after its declaration.
    reassigned: BitSet,
    /// Per slot: holds only numbers.
    numeric: BitSet,
    /// Some return statement or library call can yield a count other than one.
    pub multi_possible: bool,
    /// Global names the chunk assigns.
    assigned_globals: Vec<String>,
    /// The lowering modes the chunk demands: twins when it reads the global `coroutine`,
    /// environments when it names a function in `ENVIRONMENT_SETTERS` (as a global or a
    /// string constant, as in `_G.setfenv`).
    pub modes: Modes,
}

/// The library functions that give a function another environment (5.1 §5.1, §5.3).
const ENVIRONMENT_SETTERS: [&str; 2] = ["setfenv", "module"];

/// What may flow into a slot: its initializing and assigned expressions; `None` for an
/// unknown value (a parameter, a missing initializer's nil, a multi-value tail).
#[derive(Default)]
struct Flows<'a> {
    sources: Vec<Vec<Option<&'a Expr>>>,
    reassigned: BitSet,
    multi: bool,
    assigned_globals: Vec<String>,
    modes: Modes,
}

impl Facts {
    pub fn analyze(chunk: &Function, slots: u32) -> Facts {
        let mut flows = Flows {
            sources: (0..slots).map(|_| Vec::new()).collect(),
            reassigned: BitSet::new(slots as usize),
            multi: false,
            assigned_globals: Vec::new(),
            modes: Modes::default(),
        };
        flows.function(chunk);
        let numeric = fixpoint(&flows.sources);
        Facts {
            reassigned: flows.reassigned,
            numeric,
            // A function `coroutine.wrap` made returns what the coroutine yields, under any name.
            multi_possible: flows.multi || flows.modes.has(Modes::TWINS),
            assigned_globals: flows.assigned_globals,
            modes: flows.modes,
        }
    }

    pub fn global_assigned(&self, name: &str) -> bool {
        self.assigned_globals.iter().any(|g| g == name)
    }

    pub fn is_reassigned(&self, var: &Var) -> bool {
        self.reassigned.get(var.slot as usize)
    }

    /// Whether `expr` always evaluates to a number.
    pub fn is_numeric(&self, expr: &Expr) -> bool {
        numeric_under(&self.numeric, expr)
    }
}

/// Start from "every slot numeric" and clear slots with a non-numeric source until stable.
fn fixpoint(sources: &[Vec<Option<&Expr>>]) -> BitSet {
    let mut numeric = BitSet::new(sources.len());
    for (slot, slot_sources) in sources.iter().enumerate() {
        if !slot_sources.is_empty() {
            numeric.set(slot);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (slot, slot_sources) in sources.iter().enumerate() {
            let holds = slot_sources.iter().all(|s| s.is_some_and(|e| numeric_under(&numeric, e)));
            if numeric.get(slot) && !holds {
                numeric.clear(slot);
                changed = true;
            }
        }
    }
    numeric
}

fn numeric_under(numeric: &BitSet, expr: &Expr) -> bool {
    match expr {
        Expr::Num(_) => true,
        Expr::Local(var) => numeric.get(var.slot as usize),
        Expr::Paren(inner) => numeric_under(numeric, inner),
        Expr::Unary(UnOp::Neg, operand) => numeric_under(numeric, operand),
        Expr::Unary(UnOp::BNot, _) => true,
        Expr::Binary(op, left, right) => match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::IDiv | BinOp::Mod
            | BinOp::Pow => numeric_under(numeric, left) && numeric_under(numeric, right),
            BinOp::BAnd | BinOp::BOr | BinOp::BXor | BinOp::Shl | BinOp::Shr => true,
            _ => false,
        },
        _ => false,
    }
}

impl<'a> Flows<'a> {
    fn flow(&mut self, var: &Var, source: Option<&'a Expr>) {
        self.sources[var.slot as usize].push(source);
    }

    /// Bind `vars` to `exprs` with Lua's adjustment: a slot past the list, or one a
    /// multi-value expression fills, receives an unknown value.
    fn bind(&mut self, vars: &'a [Var], exprs: &'a [Expr]) {
        for (index, var) in vars.iter().enumerate() {
            self.flow(var, exprs.get(index).filter(|e| !e.is_multi()));
        }
    }

    fn function(&mut self, function: &'a Function) {
        // A body that can fall off its end returns no values.
        self.multi |= function.body.ret.is_none();
        for param in &function.params {
            self.flow(param, None);
        }
        self.block(&function.body);
    }

    fn block(&mut self, block: &'a Block) {
        for stat in &block.stats {
            self.stat(stat);
        }
        if let Some(ret) = &block.ret {
            self.multi |= ret.len() != 1 || ret.last().is_some_and(Expr::is_multi);
            ret.iter().for_each(|e| self.expr(e));
        }
    }

    fn stat(&mut self, stat: &'a Stat) {
        match stat {
            Stat::Expr(expr) => self.expr(expr),
            Stat::Assign(targets, exprs) => {
                exprs.iter().for_each(|e| self.expr(e));
                targets.iter().for_each(|e| self.expr(e));
                for (index, target) in targets.iter().enumerate() {
                    if let Expr::Global(name) = target {
                        self.assigned_globals.push(name.clone());
                    }
                    if let Expr::Local(var) = target {
                        self.reassigned.set(var.slot as usize);
                        self.flow(var, exprs.get(index).filter(|e| !e.is_multi()));
                    }
                }
            }
            Stat::Local(vars, exprs) => {
                exprs.iter().for_each(|e| self.expr(e));
                self.bind(vars, exprs);
            }
            Stat::LocalFunction(var, function) => {
                self.flow(var, None);
                self.function(function);
            }
            _ => self.control(stat),
        }
    }

    fn control(&mut self, stat: &'a Stat) {
        match stat {
            Stat::Do(body) => self.block(body),
            Stat::While(cond, body) | Stat::Repeat(body, cond) => {
                self.expr(cond);
                self.block(body);
            }
            Stat::If(arms, otherwise) => {
                for (cond, body) in arms {
                    self.expr(cond);
                    self.block(body);
                }
                otherwise.iter().for_each(|b| self.block(b));
            }
            Stat::NumericFor(var, start, limit, step, body) => {
                for expr in [Some(start), Some(limit), step.as_ref()].into_iter().flatten() {
                    self.expr(expr);
                }
                self.flow(var, Some(&NUMERIC_SOURCE));
                self.block(body);
            }
            Stat::GenericFor(vars, exprs, body, _) => {
                // An iterator triple is the multi-value case: `pairs`, `ipairs`, `gmatch`, ….
                self.multi = true;
                exprs.iter().for_each(|e| self.expr(e));
                vars.iter().for_each(|v| self.flow(v, None));
                self.block(body);
            }
            _ => {}
        }
    }

    fn expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Global(_) | Expr::Str(_) => self.name(expr),
            Expr::Function(function) => self.function(function),
            Expr::Index(object, key) => {
                self.expr(object);
                self.multi |= multi_key(key);
                self.expr(key);
            }
            Expr::Call(callee, args) => {
                self.expr(callee);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Method(object, name, args) => {
                self.multi |= MULTI_RESULT_NAMES.contains(&name.as_str());
                self.expr(object);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Binary(_, left, right) => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Unary(_, operand) | Expr::Paren(operand) => self.expr(operand),
            Expr::Table(fields) => fields.iter().for_each(|field| match field {
                Field::Positional(value) => self.expr(value),
                Field::Named(key, value) => {
                    self.expr(key);
                    self.expr(value);
                }
            }),
            _ => {}
        }
    }
}

impl Flows<'_> {
    /// A global name or a string constant: what it may call or reach in the library.
    fn name(&mut self, expr: &Expr) {
        let bytes = match expr {
            Expr::Global(name) => {
                self.multi |= MULTI_RESULT_NAMES.contains(&name.as_str());
                if name == COROUTINE_LIBRARY {
                    self.modes |= Modes::TWINS;
                }
                name.as_bytes()
            }
            Expr::Str(bytes) => bytes,
            _ => unreachable!("names are globals and string constants"),
        };
        if ENVIRONMENT_SETTERS.iter().any(|name| name.as_bytes() == bytes) {
            self.modes |= Modes::ENVIRONMENTS;
        }
    }
}

/// Whether a string key names a library member that returns several values.
fn multi_key(key: &Expr) -> bool {
    matches!(key, Expr::Str(bytes) if MULTI_RESULT_NAMES.iter().any(|n| n.as_bytes() == bytes.as_slice()))
}

/// The source a numeric `for` control variable receives: Lua's loop counts in numbers.
static NUMERIC_SOURCE: Expr = Expr::Num(0.0);
