//! The machine forms of an unfolded prim body (qc/ops/prims.qc lists them), lowered one to one:
//! a form is one Cranelift instruction, a `let` a name for a value, an `if` a branch. Words are
//! `i64`, a compare's outcome is the `i8` Cranelift gives it, floats are `f64`.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{InstBuilder, InstructionData, MemFlagsData, Opcode, Value, types};

use crate::clif::cx::{Cx, WORD, WORD_SHIFT};
use crate::clif::model::{OFFSET_OF, SIZE_OF};
use crate::clif::R;
use crate::block::{Atom, Ref};

/// Words loaded and stored by a body are aligned and live.
fn flags() -> MemFlagsData {
    MemFlagsData::trusted()
}

/// Two-operand word arithmetic.
fn binary(name: &str) -> Option<fn(&mut Cx, Value, Value) -> Value> {
    Some(match name {
        "iadd" => |c, x, y| c.b.ins().iadd(x, y),
        // Less a constant is plus its negation, which folds into an address.
        "isub" => |c, x, y| match c.constant(y) {
            Some(k) => c.b.ins().iadd_imm_s(x, k.wrapping_neg()),
            None => c.b.ins().isub(x, y),
        },
        "imul" => |c, x, y| c.b.ins().imul(x, y),
        "band" | "and" => |c, x, y| c.b.ins().band(x, y),
        "bor" | "or" => |c, x, y| c.b.ins().bor(x, y),
        "bxor" => |c, x, y| c.b.ins().bxor(x, y),
        "ishl" => |c, x, y| c.b.ins().ishl(x, y),
        "sshr" => |c, x, y| c.b.ins().sshr(x, y),
        "ushr" => |c, x, y| c.b.ins().ushr(x, y),
        "udiv" => |c, x, y| c.b.ins().udiv(x, y),
        "srem" => |c, x, y| c.b.ins().srem(x, y),
        "fadd" => |c, x, y| c.b.ins().fadd(x, y),
        "fsub" => |c, x, y| c.b.ins().fsub(x, y),
        "fmul" => |c, x, y| c.b.ins().fmul(x, y),
        "fdiv" => |c, x, y| c.b.ins().fdiv(x, y),
        _ => return None,
    })
}

const INT_COMPARES: &[(&str, IntCC)] = &[
    ("eq", IntCC::Equal),
    ("ne", IntCC::NotEqual),
    ("slt", IntCC::SignedLessThan),
    ("sle", IntCC::SignedLessThanOrEqual),
    ("ult", IntCC::UnsignedLessThan),
    ("ugt", IntCC::UnsignedGreaterThan),
];

const FLOAT_COMPARES: &[(&str, FloatCC)] = &[("flt", FloatCC::LessThan), ("fle", FloatCC::LessThanOrEqual), ("fne", FloatCC::NotEqual)];

/// One-operand forms.
fn unary(name: &str) -> Option<fn(&mut Cx, Value) -> Value> {
    Some(match name {
        "clz" => |c, x| c.b.ins().clz(x),
        "not" => |c, x| c.b.ins().icmp_imm_s(IntCC::Equal, x, 0),
        "word" => |c, x| c.b.ins().uextend(types::I64, x),
        "f64" => |c, x| c.b.ins().bitcast(types::F64, flags(), x),
        "bits" => |c, x| c.b.ins().bitcast(types::I64, flags(), x),
        "sitof" => |c, x| c.b.ins().fcvt_from_sint(types::F64, x),
        "fneg" => |c, x| c.b.ins().fneg(x),
        "ffloor" => |c, x| c.b.ins().floor(x),
        "load" => |c, x| c.b.ins().load(types::I64, flags(), x, 0),
        "load32" => |c, x| c.b.ins().uload32(flags(), x, 0),
        // A word its object keeps for life: the load is pure, merged and placed at its use.
        "frozen" => |c, x| c.b.ins().load(types::I64, flags().with_readonly().with_can_move(), x, 0),
        _ => return None,
    })
}

