//! Machine code for x86-64 from the simplified forms, in one pass over the blocks: each value's next use decides which register is given up,
//! a value is stored where it first has to be (so an unlikely call costs the likely way nothing), and a frame exists only from the first block that needs one.
//! r13 points at the machine's state, r14 holds how far a boxed float is above its bits and r15 the top of the roots.
use crate::qs::{Code, R};
use crate::kernel::layout;
use crate::qs::ir::{Conv, EQ, Func, Ins, NE, NO, Op::*, UGE, ULT, RAISE, V};

const NONE: u8 = 0xff;
const RAX: u8 = 0;
const RCX: u8 = 1;
const RDX: u8 = 2;
const RSP: u8 = 4;
const RBP: u8 = 5;
const RSI: u8 = 6;
const RDI: u8 = 7;
const STATE: u8 = 13;
const UP: u8 = 14;
const PIN: u8 = 15;
/// The state's register points this far into it, so most of its words are one byte away.
const BIAS: i64 = 128;
/// Constants the state page holds, by word: `nil`, the tag of an int and the end of the floats' bits.
const HELD: [(i64, i64); 3] = [(-6 << 48, layout("S-NIL-WORD") as i64), (-1 << 48, layout("S-INT-WORD") as i64), (-7 << 48, layout("S-FLOAT-END") as i64)];
/// Where a function finds its operands; the ones after these come in xmm0 and on.
const ARGS: [u8; 10] = [RDI, RSI, RDX, RCX, 8, 9, 10, 11, 3, 12];
const HOST_KEEPS: u32 = 1 << 3 | 1 << RBP | 1 << 12;
const INTS: u32 = 0x1fff & !(1 << RSP);
/// xmm14 and xmm15 only carry moves between blocks.
const FLOATS: u32 = 0x3fff << 16;
const HOP: u8 = 31;
const SWAP: u8 = 30;
/// The order registers are given out in.
const ORDER: [u8; 26] = [RAX, RCX, RDX, RSI, RDI, 8, 9, 10, 11, 3, RBP, 12, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29];
/// How much farther a use counts after a call that keeps no register, and in an unlikely block.
const FAR: u32 = 1000;
const NEVER: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
struct Mem { base: u8, index: u8, scale: u8, disp: i32 }
#[derive(Clone, Copy, Debug)]
enum Rm { Reg(u8), Mem(Mem), Imm(i32) }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Loc { Reg(u8), Slot(u32), Made(V) }
/// A condition of the machine; a comparison of floats for equality also asks for the parity flag.
#[derive(Clone, Copy)]
enum Cond { One(u8), Equal, Unequal }
enum End { Jump, Branch(Cond), Return, Tail(Option<u32>), TailAt(i32), Stop }
#[derive(Clone, Copy)]
struct Held { v: V, reg: u8, saved: bool }
#[derive(Clone, Copy)]
enum Part { Code(u32, u32), Jump(u8, u32), Label(u32) }
const ALWAYS: u8 = 16;

pub fn compile(f: Func, state: i64) -> R<Code> {
    let n = f.ins.len();
    let mut g = Gen { folded: vec![false; n], reg: vec![NONE; n], hint: vec![NONE; n], saved: vec![false; n], slot: vec![NO; n], head: vec![NO; n], last: vec![0; n], uses: Vec::new(), live: vec![Vec::new(); f.blocks.len()], ways: vec![Vec::new(); f.blocks.len()], in_loop: vec![None; f.order.len()], loops: (Vec::new(), Vec::new()),
        val: [NO; 32], busy: 0, clobbered: 0, allowed: INTS | FLOATS, pos: 0, off: 0, flags: false, shifted: (NO, 0), code: Code { bytes: Vec::with_capacity(4 * n), relocs: Vec::new(), runs: Vec::new() },
        slots: 0, spare: Vec::new(), dying: vec![Vec::new(); f.order.len()], entry: vec![Vec::new(); f.blocks.len()], exit: vec![Vec::new(); f.blocks.len()], need: vec![false; f.blocks.len()], here: 0, start: Vec::new(), state, f };
    g.fold();
    g.liveness();
    let mut ends = Vec::with_capacity(g.f.order.len());
    for k in 0..g.f.order.len() { let end = g.block(k)?; ends.push(end) }
    g.layout(ends)
}

struct Gen {
    f: Func, state: i64,
    /// A form that is made where it is used, as part of that instruction.
    folded: Vec<bool>,
    reg: Vec<u8>, hint: Vec<u8>, saved: Vec<bool>, slot: Vec<u32>,
    /// The uses of each value still to come in this block, as a list in `uses`, and the last block that has it.
    head: Vec<u32>, uses: Vec<(u32, u32)>, last: Vec<u32>,
    live: Vec<Vec<(V, u32)>>,
    /// The edges into each block from the blocks already done, and their arguments.
    ways: Vec<Vec<(usize, (u32, u32))>>,
    /// For the first block of a loop, whether the loop calls on its likely way.
    in_loop: Vec<Option<bool>>,
    /// The loop around each block and around each loop.
    loops: (Vec<u32>, Vec<u32>),
    val: [V; 32], busy: u32, clobbered: u32, allowed: u32, pos: u32, off: i64,
    code: Code,
    /// Whether the flags still have to be read.
    flags: bool,
    /// The value this block made last by a shift and where the code of that ends: the flags tell whether it is zero.
    shifted: (V, usize),
    /// The current block, where the code of each block starts, and the stack places: how many, the free ones, and whose are free after a block.
    here: usize, start: Vec<u32>, slots: u32, spare: Vec<u32>, dying: Vec<Vec<V>>,
    entry: Vec<Vec<Held>>, exit: Vec<Vec<Held>>, need: Vec<bool>,
}

impl Gen {
    fn i(&self, v: V) -> Ins { self.f.ins[v as usize] }
    fn konst(&self, v: V) -> Option<i64> { if v != NO && self.i(v).op == Const { Some(self.i(v).imm) } else { None } }
    fn float(&self, v: V) -> bool { self.i(v).float() }
    fn is_pin(&self, v: V) -> bool { v != NO && self.f.pins.is_some() && self.i(v).op == Pin }
    /// A value that is made again rather than kept in memory.
    fn made(&self, v: V) -> bool { matches!(self.i(v).op, Const | Sym | Func) || self.is_pin(v) }

    /// The constant X as part of the instruction of I.
    fn imm(&self, i: &Ins, x: V) -> Option<i32> {
        let k = self.konst(x)?;
        match i.op {
            Add | Sub | AddV | SubV | Or | Xor | Mul | Icmp if x == i.b => i32::try_from(k).ok(),
            And if x == i.b => i32::try_from(k).ok().or(u32::try_from(k).ok().map(|k| k as i32)),
            Shl | Shr | Sar if x == i.b => Some((k & 63) as i32),
            Store if x == i.c => if i.size == 8 { i32::try_from(k).ok() } else { Some(k as i8 as i32) },
            _ => None,
        }
    }
    /// The test `x < 2^k` (or its opposite) for a K that is no immediate.
    fn high_test(&self, i: &Ins) -> Option<u32> { let k = self.konst(i.b)? as u64; if i.op == Icmp && matches!(i.cc, ULT | UGE) && k.is_power_of_two() && k > i32::MAX as u64 && k != RAISE as u64 { Some(k.trailing_zeros()) } else { None } }
    fn by_const(&self, i: &Ins) -> Option<i64> { self.konst(i.b).filter(|&k| matches!(i.op, Div | Rem) && k.unsigned_abs() > 1 && k != i64::MIN) }

    /// Calls GO with each value the instruction of V reads from a register.
    fn reads(&self, v: V, go: &mut impl FnMut(V)) {
        let i = self.i(v);
        let mut one = |x: V| {
            if x == NO || self.konst(x) == Some(RAISE) { return }
            if self.folded[x as usize] { return self.reads(x, go) }
            go(x)
        };
        match i.op {
            Load | Store => { if !self.is_pin(i.a) { one(i.a) } one(i.b); if i.c != NO && self.imm(&i, i.c).is_none() { one(i.c) } }
            Add if self.is_pin(i.a) && self.imm(&i, i.b).is_some() => {}
            Sym | Func | Const | Param => {}
            Call | CallInd | Tail => {
                for &x in self.f.args(i.args) { if x != NO && !self.made(x) { one(x) } }
                if i.a != NO && !self.made(i.a) { one(i.a) }
            }
            _ => { one(i.a); if i.b != NO && self.imm(&i, i.b).is_none() && self.high_test(&i).is_none() && self.by_const(&i).is_none() { one(i.b) } }
        }
    }

