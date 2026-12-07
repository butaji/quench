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
mod store;

use crate::ast::{Block, Expr, Function, Stat};
use crate::facts::Facts;
use crate::modes::{Modes, Options};
use crate::Error;

pub struct Emitter<'f> {
    facts: &'f Facts,
    /// How this chunk is lowered: the program's modes with its own, and its index in the
    /// library's chunk table (`$chunks`), which its functions' descriptors name.
    options: Options,
    /// The enclosing functions, innermost last.
    frames: Vec<Frame>,
    /// Labels that close an enclosing block: (Lua name, JS label); `goto` to one is `break`.
    labels: Vec<(String, String)>,
    next_label: u32,
}

/// A function being lowered.
struct Frame {
    /// The function expression's own name.
    name: String,
    temps: u32,
    /// Where its self tail calls loop to, when it has fixed parameters.
    tail: Option<SelfTail>,
    /// It is a generator twin (`twin.rs`).
    generator: bool,
}

impl Frame {
    /// The running Lua closure, from inside the body: the function itself, or for a generator
    /// twin the plain function it belongs to (`$plain`, set by the library's `$closure`).
    fn closure(&self) -> String {
        if self.generator { format!("{}.$plain", self.name) } else { self.name.clone() }
    }
}

/// A function's self tail call (`return f(…)` where `f` is the running function, §2.5.8):
/// it rebinds the parameters and loops instead of growing the host stack.
struct SelfTail {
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
    pub fn new(facts: &'f Facts, options: Options) -> Self {
        Emitter { facts, options, frames: Vec::new(), labels: Vec::new(), next_label: 0 }
    }

    /// Globals resolve through each closure's own environment (5.1 §2.9), not the shared `$G`.
    fn environments(&self) -> bool {
        self.options.modes.has(Modes::ENVIRONMENTS)
    }

    /// A fresh temporary of the current function.
    fn temp(&mut self) -> String {
        let count = &mut self.frames.last_mut().expect("temporaries belong to a function").temps;
        *count += 1;
        format!("${count}")
    }

    /// The table the running function's globals live in: the shared `$G`, or under
    /// environments the closure's own (`$env`, set by the library's `$closure`).
    fn globals(&self) -> String {
        match self.frames.last() {
            Some(frame) if self.environments() => format!("{}.$env", frame.closure()),
            _ => "$G".into(),
        }
    }

    /// The global variable `name` as an assignable JS place.
    fn global(&self, name: &str) -> String {
        format!("{}{}", self.globals(), property(name.as_bytes()))
    }

    /// The environment a closure created here takes under environments: its creator's, and
    /// for a chunk the thread's (`$genv`).
    fn creator_environment(&self) -> String {
        if self.frames.is_empty() { "$genv".into() } else { self.globals() }
    }

    /// `function`, made into a closure: under environments, given `creator`'s environment.
    fn closure(&self, function: String, creator: &str) -> String {
        if self.environments() { format!("$closure({function}, {creator})") } else { function }
    }

    /// Lower a function to a JavaScript function expression: a plain function, or with
    /// `generator`, its generator twin, which never loops self tail calls.
    fn lower_function(&mut self, function: &Function, generator: bool) -> Result<String, Error> {
        let params: Vec<String> = function.params.iter().map(local_name).collect();
        self.next_label += 1;
        let name = format!("$F{}", self.next_label);
        let tail = (!function.vararg && !generator).then(|| SelfTail { params: params.clone(), used: false });
        self.frames.push(Frame { name, temps: 0, tail, generator });
        let saved_labels = std::mem::take(&mut self.labels);
        let body = self.block(&function.body);
        self.labels = saved_labels;
        let frame = self.frames.pop().expect("pushed above");
        let mut body = compat_arg(function) + &body?;
        if function.body.ret.is_none() {
            // Falling off the end returns no values.
            body.push_str("$r = $none; $n = 0;\n");
        }
        let descriptor = self.descriptor(function);
        Ok(self.function_text(&frame, params, function.vararg, &descriptor, body))
    }

    /// The function expression of a lowered `body`: its descriptor first, its temporaries
    /// declared, its self tail calls looping, and under environments its closure on `$frames`
    /// while it runs.
    fn function_text(&self, frame: &Frame, mut params: Vec<String>, vararg: bool, descriptor: &str, body: String) -> String {
        let name = &frame.name;
        let looped = frame.tail.as_ref().is_some_and(|tail| tail.used);
        let mut contents = body;
        if looped {
            contents = self_tail_loop(name, &params, &contents);
            params = params.iter().map(|p| format!("{p}$in")).collect();
        }
        if vararg {
            params.push("...$va".into());
        }
        if self.environments() {
            contents = activation(frame, &contents);
        }
        let keyword = if frame.generator { "function*" } else { "function" };
        let label = if looped || self.environments() { name.as_str() } else { "" };
        let temps = temporaries(frame.temps);
        format!("{keyword} {label}({}) {{{descriptor}{temps}{contents}}}", params.join(", "))
    }

    /// The function's static debug information, read by the library's `debug` and error
    /// positions from the function's source text: `/*@F chunk linedefined lastlinedefined
    /// first-slot nups*/`, right after the body's opening brace.
    fn descriptor(&self, function: &Function) -> String {
        let (first, last) = function.lines;
        format!("/*@F{} {first} {last} {} {}*/\n", self.options.chunk, function.first_slot, function.upvalues)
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
            out.push_str(&format!("/*@{}*/ ", block.ret_line));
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

/// A function's `contents` with its closure on `$frames` while they run (environments).
fn activation(frame: &Frame, contents: &str) -> String {
    let closure = frame.closure();
    format!("$frames.push({closure});\ntry {{\n{contents}}} finally {{ $frames.pop(); }}\n")
}

/// The declaration of a function's `count` temporaries.
fn temporaries(count: u32) -> String {
    if count == 0 {
        return String::new();
    }
    let names: Vec<String> = (1..=count).map(|t| format!("${t}")).collect();
    format!("let {};\n", names.join(", "))
}

/// The declaration of a function's local `arg`, when its body references it.
fn compat_arg(function: &Function) -> String {
    match &function.compat_arg {
        Some(arg) if arg.packs => format!("let {} = $argTable($va);\n", local_name(&arg.var)),
        Some(arg) => format!("let {};\n", local_name(&arg.var)),
        None => String::new(),
    }
}

/// The loop a function whose self tail calls loop runs: per-iteration parameter bindings
/// from the incoming `p$in`, so a closure keeps the activation it was made in.
fn self_tail_loop(name: &str, params: &[String], body: &str) -> String {
    let lets: Vec<String> = params.iter().map(|p| format!("{p} = {p}$in")).collect();
    let head = if lets.is_empty() { String::new() } else { format!("let {}", lets.join(", ")) };
    format!("{name}: for ({head};;) {{\n{body}return;\n}}\n")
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

/// The bytes of a string key that is a JS property name of its own: one that cannot spell a
/// canonical number, whose property it would share (its first byte is no digit and no minus
/// sign). Any other string key takes the dynamic path, where the library's `$keyed` decides.
pub fn name_key(key: &Expr) -> Option<&[u8]> {
    match key {
        Expr::Str(bytes) if !bytes.first().is_some_and(|c| c.is_ascii_digit() || *c == b'-') => Some(bytes),
        _ => None,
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
