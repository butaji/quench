//! The primitives' machine bodies printed as Rust functions (`qc_prims!`, `src/vm/prim/mod.rs`):
//! each `defprim` row with a body `(fn (PARAM...) EXPR)` becomes the `pub(crate) fn` its path names,
//! with the signature the row declares (`(PATH PARAM-TYPE... RET-TYPE)`). The body is lowered one
//! machine form to one Rust expression over `u64` words (`qc/ops/prims.qc` lists the forms): a
//! `defword` (or a body prim) is unfolded at its use, its parameters let-bound once (a symbol
//! argument is an alias), a `case` on a static parameter is a Rust `match`, and an `opt` body's
//! `some`/`none` are the `Option` the signature names. Types cross the words at the boundary only,
//! by the signature's vocabulary (`value`, `bool`, pointers, the static enums `arith` and `order`).

use std::collections::HashMap;

use proc_macro::Literal;

use super::load;
use super::model::{Kind, Program, Prim};
use crate::block::{Atom, Ref};
use crate::emit::R;
use crate::tokens::{T, t};

/// The type of a printed expression: a word, a flag, a float, an `Option` of a word (or of two,
/// a frame's next), nothing, or a static enum a `case` dispatches on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    Word,
    Bool,
    Float,
    Opt,
    Opt2,
    Unit,
    Static,
}

/// A name in scope: a Rust local of the printed function, with its type.
#[derive(Clone)]
struct Bind {
    local: String,
    ty: Ty,
}

type Env = HashMap<String, Bind>;

fn par(x: T) -> T {
    t().paren(x)
}

fn ptr_ty(mutable: bool, pointee: T) -> T {
    let t0 = t().p("*");
    let t0 = if mutable { t0.id("mut") } else { t0.id("const") };
    t0.add(pointee)
}

fn word_ty() -> T {
    t().id("u64")
}

/// `(x as usize as TY)`: a word as a pointer type.
fn ptr_cast(x: T, ty: T) -> T {
    par(x).id("as").id("usize").id("as").add(ty)
}

/// `path::to::name` as tokens. A name the prims module refers to (`prim::`, the module the
/// functions are printed in) and the static enums a `case` names resolve from the crate.
fn path_of(s: &str) -> T {
    let full = if let Some(rest) = s.strip_prefix("prim::") {
        format!("crate::vm::prim::{rest}")
    } else if s.starts_with("Arith::") || s.starts_with("Order::") {
        format!("crate::vm::arith::{s}")
    } else {
        s.to_string()
    };
    t().path(&full.split("::").collect::<Vec<_>>())
}

fn lit_u64(n: u64) -> T {
    t().lit(Literal::u64_unsuffixed(n))
}

/// The Rust type a signature names.
pub(super) fn rust_ty(sym: &str) -> R<T> {
    Ok(match sym {
        "value" => path_of("crate::value::Value"),
        "word" => word_ty(),
        "code" => ptr_ty(false, word_ty()),
        "slot" => ptr_ty(true, path_of("crate::value::Value")),
        "pslot" => ptr_ty(false, path_of("crate::value::Value")),
        "func" => ptr_ty(true, path_of("crate::heap::func::Func")),
        "str" => ptr_ty(true, path_of("crate::heap::str::Str")),
        "site" => ptr_ty(true, path_of("crate::vm::site::Site")),
        "cell" => ptr_ty(true, word_ty()),
        "grow" => path_of("crate::heap::table::Grow"),
        "usize" => t().id("usize"),
        "i32" => t().id("i32"),
        "bool" => t().id("bool"),
        "unit" => t().paren(t()),
        "arith" => path_of("crate::vm::arith::Arith"),
        "order" => path_of("crate::vm::arith::Order"),
        "vm" => t().p("&").id("mut").add(path_of("crate::vm::Vm")),
        "opt-next" => t().id("Option").p("<").add(path_of("crate::vm::frame::Next")).p(">"),
        opt if opt.starts_with("opt-") => t().id("Option").p("<").add(rust_ty(&opt[4..])?).p(">"),
        other => return Err(format!("prim signature: unknown type {other}")),
    })
}

/// The type a signature's result is printed in, before it crosses to Rust.
fn body_ty(sym: &str) -> R<Ty> {
    Ok(match sym {
        "bool" => Ty::Bool,
        "unit" => Ty::Unit,
        "opt-next" => Ty::Opt2,
        opt if opt.starts_with("opt-") => Ty::Opt,
        "value" | "word" | "usize" | "i32" | "code" | "slot" | "pslot" | "func" | "str" | "site" => Ty::Word,
        other => return Err(format!("prim signature: {other} is not a result")),
    })
}

