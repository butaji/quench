//! Lowers a resolved Lua chunk onto the engine's JavaScript goal.
//!
//! Value mapping: nil is `undefined`, booleans, numbers and strings are themselves (strings
//! hold one byte per code unit), tables are null-prototype objects whose `__index` table, when
//! a metatable names one, is the object's prototype, and functions are functions.
//!
//! Multi-value protocol: a function returns its first value; a return of a count other than
//! one also sets `$r` (all values) and `$n` (their count). `$n` is one outside the window
//! between such a return and the call site that reads it: consumers read and reset it, and
//! when any multi-value source exists (`Facts::multi_possible`), truncating call sites reset
//! it as well.

mod call;
mod tail;
mod twin;
mod expr;
mod stat;

use crate::ast::{Block, Expr, Function, Stat};
use crate::facts::Facts;
use crate::Error;

pub struct Emitter<'f> {
    facts: &'f Facts,
    /// Per enclosing function: its temporaries counter.
    temps: Vec<u32>,
    /// Labels that close an enclosing block: (Lua name, JS label); `goto` to one is `break`.
    labels: Vec<(String, String)>,
    next_label: u32,
    /// Per enclosing function: where its self tail calls loop to, when it has fixed parameters.
    tails: Vec<Option<SelfTail>>,
    /// Functions that call out carry generator twins (`twin.rs`).
    twins: bool,
    /// The function being lowered is a generator twin.
    generator: bool,
}

/// A function's self tail call (`return f(…)` where `f` is the running function, §2.5.8):
/// it rebinds the parameters and loops instead of growing the host stack.
struct SelfTail {
    /// The function expression's own name, compared with the callee.
    name: String,
    params: Vec<String>,
    used: bool,
}

/// The static type of an expression, where it is known without running it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Num,
    Str,
    Bool,
    Nil,
    Any,
}

impl<'f> Emitter<'f> {
    pub fn new(facts: &'f Facts, twins: bool) -> Self {
        Emitter { facts, temps: Vec::new(), labels: Vec::new(), next_label: 0, tails: Vec::new(), twins, generator: false }
    }

    /// A fresh temporary of the current function.
    fn temp(&mut self) -> String {
        let count = self.temps.last_mut().expect("temporaries belong to a function");
        *count += 1;
        format!("${count}")
    }

    /// Lower a function to a JavaScript function expression: a plain function, or with
    /// `generator`, its generator twin, which never loops self tail calls.
    fn lower_function(&mut self, function: &Function, generator: bool) -> Result<String, Error> {
        self.temps.push(0);
        let mut params: Vec<String> = function.params.iter().map(local_name).collect();
        self.next_label += 1;
        let name = format!("$F{}", self.next_label);
        let tail = (!function.vararg && !generator).then(|| SelfTail { name: name.clone(), params: params.clone(), used: false });
        self.tails.push(tail);
        let saved_labels = std::mem::take(&mut self.labels);
        let outer = std::mem::replace(&mut self.generator, generator);
        let body = self.block(&function.body);
        self.generator = outer;
        self.labels = saved_labels;
        let temps = self.temps.pop().unwrap_or_default();
        let looped = self.tails.pop().flatten().is_some_and(|tail| tail.used);
        let mut body = body?;
        if function.body.ret.is_none() {
            // Falling off the end returns no values.
            body.push_str("$r = $none; $n = 0;\n");
        }
        if function.vararg {
            params.push("...$va".into());
        }
        let mut out = String::new();
        if temps > 0 {
            let names: Vec<String> = (1..=temps).map(|t| format!("${t}")).collect();
            out.push_str(&format!("let {};\n", names.join(", ")));
        }
        if looped {
            return Ok(self_tail_loop(&name, &params, out, &body));
        }
        out.push_str(&body);
        let keyword = if generator { "function*" } else { "function" };
        Ok(format!("{keyword} ({}) {{\n{out}}}", params.join(", ")))
    }