    /// Marks the forms that become part of the one instruction that reads them: a test in its branch, a load in its operation.
    fn fold(&mut self) {
        let mut place = vec![(NO, 0u32); self.f.ins.len()];
        let (mut acts, mut at, mut writes) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..self.f.order.len() {
            let b = self.f.order[k];
            let body = std::mem::take(&mut self.f.blocks[b as usize].body);
            acts.clear();
            writes.clear();
            let (mut n, mut m) = (0u32, 0u32);
            for (j, &v) in body.iter().enumerate() {
                place[v as usize] = (b, j as u32);
                acts.push(n);
                writes.push(m);
                let i = self.i(v);
                // The machine's state and the roots are apart from every block.
                m += (i.op == Store && i.a != NO && !self.is_pin(i.a) || i.calls()) as u32;
                n += (i.op == Store || i.calls() || i.op == SetPin) as u32;
            }
            at.clear();
            at.extend(0..body.len() as u32);
            for j in (0..body.len()).rev() {
                let i = self.i(body[j]);
                let e = at[j];
                let near = |x: V| if x != NO && self.f.uses[x as usize] == 1 && place[x as usize].0 == b { Some(place[x as usize].1 as usize) } else { None };
                let quiet = |j: usize| acts[e as usize] == acts[j];
                let load = |x: V| near(x).filter(|&j| self.i(x).op == Load && self.i(x).size == 8 && quiet(j));
                let mut go = [NO; 1];
                match i.op {
                    Brif if near(i.a).is_some() && matches!(self.i(i.a).op, Icmp | Fcmp | Over) => go[0] = i.a,
                    Icmp if self.konst(i.b) == Some(0) && matches!(i.cc, EQ | NE) && near(i.a).is_some() && self.i(i.a).op == And => go[0] = i.a,
                    // A half word or a byte of a block against a constant: one compare with memory.
                    Icmp if matches!(i.cc, EQ | NE) && near(i.a).is_some_and(|j| { let l = self.i(i.a); l.op == Load && l.size < 8 && quiet(j) && self.konst(i.b).is_some_and(|k| (0..1 << (8 * l.size - 1)).contains(&k)) }) => go[0] = i.a,
                    Icmp if self.high_test(&i).is_none() => if load(i.a).is_some() && (self.imm(&i, i.b).is_some() || self.konst(i.b).is_none()) { go[0] = i.a } else if load(i.b).is_some() { go[0] = i.b },
                    And if self.folded[body[j] as usize] && load(i.a).is_some() && self.konst(i.b).is_some_and(|k| (0..1 << 31).contains(&k)) => go[0] = i.a,
                    Add | Sub | AddV | And | Or | Xor | Mul => if load(i.b).is_some() { go[0] = i.b } else if i.op != Sub && load(i.a).is_some() && self.konst(i.b).is_none() {
                        let m = &mut self.f.ins[body[j] as usize];
                        (m.a, m.b) = (i.b, i.a);
                        go[0] = i.a
                    },
                    ToF if load(i.a).is_some() => go[0] = i.a,
                    // The code of the block that is the first operand: called through that block, once the operand is in its place.
                    CallInd | Tail if i.conv == Conv::Tail && i.args.0 < i.args.1 && near(i.a).is_some_and(|k| {
                        let l = self.i(i.a);
                        l.op == Load && l.size == 8 && l.b == NO && l.a == self.f.pool[i.args.0 as usize] && !self.made(l.a) && writes[j] == writes[k]
                    }) => go[0] = i.a,
                    Store if i.size == 8 && near(i.c).is_some() && self.i(i.c).op == ToI => go[0] = i.c,
                    _ => {}
                }
                for x in go { if x != NO { self.folded[x as usize] = true; at[place[x as usize].1 as usize] = e } }
            }
            self.f.blocks[b as usize].body = body;
        }
    }

    /// What lives into each block and how far its next use is, and which register each value would like.
    fn liveness(&mut self) {
        let n = self.f.order.len();
        let (around, out) = self.f.loops();
        let calls = self.f.calling(&around, &out);
        for (h, &a) in around.iter().enumerate() { if a == h as u32 { self.in_loop[h] = Some(calls[h]) } }
        let loops = around.iter().any(|&h| h != NO);
        self.loops = (around, out);
        let mut far = vec![NEVER; self.f.ins.len()];
        let mut now: Vec<V> = Vec::new();
        for round in 0.. {
            let mut changed = false;
            for k in (0..n).rev() {
                let b = self.f.order[k] as usize;
                now.clear();
                self.live_out(b, &mut |v, d| { if far[v as usize] == NEVER { now.push(v) } far[v as usize] = far[v as usize].min(d) });
                let body = std::mem::take(&mut self.f.blocks[b].body);
                let len = self.length(&body);
                for &v in &now { far[v as usize] = far[v as usize].saturating_add(len).min(NEVER - 1) }
                let mut at = len;
                for &v in body.iter().rev() {
                    at -= self.weight(v);
                    if self.folded[v as usize] { continue }
                    far[v as usize] = NEVER;
                    self.reads(v, &mut |x| { if far[x as usize] == NEVER { now.push(x) } far[x as usize] = at });
                    self.wish(v);
                }
                self.f.blocks[b].body = body;
                for &p in &self.f.blocks[b].params { if far[p as usize] != NEVER { self.last[p as usize] = self.last[p as usize].max(far[p as usize]); far[p as usize] = NEVER } }
                let mut live = std::mem::take(&mut self.live[b]);
                let old = live.len();
                live.clear();
                for &v in &now { let d = std::mem::replace(&mut far[v as usize], NEVER); if d != NEVER { live.push((v, d)) } }
                changed |= live.len() != old;
                self.live[b] = live;
            }
            if !loops || !changed && round > 0 { break }
        }
        // From here on `last` is a block: a value's memory is free after it.
        self.last.fill(0);
        for k in 0..n {
            let b = self.f.order[k] as usize;
            for &(v, _) in &self.live[b] { self.last[v as usize] = k as u32 }
            for &v in self.f.blocks[b].params.iter().chain(&self.f.blocks[b].body) { self.last[v as usize] = k as u32 }
        }
    }

    fn weight(&self, v: V) -> u32 { let i = self.i(v); if i.calls() && i.conv != Conv::Keep { FAR } else { 1 } }
    fn length(&self, body: &[V]) -> u32 { body.iter().map(|&v| self.weight(v)).sum() }

    /// Each value that lives out of block B, with the distance from its end to the next use.
    fn live_out(&self, b: usize, go: &mut impl FnMut(V, u32)) {
        for e in &self.f.blocks[b].succ {
            let to = &self.f.blocks[e.to as usize];
            let more = if to.cold && !self.f.blocks[b].cold { FAR } else { 0 };
            for &(v, d) in &self.live[e.to as usize] { go(v, d + more) }
            for (&p, &x) in to.params.iter().zip(self.f.args(e.args)) { if self.f.uses[p as usize] > 0 && !self.made(x) { go(x, more) } }
        }
    }

    /// Notes the registers the operands of V would best be in.
    fn wish(&mut self, v: V) {
        let i = self.i(v);
        match i.op {
            Call | CallInd | Tail => for k in 0..(i.args.1 - i.args.0).min(ARGS.len() as u32) { let x = self.f.pool[(i.args.0 + k) as usize]; if x != NO { self.hint[x as usize] = ARGS[k as usize] } },
            Ret if i.a != NO && !self.float(i.a) => self.hint[i.a as usize] = RAX,
            Add | Sub | AddV | SubV | Mul | And | Or | Xor | Shl | Shr | Sar | Neg if self.hint[v as usize] != NONE => self.hint[i.a as usize] = self.hint[v as usize],
            _ => {}
        }
        if matches!(i.op, Shl | Shr | Sar) && self.konst(i.b).is_none() { self.hint[i.b as usize] = RCX }
    }

    fn next(&self, v: V) -> u32 { let h = self.head[v as usize]; if h == NO { NEVER } else { self.uses[h as usize].0 } }

    fn put(&mut self, v: V, r: u8) { self.reg[v as usize] = r; self.val[r as usize] = v; self.clobbered |= 1 << r }
    fn drop_reg(&mut self, r: u8) { let v = self.val[r as usize]; if v != NO { self.reg[v as usize] = NONE; self.val[r as usize] = NO } }

    fn slot_of(&mut self, v: V) -> u32 {
        if self.slot[v as usize] == NO {
            self.slot[v as usize] = self.spare.pop().unwrap_or_else(|| { self.slots += 1; self.slots - 1 });
            self.dying[self.last[v as usize] as usize].push(v);
        }
        self.slot[v as usize]
    }
    fn held_at(k: i64) -> Option<Mem> { HELD.iter().find(|h| h.0 == k).map(|h| Mem { base: STATE, index: NONE, scale: 0, disp: 8 * h.1 as i32 - BIAS as i32 }) }
    fn slot_mem(&self, s: u32) -> Mem { Mem { base: RSP, index: NONE, scale: 0, disp: 8 * s as i32 } }

    /// Stores V if memory does not have it yet.
    fn save(&mut self, v: V) {
        if self.saved[v as usize] || self.made(v) { return }
        let (s, r) = (self.slot_of(v), self.reg[v as usize]);
        self.saved[v as usize] = true;
        self.need[self.here] = true;
        self.mov(Loc::Slot(s), Loc::Reg(r));
    }

    fn evict(&mut self, r: u8) { let v = self.val[r as usize]; if self.next(v) != NEVER { self.save(v) } self.drop_reg(r) }

    /// A free register for a value that would like to be in WISH; the one whose value is used last is given up if there is none.
    fn grab(&mut self, float: bool, wish: u8) -> u8 {
        let class = self.allowed & if float { FLOATS } else { INTS } & !self.busy;
        let mut best = (NONE, 0);
        if wish != NONE && class >> wish & 1 == 1 && self.val[wish as usize] == NO { best.0 = wish } else {
            for r in ORDER {
                if class >> r & 1 == 0 { continue }
                let v = self.val[r as usize];
                if v == NO { best.0 = r; break }
                // What can be had again without a store is given up a little sooner.
                let d = self.next(v).saturating_mul(2).saturating_add((self.saved[v as usize] || self.made(v)) as u32 * 8);
                if d >= best.1 { best = (r, d) }
            }
            if self.val[best.0 as usize] != NO { self.evict(best.0) }
        }
        self.busy |= 1 << best.0;
        self.clobbered |= 1 << best.0;
        best.0
    }