/// A word as the Rust value of type `sym` (a result, or an argument of a Rust function).
fn from_word(sym: &str, w: T) -> R<T> {
    Ok(match sym {
        "value" => path_of("crate::value::Value").paren(w),
        "word" => w,
        "usize" => par(w).id("as").id("usize"),
        "i32" => par(w).id("as").id("i32"),
        "bool" => par(w).p("!=").add(lit_u64(0)),
        "code" | "slot" | "pslot" | "func" | "str" | "site" => {
            let ty = rust_ty(sym)?;
            par(w).id("as").id("usize").id("as").add(ty)
        }
        "vm" => t().id("unsafe").brace(t().p("&").id("mut").p("*").paren(par(w).id("as").id("usize").id("as").p("*").id("mut").add(path_of("crate::vm::Vm")))),
        other => return Err(format!("prim signature: no word for {other}")),
    })
}

/// The word of a Rust value of type `sym` (a parameter, or a Rust function's result).
fn to_word(sym: &str, x: T) -> R<T> {
    Ok(match sym {
        "value" => par(x).p(".").lit(Literal::usize_unsuffixed(0)),
        "word" => x,
        "usize" | "i32" | "bool" => par(x).id("as").add(word_ty()),
        "code" | "slot" | "pslot" | "func" | "str" | "site" => ptr_cast(x, word_ty()),
        "vm" => par(x).id("as").p("*").id("mut").add(path_of("crate::vm::Vm")).id("as").id("usize").id("as").add(word_ty()),
        other => return Err(format!("prim signature: no word from {other}")),
    })
}

/// The Rust type of a coded result's payload, as its signature names it (`value`, `bool`, `unit`,
/// `next` a frame's resume point, or `opt-` one of them): what a printed call decodes the slot to.
pub fn payload_ty(sym: &str) -> R<T> {
    Ok(match sym {
        "value" => path_of("crate::value::Value"),
        "bool" => t().id("bool"),
        "unit" => t().paren(t()),
        "next" => path_of("crate::vm::frame::Next"),
        opt if opt.starts_with("opt-") => t().id("Option").p("<").add(payload_ty(&opt[4..])?).p(">"),
        other => rust_ty(other)?,
    })
}

/// The payload type of a coded prim's slot at a use of `kind`: an `opt` row's `opt-` is not part of it.
pub fn slot_payload(kind: Kind, ret: &str) -> R<T> {
    payload_ty(if kind == Kind::Opt { ret.strip_prefix("opt-").unwrap_or(ret) } else { ret })
}

/// Whether a signature's type is a static enum (a `case` scrutinee, passed as it is).
fn is_static(sym: &str) -> bool {
    matches!(sym, "arith" | "order" | "grow")
}

pub struct Printer<'p> {
    p: &'p Program,
    names: usize,
}

impl<'p> Printer<'p> {
    /// A Rust local named for `base`, unique in the printed program (so an unfolded body's lets
    /// cannot capture a caller's names).
    fn fresh(&mut self, base: &str) -> String {
        self.names += 1;
        format!("{base}_{}", self.names)
    }

    /// Converts an expression of type `from` to `to`.
    fn coerce(&self, c: T, from: Ty, to: Ty) -> R<T> {
        Ok(match (from, to) {
            (a, b) if a == b => c,
            (Ty::Bool, Ty::Word) => par(c).id("as").add(word_ty()),
            (Ty::Word, Ty::Bool) => par(par(c).p("!=").add(lit_u64(0))),
            (_, Ty::Unit) => t().brace(t().id("let").id("_").p("=").add(c).p(";")),
            _ => return Err(format!("prim body: a {from:?} where a {to:?} is wanted")),
        })
    }

    /// The expression `e` in `want` (its own type when None), with the type it has.
    fn lower(&mut self, e: Ref, env: &Env, want: Option<Ty>) -> R<(T, Ty)> {
        let (c, ty) = self.form(e, env, want)?;
        match want {
            Some(w) => Ok((self.coerce(c, ty, w)?, w)),
            None => Ok((c, ty)),
        }
    }