impl Cx<'_, '_> {
    /// The value of a machine expression.
    pub fn expr(&mut self, e: Ref) -> R<Value> {
        let p = self.prog;
        let items = match (p.b.atom(e), p.b.sym(e)) {
            (Atom::Int(n), _) => return Ok(self.iconst(n)),
            (_, Some(s)) => return self.var(s).map_or_else(|| self.atom(e), Ok),
            (Atom::Node(_), _) => p.list(e)?,
            _ => return Err(format!("{}: not an expression: {}", self.op, p.text(e))),
        };
        let head = p.sym(items[0])?;
        match head {
            "prim" => self.operand(e),
            "let" => self.let_in(items[1], |c| c.expr(items[2])),
            "if" => self.choose(&items[1..]),
            "seq" => items[1..].iter().try_fold(self.iconst(0), |_, &x| self.expr(x)),
            "select" => {
                let (c, x, y) = (self.expr(items[1])?, self.expr(items[2])?, self.expr(items[3])?);
                Ok(self.b.ins().select(c, x, y))
            }
            "store" | "store32" => {
                let (a, v) = (self.expr(items[1])?, self.expr(items[2])?);
                let v = if head == "store32" { self.b.ins().ireduce(types::I32, v) } else { v };
                self.b.ins().store(flags(), v, a, 0);
                self.path.wrote = true;
                Ok(v)
            }
            "fill" => {
                let (at, n, w) = (self.expr(items[1])?, self.expr(items[2])?, self.expr(items[3])?);
                self.words(n, |c, off| {
                    let to = c.b.ins().iadd(at, off);
                    c.b.ins().store(flags(), w, to, 0);
                });
                self.path.wrote = true;
                Ok(w)
            }
            "copy" => {
                let (to, from, n) = (self.expr(items[1])?, self.expr(items[2])?, self.expr(items[3])?);
                self.words(n, |c, off| {
                    let (src, dst) = (c.b.ins().iadd(from, off), c.b.ins().iadd(to, off));
                    let v = c.b.ins().load(types::I64, flags(), src, 0);
                    c.b.ins().store(flags(), v, dst, 0);
                });
                self.path.wrote = true;
                Ok(n)
            }
            OFFSET_OF | SIZE_OF => self.konst_of(e),
            h if h.len() == 1 => self.leaf(items),
            _ => self.machine(head, &items[1..]),
        }
    }

    fn machine(&mut self, head: &str, args: &[Ref]) -> R<Value> {
        let vals = args.iter().map(|&a| self.expr(a)).collect::<R<Vec<_>>>()?;
        if let Some(f) = binary(head) {
            return Ok(f(self, vals[0], vals[1]));
        }
        if let Some(f) = unary(head) {
            return Ok(f(self, vals[0]));
        }
        if let Some((_, cc)) = INT_COMPARES.iter().find(|(n, _)| *n == head) {
            return Ok(self.b.ins().icmp(*cc, vals[0], vals[1]));
        }
        if let Some((_, cc)) = FLOAT_COMPARES.iter().find(|(n, _)| *n == head) {
            return Ok(self.b.ins().fcmp(*cc, vals[0], vals[1]));
        }
        Err(format!("{}: unknown machine form {head}", self.op))
    }

    /// The integer `v` is, when an `iconst` defines it.
    pub fn constant(&self, v: Value) -> Option<i64> {
        let inst = self.b.func.dfg.value_def(v).inst()?;
        match self.b.func.dfg.insts[inst] {
            InstructionData::UnaryImm { opcode: Opcode::Iconst, imm } => Some(imm.bits()),
            _ => None,
        }
    }

    /// `step` for each of `n` words in order, at its byte offset: a loop that runs zero or more times.
    fn words(&mut self, n: Value, step: impl FnOnce(&mut Self, Value)) {
        let end = self.b.ins().ishl_imm_s(n, WORD_SHIFT);
        let (head, body, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        let off = self.b.append_block_param(head, types::I64);
        let zero = self.iconst(0);
        self.b.ins().jump(head, &[zero.into()]);
        self.b.switch_to_block(head);
        let more = self.b.ins().icmp(IntCC::UnsignedLessThan, off, end);
        self.b.ins().brif(more, body, &[], done, &[]);
        self.b.switch_to_block(body);
        step(self, off);
        let next = self.b.ins().iadd_imm_s(off, WORD);
        self.b.ins().jump(head, &[next.into()]);
        self.b.switch_to_block(done);
    }

    /// `(offset-of TYPE FIELD)` or `(size-of TYPE)`: the host's value for it.
    fn konst_of(&mut self, e: Ref) -> R<Value> {
        let p = self.prog;
        let key = p.list(e)?.iter().map(|&i| p.sym(i)).collect::<R<Vec<_>>>()?.join(" ");
        let v = self.host.konst(&key).ok_or_else(|| format!("{}: the host has no {key}", self.op))?;
        Ok(self.iconst(v as i64))
    }

    /// The innermost binding of `name`.
    fn var(&self, name: &str) -> Option<Value> {
        self.vars.iter().rev().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    /// `body` with `(NAME EXPR)` bound.
    pub fn let_in<T>(&mut self, binding: Ref, body: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let p = self.prog;
        let b = p.list(binding)?;
        let v = self.expr(b[1])?;
        self.vars.push((p.sym(b[0])?.to_string(), v));
        let r = body(self);
        self.vars.pop();
        r
    }

    /// `(if C A B)` as a value: a branch to two blocks that join with the chosen value.
    fn choose(&mut self, items: &[Ref]) -> R<Value> {
        let c = self.expr(items[0])?;
        let (then, other, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().brif(c, then, &[], other, &[]);
        for (block, arm) in [(then, items[1]), (other, items[2])] {
            self.b.switch_to_block(block);
            let v = self.expr(arm)?;
            if self.b.block_params(join).is_empty() {
                let ty = self.b.func.dfg.value_type(v);
                self.b.append_block_param(join, ty);
            }
            self.b.ins().jump(join, &[v.into()]);
        }
        self.b.switch_to_block(join);
        Ok(self.b.block_params(join)[0])
    }

}