    /// Empties register R and holds it for this instruction.
    fn take(&mut self, r: u8) {
        self.busy |= 1 << r;
        self.clobbered |= 1 << r;
        let v = self.val[r as usize];
        if v == NO { return }
        let class = self.allowed & INTS & !self.busy;
        if self.next(v) != NEVER && let Some(to) = ORDER.into_iter().find(|&t| class >> t & 1 == 1 && self.val[t as usize] == NO) {
            self.mov(Loc::Reg(to), Loc::Reg(r));
            self.drop_reg(r);
            self.put(v, to);
        } else { self.evict(r) }
    }

    /// The register that holds V, which it is loaded into if need be.
    fn get(&mut self, v: V) -> u8 {
        if self.konst(v) == Some(RAISE) { return UP }
        let mut r = self.reg[v as usize];
        if r == NONE {
            r = self.grab(self.float(v), self.hint[v as usize]);
            let from = self.home(v);
            self.mov(Loc::Reg(r), from);
            self.put(v, r);
        }
        self.busy |= 1 << r;
        r
    }

    /// Where V can be read from now.
    fn home(&mut self, v: V) -> Loc {
        let r = self.reg[v as usize];
        if r != NONE { Loc::Reg(r) } else if self.made(v) { Loc::Made(v) } else { assert!(self.saved[v as usize], "qs: v{v} is nowhere"); Loc::Slot(self.slot_of(v)) }
    }

    /// The second operand of I: a constant, a place in memory, or a register.
    fn second(&mut self, i: &Ins, x: V) -> Rm {
        if let Some(k) = self.imm(i, x) { return Rm::Imm(k) }
        if let Some(m) = self.konst(x).and_then(Self::held_at) { return Rm::Mem(m) }
        if self.folded[x as usize] && self.i(x).op == Load { let l = self.i(x); return Rm::Mem(self.address(&l)) }
        if self.reg[x as usize] == NONE && !self.made(x) && self.saved[x as usize] {
            let h = self.head[x as usize];
            let after = self.uses[h as usize].1;
            if after == NO || self.uses[after as usize].0 > self.pos + 40 { let s = self.slot_of(x); return Rm::Mem(self.slot_mem(s)) }
        }
        Rm::Reg(self.get(x))
    }

    fn address(&mut self, i: &Ins) -> Mem {
        let (base, disp) = if i.a == NO { (STATE, i.imm - BIAS) } else if self.is_pin(i.a) { (PIN, i.imm - self.off) } else { (self.get(i.a), i.imm) };
        let index = if i.b == NO { NONE } else { self.get(i.b) };
        Mem { base, index, scale: i.cc & 3, disp: disp as i32 }
    }

    /// The uses by V are over; a register whose value has no other is free, though not for this instruction's own operands.
    fn done(&mut self, v: V) {
        let mut xs = [NO; crate::qs::ir::NEAR + 2];
        let mut n = 0;
        self.reads(v, &mut |x| { xs[n] = x; n += 1 });
        for &x in &xs[..n] {
            let h = self.head[x as usize];
            if h != NO { self.head[x as usize] = self.uses[h as usize].1 }
            if self.head[x as usize] == NO && self.reg[x as usize] != NONE { self.drop_reg(self.reg[x as usize]) }
        }
    }

    /// The register for what V gives; with A free, that one, so that the instruction works in place.
    fn give(&mut self, v: V, a: u8) -> u8 {
        let float = self.float(v);
        let r = if a != NONE && a != UP && self.val[a as usize] == NO && (a >= 16) == float { a } else { self.grab(float, self.hint[v as usize]) };
        self.busy |= 1 << r;
        self.put(v, r);
        self.saved[v as usize] = false;
        r
    }

    /// Decides where the values that live into block B are, and sets them there.
    fn enter(&mut self, k: usize) {
        let b = self.f.order[k] as usize;
        self.val = [NO; 32];
        let params = self.f.blocks[b].params.clone();
        if k == 0 {
            for (j, &p) in params.iter().enumerate() { if self.next(p) != NEVER { self.saved[p as usize] = false; self.put(p, if j < ARGS.len() { ARGS[j] } else { 16 + (j - ARGS.len()) as u8 }) } }
            for (j, &p) in params.iter().enumerate().skip(ARGS.len()) {
                if self.next(p) == NEVER { continue }
                self.busy = 0;
                let r = self.grab(false, self.hint[p as usize]);
                self.mov(Loc::Reg(r), Loc::Reg(16 + (j - ARGS.len()) as u8));
                self.drop_reg(self.reg[p as usize]);
                self.put(p, r);
            }
            return
        }
        let ways = std::mem::take(&mut self.ways[b]);
        let cold = self.f.blocks[b].cold;
        let hot: Vec<usize> = ways.iter().map(|w| w.0).filter(|&q| cold || !self.f.blocks[q].cold).collect();
        let (from, args) = ways.iter().rev().copied().find(|w| hot.is_empty() || hot.contains(&w.0)).unwrap_or(ways[0]);
        let head = self.in_loop[k];
        let live = std::mem::take(&mut self.live[b]);
        let of = |g: &Gen, q: usize, v: V| g.exit[q].iter().copied().find(|h| h.v == v);
        for &(v, _) in &live { self.reg[v as usize] = NONE; self.saved[v as usize] = true }
        for h in self.exit[from].clone() {
            let Some(&(v, far)) = live.iter().find(|l| l.0 == h.v) else { continue };
            if self.made(v) { if head != Some(true) && ways.iter().all(|w| of(self, w.0, v).is_some()) { self.put(v, h.reg) } continue }
            let have = hot.iter().filter(|&&q| of(self, q, v).is_some()).count();
            if 2 * have < hot.len() || far >= FAR && (head == Some(true) || have < hot.len()) { continue }
            self.put(v, h.reg);
            self.saved[v as usize] = head == Some(true) || ways.iter().all(|w| of(self, w.0, v).is_none_or(|h| h.saved));
        }
        // A loop that does not call finds what it reads in registers, while there are some.
        if head == Some(false) {
            let mut wanted: Vec<(u32, V)> = live.iter().filter(|l| l.1 < FAR && self.reg[l.0 as usize] == NONE && !self.made(l.0)).map(|l| (l.1, l.0)).collect();
            wanted.sort_unstable();
            for (_, v) in wanted {
                let class = self.allowed & if self.float(v) { FLOATS } else { INTS };
                let free: Vec<u8> = ORDER.into_iter().filter(|&r| class >> r & 1 == 1 && self.val[r as usize] == NO).collect();
                if free.len() < 3 + params.len() { break }
                self.put(v, free[free.len() - 1]);
            }
        }
        for (j, &p) in params.iter().enumerate() {
            if self.next(p) == NEVER { continue }
            let x = self.f.pool[args.0 as usize + j];
            let class = self.allowed & if self.float(p) { FLOATS } else { INTS };
            let free = |g: &Gen, r: u8| r != NONE && class >> r & 1 == 1 && g.val[r as usize] == NO;
            let at = of(self, from, x).map_or(NONE, |h| h.reg);
            let wish = self.hint[p as usize];
            let r = if self.next(p) < FAR && free(self, wish) { wish } else if free(self, at) { at } else { ORDER.into_iter().find(|&r| free(self, r)).unwrap_or(NONE) };
            self.saved[p as usize] = r == NONE;
            if r == NONE { self.reg[p as usize] = NONE } else { self.put(p, r) }
        }
        for v in live.iter().map(|l| l.0).chain(params.iter().copied()) {
            if self.made(v) || self.next(v) == NEVER || !self.saved[v as usize] { continue }
            self.slot_of(v);
            self.need[b] = true;
        }
        self.live[b] = live;
        self.entry[b] = self.held();
    }

    fn held(&self) -> Vec<Held> { (0..32).filter(|&r| self.val[r as usize] != NO).map(|reg| { let v = self.val[reg as usize]; Held { v, reg, saved: self.saved[v as usize] } }).collect() }

    fn block(&mut self, k: usize) -> R<End> {
        let b = self.f.order[k] as usize;
        let body = std::mem::take(&mut self.f.blocks[b].body);
        self.uses.clear();
        // The uses of this block and the first ones after it, last first.
        let len = self.length(&body);
        let (mut reads, mut heads) = (std::mem::take(&mut self.uses), std::mem::take(&mut self.head));
        self.live_out(b, &mut |v, d| match heads[v as usize] { NO => { reads.push((len + d, NO)); heads[v as usize] = reads.len() as u32 - 1 }, h => reads[h as usize].0 = reads[h as usize].0.min(len + d) });
        for e in self.f.blocks[b].succ.clone() {
            for h in &self.entry[e.to as usize] {
                let at = self.f.blocks[e.to as usize].params.iter().position(|&p| p == h.v);
                let v = at.map_or(h.v, |j| self.f.pool[e.args.0 as usize + j]);
                self.hint[v as usize] = h.reg
            }
            if self.entry[e.to as usize].is_empty() { for (j, &p) in self.f.blocks[e.to as usize].params.iter().enumerate() { let v = self.f.pool[e.args.0 as usize + j]; if self.hint[p as usize] != NONE { self.hint[v as usize] = self.hint[p as usize] } } }
        }
        let mut at = len;
        for &v in body.iter().rev() {
            at -= self.weight(v);
            if self.folded[v as usize] { continue }
            self.reads(v, &mut |x| { reads.push((at, heads[x as usize])); heads[x as usize] = reads.len() as u32 - 1 });
            self.wish(v);
        }
        (self.uses, self.head) = (reads, heads);
        self.code.runs.push((self.code.bytes.len() as u32, 0));
        self.start.push(self.code.bytes.len() as u32);
        self.shifted = (NO, 0);
        self.here = b;
        self.off = self.f.pins.as_ref().map_or(0, |p| p[b]);
        self.busy = 0;
        self.enter(k);
        let mut end = End::Stop;
        self.pos = 0;
        for &v in &body {
            if !self.folded[v as usize] {
                self.busy = 0;
                let loc = self.i(v).loc;
                self.code.runs.push((self.code.bytes.len() as u32, loc));
                if let Some(e) = self.form(v, b)? { end = e }
            }
            self.pos += self.weight(v);
        }
        self.exit[b] = self.held();
        // The lists end here: what is left of them are the uses after the block.
        for h in &self.exit[b] { self.head[h.v as usize] = NO; self.reg[h.v as usize] = NONE }
        let mut out = Vec::new();
        self.live_out(b, &mut |v, _| out.push(v));
        for v in out { self.head[v as usize] = NO }
        for v in std::mem::take(&mut self.dying[k]) { self.spare.push(self.slot[v as usize]) }
        for e in &self.f.blocks[b].succ { self.ways[e.to as usize].push((b, e.args)) }
        self.f.blocks[b].body = body;
        Ok(end)
    }
}