    /// Lower a block's statements; a block ending in a label becomes a labeled JS block, so a
    /// `goto` to that label (`continue` idiom) is a `break` out of it.
    fn block(&mut self, block: &Block) -> Result<String, Error> {
        let closing = match block.stats.last() {
            Some(Stat::Label(name)) if block.ret.is_none() => Some(name.clone()),
            _ => None,
        };
        let mut out = String::new();
        if let Some(name) = &closing {
            self.next_label += 1;
            let label = format!("$L{}", self.next_label);
            out.push_str(&format!("{label}: {{\n"));
            self.labels.push((name.clone(), label));
        }
        for (stat, line) in block.stats.iter().zip(&block.lines) {
            out.push_str(&format!("/*@{line}*/ "));
            out.push_str(&self.stat(stat)?);
        }
        if let Some(ret) = &block.ret {
            out.push_str(&self.return_stat(ret)?);
        }
        if closing.is_some() {
            self.labels.pop();
            out.push_str("}\n");
        }
        Ok(out)
    }

    /// The static type of `expr`.
    pub fn ty(&self, expr: &Expr) -> Ty {
        use crate::ast::{BinOp, UnOp};
        if self.facts.is_numeric(expr) {
            return Ty::Num;
        }
        match expr {
            Expr::Str(_) => Ty::Str,
            // A concat of strings and numbers is a string; any other operand may meet `__concat`.
            Expr::Binary(BinOp::Concat, a, b)
                if [a, b].iter().all(|e| matches!(self.ty(e), Ty::Str | Ty::Num)) =>
            {
                Ty::Str
            }
            Expr::True | Expr::False | Expr::Unary(UnOp::Not, _) => Ty::Bool,
            Expr::Binary(op, ..) if is_comparison(*op) => Ty::Bool,
            Expr::Nil => Ty::Nil,
            Expr::Unary(UnOp::Len, _) => Ty::Num,
            _ => Ty::Any,
        }
    }
}

/// A function whose self tail calls loop: per-iteration parameter bindings, so a closure keeps
/// the activation it was made in.
fn self_tail_loop(name: &str, params: &[String], mut out: String, body: &str) -> String {
    let incoming: Vec<String> = params.iter().map(|p| format!("{p}$in")).collect();
    let lets: Vec<String> = params.iter().zip(&incoming).map(|(p, i)| format!("{p} = {i}")).collect();
    let head = if lets.is_empty() { String::new() } else { format!("let {}", lets.join(", ")) };
    out.push_str(&format!("{name}: for ({head};;) {{\n{body}return;\n}}\n"));
    format!("function {name}({}) {{\n{out}}}", incoming.join(", "))
}

pub fn is_comparison(op: crate::ast::BinOp) -> bool {
    use crate::ast::BinOp::*;
    matches!(op, Eq | Ne | Lt | Le | Gt | Ge)
}

/// The JavaScript name of a local: its Lua name plus its slot, unique and never reserved.
pub fn local_name(var: &crate::ast::Var) -> String {
    format!("{}_{}", var.name, var.slot)
}

/// The printable ASCII bytes, space through tilde, which a string literal spells as they are.
const FIRST_PRINTABLE: u8 = 0x20;
const LAST_PRINTABLE: u8 = 0x7e;

/// Integers below this bound (2^53) are exact in a double and print as integers.
const EXACT_INTEGER_LIMIT: f64 = 9.007_199_254_740_992e15;

/// A JavaScript string literal holding `bytes` one per code unit.
pub fn string_literal(bytes: &[u8]) -> String {
    /// The two quotes around the literal.
    const QUOTES: usize = 2;
    let mut out = String::with_capacity(bytes.len() + QUOTES);
    out.push('"');
    for &byte in bytes {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            FIRST_PRINTABLE..=LAST_PRINTABLE => out.push(char::from(byte)),
            _ => out.push_str(&format!("\\x{byte:02x}")),
        }
    }
    out.push('"');
    out
}

/// A JavaScript numeric literal for `n`, parenthesized when negative.
pub fn number_literal(n: f64) -> String {
    let text = if n.is_infinite() {
        "Infinity".to_owned()
    } else if n.is_nan() {
        "NaN".to_owned()
    } else if n.fract() == 0.0 && n.abs() < EXACT_INTEGER_LIMIT {
        format!("{}", n.abs() as i64)
    } else {
        format!("{:e}", n.abs())
    };
    if n.is_sign_negative() {
        format!("(-{text})")
    } else {
        text
    }
}

/// A property access suffix for a string key: `.name` when it is an identifier, else `["…"]`.
pub fn property(bytes: &[u8]) -> String {
    let identifier = bytes.first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && bytes.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
    if identifier && bytes != b"__proto__" {
        format!(".{}", String::from_utf8_lossy(bytes))
    } else {
        format!("[{}]", string_literal(bytes))
    }
}