    fn want(&mut self, e: Ref, env: &Env, ty: Ty) -> R<T> {
        Ok(self.lower(e, env, Some(ty))?.0)
    }

    fn form(&mut self, e: Ref, env: &Env, want: Option<Ty>) -> R<(T, Ty)> {
        let p = self.p;
        if let Some(name) = p.b.sym(e) {
            if name.contains("::") {
                // A constant: its value, as a word.
                return Ok((ptr_cast(path_of(name), word_ty()), Ty::Word));
            }
            let bind = env.get(name).ok_or_else(|| format!("prim body: {name} is not bound"))?;
            return Ok((t().id(&bind.local), bind.ty));
        }
        if let Atom::Int(n) = p.b.atom(e) {
            return Ok((par(t().lit(Literal::i64_suffixed(n))).id("as").add(word_ty()), Ty::Word));
        }
        let items = p.list(e)?;
        let (head, args) = (p.sym(items[0])?, &items[1..]);
        let arity = |n: usize| if args.len() == n { Ok(()) } else { Err(format!("prim body: {head} takes {n} arguments, got {}", args.len())) };
        match head {
            "seq" => {
                let (last, init) = args.split_last().ok_or("prim body: an empty seq")?;
                let mut stmts = t();
                for &s in init {
                    stmts = stmts.add(self.want(s, env, Ty::Unit)?).p(";");
                }
                let (c, ty) = self.lower(*last, env, want)?;
                Ok((t().brace(stmts.add(c)), ty))
            }
            "let" => {
                arity(2)?;
                let binding = p.list(args[0])?;
                let (name, value) = (p.sym(binding[0])?, binding[1]);
                let (v, vty) = self.lower(value, env, None)?;
                let local = self.fresh(name);
                let mut inner = env.clone();
                inner.insert(name.to_string(), Bind { local: local.clone(), ty: vty });
                let (body, ty) = self.lower(args[1], &inner, want)?;
                Ok((t().brace(t().id("let").id(&local).p("=").add(v).p(";").add(body)), ty))
            }
            "if" => {
                let cond = self.want(args[0], env, Ty::Bool)?;
                let (then, ty, other) = match args {
                    [_, then] => (self.want(*then, env, Ty::Unit)?, Ty::Unit, t().brace(t())),
                    [_, then, other] => {
                        let (then, ty) = self.lower(*then, env, want)?;
                        (then, ty, t().brace(self.want(*other, env, ty)?))
                    }
                    _ => return Err("prim body: an if takes a condition and one or two branches".into()),
                };
                let code = t().id("if").add(par(cond)).brace(then).id("else").add(other);
                Ok((par(code), ty))
            }
            "case" => {
                let want = want.ok_or("prim body: a case in a value position")?;
                let scrut = p.sym(args[0])?;
                let bind = env.get(scrut).filter(|b| b.ty == Ty::Static).ok_or_else(|| format!("prim body: case on {scrut}, not a static parameter"))?;
                let mut arms = t();
                for &arm in &args[1..] {
                    let arm = p.list(arm)?;
                    let pat = match p.sym(arm[0])? {
                        "else" => t().id("_"),
                        path => path_of(path),
                    };
                    arms = arms.add(pat).p("=>").brace(self.want(arm[1], env, want)?).p(",");
                }
                Ok((par(t().id("match").id(&bind.local).brace(arms)), want))
            }
            "bind" => {
                let want = want.ok_or("prim body: a bind in a value position")?;
                arity(2)?;
                let binding = p.list(args[0])?;
                let (name, opt) = (p.sym(binding[0])?, binding[1]);
                let scrut = self.want(opt, env, Ty::Opt)?;
                let local = self.fresh(name);
                let mut inner = env.clone();
                inner.insert(name.to_string(), Bind { local: local.clone(), ty: Ty::Word });
                let body = self.want(args[1], &inner, want)?;
                let none = match want {
                    Ty::Bool => t().id("false"),
                    Ty::Opt | Ty::Opt2 => t().id("None"),
                    other => return Err(format!("prim body: a bind in {other:?}")),
                };
                let arms = t().id("Some").paren(t().id(&local)).p("=>").brace(body).p(",").id("None").p("=>").add(none).p(",");
                Ok((par(t().id("match").paren(scrut).brace(arms)), want))
            }
            "some" => {
                let want = want.ok_or("prim body: some in a value position")?;
                match (want, args.len()) {
                    (Ty::Bool, 0) => Ok((t().id("true"), Ty::Bool)),
                    (Ty::Opt, 1) => Ok((t().id("Some").paren(self.want(args[0], env, Ty::Word)?), Ty::Opt)),
                    (Ty::Opt2, 2) => {
                        let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                        Ok((t().id("Some").paren(par(a.p(",").add(b))), Ty::Opt2))
                    }
                    _ => Err(format!("prim body: some of {} arguments in {want:?}", args.len())),
                }
            }
            "none" => {
                let want = want.ok_or("prim body: none in a value position")?;
                match want {
                    Ty::Bool => Ok((t().id("false"), Ty::Bool)),
                    Ty::Opt | Ty::Opt2 => Ok((t().id("None"), want)),
                    other => Err(format!("prim body: none in {other:?}")),
                }
            }
            "prim" => self.prim(args, env, want),
            "offset-of" => {
                arity(2)?;
                let ty = p.sym(args[0])?;
                let field = t().id(p.sym(args[1])?);
                let call = t().path(&["std", "mem", "offset_of"]).p("!").paren(path_of(ty).p(",").add(field));
                Ok((par(call).id("as").add(word_ty()), Ty::Word))
            }
            "size-of" => {
                arity(1)?;
                let call = t().path(&["std", "mem", "size_of"]).p("::").p("<").add(path_of(p.sym(args[0])?)).p(">").paren(t());
                Ok((par(call).id("as").add(word_ty()), Ty::Word))
            }
            "iadd" | "isub" | "imul" => {
                arity(2)?;
                let method = match head {
                    "iadd" => "wrapping_add",
                    "isub" => "wrapping_sub",
                    _ => "wrapping_mul",
                };
                let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                Ok((par(par(a).p(".").id(method).paren(b)), Ty::Word))
            }
            "udiv" | "band" | "bor" | "bxor" => {
                arity(2)?;
                let op = match head {
                    "udiv" => "/",
                    "band" => "&",
                    "bor" => "|",
                    _ => "^",
                };
                let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                Ok((par(par(a).p(op).add(par(b))), Ty::Word))
            }
            "ishl" | "ushr" => {
                arity(2)?;
                let method = if head == "ishl" { "wrapping_shl" } else { "wrapping_shr" };
                let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                Ok((par(par(a).p(".").id(method).paren(par(b).id("as").id("u32"))), Ty::Word))
            }
            "sshr" | "sdiv" | "srem" => {
                arity(2)?;
                let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                let signed = |x: T| par(x).id("as").id("i64");
                let call = match head {
                    "sshr" => par(signed(a)).p(".").id("wrapping_shr").paren(par(b).id("as").id("u32")),
                    "sdiv" => par(signed(a)).p(".").id("wrapping_div").paren(signed(b)),
                    _ => par(signed(a)).p(".").id("wrapping_rem").paren(signed(b)),
                };
                Ok((par(par(call).id("as").add(word_ty())), Ty::Word))
            }
            "clz" => {
                arity(1)?;
                let a = self.want(args[0], env, Ty::Word)?;
                Ok((par(par(a).p(".").id("leading_zeros").paren(t())).id("as").add(word_ty()), Ty::Word))
            }
            "iadd-ovf" | "isub-ovf" => {
                arity(2)?;
                let method = if head == "iadd-ovf" { "overflowing_add" } else { "overflowing_sub" };
                let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                let (a, b) = (par(a).id("as").id("i64"), par(b).id("as").id("i64"));
                Ok((par(par(a).p(".").id(method).paren(b).p(".").lit(Literal::usize_unsuffixed(1))), Ty::Bool))
            }
            "eq" | "ne" | "ult" | "ugt" | "slt" | "sle" => {
                arity(2)?;
                let op = match head {
                    "eq" => "==",
                    "ne" => "!=",
                    "ult" | "slt" => "<",
                    "ugt" => ">",
                    _ => "<=",
                };
                let (a, b) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?);
                let (a, b) = if matches!(head, "slt" | "sle") { (par(a).id("as").id("i64"), par(b).id("as").id("i64")) } else { (a, b) };
                Ok((par(par(a).p(op).add(par(b))), Ty::Bool))
            }
            "flt" | "fle" | "fne" => {
                arity(2)?;
                let op = match head {
                    "flt" => "<",
                    "fle" => "<=",
                    _ => "!=",
                };
                let (a, b) = (self.want(args[0], env, Ty::Float)?, self.want(args[1], env, Ty::Float)?);
                Ok((par(par(a).p(op).add(par(b))), Ty::Bool))
            }
            "fadd" | "fsub" | "fmul" | "fdiv" => {
                arity(2)?;
                let op = match head {
                    "fadd" => "+",
                    "fsub" => "-",
                    "fmul" => "*",
                    _ => "/",
                };
                let (a, b) = (self.want(args[0], env, Ty::Float)?, self.want(args[1], env, Ty::Float)?);
                Ok((par(par(a).p(op).add(par(b))), Ty::Float))
            }
            "fneg" => {
                arity(1)?;
                Ok((par(t().p("-").paren(self.want(args[0], env, Ty::Float)?)), Ty::Float))
            }
            "ffloor" | "fsqrt" => {
                arity(1)?;
                let method = if head == "ffloor" { "floor" } else { "sqrt" };
                Ok((par(par(self.want(args[0], env, Ty::Float)?).p(".").id(method).paren(t())), Ty::Float))
            }
            "and" | "or" => {
                arity(2)?;
                let op = if head == "and" { "&&" } else { "||" };
                let (a, b) = (self.want(args[0], env, Ty::Bool)?, self.want(args[1], env, Ty::Bool)?);
                Ok((par(par(a).p(op).add(par(b))), Ty::Bool))
            }
            "not" => {
                arity(1)?;
                Ok((par(t().p("!").paren(self.want(args[0], env, Ty::Bool)?)), Ty::Bool))
            }
            "select" => {
                arity(3)?;
                let c = self.want(args[0], env, Ty::Bool)?;
                let (a, b) = (self.want(args[1], env, Ty::Word)?, self.want(args[2], env, Ty::Word)?);
                Ok((par(t().id("if").add(c).brace(a).id("else").brace(b)), Ty::Word))
            }
            "word" => {
                arity(1)?;
                Ok((par(self.want(args[0], env, Ty::Bool)?).id("as").add(word_ty()), Ty::Word))
            }
            "f64" => {
                arity(1)?;
                Ok((path_of("f64::from_bits").paren(self.want(args[0], env, Ty::Word)?), Ty::Float))
            }
            "bits" => {
                arity(1)?;
                Ok((par(par(self.want(args[0], env, Ty::Float)?).p(".").id("to_bits").paren(t())), Ty::Word))
            }
            "sitof" => {
                arity(1)?;
                let x = self.want(args[0], env, Ty::Word)?;
                Ok((par(par(x).id("as").id("i64")).id("as").id("f64"), Ty::Float))
            }
            "ftoi" => {
                arity(1)?;
                let x = self.want(args[0], env, Ty::Float)?;
                Ok((par(par(x).id("as").id("i64")).id("as").add(word_ty()), Ty::Word))
            }
            "load" | "frozen" => {
                arity(1)?;
                let a = self.want(args[0], env, Ty::Word)?;
                Ok((t().id("unsafe").brace(t().p("*").paren(ptr_cast(a, ptr_ty(false, word_ty())))), Ty::Word))
            }
            "load32" => {
                arity(1)?;
                let a = self.want(args[0], env, Ty::Word)?;
                let read = t().id("unsafe").brace(t().p("*").paren(ptr_cast(a, ptr_ty(false, t().id("u32")))));
                Ok((par(par(read).id("as").add(word_ty())), Ty::Word))
            }
            "store" | "store32" => {
                arity(2)?;
                let a = self.want(args[0], env, Ty::Word)?;
                let (pointee, v) = if head == "store" {
                    (word_ty(), self.want(args[1], env, Ty::Word)?)
                } else {
                    (t().id("u32"), par(self.want(args[1], env, Ty::Word)?).id("as").id("u32"))
                };
                Ok((t().id("unsafe").brace(t().p("*").paren(ptr_cast(a, ptr_ty(true, pointee))).p("=").add(v).p(";")), Ty::Unit))
            }
            "fill" | "copy" => {
                // A word loop, forward: LLVM keeps it inline (a library `fill` or `memmove` is a call).
                arity(3)?;
                let fill = head == "fill";
                // fill (address, count, word); copy (to, from, count).
                let (x0, x1, x2) = (self.want(args[0], env, Ty::Word)?, self.want(args[1], env, Ty::Word)?, self.want(args[2], env, Ty::Word)?);
                let (a, b, n) = if fill { (x0, x2, x1) } else { (x0, x1, x2) };
                let (dst, count, k) = (self.fresh("dst"), self.fresh("count"), self.fresh("k"));
                let mut lets = t().id("let").id(&dst).p("=").add(ptr_cast(a, ptr_ty(true, word_ty()))).p(";");
                lets = lets.id("let").id(&count).p("=").add(par(n).id("as").id("usize")).p(";");
                let at = |name: &str| t().id(name).p(".").id("add").paren(t().id(&k));
                let assign = if fill {
                    let w = self.fresh("w");
                    lets = lets.id("let").id(&w).p("=").add(b).p(";");
                    t().p("*").add(at(&dst)).p("=").id(&w).p(";")
                } else {
                    let src = self.fresh("src");
                    lets = lets.id("let").id(&src).p("=").add(ptr_cast(b, ptr_ty(false, word_ty()))).p(";");
                    t().p("*").add(at(&dst)).p("=").p("*").add(at(&src)).p(";")
                };
                let lp = t().id("for").id(&k).id("in").usize(0).p("..").id(&count).brace(t().id("unsafe").brace(assign));
                Ok((t().brace(lets.add(lp)), Ty::Unit))
            }
            other => {
                if let Some((params, body)) = p.words.get(other) {
                    return self.apply(params, *body, args, env, want);
                }
                Err(format!("prim body: no machine form or defword {other}"))
            }
        }
    }

    /// A defword's or a body prim's body unfolded at a use: its parameters bound to the arguments
    /// (a symbol aliases the caller's name, any other argument is let-bound once).
    fn apply(&mut self, params: &[String], body: Ref, args: &[Ref], env: &Env, want: Option<Ty>) -> R<(T, Ty)> {
        if params.len() != args.len() {
            return Err(format!("prim body: a use takes {} arguments, got {}", params.len(), args.len()));
        }
        let mut lets = t();
        let mut inner = Env::new();
        for (param, &arg) in params.iter().zip(args) {
            if let Some(bind) = self.p.b.sym(arg).and_then(|s| env.get(s)) {
                inner.insert(param.clone(), bind.clone());
            } else {
                let (c, ty) = self.lower(arg, env, None)?;
                let local = self.fresh(param);
                lets = lets.id("let").id(&local).p("=").add(c).p(";");
                inner.insert(param.clone(), Bind { local, ty });
            }
        }
        let (c, ty) = self.lower(body, &inner, want)?;
        Ok((if lets.0.is_empty() { c } else { t().brace(lets.add(c)) }, ty))
    }

    /// `(prim NAME ARG...)`: a body prim unfolded, else its Rust function called with its
    /// arguments as their signature types them.
    fn prim(&mut self, args: &[Ref], env: &Env, want: Option<Ty>) -> R<(T, Ty)> {
        let p = self.p;
        let name = p.sym(args[0])?;
        let prim: &Prim = p.prims.get(name).ok_or_else(|| format!("prim body: no prim {name}"))?;
        if let Some((params, body)) = &prim.body {
            return self.apply(params, *body, &args[1..], env, want);
        }
        let sig = prim.sig.as_ref().ok_or_else(|| format!("prim body: {name} has no signature to call"))?;
        if sig.params.len() + 1 != args.len() {
            return Err(format!("prim body: {name} takes {} arguments, got {}", sig.params.len(), args.len() - 1));
        }
        let mut call_args = t();
        for (i, (sym, &arg)) in sig.params.iter().zip(&args[1..]).enumerate() {
            if i > 0 {
                call_args = call_args.p(",");
            }
            call_args = call_args.add(if is_static(sym) {
                self.lower(arg, env, None)?.0
            } else {
                from_word(sym, self.want(arg, env, Ty::Word)?)?
            });
        }
        let call = path_of(&prim.path).paren(call_args);
        let ty = body_ty(&sig.ret)?;
        Ok(match ty {
            Ty::Word => (to_word(&sig.ret, call)?, Ty::Word),
            other => (call, other),
        })
    }

    /// `#[inline(always)] pub(crate) fn NAME(...) -> RET`, or the same in `impl TYPE` for a
    /// `Value` or `Vm` path (its first parameter is the receiver).
    fn prim_fn(&mut self, name: &str, prim: &Prim) -> R<T> {
        let (params, body) = prim.body.as_ref().ok_or_else(|| format!("prim fn: {name} has no body"))?;
        let sig = prim.sig.as_ref().ok_or_else(|| format!("prim fn: {name} has no signature"))?;
        if params.len() != sig.params.len() {
            return Err(format!("prim fn: {name} has {} parameters and a signature of {}", params.len(), sig.params.len()));
        }
        let segs: Vec<&str> = prim.path.split("::").collect();
        let (ty, fname) = match segs[..] {
            ["prim", f] => (None, f),
            [ty @ ("Value" | "Vm"), f] => (Some(ty), f),
            _ => return Err(format!("prim fn: {name} names {}, not prim::NAME, Value::NAME or Vm::NAME", prim.path)),
        };
        let (mut decl, mut lets, mut env) = (t(), t(), Env::new());
        let mut receiver = None;
        for (i, (pname, sym)) in params.iter().zip(&sig.params).enumerate() {
            if i == 0 && ty.is_some() {
                receiver = Some(if ty == Some("Vm") { t().p("&").id("mut").id("self") } else { t().id("self") });
                if (ty == Some("Vm")) != (sym == "vm") {
                    return Err(format!("prim fn: {name}'s receiver is not its {} type", ty.unwrap_or_default()));
                }
                let local = self.fresh(pname);
                lets = lets.id("let").id(&local).p("=").add(to_word(sym, t().id("self"))?).p(";");
                env.insert(pname.clone(), Bind { local, ty: Ty::Word });
                continue;
            }
            if !decl.0.is_empty() {
                decl = decl.p(",");
            }
            decl = decl.id(pname).p(":").add(rust_ty(sym)?);
            if is_static(sym) {
                env.insert(pname.clone(), Bind { local: pname.clone(), ty: Ty::Static });
            } else {
                let local = self.fresh(pname);
                lets = lets.id("let").id(&local).p("=").add(to_word(sym, t().id(pname))?).p(";");
                env.insert(pname.clone(), Bind { local, ty: Ty::Word });
            }
        }
        // An Option result is a code, its payload written to the last argument (`vm/wire.rs`).
        let coded = sig.ret.starts_with("opt-");
        let put = |opt: T| t().path(&["crate", "vm", "wire", "Wire", "put"]).paren(opt.p(",").id("out"));
        if coded {
            let slot = slot_payload(prim.kind, &sig.ret)?;
            let out_param = t().id("out").p(":").p("*").id("mut").path(&["crate", "vm", "wire", "Out"]).p("<").add(slot).p(">");
            decl = if decl.0.is_empty() { out_param } else { decl.p(",").add(out_param) };
        }
        if let Some(r) = receiver {
            decl = r.p(",").add(decl);
        }
        let ret = body_ty(&sig.ret)?;
        let (code, _) = self.lower(*body, &env, Some(ret))?;
        let out = match sig.ret.as_str() {
            "opt-next" => {
                let closure = t().p("|").paren(t().id("a").p(",").id("b")).p("|");
                let pair = par(from_word("code", t().id("a"))?.p(",").add(from_word("slot", t().id("b"))?));
                put(par(code).p(".").id("map").paren(closure.add(pair)))
            }
            opt if opt.starts_with("opt-") => {
                let closure = t().p("|").id("w").p("|").add(from_word(&opt[4..], t().id("w"))?);
                put(par(code).p(".").id("map").paren(closure))
            }
            "bool" | "unit" => code,
            sym => from_word(sym, code)?,
        };
        let ret_ty = if coded { word_ty() } else { rust_ty(&sig.ret)? };
        let func = t().p("#").bracket(t().id("inline").paren(t().id("always")))
            .id("pub").paren(t().id("crate")).id("fn").id(fname).paren(decl).p("->").add(ret_ty)
            .brace(lets.add(out));
        Ok(match ty {
            None => func,
            Some("Value") => t().id("impl").add(path_of("crate::value::Value")).brace(func),
            Some(_) => t().id("impl").add(path_of("crate::vm::Vm")).brace(func),
        })
    }
}

/// The prims' Rust functions, printed from the bodies in `qc/ops/prims.qc`.
pub fn expand() -> R<T> {
    let (program, _) = load("PRIMS")?;
    let mut printer = Printer { p: &program, names: 0 };
    let mut bodied: Vec<(&String, &Prim)> = program.prims.iter().filter(|(_, p)| p.body.is_some()).collect();
    bodied.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = t();
    for (name, prim) in bodied {
        out = out.add(printer.prim_fn(name, prim)?);
    }
    Ok(out)
}