/// The instructions.
impl Gen {
    fn byte(&mut self, b: u8) { self.code.bytes.push(b) }
    fn word(&mut self, k: i32) { self.code.bytes.extend(k.to_le_bytes()) }

    /// One instruction: PRE is its prefix byte or 0, REG the register or the number that goes with the opcode. NARROW marks a byte register that needs a prefix to be named.
    fn enc(&mut self, pre: u8, wide: bool, op: &[u8], reg: u8, rm: Rm, narrow: bool) {
        if pre != 0 { self.byte(pre) }
        let (reg, x, b) = (reg & 15, match rm { Rm::Mem(m) if m.index != NONE => m.index >> 3, _ => 0 }, match rm { Rm::Reg(r) => r & 15, Rm::Mem(m) => m.base, Rm::Imm(_) => 0 });
        let rex = 0x40 | (wide as u8) << 3 | (reg >> 3) << 2 | x << 1 | b >> 3;
        if rex != 0x40 || narrow { self.byte(rex) }
        self.code.bytes.extend(op);
        let m = match rm { Rm::Mem(m) => m, _ => return self.byte(0xc0 | (reg & 7) << 3 | b & 7) };
        let form = if m.disp == 0 && b & 7 != RBP { 0 } else if i8::try_from(m.disp).is_ok() { 1 } else { 2 };
        let sib = m.index != NONE || b & 7 == RSP;
        self.byte(form << 6 | (reg & 7) << 3 | if sib { RSP } else { b & 7 });
        if sib { self.byte(m.scale << 6 | if m.index == NONE { RSP } else { m.index & 7 } << 3 | b & 7) }
        match form { 0 => {} 1 => self.byte(m.disp as u8), _ => self.word(m.disp) }
    }
    /// An operation of the first eight (add or adc sbb and sub xor cmp), 64 bits wide or 32.
    fn alu(&mut self, n: u8, wide: bool, d: Rm, s: Rm) {
        match (d, s) {
            (_, Rm::Imm(k)) => if let Ok(k) = i8::try_from(k) { self.enc(0, wide, &[0x83], n, d, false); self.byte(k as u8) } else { self.enc(0, wide, &[0x81], n, d, false); self.word(k) },
            (Rm::Reg(d), s) => self.enc(0, wide, &[n << 3 | 3], d, s, false),
            (d, Rm::Reg(s)) => self.enc(0, wide, &[n << 3 | 1], s, d, false),
            _ => unreachable!("qs: two places in memory"),
        }
    }
    fn lea(&mut self, d: u8, m: Mem) { if m.index == NONE && m.disp == 0 { self.mov(Loc::Reg(d), Loc::Reg(m.base)) } else { self.enc(0, true, &[0x8d], d, Rm::Mem(m), false) } }
    fn shift(&mut self, n: u8, r: u8, k: u8) { if k == 1 { self.enc(0, true, &[0xd1], n, Rm::Reg(r), false) } else { self.enc(0, true, &[0xc1], n, Rm::Reg(r), false); self.byte(k) } }

    fn mov(&mut self, d: Loc, s: Loc) {
        if d == s { return }
        match (d, s) {
            (Loc::Reg(d), Loc::Reg(s)) => match (d >= 16, s >= 16) {
                (false, false) => self.enc(0, true, &[0x8b], d, Rm::Reg(s), false),
                (true, true) => self.enc(0, false, &[0x0f, 0x28], d, Rm::Reg(s), false),
                (true, false) => self.enc(0x66, true, &[0x0f, 0x6e], d, Rm::Reg(s), false),
                (false, true) => self.enc(0x66, true, &[0x0f, 0x7e], s, Rm::Reg(d), false),
            },
            (Loc::Reg(d), Loc::Slot(s)) => { let m = Rm::Mem(self.slot_mem(s)); if d >= 16 { self.enc(0xf2, false, &[0x0f, 0x10], d, m, false) } else { self.enc(0, true, &[0x8b], d, m, false) } }
            (Loc::Slot(d), Loc::Reg(s)) => { let m = Rm::Mem(self.slot_mem(d)); if s >= 16 { self.enc(0xf2, false, &[0x0f, 0x11], s, m, false) } else { self.enc(0, true, &[0x89], s, m, false) } }
            (Loc::Slot(_), Loc::Slot(_)) => { self.mov(Loc::Reg(HOP), s); self.mov(d, Loc::Reg(HOP)) }
            (Loc::Reg(r), Loc::Made(v)) if r < 16 => self.make(r, v),
            (Loc::Slot(at), Loc::Made(v)) => match self.konst(v) {
                Some(RAISE) => self.mov(d, Loc::Reg(UP)),
                Some(k) if i32::try_from(k).is_ok() => { let m = Rm::Mem(self.slot_mem(at)); self.enc(0, true, &[0xc7], 0, m, false); self.word(k as i32) }
                _ => self.by_rax(d, v),
            },
            (_, Loc::Made(v)) => self.by_rax(d, v),
            (Loc::Made(_), _) => unreachable!("qs: a move into a constant"),
        }
    }
    fn by_rax(&mut self, d: Loc, v: V) { self.mov(Loc::Reg(HOP), Loc::Reg(RAX)); self.make(RAX, v); self.mov(d, Loc::Reg(RAX)); self.mov(Loc::Reg(RAX), Loc::Reg(HOP)) }

    /// Makes the constant, address or place of the roots V in register D.
    fn make(&mut self, d: u8, v: V) {
        let i = self.i(v);
        match i.op {
            Sym => { self.big(d, 0); let at = self.code.bytes.len() as u32 - 8; self.code.relocs.push((at, true, i.b, i.imm)) }
            Func => { self.byte(0x48 | (d >> 3) << 2); self.byte(0x8d); self.byte((d & 7) << 3 | 5); self.near(i.imm as u32) }
            Pin => self.lea(d, Mem { base: PIN, index: NONE, scale: 0, disp: -self.off as i32 }),
            _ => self.int(d, i.imm),
        }
    }
    fn big(&mut self, d: u8, k: i64) { self.byte(0x48 | d >> 3); self.byte(0xb8 | d & 7); self.code.bytes.extend(k.to_le_bytes()) }
    fn int(&mut self, d: u8, k: i64) {
        if k == 0 && !self.flags { self.enc(0, false, &[0x33], d, Rm::Reg(d), false) }
        else if let Some(m) = Self::held_at(k) { self.enc(0, true, &[0x8b], d, Rm::Mem(m), false) }
        else if k == RAISE { self.mov(Loc::Reg(d), Loc::Reg(UP)) }
        else if u32::try_from(k).is_ok() { if d >= 8 { self.byte(0x41) } self.byte(0xb8 | d & 7); self.word(k as i32) }
        else if i32::try_from(k).is_ok() { self.enc(0, true, &[0xc7], 0, Rm::Reg(d), false); self.word(k as i32) }
        else if let Ok(disp) = i32::try_from(k.wrapping_sub(self.state).wrapping_sub(BIAS)) { self.lea(d, Mem { base: STATE, index: NONE, scale: 0, disp }) }
        else { self.big(d, k) }
    }
    /// The last four bytes of an instruction, the distance to the function NAME.
    fn near(&mut self, name: u32) { self.code.relocs.push((self.code.bytes.len() as u32, false, name, -4)); self.word(0) }

    /// Makes all MOVES as if at once.
    fn moves(&mut self, mut moves: Vec<(Loc, Loc)>) {
        moves.retain(|m| m.0 != m.1);
        let made: Vec<(Loc, Loc)> = moves.iter().copied().filter(|m| matches!(m.1, Loc::Made(_))).collect();
        moves.retain(|m| !matches!(m.1, Loc::Made(_)));
        while !moves.is_empty() {
            if let Some(k) = (0..moves.len()).find(|&k| moves.iter().enumerate().all(|(j, m)| j == k || m.1 != moves[k].0)) { let (d, s) = moves.swap_remove(k); self.mov(d, s); continue }
            let (d, s) = moves[0];
            match (d, s) {
                (Loc::Reg(x), Loc::Reg(y)) if x < 16 && y < 16 => {
                    self.enc(0, true, &[0x87], x, Rm::Reg(y), false);
                    moves.swap_remove(0);
                    for m in &mut moves { m.1 = if m.1 == d { s } else if m.1 == s { d } else { m.1 } }
                }
                _ => { self.mov(Loc::Reg(SWAP), d); for m in &mut moves { if m.1 == d { m.1 = Loc::Reg(SWAP) } } }
            }
            moves.retain(|m| m.0 != m.1);
        }
        for (d, s) in made { self.mov(d, s) }
    }

