//! The machine forms of an unfolded prim body (qc/ops/prims.qc lists them), lowered one to one:
//! a form is one Cranelift instruction, a `let` a name for a value, an `if` a branch. Words are
//! `i64`, a compare's outcome is the `i8` Cranelift gives it, floats are `f64`.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{InstBuilder, InstructionData, MemFlagsData, Opcode, Type, Value, ValueDef, types};

use crate::clif::cx::{Arm, Cx, Fact, FLOAT_BELOW, Known, Kind, Learn, WORD, WORD_SHIFT, meet_known};
use crate::clif::{OFFSET_OF, SIZE_OF};
use crate::clif::R;
use crate::block::{Atom, Ref};
use crate::value::{PAYLOAD_BITS, TAG_INT, TAG_MIN, TAG_TABLE};

/// The tag of a float's neighbour in a word: `ushr x PAYLOAD_BITS`.
const TAG_SHIFT: i64 = PAYLOAD_BITS as i64;

/// Words loaded and stored by a body are aligned and live.
fn flags() -> MemFlagsData {
    MemFlagsData::trusted()
}

/// The result of `head` on two constant words: its value and type (compares give an `i8`).
fn fold_const(head: &str, a: i64, b: i64) -> Option<(i64, Type)> {
    let (ua, ub) = (a as u64, b as u64);
    let sh = (ub & 63) as u32;
    Some(match head {
        "iadd" => (a.wrapping_add(b), types::I64),
        "isub" => (a.wrapping_sub(b), types::I64),
        "imul" => (a.wrapping_mul(b), types::I64),
        "band" | "and" => (a & b, types::I64),
        "bor" | "or" => (a | b, types::I64),
        "bxor" => (a ^ b, types::I64),
        "ishl" => ((ua << sh) as i64, types::I64),
        "sshr" => (a >> sh, types::I64),
        "ushr" => ((ua >> sh) as i64, types::I64),
        "eq" => (i64::from(a == b), types::I8),
        "ne" => (i64::from(a != b), types::I8),
        "ult" => (i64::from(ua < ub), types::I8),
        "ugt" => (i64::from(ua > ub), types::I8),
        "slt" => (i64::from(a < b), types::I8),
        "sle" => (i64::from(a <= b), types::I8),
        "iadd-ovf" => (i64::from(a.checked_add(b).is_none()), types::I8),
        "isub-ovf" => (i64::from(a.checked_sub(b).is_none()), types::I8),
        _ => return None,
    })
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
        "sdiv" => |c, x, y| c.b.ins().sdiv(x, y),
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
        "fsqrt" => |c, x| c.b.ins().sqrt(x),
        // Truncation toward zero, saturating as Rust's `as` does: a body's `and` evaluates both
        // operands, so a guard before it does not keep an out-of-range float from converting.
        "ftoi" => |c, x| c.b.ins().fcvt_to_sint_sat(types::I64, x),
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
                if let (Some(_), Some(k)) = (self.region, self.constant(c)) {
                    return Ok(if k != 0 { x } else { y });
                }
                let v = self.b.ins().select(c, x, y);
                self.note_choice(v, c, x, y);
                Ok(v)
            }
            "store" | "store32" => {
                let (a, v) = (self.expr(items[1])?, self.expr(items[2])?);
                self.path.wrote = true;
                let at = self.frame_ptr(a);
                if head == "store" && let Some(Some(off)) = at && off >= 0 && off % WORD == 0 {
                    self.reg_write((off / WORD) as usize, v);
                    return Ok(v);
                }
                if at.is_some() {
                    self.flush();
                }
                // A float is stored as its own f64: its bits are the word.
                let v = match (head, self.known.unboxed.get(&v)) {
                    ("store", Some(&f)) if self.b.func.dfg.value_type(f) == types::F64 => f,
                    _ => v,
                };
                let v = if head == "store32" { self.b.ins().ireduce(types::I32, v) } else { v };
                self.b.ins().store(flags(), v, a, 0);
                if at.is_some() {
                    self.invalidate();
                    self.path.wrote_from = 0;
                }
                if self.known.slot_addr.contains_key(&a) || self.heap_offset(a) == Some(crate::heap::table::layout::ARR_LEN as i64) {
                    self.known.wrote_slot();
                } else if self.in_heap(a) {
                    self.known.wrote_heap();
                } else {
                    self.known.wrote();
                }
                Ok(v)
            }
            "fill" => {
                let (at, n, w) = (self.expr(items[1])?, self.expr(items[2])?, self.expr(items[3])?);
                let frame = self.frame_ptr(at).is_some();
                if frame {
                    self.flush();
                    self.invalidate();
                    self.path.wrote_from = 0;
                }
                self.words(n, |c, off| {
                    let to = c.b.ins().iadd(at, off);
                    c.b.ins().store(flags(), w, to, 0);
                });
                self.path.wrote = true;
                self.known.wrote();
                Ok(w)
            }
            "copy" => {
                let (to, from, n) = (self.expr(items[1])?, self.expr(items[2])?, self.expr(items[3])?);
                // Registers copied out of the frame (a return's values): their words, as held.
                if self.frame_ptr(to).is_none()
                    && let Some(Some(off)) = self.frame_ptr(from)
                    && off >= 0
                    && off % WORD == 0
                    && let Some(k) = self.constant(n)
                {
                    for i in 0..k {
                        let w = self.reg_read((off / WORD + i) as usize);
                        self.b.ins().store(flags(), w, to, (i * WORD) as i32);
                    }
                    self.path.wrote = true;
                    self.known.wrote();
                    return Ok(n);
                }
                if self.frame_ptr(to).is_some() || self.frame_ptr(from).is_some() {
                    self.flush();
                    self.invalidate();
                }
                if self.frame_ptr(to).is_some() {
                    self.path.wrote_from = 0;
                }
                self.words(n, |c, off| {
                    let (src, dst) = (c.b.ins().iadd(from, off), c.b.ins().iadd(to, off));
                    let v = c.b.ins().load(types::I64, flags(), src, 0);
                    c.b.ins().store(flags(), v, dst, 0);
                });
                self.path.wrote = true;
                self.known.wrote();
                Ok(n)
            }
            OFFSET_OF | SIZE_OF => self.konst_of(e),
            h if h.len() == 1 => self.leaf(items),
            _ => self.machine(head, &items[1..]),
        }
    }

    fn machine(&mut self, head: &str, args: &[Ref]) -> R<Value> {
        let vals = args.iter().map(|&a| self.expr(a)).collect::<R<Vec<_>>>()?;
        if self.region.is_none() {
            return self.emit(head, &vals);
        }
        // A frame word: a register's is its Variable's; one below the frame (the running closure)
        // is never a register's; anywhere else in the frame, memory is brought up to date first.
        if let ("load" | "load32", &[a]) = (head, &vals[..]) && let Some(at) = self.frame_ptr(a) {
            match at {
                Some(off) if head == "load" && off >= 0 && off % WORD == 0 => {
                    let r = (off / WORD) as usize;
                    let v = self.reg_read(r);
                    self.read_known(r, v);
                    return Ok(v);
                }
                Some(off) if off < 0 => {}
                _ => self.flush(),
            }
        }
        if let Some(v) = self.fold(head, &vals) {
            return Ok(v);
        }
        if let Some(v) = self.fold_load(head, &vals) {
            return Ok(v);
        }
        // A float stays an f64 and an int its i64 payload: their words' consumers that take the
        // representation back get it (`Known::unboxed`).
        let raw = |cx: &Self, w: Value, ty| cx.known.unboxed.get(&w).copied().filter(|&v| cx.b.func.dfg.value_type(v) == ty);
        let shift = 64 - PAYLOAD_BITS as i64;
        let lift = Some(shift);
        match (head, &vals[..]) {
            ("bits", &[f]) => return Ok(self.boxed(f)),
            ("f64", &[w]) => {
                if let Some(f) = raw(self, w, types::F64) {
                    return Ok(f);
                }
            }
            // `box-int i`: the box of the payload `as-int` gives back.
            ("bor", &[p, t]) if self.region.is_some() && self.constant(t) == Some((TAG_INT << PAYLOAD_BITS) as i64) => {
                if let Some(&i) = self.known.masked.get(&p) {
                    let i = if self.known.payloads.contains(&i) { i } else { self.payload(i) };
                    return Ok(self.boxed(i));
                }
            }
            // `as-int w` of a boxed payload: the payload.
            ("ishl", &[w, s]) if self.constant(s) == lift => {
                if let Some(i) = raw(self, w, types::I64) {
                    let t = self.b.ins().ishl_imm_s(i, shift);
                    self.known.lifted.insert(t, i);
                    return Ok(t);
                }
            }
            // The payload bits of a boxed payload: the payload's own.
            ("band", &[w, m]) if self.constant(m) == Some(crate::value::PAYLOAD_MASK as i64) => {
                if let Some(i) = raw(self, w, types::I64) {
                    let p = self.b.ins().band_imm_s(i, crate::value::PAYLOAD_MASK as i64);
                    self.known.masked.insert(p, i);
                    return Ok(p);
                }
            }
            ("sshr", &[t, s]) if self.constant(s) == lift => {
                if let Some(&i) = self.known.lifted.get(&t) {
                    return Ok(i);
                }
            }
            _ => {}
        }
        let v = self.emit(head, &vals)?;
        if let ("band", &[i, m]) = (head, &vals[..]) && self.region.is_some() && self.constant(m) == Some(crate::value::PAYLOAD_MASK as i64) {
            self.known.masked.insert(v, i);
        }
        if head == "sshr" && self.constant(vals[1]) == lift {
            self.known.payloads.insert(v);
        }
        self.note(head, &vals, v);
        self.note_ptr(head, &vals, v);
        Ok(v)
    }

    /// Records where an arithmetic result on a frame pointer points: `base` plus a constant, or
    /// somewhere in the frame (region mode). A load's or compare's result points nowhere.
    fn note_ptr(&mut self, head: &str, vals: &[Value], v: Value) {
        if matches!(head, "load" | "load32" | "frozen") || self.b.func.dfg.value_type(v) != types::I64 {
            return;
        }
        let ats: Vec<Option<Option<i64>>> = vals.iter().map(|&x| self.frame_ptr(x)).collect();
        if ats.iter().all(Option::is_none) {
            return;
        }
        let off = match (head, vals, &ats[..]) {
            ("iadd", &[_, y], &[Some(Some(a)), None]) => self.constant(y).map(|c| a + c),
            ("iadd", &[x, _], &[None, Some(Some(a))]) => self.constant(x).map(|c| a + c),
            ("isub", &[_, y], &[Some(Some(a)), None]) => self.constant(y).map(|c| a - c),
            _ => None,
        };
        self.known.ptr.insert(v, off);
    }

    /// A load the path decides (region mode, shapes on): the shape word of a table whose shape the
    /// path knows, or a word of the cell's site as its image holds it (`Cx::site_word`).
    fn fold_load(&mut self, head: &str, vals: &[Value]) -> Option<Value> {
        let [addr] = *vals else { return None };
        if !self.shapes_on() {
            return None;
        }
        if head == "load"
            && let Some(&t) = self.known.shape_addr.get(&addr)
            && let Some(&shape) = self.known.shapes.get(&t)
        {
            return Some(self.iconst(shape as i64));
        }
        let width = match head {
            "load" => 8,
            "load32" => 4,
            _ => return None,
        };
        let word = self.site_word(addr, width)?;
        Some(self.iconst(word))
    }

    /// The value of a machine form on evaluated operands, as printed.
    fn emit(&mut self, head: &str, vals: &[Value]) -> R<Value> {
        if let Some(f) = binary(head) {
            return Ok(f(self, vals[0], vals[1]));
        }
        if let Some(f) = unary(head) {
            return Ok(f(self, vals[0]));
        }
        if let Some((_, cc)) = INT_COMPARES.iter().find(|(n, _)| *n == head) {
            return Ok(self.b.ins().icmp(*cc, vals[0], vals[1]));
        }
        // The overflow flag of the signed operation: its result word is unused.
        match head {
            "iadd-ovf" => return Ok(self.b.ins().sadd_overflow(vals[0], vals[1]).1),
            "isub-ovf" => return Ok(self.b.ins().ssub_overflow(vals[0], vals[1]).1),
            _ => {}
        }
        if let Some((_, cc)) = FLOAT_COMPARES.iter().find(|(n, _)| *n == head) {
            return Ok(self.b.ins().fcmp(*cc, vals[0], vals[1]));
        }
        Err(format!("{}: unknown machine form {head}", self.op))
    }

    /// The value of `head` on `vals` when the path decides it: a fold of constants, or of a fact
    /// (a word of known kind has a known tag; a word below a bound compares to a constant past it).
    fn fold(&mut self, head: &str, vals: &[Value]) -> Option<Value> {
        if let [x, y] = *vals && let (Some(a), Some(b)) = (self.constant(x), self.constant(y)) {
            let (k, ty) = fold_const(head, a, b)?;
            return Some(self.b.ins().iconst(ty, k));
        }
        // A compare's outcome is 0 or 1: its truth is itself, and its inequality to 1 its negation.
        if let [x, c] = *vals && head == "ne" && let Some(k) = self.constant(c) && let Some(b) = self.outcome_of(x) {
            match k {
                0 => return Some(b),
                1 => return Some(self.b.ins().icmp_imm_s(IntCC::Equal, b, 0)),
                _ => {}
            }
        }
        match (head, vals) {
            // A word its object keeps for life, at an address the compile knows: read it now.
            ("frozen", &[a]) if self.region.is_some() => {
                let at = self.constant(a)?;
                // SAFETY: a frozen form names a live object's word that never changes (prims.qc).
                Some(self.iconst(unsafe { *(at as usize as *const i64) }))
            }
            ("ushr", &[x, s]) if self.constant(s) == Some(TAG_SHIFT) && let Some(Fact::Tag(t)) = self.fact(x) => Some(self.iconst(t as i64)),
            // A word of known tag is no constant of another.
            ("eq" | "ne", &[x, c]) if let Some(Fact::Tag(t)) = self.fact(x) && self.constant(c).is_some_and(|k| (k as u64) >> PAYLOAD_BITS != t) => {
                Some(self.b.ins().iconst(types::I8, i64::from(head == "ne")))
            }
            ("ushr", &[x, s]) if self.constant(s) == Some(TAG_SHIFT) && self.known.shapes.contains_key(&x) => Some(self.iconst(TAG_TABLE as i64)),
            // A table always has a shape: its shape word is never an empty way's 0.
            ("eq" | "ne", &[x, c]) if self.shapes_on() && self.constant(c) == Some(0) && self.known.shape_word.contains_key(&x) => {
                Some(self.b.ins().iconst(types::I8, i64::from(head == "ne")))
            }
            ("eq" | "ne" | "ult", &[x, c]) => {
                let k = self.constant(c)?;
                match self.fact(x)? {
                    Fact::Below(bound) if k as u64 >= bound => {
                        let outcome = i64::from(head == "ne" || head == "ult");
                        Some(self.b.ins().iconst(types::I8, outcome))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether the address `a` is a word of a heap object: a value's payload (a `band` with the
    /// payload mask) plus constant offsets. The frame is the VM's stack, no object of the heap.
    fn in_heap(&self, a: Value) -> bool {
        self.heap_offset(a).is_some()
    }

    /// The constant byte offset of the address `a` into a heap object (`in_heap`).
    fn heap_offset(&self, a: Value) -> Option<i64> {
        let dfg = &self.b.func.dfg;
        let (mut a, mut off) = (dfg.resolve_aliases(a), 0);
        loop {
            let ValueDef::Result(i, _) = dfg.value_def(a) else { return None };
            let args = dfg.inst_args(i);
            match dfg.insts[i].opcode() {
                Opcode::Iadd if let Some(c) = self.constant(args[1]) => (a, off) = (args[0], off + c),
                Opcode::Band if args.iter().any(|&x| self.constant(x) == Some(crate::value::PAYLOAD_MASK as i64)) => return Some(off),
                _ => return None,
            }
        }
    }

    /// The compare outcome (an `i8` 0 or 1) that the word `x` is: itself, or the `uextend` of one.
    fn outcome_of(&self, x: Value) -> Option<Value> {
        let dfg = &self.b.func.dfg;
        if dfg.value_type(x) == types::I8 {
            return Some(x);
        }
        match dfg.insts[dfg.value_def(x).inst()?] {
            InstructionData::Unary { opcode: Opcode::Uextend, arg } if dfg.value_type(arg) == types::I8 => Some(arg),
            _ => None,
        }
    }

    /// Records what the value `v` of `head` over `vals` proves: its bits' bounds, the tag it
    /// takes, and the guard a compare of it proves in its taken branch (region mode).
    fn note(&mut self, head: &str, vals: &[Value], v: Value) {
        if self.shapes_on() {
            self.note_shapes(head, vals, v);
        }
        // A word of a proven kind carried in its boxed form: the move into the representation its
        // kind gives (an f64, an i64 payload) or back out of it.
        let rep = match (head, vals) {
            ("f64", &[x]) => self.fact(x).and_then(Fact::kind) == Some(Kind::Float),
            ("ishl", &[x, s]) => self.constant(s) == Some(64 - PAYLOAD_BITS as i64) && self.fact(x) == Some(Fact::INT),
            _ => false,
        };
        if rep && !vals.iter().any(|v| self.known.tested.contains(v)) {
            self.count_at(v, |c| &mut c.rep);
        }
        if let ("eq" | "ne" | "ult", &[x, y]) = (head, vals) {
            let nil = crate::value::NIL_BITS as i64;
            if self.known.tags.contains_key(&x) {
                self.count_at(v, |c| &mut c.tag);
            } else if self.constant(y) == Some(nil) || self.constant(x) == Some(nil) {
                self.count_at(v, |c| &mut c.nil);
            } else if self.known.shape_word.contains_key(&x) || self.known.shape_word.contains_key(&y) {
                self.count_at(v, |c| &mut c.shape);
            }
        }
        let f: Vec<Option<Fact>> = vals.iter().map(|&x| self.fact(x)).collect();
        let consts: Vec<Option<i64>> = vals.iter().map(|&x| self.constant(x)).collect();
        let float = |o: Option<Fact>| o.and_then(Fact::kind) == Some(Kind::Float);
        let (mut fact, mut tags, mut ands, mut learn): (_, _, _, Option<Learn>) = (None, None, None, None);
        match (head, vals.len()) {
            ("ushr", 2) if consts[1] == Some(TAG_SHIFT) => {
                if let Some(Fact::Below(b)) = f[0] {
                    fact = b.checked_sub(1).map(|m| Fact::Below((m >> TAG_SHIFT) + 1));
                }
                tags = Some(self.known.ands.get(&vals[0]).cloned().unwrap_or_else(|| vec![vals[0]]));
            }
            ("band", 2) => {
                ands = Some(vec![vals[0], vals[1]]);
                fact = match (f[0], f[1]) {
                    (Some(Fact::INT), Some(Fact::INT)) => Some(Fact::INT),
                    (Some(Fact::Below(a)), Some(Fact::Below(b))) => Some(Fact::Below(a.min(b))),
                    (Some(Fact::Below(a)), _) | (_, Some(Fact::Below(a))) => Some(Fact::Below(a)),
                    _ => None,
                };
            }
            // A payload boxed with a tag (`box-int`, a pointer's box): the word of that tag.
            ("bor", 2) => {
                let tag = |k: Option<i64>| k.map(|k| k as u64).filter(|&k| k & crate::value::PAYLOAD_MASK == 0 && k >> PAYLOAD_BITS >= TAG_MIN).map(|k| Fact::Tag(k >> PAYLOAD_BITS));
                fact = tag(consts[1]).or_else(|| tag(consts[0]));
            }
            ("bits" | "f64", 1) => fact = f[0],
            ("fneg" | "ffloor" | "fsqrt", 1) if float(f[0]) => fact = Some(Fact::Below(FLOAT_BELOW)),
            ("fadd" | "fsub" | "fmul" | "fdiv", 2) if float(f[0]) && float(f[1]) => fact = Some(Fact::Below(FLOAT_BELOW)),
            ("sitof", 1) => fact = Some(Fact::Below(FLOAT_BELOW)),
            ("eq" | "ult", 2) => {
                if let (Some(bits), Some(words)) = (consts[1], self.known.tags.get(&vals[0]).cloned()) {
                    if head == "eq" && bits == TAG_INT as i64 {
                        learn = Some(Learn { words, fact: Some(Fact::INT), table: None });
                    } else if head == "eq" && (TAG_MIN as i64..TAG_INT as i64).contains(&bits) && words.len() == 1 {
                        learn = Some(Learn { words, fact: Some(Fact::Tag(bits as u64)), table: None });
                    } else if head == "ult" && bits == TAG_MIN as i64 && words.len() == 1 {
                        learn = Some(Learn { words, fact: Some(Fact::Below(FLOAT_BELOW)), table: None });
                    }
                }
            }
            _ => {}
        }
        let k = &mut self.known;
        if let Some(f) = fact {
            k.facts.insert(v, f);
        }
        if let Some(t) = tags {
            k.tags.insert(v, t);
        }
        if let Some(a) = ands {
            k.ands.insert(v, a);
        }
        if let Some(l) = learn {
            k.learn.insert(v, l);
        }
    }

    /// Records the shape structure of a machine form (region mode, shapes on): the address of a
    /// table word's shape or slots, a shape load, a slot address, and the compare that proves a
    /// table word's shape (its taken branch learns it).
    fn note_shapes(&mut self, head: &str, vals: &[Value], v: Value) {
        let shape_at = self.host.konst("crate::heap::table::layout::SHAPE");
        let slots_at = self.host.konst("crate::heap::table::layout::SLOTS");
        let arr_at = self.host.konst("crate::heap::table::layout::ARR");
        let consts: Vec<Option<i64>> = vals.iter().map(|&x| self.constant(x)).collect();
        let k = &mut self.known;
        match (head, vals) {
            ("iadd", &[x, _]) => {
                if let (Some(off), Some(t)) = (consts[1], k.ands.get(&x).map(|a| a[0])) {
                    if Some(off as u64) == shape_at {
                        k.shape_addr.insert(v, t);
                    } else if Some(off as u64) == slots_at || Some(off as u64) == arr_at {
                        k.slots_addr.insert(v, (t, Some(off as u64) == slots_at));
                    }
                }
                if let Some(&(t, fields)) = k.slots_base.get(&x) {
                    k.slot_addr.insert(v, (t, fields, consts[1]));
                }
            }
            ("load", &[addr]) => {
                if let Some(&t) = k.shape_addr.get(&addr) {
                    k.shape_word.insert(v, t);
                }
                if let Some(&base) = k.slots_addr.get(&addr) {
                    k.slots_base.insert(v, base);
                }
                // A slot of a table of known shape holds its kind (`Shape::kinds`): the shape is
                // the table's type, fixed for life.
                // An array item of a table of known shape holds the shape's items' kind (the loads
                // the Blocks make of the array part are of its items).
                if let Some(&(t, fields, off)) = k.slot_addr.get(&addr)
                    && let Some(&shape) = k.shapes.get(&t)
                {
                    let shape = shape as *const crate::heap::shape::Shape;
                    // SAFETY: shapes are permanent; a table's shape has the slot the site found.
                    let kind = unsafe {
                        match (fields, off) {
                            (true, Some(off)) => (*shape).kinds.get(off as usize / size_of::<u64>()).copied(),
                            (true, None) => None,
                            (false, _) => Some((*shape).items),
                        }
                    };
                    let fact = match kind {
                        Some(crate::heap::shape::KIND_FLOAT) => Some(Fact::Below(FLOAT_BELOW)),
                        Some(t) if t >= TAG_MIN => Some(Fact::Tag(t)),
                        _ => None,
                    };
                    if let Some(f) = fact {
                        k.facts.insert(v, f);
                    }
                    // A float slot is read as the f64 it is too, where the word is read.
                    if fact.and_then(Fact::kind) == Some(Kind::Float) {
                        let f = self.b.ins().load(types::F64, flags(), addr, 0);
                        self.known.unboxed.insert(v, f);
                    }
                }
            }
            ("eq", &[x, y]) => {
                let (word, shape) = if k.shape_word.contains_key(&x) { (x, consts[1]) } else { (y, consts[0]) };
                let (Some(&t), Some(shape)) = (k.shape_word.get(&word), shape) else { return };
                k.learn.insert(v, Learn { words: Vec::new(), fact: None, table: Some((t, shape as usize)) });
            }
            _ => {}
        }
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

    /// `(if C A B)` as a value: a branch to two blocks that join with the chosen value. A constant
    /// C (region mode) prints the arm it takes alone; the arms join with what both know of the
    /// registers.
    fn choose(&mut self, items: &[Ref]) -> R<Value> {
        let c = self.expr(items[0])?;
        if let (Some(_), Some(k)) = (self.region, self.constant(c)) {
            return self.expr(if k != 0 { items[1] } else { items[2] });
        }
        let (then, other, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().brif(c, then, &[], other, &[]);
        let snap = self.known.clone();
        let mut arms = Vec::new();
        let mut vals = Vec::new();
        let mut edges = Vec::new();
        for (block, arm) in [(then, items[1]), (other, items[2])] {
            self.b.switch_to_block(block);
            self.known = snap.clone();
            let v = self.expr(arm)?;
            vals.push(v);
            if self.b.block_params(join).is_empty() {
                let ty = self.b.func.dfg.value_type(v);
                self.b.append_block_param(join, ty);
            }
            edges.push(self.join_edge(join, Some(v)));
            arms.push(std::mem::take(&mut self.known));
            self.known = Known::default();
        }
        self.known = meet_known(&arms[0], &arms[1], snap);
        self.known.frame = self.join_frames(join, &edges);
        self.b.switch_to_block(join);
        let v = self.b.block_params(join)[0];
        // Only constant arms are recorded: a nested choice's arms are not in scope at the join.
        let addrs: Vec<Option<Arm>> = vals.iter().map(|&a| self.constant(a).map(|k| Arm::Addr(k as u64))).collect();
        if let [Some(then), Some(other)] = addrs[..] {
            self.note_choice_arms(v, c, then, other);
        }
        Ok(v)
    }

}