    /// Emits the form V of block B; a last form gives how the block ends.
    fn form(&mut self, v: V, b: usize) -> R<Option<End>> {
        let i = self.i(v);
        match i.op {
            Add if self.is_pin(i.a) && let Some(k) = self.imm(&i, i.b) => { let d = self.give(v, NONE); self.lea(d, Mem { base: PIN, index: NONE, scale: 0, disp: (k as i64 - self.off) as i32 }) }
            Add | Sub | And | Or | Xor | Mul | AddV | SubV => { self.two(v, i); self.flags = matches!(i.op, AddV | SubV) }
            Shl | Shr | Sar => {
                let n = match i.op { Shl => 4, Shr => 5, _ => 7 };
                if let Some(k) = self.imm(&i, i.b) {
                    let a = self.get(i.a);
                    self.done(v);
                    let d = self.give(v, a);
                    if n == 4 && k == 1 { if d == a { self.alu(0, true, Rm::Reg(d), Rm::Reg(d)) } else { self.lea(d, Mem { base: a, index: a, scale: 0, disp: 0 }) } } else { self.mov(Loc::Reg(d), Loc::Reg(a)); self.shift(n, d, k as u8); if k & 63 != 0 { self.shifted = (v, self.code.bytes.len()) } }
                } else {
                    self.take(RCX);
                    let a = self.get(i.a);
                    let by = self.home(i.b);
                    self.mov(Loc::Reg(RCX), by);
                    self.done(v);
                    let d = self.give(v, a);
                    self.mov(Loc::Reg(d), Loc::Reg(a));
                    self.enc(0, true, &[0xd3], n, Rm::Reg(d), false)
                }
            }
            Neg => { let a = self.get(i.a); self.done(v); let d = self.give(v, a); self.mov(Loc::Reg(d), Loc::Reg(a)); self.enc(0, true, &[0xf7], 3, Rm::Reg(d), false) }
            Div | Rem => self.divide(v, i),
            FAdd | FSub | FMul | FDiv => {
                // The operand that is not read again gives its register to the result.
                let ends = |g: &Gen, x: V| { let h = g.head[x as usize]; g.reg[x as usize] != NONE && (h == NO || g.uses[h as usize].1 == NO) };
                let i = if matches!(i.op, FAdd | FMul) && ends(self, i.b) && !ends(self, i.a) { Ins { a: i.b, b: i.a, ..i } } else { i };
                let y = self.second(&i, i.b);
                let x = self.get(i.a);
                self.done(v);
                let op = match i.op { FAdd => 0x58, FMul => 0x59, FSub => 0x5c, _ => 0x5e };
                let d = self.give(v, x);
                self.mov(Loc::Reg(d), Loc::Reg(x));
                self.enc(0xf2, false, &[0x0f, op], d, y, false)
            }
            Icmp | Fcmp => {
                if i.op == Fcmp && matches!(i.cc, EQ | NE) {
                    let y = self.get(i.b);
                    let x = self.get(i.a);
                    self.done(v);
                    self.mov(Loc::Reg(HOP), Loc::Reg(x));
                    self.enc(0xf2, false, &[0x0f, 0xc2], HOP, Rm::Reg(y), false);
                    self.byte(if i.cc == EQ { 0 } else { 4 });
                    let d = self.give(v, NONE);
                    self.mov(Loc::Reg(d), Loc::Reg(HOP));
                    self.alu(4, false, Rm::Reg(d), Rm::Imm(1))
                } else {
                    let Cond::One(cc) = self.test(v, v) else { return Err("qs: a test".into()) };
                    self.busy = 0;
                    let d = self.give(v, NONE);
                    self.enc(0, false, &[0x0f, 0x90 | cc], 0, Rm::Reg(d), d >= 4);
                    self.enc(0, false, &[0x0f, 0xb6], d, Rm::Reg(d), d >= 4)
                }
            }
            ToF => {
                if self.konst(i.a) == Some(0) { let d = self.give(v, NONE); self.done(v); self.enc(0, false, &[0x0f, 0x57], d, Rm::Reg(d), false); return Ok(None) }
                let from = if self.folded[i.a as usize] { let l = self.i(i.a); let m = self.address(&l); Rm::Mem(m) } else if self.made(i.a) { Rm::Reg(self.get(i.a)) } else { match self.home(i.a) { Loc::Slot(s) => Rm::Mem(self.slot_mem(s)), _ => Rm::Reg(self.get(i.a)) } };
                self.done(v);
                let d = self.give(v, NONE);
                if let Rm::Reg(r) = from { self.mov(Loc::Reg(d), Loc::Reg(r)) } else { self.enc(0xf2, false, &[0x0f, 0x10], d, from, false) }
            }
            ToI => { let x = self.get(i.a); self.done(v); let d = self.give(v, NONE); self.mov(Loc::Reg(d), Loc::Reg(x)) }
            IntF => { let x = self.get(i.a); self.done(v); let d = self.give(v, NONE); self.enc(0, false, &[0x0f, 0x57], d, Rm::Reg(d), false); self.enc(0xf2, true, &[0x0f, 0x2a], d, Rm::Reg(x), false) }
            FInt => {
                let x = self.get(i.a);
                self.done(v);
                let d = self.give(v, NONE);
                self.enc(0xf2, true, &[0x0f, 0x2c], d, Rm::Reg(x), false);
                // Only the least int overflows in `d - 1`; it stands for every float that does not fit: 0 for NaN, and the greatest int for one above 0.
                self.alu(7, true, Rm::Reg(d), Rm::Imm(1));
                let done = self.hop(1);
                self.enc(0, false, &[0x0f, 0x57], HOP, Rm::Reg(HOP), false);
                self.enc(0x66, false, &[0x0f, 0x2e], HOP, Rm::Reg(x), false);
                let nan = self.hop(10);
                let low = self.hop(7);
                self.alu(5, true, Rm::Reg(d), Rm::Imm(1));
                let high = self.hop(ALWAYS);
                self.land(nan);
                self.int(d, 0);
                for at in [done, low, high] { self.land(at) }
            }
            Demote | Promote => { let x = self.get(i.a); self.done(v); let d = self.give(v, x); self.enc(if i.op == Demote { 0xf2 } else { 0xf3 }, false, &[0x0f, 0x5a], d, Rm::Reg(x), false) }
            Floor => { let x = self.get(i.a); self.done(v); let d = self.give(v, x); self.enc(0x66, false, &[0x0f, 0x3a, 0x0b], d, Rm::Reg(x), false); self.byte(9) }
            Sqrt => { let x = self.get(i.a); self.done(v); let d = self.give(v, x); self.enc(0xf2, false, &[0x0f, 0x51], d, Rm::Reg(x), false) }
            Load => {
                let m = Rm::Mem(self.address(&i));
                self.done(v);
                self.busy = 0;
                let d = self.give(v, NONE);
                match i.size { 1 => self.enc(0, false, &[0x0f, 0xb6], d, m, false), n => self.enc(0, n == 8, &[0x8b], d, m, false) }
            }
            Store => {
                let c = if let Some(k) = self.imm(&i, i.c) { Rm::Imm(k) } else if self.folded[i.c as usize] { Rm::Reg(self.get(self.i(i.c).a)) } else { Rm::Reg(self.get(i.c)) };
                let m = Rm::Mem(self.address(&i));
                self.done(v);
                match (c, i.size) {
                    (Rm::Imm(k), 1) => { self.enc(0, false, &[0xc6], 0, m, false); self.byte(k as u8) }
                    (Rm::Imm(k), n) => { self.enc(0, n == 8, &[0xc7], 0, m, false); self.word(k) }
                    (Rm::Reg(r), 1) => self.enc(0, false, &[0x88], r, m, r >= 4),
                    (Rm::Reg(r), _) if r >= 16 => self.enc(0xf2, false, &[0x0f, 0x11], r, m, false),
                    (Rm::Reg(r), n) => self.enc(0, n == 8, &[0x89], r, m, false),
                    _ => return Err("qs: a store".into()),
                }
            }
            Pin => { let d = self.give(v, NONE); self.mov(Loc::Reg(d), Loc::Reg(PIN)) }
            SetPin if i.a == NO => { self.lea(PIN, Mem { base: PIN, index: NONE, scale: 0, disp: (i.imm - self.off) as i32 }); self.off = i.imm }
            SetPin => { let a = self.get(i.a); self.done(v); self.mov(Loc::Reg(PIN), Loc::Reg(a)) }
            Call | CallInd => self.call(v, i, b),
            Tail if self.f.conv != Conv::Tail => { self.call(v, i, b); return Ok(Some(End::Return)) }
            Tail => {
                let to = if self.i(i.a).op == Func { Some(self.i(i.a).imm as u32) } else { None };
                let mut moves = self.operands(&i);
                let through = to.is_none() && self.folded[i.a as usize];
                if to.is_none() && !through { let a = self.home(i.a); moves.push((Loc::Reg(RAX), a)) }
                self.done(v);
                self.moves(moves);
                return Ok(Some(if through { End::TailAt(self.i(i.a).imm as i32) } else { End::Tail(to) }))
            }
            Ret => {
                if i.a != NO { let a = self.home(i.a); self.mov(Loc::Reg(RAX), a) }
                self.done(v);
                return Ok(Some(End::Return))
            }
            Jump => return Ok(Some(End::Jump)),
            Brif => {
                self.flags = false;
                if self.i(i.a).op == Over { self.done(v); return Ok(Some(End::Branch(Cond::One(self.i(i.a).cc)))) }
                if self.folded[i.a as usize] { return Ok(Some(End::Branch(self.test(i.a, v)))) }
                let a = self.get(i.a);
                self.done(v);
                self.enc(0, false, &[0x85], a, Rm::Reg(a), false);
                return Ok(Some(End::Branch(Cond::One(NE))))
            }
            Trap => { self.byte(0x0f); self.byte(0x0b); return Ok(Some(End::Stop)) }
            Param | Const | Sym | Func | Same | Over => return Err(format!("qs: {:?} in a block", i.op)),
        }
        // A result nobody reads.
        if self.reg[v as usize] != NONE && self.next(v) == NEVER { self.drop_reg(self.reg[v as usize]) }
        Ok(None)
    }

    /// A short jump on CC whose target is given to `land`.
    fn hop(&mut self, cc: u8) -> usize { self.byte(if cc == ALWAYS { 0xeb } else { 0x70 | cc }); self.byte(0); self.code.bytes.len() }
    fn land(&mut self, at: usize) { self.code.bytes[at - 1] = (self.code.bytes.len() - at) as u8 }

    /// An operation whose result takes the place of its first operand.
    fn two(&mut self, v: V, i: Ins) {
        if i.op == And && let Some(k) = self.konst(i.b) && (0..=u32::MAX as i64).contains(&k) {
            let a = self.get(i.a);
            self.done(v);
            let d = self.give(v, a);
            match k {
                0xff => self.enc(0, false, &[0x0f, 0xb6], d, Rm::Reg(a), a >= 4),
                0xffff => self.enc(0, false, &[0x0f, 0xb7], d, Rm::Reg(a), false),
                0xffff_ffff => self.enc(0, false, &[0x8b], d, Rm::Reg(a), false),
                _ => { if d != a { self.enc(0, false, &[0x8b], d, Rm::Reg(a), false) } self.alu(4, false, Rm::Reg(d), Rm::Imm(k as i32)) }
            }
            return
        }
        if i.op == Add && self.konst(i.b) == Some(-RAISE) {
            let a = self.get(i.a);
            self.done(v);
            let d = self.give(v, a);
            self.mov(Loc::Reg(d), Loc::Reg(a));
            return self.alu(5, true, Rm::Reg(d), Rm::Reg(UP))
        }
        let mut y = self.second(&i, i.b);
        let mut a = self.get(i.a);
        self.done(v);
        let dead = |g: &Gen, r: u8| r != UP && g.val[r as usize] == NO;
        if i.op == Mul && let Rm::Imm(k) = y {
            let d = self.give(v, a);
            if let Ok(k) = i8::try_from(k) { self.enc(0, true, &[0x6b], d, Rm::Reg(a), false); self.byte(k as u8) } else { self.enc(0, true, &[0x69], d, Rm::Reg(a), false); self.word(k) }
            return
        }
        if !matches!(i.op, Sub | SubV) && !dead(self, a) && let Rm::Reg(r) = y && dead(self, r) { (a, y) = (r, Rm::Reg(a)) }
        let wish = self.hint[v as usize];
        let better = wish != NONE && wish != a && self.allowed >> wish & 1 == 1 && self.val[wish as usize] == NO && self.busy >> wish & 1 == 0;
        if i.op == Add && !matches!(y, Rm::Mem(_)) && (better || !dead(self, a)) {
            let d = self.give(v, if better { wish } else { NONE });
            let m = match y { Rm::Reg(r) => Mem { base: a, index: r, scale: 0, disp: 0 }, Rm::Imm(k) => Mem { base: a, index: NONE, scale: 0, disp: k }, Rm::Mem(m) => m };
            return self.lea(d, m)
        }
        let d = self.give(v, a);
        self.mov(Loc::Reg(d), Loc::Reg(a));
        match (i.op, y) {
            (Mul, _) => self.enc(0, true, &[0x0f, 0xaf], d, y, false),
            _ => self.alu(match i.op { Add | AddV => 0, Or => 1, And => 4, Sub | SubV => 5, _ => 6 }, true, Rm::Reg(d), y),
        }
    }

    /// Whether V is known to be the same as its low 31 bits.
    fn low(&self, v: V) -> bool {
        let i = self.i(v);
        match i.op { Icmp | Fcmp => true, Load => i.size == 1, And => self.konst(i.b).is_some_and(|k| (0..1 << 31).contains(&k)), Shr => self.konst(i.b).is_some_and(|k| k & 63 > 32), Const => (0..1 << 31).contains(&i.imm), _ => false }
    }

    /// Sets the flags for the test T, whose operands OWNER reads, and gives the condition that holds when it is true.
    fn test(&mut self, t: V, owner: V) -> Cond {
        let i = self.i(t);
        if i.op == Fcmp {
            let swap = matches!(i.cc, ULT | 6);
            let (x, y) = if swap { (i.b, i.a) } else { (i.a, i.b) };
            let y = self.second(&i, y);
            let x = self.get(x);
            self.done(owner);
            self.enc(0x66, false, &[0x0f, 0x2e], x, y, false);
            return match i.cc { EQ => Cond::Equal, NE => Cond::Unequal, ULT | 7 => Cond::One(7), 6 | UGE => Cond::One(3), cc => Cond::One(cc) }
        }
        if let Some(k) = self.high_test(&i) {
            let a = self.get(i.a);
            self.done(owner);
            let mut r = a;
            if self.val[a as usize] != NO || a == UP { r = self.grab(false, NONE); self.mov(Loc::Reg(r), Loc::Reg(a)) }
            self.shift(5, r, k as u8);
            return Cond::One(if i.cc == ULT { EQ } else { NE })
        }
        let and = self.i(i.a);
        if self.folded[i.a as usize] && and.op == And {
            let k = self.konst(and.b).filter(|k| (0..=u32::MAX as i64).contains(k));
            let (x, y) = if self.folded[and.a as usize] { let l = self.i(and.a); (Rm::Mem(self.address(&l)), Rm::Imm(0)) } else { let y = self.second(&and, and.b); (Rm::Reg(self.get(and.a)), y) };
            self.done(owner);
            match (k, x, y) {
                (Some(k @ 0..=0xff), x, _) => { self.enc(0, false, &[0xf6], 0, x, matches!(x, Rm::Reg(4..))); self.byte(k as u8) }
                (Some(k), x, _) => { self.enc(0, false, &[0xf7], 0, x, false); self.word(k as i32) }
                (_, x, Rm::Imm(k)) => { self.enc(0, true, &[0xf7], 0, x, false); self.word(k) }
                (_, Rm::Reg(x), y) => self.enc(0, true, &[0x85], x, y, false),
                _ => unreachable!("qs: a test of memory"),
            }
            return Cond::One(i.cc)
        }
        if self.folded[i.a as usize] && self.i(i.a).size < 8 && self.i(i.a).op == Load {
            let (l, k) = (self.i(i.a), self.konst(i.b).unwrap() as i32);
            let at = Rm::Mem(self.address(&l));
            self.done(owner);
            if l.size == 1 { self.enc(0, false, &[0x80], 7, at, false); self.byte(k as u8) } else { self.alu(7, false, at, Rm::Imm(k)) }
            return Cond::One(i.cc)
        }
        let y = if self.folded[i.a as usize] && self.imm(&i, i.b).is_none() { Rm::Reg(self.get(i.b)) } else { self.second(&i, i.b) };
        let x = if matches!(y, Rm::Mem(_)) { Rm::Reg(self.get(i.a)) } else { self.second(&i, i.a) };
        self.done(owner);
        let wide = !(self.low(i.a) && self.low(i.b));
        match (x, y) {
            // A shift has set the flags already.
            (Rm::Reg(_), Rm::Imm(0)) if matches!(i.cc, EQ | NE | 12 | 13) && self.shifted == (i.a, self.code.bytes.len()) => return Cond::One(match i.cc { 12 => 8, 13 => 9, cc => cc }),
            (Rm::Reg(r), Rm::Imm(0)) => self.enc(0, wide, &[0x85], r, x, false), _ => self.alu(7, wide || matches!(x, Rm::Mem(_)) || matches!(y, Rm::Mem(_)), x, y) }
        Cond::One(i.cc)
    }

    /// The moves that bring the operands of a call where the called function finds them.
    fn operands(&mut self, i: &Ins) -> Vec<(Loc, Loc)> {
        (i.args.0..i.args.1).enumerate().filter_map(|(k, x)| { let v = self.f.pool[x as usize]; if v == NO { None } else { Some((Loc::Reg(if k < ARGS.len() { ARGS[k] } else { 16 + (k - ARGS.len()) as u8 }), self.home(v))) } }).collect()
    }

    fn call(&mut self, v: V, i: Ins, b: usize) {
        let mut moves = self.operands(&i);
        let name = if i.op == Call { Some(i.imm as u32) } else if self.i(i.a).op == Func { Some(self.i(i.a).imm as u32) } else { None };
        let through = name.is_none() && self.folded[i.a as usize];
        if name.is_none() && !through { let a = self.home(i.a); moves.push((Loc::Reg(RAX), a)) }
        self.done(v);
        let keep = match i.conv { Conv::Keep => INTS, Conv::Host => HOST_KEEPS, Conv::Tail => 0 };
        for r in 0..32 {
            let x = self.val[r as usize];
            if x == NO { continue }
            if keep >> r & 1 == 0 { self.save(x) } else if moves.iter().any(|m| m.0 == Loc::Reg(r) && m.1 != Loc::Reg(r)) {
                // An operand goes where a value lives that is read later: that one moves out of the way, or into memory.
                let to = ORDER.into_iter().find(|&t| (self.allowed & INTS) >> t & 1 == 1 && self.val[t as usize] == NO && !moves.iter().any(|m| m.0 == Loc::Reg(t) || m.1 == Loc::Reg(t)));
                if let Some(t) = to { self.mov(Loc::Reg(t), Loc::Reg(r)); self.drop_reg(r); self.put(x, t) } else { self.save(x); self.drop_reg(r) }
            }
        }
        for m in &moves { if let Loc::Reg(r) = m.0 { self.clobbered |= 1 << r } }
        self.moves(moves);
        match name { Some(name) => { self.byte(0xe8); self.near(name) } None if through => self.enc(0, false, &[0xff], 2, Rm::Mem(Mem { base: ARGS[0], index: NONE, scale: 0, disp: self.i(i.a).imm as i32 }), false), None => { self.byte(0xff); self.byte(0xd0) } }
        for r in 0..32 { if keep >> r & 1 == 0 { self.drop_reg(r) } }
        if i.conv != Conv::Keep { self.clobbered = !0; self.need[b] = true }
        if self.next(v) != NEVER { self.put(v, RAX); self.saved[v as usize] = false }
    }

    fn divide(&mut self, v: V, i: Ins) {
        let rem = i.op == Rem;
        let Some(d) = self.by_const(&i) else {
            self.take(RAX);
            self.take(RDX);
            let y = self.get(i.b);
            let x = self.home(i.a);
            self.mov(Loc::Reg(RAX), x);
            self.done(v);
            // The remainder by -1 is 0, which the machine would trap on for the least int.
            let skip = rem.then(|| { self.alu(7, true, Rm::Reg(y), Rm::Imm(-1)); self.hop(EQ) });
            self.byte(0x48);
            self.byte(0x99);
            self.enc(0, true, &[0xf7], 7, Rm::Reg(y), false);
            if let Some(at) = skip { let end = self.hop(ALWAYS); self.land(at); self.int(RDX, 0); self.land(end) }
            self.put(v, if rem { RDX } else { RAX });
            self.saved[v as usize] = false;
            return
        };
        let (q, n);
        if d.unsigned_abs().is_power_of_two() {
            let k = d.unsigned_abs().trailing_zeros() as u8;
            n = self.get(i.a);
            self.done(v);
            q = self.grab(false, NONE);
            self.mov(Loc::Reg(q), Loc::Reg(n));
            if k > 1 { self.shift(7, q, 63) }
            self.shift(5, q, 64 - k);
            self.alu(0, true, Rm::Reg(q), Rm::Reg(n));
            if rem { if k < 32 { self.alu(4, true, Rm::Reg(q), Rm::Imm((-1i64 << k) as i32)) } else { self.shift(5, q, k); self.shift(4, q, k) } } else { self.shift(7, q, k); if d < 0 { self.enc(0, true, &[0xf7], 3, Rm::Reg(q), false) } }
        } else {
            let (m, s) = magic(d);
            self.take(RAX);
            self.take(RDX);
            n = self.get(i.a);
            self.done(v);
            self.int(RAX, m);
            self.enc(0, true, &[0xf7], 5, Rm::Reg(n), false);
            if d > 0 && m < 0 { self.alu(0, true, Rm::Reg(RDX), Rm::Reg(n)) }
            if d < 0 && m > 0 { self.alu(5, true, Rm::Reg(RDX), Rm::Reg(n)) }
            if s > 0 { self.shift(7, RDX, s) }
            self.mov(Loc::Reg(RAX), Loc::Reg(RDX));
            self.shift(5, RAX, 63);
            self.alu(0, true, Rm::Reg(RDX), Rm::Reg(RAX));
            if rem { if let Ok(d) = i32::try_from(d) { self.enc(0, true, &[0x69], RAX, Rm::Reg(RDX), false); self.word(d) } else { self.int(RAX, d); self.enc(0, true, &[0x0f, 0xaf], RAX, Rm::Reg(RDX), false) } }
            q = if rem { RAX } else { RDX };
        }
        let to = if !rem { q } else { let to = if self.val[n as usize] == NO && n != UP { n } else { self.grab(false, NONE) }; self.mov(Loc::Reg(to), Loc::Reg(n)); self.alu(5, true, Rm::Reg(to), Rm::Reg(q)); to };
        self.put(v, to);
        self.saved[v as usize] = false;
    }

    /// The code from the end of block P into its way E, as a part of `bytes`.
    fn edge(&mut self, p: usize, k: usize, framed: &[bool], frame: i32) -> (u32, u32) {
        let from = self.code.bytes.len() as u32;
        let e = self.f.blocks[p].succ[k];
        let to = e.to as usize;
        if framed[to] && !framed[p] { self.alu(5, true, Rm::Reg(RSP), Rm::Imm(frame)) }
        self.off = self.f.pins.as_ref().map_or(0, |p| p[to]);
        let was = |g: &Gen, v: V| g.exit[p].iter().copied().find(|h| h.v == v);
        let at = |g: &Gen, v: V| if let Some(h) = was(g, v) { Loc::Reg(h.reg) } else if g.made(v) { Loc::Made(v) } else { assert!(g.slot[v as usize] != NO, "qs: v{v} is nowhere"); Loc::Slot(g.slot[v as usize]) };
        let mut moves = Vec::new();
        for (j, &p) in self.f.blocks[to].params.iter().enumerate() {
            let x = self.f.pool[e.args.0 as usize + j];
            if let Some(h) = self.entry[to].iter().find(|h| h.v == p) { moves.push((Loc::Reg(h.reg), at(self, x))) } else if self.f.uses[p as usize] > 0 && self.slot[p as usize] != NO { moves.push((Loc::Slot(self.slot[p as usize]), at(self, x))) }
        }
        for &(v, _) in &self.live[to] {
            let h = self.entry[to].iter().find(|h| h.v == v);
            if let Some(h) = h { moves.push((Loc::Reg(h.reg), at(self, v))) }
            if self.made(v) || h.is_some_and(|h| !h.saved) { continue }
            if let Some(w) = was(self, v).filter(|w| !w.saved) { moves.push((Loc::Slot(self.slot[v as usize]), Loc::Reg(w.reg))) }
        }
        self.moves(moves);
        (from, self.code.bytes.len() as u32)
    }

    /// Puts the blocks in their final order, with frames, returns and the shortest jumps.
    fn layout(mut self, ends: Vec<End>) -> R<Code> {
        let order = std::mem::take(&mut self.f.order);
        self.start.push(self.code.bytes.len() as u32);
        let leaf = !self.need.contains(&true);
        let mut framed = if self.f.conv == Conv::Tail { std::mem::take(&mut self.need) } else { vec![true; self.f.blocks.len()] };
        loop {
            let mut changed = false;
            for &b in &order { if framed[b as usize] { for e in &self.f.blocks[b as usize].succ { changed |= !std::mem::replace(&mut framed[e.to as usize], true) } } }
            if !changed { break }
        }
        let frame = if self.f.conv == Conv::Tail { self.slots as i32 * 8 + 8 * (self.slots as i32 + 1 & 1) } else { (self.slots as i32 * 8 + 15) & !15 };
        let saves: Vec<u8> = match self.f.conv { Conv::Tail => vec![], Conv::Host => vec![3, RBP, 12, STATE, UP], Conv::Keep => ORDER.into_iter().filter(|&r| r < 16 && (self.clobbered >> r & 1 == 1 || r == RBP && !leaf)).collect() };
        let mut parts = Vec::with_capacity(4 * order.len());
        let bit = |g: &mut Gen, go: &mut dyn FnMut(&mut Gen)| { let from = g.code.bytes.len() as u32; go(g); Part::Code(from, g.code.bytes.len() as u32) };
        let push = |g: &mut Gen, r: u8| { if r >= 8 { g.byte(0x41) } g.byte(0x50 | r & 7) };
        let pop = |g: &mut Gen, r: u8| { if r >= 8 { g.byte(0x41) } g.byte(0x58 | r & 7) };
        let (conv, state) = (self.f.conv, self.state);
        parts.push(bit(&mut self, &mut |g| {
            for &r in &saves { push(g, r) }
            if conv == Conv::Host { g.big(STATE, state + BIAS); g.big(UP, RAISE) }
            // Its callers do not keep the stack aligned: where it was is kept above the frame.
            if conv == Conv::Keep && !leaf { g.mov(Loc::Reg(RBP), Loc::Reg(RSP)); g.alu(4, true, Rm::Reg(RSP), Rm::Imm(-16)); g.alu(5, true, Rm::Reg(RSP), Rm::Imm(frame + 16)); g.mov(Loc::Slot(frame as u32 / 8), Loc::Reg(RBP)) }
            else if framed[order[0] as usize] && frame > 0 { g.alu(5, true, Rm::Reg(RSP), Rm::Imm(frame)) }
        }));
        let mut late: Vec<Part> = Vec::new();
        let mut label = self.f.blocks.len() as u32;
        let mut turn: Vec<usize> = (0..order.len()).filter(|&k| !self.f.blocks[order[k] as usize].cold).collect();
        turn.extend((0..order.len()).filter(|&k| self.f.blocks[order[k] as usize].cold));
        // A loop that may end in its first block goes there last, so that a round takes one jump.
        let (around, out) = std::mem::take(&mut self.loops);
        let inside = |k: u32, h: u32| { let mut a = around[k as usize]; while a != NO && a != h { a = out[a as usize] } a == h };
        for h in (1..order.len()).rev() {
            let b = &self.f.blocks[order[h] as usize];
            if around[h] != h as u32 || b.cold || b.succ.len() != 2 || b.succ.iter().filter(|e| inside(self.f.at[e.to as usize], h as u32)).count() != 1 { continue }
            let from = turn.iter().position(|&k| k == h).unwrap_or(0);
            let last = turn.iter().rposition(|&k| !self.f.blocks[order[k] as usize].cold && inside(k as u32, h as u32)).unwrap_or(0);
            if last > from { turn[from..=last].rotate_left(1) }
        }
        let mut same: Vec<u32> = (0..label).collect();
        // What the only way into a later block has to do is done at the start of that block.
        let mut into = vec![0u32; self.f.blocks.len()];
        for &b in &order { for e in &self.f.blocks[b as usize].succ { into[e.to as usize] += 1 } }
        let mut first = vec![(0, 0); self.f.blocks.len()];
        let mut all: Vec<Vec<(u32, u32)>> = vec![Vec::new(); self.f.blocks.len()];
        for &b in &order {
            for k in 0..self.f.blocks[b as usize].succ.len() {
                let (way, to) = (self.edge(b as usize, k, &framed, frame), self.f.blocks[b as usize].succ[k].to);
                let mine = to != order[0] && into[to as usize] == 1;
                if mine { first[to as usize] = way }
                all[b as usize].push(if mine { (0, 0) } else { way });
            }
        }
        for t in 0..turn.len() {
            let b = order[turn[t]] as usize;
            let next = turn.get(t + 1).map_or(NO, |&k| order[k]);
            let body = (self.start[turn[t]], self.start[turn[t] + 1]);
            parts.push(Part::Label(b as u32));
            parts.extend([Part::Code(first[b].0, first[b].1), Part::Code(body.0, body.1)]);
            let to: Vec<u32> = self.f.blocks[b].succ.iter().map(|e| e.to).collect();
            let ways = std::mem::take(&mut all[b]);
            match ends[turn[t]] {
                End::Jump => {
                    if body.0 == body.1 && ways[0].0 == ways[0].1 && first[b].0 == first[b].1 && first[to[0] as usize].0 == first[to[0] as usize].1 { same[b] = to[0] }
                    parts.push(Part::Code(ways[0].0, ways[0].1));
                    parts.push(Part::Jump(ALWAYS, to[0]))
                }
                End::Branch(cond) => {
                    // The way that goes on right here is the next block's, or else the second one.
                    let (jump, on) = if next == to[0] || next != to[1] && self.f.blocks[to[0] as usize].cold { (1, 0) } else { (0, 1) };
                    let cond = if jump == 0 { cond } else { not(cond) };
                    if ways[jump].0 == ways[jump].1 { branch(&mut parts, cond, to[jump], &mut label) } else if self.f.blocks[to[jump] as usize].cold {
                        label += 1;
                        let stub = label - 1;
                        branch(&mut parts, cond, stub, &mut label);
                        late.extend([Part::Label(stub), Part::Code(ways[jump].0, ways[jump].1), Part::Jump(ALWAYS, to[jump])]);
                    } else {
                        label += 1;
                        let over = label - 1;
                        branch(&mut parts, not(cond), over, &mut label);
                        parts.extend([Part::Code(ways[jump].0, ways[jump].1), Part::Jump(ALWAYS, to[jump]), Part::Label(over)]);
                    }
                    parts.push(Part::Code(ways[on].0, ways[on].1));
                    parts.push(Part::Jump(ALWAYS, to[on]))
                }
                End::Stop => {}
                End::Return | End::Tail(_) | End::TailAt(_) => {
                    let end = &ends[turn[t]];
                    parts.push(bit(&mut self, &mut |g| {
                        if conv == Conv::Keep && !leaf { g.mov(Loc::Reg(RSP), Loc::Slot(frame as u32 / 8)) } else if framed[b] && frame > 0 { g.alu(0, true, Rm::Reg(RSP), Rm::Imm(frame)) }
                        for &r in saves.iter().rev() { pop(g, r) }
                        match end { End::Tail(Some(name)) => { g.byte(0xe9); g.near(*name) } End::Tail(None) => { g.byte(0xff); g.byte(0xe0) } End::TailAt(disp) => g.enc(0, false, &[0xff], 4, Rm::Mem(Mem { base: ARGS[0], index: NONE, scale: 0, disp: *disp }), false), _ => g.byte(0xc3) }
                    }))
                }
            }
        }
        parts.extend(late);
        for _ in 0..4 { for k in 0..same.len() { same[k] = same[same[k] as usize] } }
        for p in &mut parts { if let Part::Jump(_, l) = p && (*l as usize) < same.len() { *l = same[*l as usize] } }
        Ok(join(&self.code, &parts, label as usize))
    }
}

fn not(c: Cond) -> Cond { match c { Cond::One(c) => Cond::One(c ^ 1), Cond::Equal => Cond::Unequal, Cond::Unequal => Cond::Equal } }

fn branch(parts: &mut Vec<Part>, c: Cond, to: u32, label: &mut u32) {
    match c {
        Cond::One(cc) => parts.push(Part::Jump(cc, to)),
        Cond::Unequal => parts.extend([Part::Jump(10, to), Part::Jump(NE, to)]),
        Cond::Equal => { *label += 1; parts.extend([Part::Jump(10, *label - 1), Part::Jump(EQ, to), Part::Label(*label - 1)]) }
    }
}

/// Copies the parts of FROM one after the other. A jump starts as nothing, or two bytes, and only grows.
fn join(from: &Code, parts: &[Part], labels: usize) -> Code {
    let mut size: Vec<u32> = parts.iter().map(|p| match p { Part::Code(a, b) => b - a, Part::Jump(ALWAYS, _) | Part::Label(_) => 0, Part::Jump(..) => 2 }).collect();
    let mut at = vec![0u32; labels];
    let total = loop {
        let mut here = 0;
        for (p, n) in parts.iter().zip(&size) { if let Part::Label(l) = p { at[*l as usize] = here } here += n }
        let (total, mut changed) = (here, false);
        here = 0;
        for (p, n) in parts.iter().zip(&mut size) {
            here += *n;
            let Part::Jump(cc, l) = p else { continue };
            let far = at[*l as usize] as i64 - here as i64;
            let need = if far == 0 && *n == 0 { 0 } else if i8::try_from(far).is_ok() { 2 } else if *cc == ALWAYS { 5 } else { 6 };
            if need > *n { *n = need; changed = true }
        }
        if !changed { break total }
    };
    let mut out = Code { bytes: Vec::with_capacity(total as usize), relocs: Vec::new(), runs: Vec::new() };
    for (p, n) in parts.iter().zip(&size) {
        let here = out.bytes.len() as u32;
        match p {
            Part::Label(_) => {}
            Part::Code(a, b) => {
                out.bytes.extend(&from.bytes[*a as usize..*b as usize]);
                let r = from.relocs.partition_point(|r| r.0 < *a);
                out.relocs.extend(from.relocs[r..].iter().take_while(|r| r.0 < *b).map(|r| (r.0 - a + here, r.1, r.2, r.3)));
                if a == b { continue }
                let r = from.runs.partition_point(|r| r.0 <= *a);
                let mut add = |at: u32, loc: u32| if loc != 0 && out.runs.last().is_none_or(|l| l.1 != loc) { out.runs.push((at, loc)) };
                if r > 0 { add(here, from.runs[r - 1].1) }
                for r in from.runs[r..].iter().take_while(|r| r.0 < *b) { add(r.0 - a + here, r.1) }
            }
            Part::Jump(cc, l) => {
                let far = at[*l as usize] as i32 - (here + n) as i32;
                match n {
                    0 => {}
                    2 => out.bytes.extend([if *cc == ALWAYS { 0xeb } else { 0x70 | cc }, far as u8]),
                    _ => { if *cc == ALWAYS { out.bytes.push(0xe9) } else { out.bytes.extend([0x0f, 0x80 | cc]) } out.bytes.extend(far.to_le_bytes()) }
                }
            }
        }
    }
    out
}

/// The multiplier and shift that divide by D (Hacker's Delight, 10-1).
fn magic(d: i64) -> (i64, u8) {
    let (two, ad) = (1u64 << 63, d.unsigned_abs());
    let t = two + (d as u64 >> 63);
    let anc = t - 1 - t % ad;
    let (mut p, mut q1, mut r1, mut q2, mut r2) = (63, two / anc, two % anc, two / ad, two % ad);
    loop {
        p += 1;
        (q1, r1) = (q1 << 1, r1 << 1);
        if r1 >= anc { q1 += 1; r1 -= anc }
        (q2, r2) = (q2 << 1, r2 << 1);
        if r2 >= ad { q2 += 1; r2 -= ad }
        let delta = ad - r2;
        if q1 > delta || q1 == delta && r1 != 0 { break }
    }
    let m = (q2 + 1) as i64;
    (if d < 0 { m.wrapping_neg() } else { m }, p - 64)
}
