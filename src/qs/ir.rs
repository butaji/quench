//! The machine forms of one function: read from the printer's code, then simplified over the dominator tree.
use crate::qs::R;
use std::collections::HashMap;

pub type V = u32;
pub const NO: V = u32::MAX;
/// How far a boxed float is above its bits; every pointer is below it. A register holds it.
pub const RAISE: i64 = 1 << 48;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Op {
    Param, Const, Sym, Func, Add, Sub, Mul, Div, Rem, And, Or, Xor, Shl, Shr, Sar, FAdd, FSub, FMul, FDiv, Neg, Icmp, Fcmp, Same, ToF, ToI, IntF, FInt, AddV, SubV, Over, Floor, Sqrt, Demote,
    Promote, Load, Store, Pin, SetPin, Call, CallInd, Tail, Ret, Jump, Brif, Trap,
}
use Op::*;

/// How a function is called: every register is the caller's (`tail`), all but the floats are the callee's (`preserve_all`), or the platform's way.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Conv { Tail, Keep, Host }

/// The conditions of `icmp`, as x86 numbers them; the lowest bit inverts one. `fcmp` uses the same numbers for its ordered ones.
pub const ULT: u8 = 2;
pub const UGE: u8 = 3;
pub const EQ: u8 = 4;
pub const NE: u8 = 5;
pub const ULE: u8 = 6;
pub const UGT: u8 = 7;

/// A value is the number of the form that gives it. The fields by form: `a` and `b` are operands; an address is `a + (b << cc) + imm`, `c` what a store writes and
/// `size` its bytes; a call has its name in `imm`, its way in `conv` and its operands in `args`; `Sym` is the symbol `b` plus `imm`; a tracked `SetPin` has its place in `imm`.
#[derive(Clone, Copy, Debug)]
pub struct Ins { pub op: Op, pub cc: u8, pub size: u8, pub fixed: bool, pub conv: Conv, pub a: V, pub b: V, pub c: V, pub imm: i64, pub args: (u32, u32), pub loc: u32 }

impl Ins {
    pub fn new(op: Op, a: V, b: V, imm: i64) -> Ins { Ins { op, cc: 0, size: 8, fixed: false, conv: Conv::Tail, a, b, c: NO, imm, args: (0, 0), loc: 0 } }
    pub fn float(&self) -> bool { matches!(self.op, FAdd | FSub | FMul | FDiv | ToF | IntF | Floor | Sqrt | Demote | Promote) || self.op == Param && self.cc == 1 || self.op == Load && self.cc & 16 != 0 }
    pub fn acts(&self) -> bool { matches!(self.op, Store | SetPin | Call | CallInd | Tail | Ret | Jump | Brif | Trap | Div | Rem) }
    pub fn calls(&self) -> bool { matches!(self.op, Call | CallInd) }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Edge { pub to: u32, pub args: (u32, u32) }

#[derive(Clone, Debug, Default)]
pub struct Block { pub params: Vec<V>, pub body: Vec<V>, pub succ: Vec<Edge>, pub cold: bool }

#[derive(Clone)]
pub struct Func { pub ins: Vec<Ins>, pub blocks: Vec<Block>, pub pool: Vec<V>, pub conv: Conv, pub order: Vec<u32>, pub at: Vec<u32>, pub uses: Vec<u32>, pub pins: Option<Vec<i64>> }

/// The numbers of the printer's code: five bits a character, the lowest first, 32 more on all but the last.
struct Words<'a> { b: &'a [u8], i: usize }

impl Words<'_> {
    fn n(&mut self) -> R<u64> {
        let (mut n, mut by) = (0, 0);
        loop {
            let c = self.b.get(self.i).and_then(|c| c.checked_sub(48)).filter(|&c| c < 64 && by < 64).ok_or("a machine code of the printer")? as u64;
            self.i += 1;
            n |= (c & 31) << by;
            if c < 32 { return Ok(n) }
            by += 5;
        }
    }
    fn half(&mut self) -> R<u64> { let hi = self.n()?; Ok(hi << 32 | self.n()?) }
    /// Four times a number, 2 more below zero; or 1 and the two halves of a wide one.
    fn signed(&mut self) -> R<i64> { let n = self.n()?; Ok(if n == 1 { self.half()? as i64 } else if n & 2 != 0 { -((n >> 2) as i64) } else { (n >> 2) as i64 }) }
    /// The value the printer calls N, which may be read before the form that gives it.
    fn val(&mut self, vals: &mut Vec<V>, f: &mut Func) -> R<V> { let n = self.n()?; Ok(val(vals, f, n as usize)) }
    fn args(&mut self, vals: &mut Vec<V>, f: &mut Func) -> R<(u32, u32)> {
        let xs = (0..self.n()?).map(|_| self.val(vals, f)).collect::<R<Vec<V>>>()?;
        Ok(f.list(&xs))
    }
}

fn val(vals: &mut Vec<V>, f: &mut Func, n: usize) -> V {
    if vals.len() <= n { vals.resize(n + 1, NO) }
    if vals[n] == NO { vals[n] = f.make(Ins::new(Trap, NO, NO, 0)) }
    vals[n]
}

/// The forms by the numbers the printer gives them (qs-text.qc); after them a block, the place of the forms that follow, and a float constant.
const FORMS: [Op; 45] = [Param, Const, Sym, Func, Add, Sub, Mul, Div, Rem, And, Or, Xor, Shl, Shr, Sar, FAdd, FSub, FMul, FDiv, Neg, Icmp, Fcmp, Same, ToF, ToI, IntF, FInt, AddV, SubV, Over, Floor, Sqrt, Demote,
    Promote, Load, Store, Pin, SetPin, Call, CallInd, Tail, Ret, Jump, Brif, Trap];
const CONVS: [Conv; 3] = [Conv::Tail, Conv::Keep, Conv::Host];

/// Reads the code of a function: how it is called, then its forms, each its number, one more than its value or 0, and its fields.
pub fn read(code: &[u8]) -> R<Func> {
    let mut t = Words { b: code, i: 0 };
    let conv = |t: &mut Words| -> R<Conv> { CONVS.get(t.n()? as usize).copied().ok_or("a way to call".into()) };
    let mut f = Func::new(conv(&mut t)?);
    let (mut vals, mut loc) = (Vec::new(), 0);
    while t.i < code.len() {
        let op = t.n()?;
        if op == 46 { loc = t.n()? as u32; continue }
        if op == 45 {
            let mut block = Block { cold: t.n()? == 1, ..Block::default() };
            for k in 0..t.n()? {
                let n = t.n()?;
                let v = val(&mut vals, &mut f, n as usize / 2);
                f.ins[v as usize] = Ins { cc: n as u8 & 1, ..Ins::new(Param, NO, NO, k as i64) };
                block.params.push(v);
            }
            f.blocks.push(block);
            continue
        }
        let to = match t.n()? { 0 => NO, n => val(&mut vals, &mut f, n as usize - 1) };
        macro_rules! v { () => { t.val(&mut vals, &mut f)? } }
        let mut i = Ins { loc, ..Ins::new(if op == 47 { ToF } else { *FORMS.get(op as usize).ok_or_else(|| format!("no machine form {op} at {} of {}", t.i, String::from_utf8_lossy(code)))? }, NO, NO, 0) };
        let wrap = |f: &mut Func, i: Ins, loc: u32| { let a = f.make(i); f.last().body.push(a); Ins { loc, ..Ins::new(ToF, a, NO, 0) } };
        match i.op {
            ToF if op == 47 => { let bits = t.signed()?; i = wrap(&mut f, Ins::new(Const, NO, NO, bits), loc) }
            Const => i.imm = t.signed()?,
            Sym => { i.b = t.n()? as u32; i.imm = t.signed()? }
            Func => i.imm = t.n()? as i64,
            Icmp | Fcmp => { i.cc = t.n()? as u8; i.a = v!(); i.b = v!() }
            Load | Store => {
                let how = t.n()?;
                (i.size, i.fixed) = ((how >> 2) as u8, how & 2 != 0);
                if i.op == Store { i.c = v!() }
                i.a = v!();
                i.imm = t.signed()?;
                if how & 1 != 0 { i = wrap(&mut f, i, loc) }
            }
            Call => { i.imm = t.n()? as i64; i.conv = conv(&mut t)?; i.args = t.args(&mut vals, &mut f)? }
            CallInd | Tail => { i.conv = conv(&mut t)?; i.a = v!(); i.args = t.args(&mut vals, &mut f)? }
            Ret => i.a = match t.n()? { 0 => NO, n => val(&mut vals, &mut f, n as usize - 1) },
            Jump | Brif => {
                if i.op == Brif { i.a = v!() }
                for _ in 0..if i.op == Brif { 2 } else { 1 } { let to = t.n()? as u32; let args = t.args(&mut vals, &mut f)?; f.last().succ.push(Edge { to, args }) }
            }
            Pin | Trap => {}
            Param | AddV | SubV | Over => return Err(format!("no machine form {op} at {} of {}", t.i, String::from_utf8_lossy(code))),
            _ => { i.a = v!(); if (Add as u8..=FDiv as u8).contains(&(i.op as u8)) { i.b = v!() } }
        }
        if to == NO { let v = f.make(i); f.last().body.push(v) } else { f.ins[to as usize] = i; f.last().body.push(to) }
    }
    Ok(f)
}

/// A quick hash for the keys of `Seen`.
#[derive(Default)]
pub struct Quick(u64);
impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 29 }
    fn write(&mut self, b: &[u8]) { for &x in b { self.write_u64(x as u64) } }
    fn write_u8(&mut self, n: u8) { self.write_u64(n as u64) }
    fn write_u32(&mut self, n: u32) { self.write_u64(n as u64) }
    fn write_i64(&mut self, n: i64) { self.write_u64(n as u64) }
    fn write_isize(&mut self, n: isize) { self.write_u64(n as u64) }
    fn write_u64(&mut self, n: u64) { self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95) }
}
pub type Map<K, T> = HashMap<K, T, std::hash::BuildHasherDefault<Quick>>;

/// Why the pinned register cannot be followed through a function: it is then read and written as it stands.
struct Untracked;

/// How many operands of a call come in registers.
pub const NEAR: usize = 24;

impl Func {
    pub fn new(conv: Conv) -> Func { Func { ins: Vec::new(), blocks: Vec::new(), pool: Vec::new(), conv, order: Vec::new(), at: Vec::new(), uses: Vec::new(), pins: None } }
    pub fn make(&mut self, i: Ins) -> V { self.ins.push(i); self.ins.len() as V - 1 }
    pub fn list(&mut self, xs: &[V]) -> (u32, u32) { let from = self.pool.len() as u32; self.pool.extend(xs); (from, self.pool.len() as u32) }
    fn last(&mut self) -> &mut Block { if self.blocks.is_empty() { self.blocks.push(Block::default()) } self.blocks.last_mut().unwrap() }

    /// Sends the operands after the registers' ones through the free places above the roots: the caller stores them there last, and the function reads them first.
    fn wide(&mut self) {
        for b in 0..self.blocks.len() {
            let mut k = 0;
            while k < self.blocks[b].body.len() {
                let v = self.blocks[b].body[k] as usize;
                let (from, to) = self.ins[v].args;
                if (to - from) as usize > NEAR {
                    let pin = self.ins.len() as V;
                    self.ins.push(Ins::new(Pin, NO, NO, 0));
                    let first = from as usize + NEAR;
                    for j in first..to as usize { let c = self.pool[j]; self.ins.push(Ins { c, fixed: true, ..Ins::new(Store, pin, NO, 8 * (j - first) as i64) }) }
                    self.blocks[b].body.splice(k..k, pin..self.ins.len() as V);
                    self.ins[v].args.1 = first as u32;
                    k += self.ins.len() - pin as usize;
                }
                k += 1;
            }
        }
        if let Some(b) = self.blocks.first_mut() && b.params.len() > NEAR {
            let pin = self.ins.len() as V;
            self.ins.push(Ins::new(Pin, NO, NO, 0));
            let mut first = vec![pin];
            for (j, p) in b.params.split_off(NEAR).into_iter().enumerate() {
                let float = self.ins[p as usize].cc == 1;
                let load = Ins::new(Load, pin, NO, 8 * j as i64);
                if float { first.push(self.ins.len() as V); self.ins[p as usize] = Ins::new(ToF, self.ins.len() as V, NO, 0); self.ins.push(load) } else { self.ins[p as usize] = load }
                first.push(p);
            }
            b.body.splice(0..0, first);
        }
    }

    /// Simplifies the function; STATE is where the machine's state lives.
    pub fn simplify(mut self, state: i64) -> R<Func> {
        self.wide();
        self.thread();
        self.split();
        if self.conv != Conv::Host { let mut f = self.clone(); if f.values(state, true).is_ok() { return Ok(f) } }
        self.values(state, false).map_err(|_| "a pinned register".to_string())?;
        Ok(self)
    }

    pub fn args(&self, (from, to): (u32, u32)) -> &[V] { &self.pool[from as usize..to as usize] }

    fn preds(&self) -> Vec<Vec<(u32, u32)>> {
        let mut ps = vec![Vec::new(); self.blocks.len()];
        for (b, block) in self.blocks.iter().enumerate() { for (k, e) in block.succ.iter().enumerate() { ps[e.to as usize].push((b as u32, k as u32)) } }
        ps
    }

    /// The block right above each one, by their places in the order (Cooper, Harvey and Kennedy).
    fn doms(&self, preds: &[Vec<(u32, u32)>]) -> Vec<u32> {
        let mut idom = vec![NO; self.order.len()];
        idom[0] = 0;
        loop {
            let mut changed = false;
            for k in 1..self.order.len() {
                let mut d = NO;
                for &(p, _) in &preds[self.order[k] as usize] {
                    let mut p = self.at[p as usize];
                    if p == NO || idom[p as usize] == NO { continue }
                    if d == NO { d = p; continue }
                    while p != d { while p > d { p = idom[p as usize] } while d > p { d = idom[d as usize] } }
                }
                if idom[k] != d { idom[k] = d; changed = true }
            }
            if !changed { break }
        }
        idom
    }

    /// The first block of the innermost loop around each block, by their places in the order, and the same for the loops themselves: `(around, out)`.
    pub fn loops(&self) -> (Vec<u32>, Vec<u32>) {
        let n = self.order.len();
        let (mut around, mut out) = (vec![NO; n], vec![NO; n]);
        let mut before = vec![Vec::new(); n];
        for k in 0..n { for e in &self.blocks[self.order[k] as usize].succ { before[self.at[e.to as usize] as usize].push(k as u32) } }
        // The inner ones come later in the order, so they are found first and stand for all of their blocks after that.
        for h in (0..n as u32).rev() {
            let mut todo: Vec<u32> = before[h as usize].iter().copied().filter(|&k| k >= h).collect();
            if todo.is_empty() { continue }
            while let Some(mut k) = todo.pop() {
                if around[k as usize] != NO { k = around[k as usize]; while out[k as usize] != NO { k = out[k as usize] } if k == h { continue } out[k as usize] = h } else if k == h { continue } else { around[k as usize] = h }
                todo.extend(before[k as usize].iter().filter(|&&p| p >= h));
            }
            around[h as usize] = h;
        }
        (around, out)
    }

    /// Whether each loop, by the place of its first block, calls on its likely way.
    pub fn calling(&self, around: &[u32], out: &[u32]) -> Vec<bool> {
        let mut calls = vec![false; around.len()];
        for (k, &h) in around.iter().enumerate() {
            let b = &self.blocks[self.order[k] as usize];
            if h == NO || b.cold || !b.body.iter().any(|&v| { let i = &self.ins[v as usize]; i.calls() && i.conv != Conv::Keep }) { continue }
            let mut h = h;
            while h != NO { calls[h as usize] = true; h = out[h as usize] }
        }
        calls
    }

    /// Makes each value where it is needed: a float constant of a loop once before it, and what only one way out of a block reads on that way.
    fn place(&mut self) {
        if !self.order.iter().any(|&b| self.blocks[b as usize].succ.len() == 2) { return }
        self.part();
        self.walk();
        let preds = self.preds();
        let idom = self.doms(&preds);
        let (around, out) = self.loops();
        let calls = self.calling(&around, &out);
        let n = self.order.len();
        // Constants go up, each once for the place it comes to.
        let mut made: Map<(u32, V), V> = Map::default();
        let mut now: Map<V, V> = Map::default();
        for k in 0..n {
            let b = self.order[k] as usize;
            if around[k] == NO || self.blocks[b].cold { continue }
            for v in self.blocks[b].body.clone() {
                let i = self.ins[v as usize];
                if i.op != ToF || self.ins[i.a as usize].op != Const { continue }
                let mut to = k as u32;
                while around[to as usize] != NO && !calls[around[to as usize] as usize] && around[to as usize] != 0 { to = idom[around[to as usize] as usize] }
                if to == k as u32 { continue }
                self.blocks[b].body.retain(|&x| x != v);
                match made.entry((to, i.a)) {
                    std::collections::hash_map::Entry::Occupied(o) => { now.insert(v, *o.get()); }
                    std::collections::hash_map::Entry::Vacant(o) => { o.insert(v); self.blocks[self.order[to as usize] as usize].body.insert(0, v) }
                }
            }
        }
        if !now.is_empty() {
            let new = |x: &mut V| if let Some(&n) = now.get(x) { *x = n };
            for i in &mut self.ins { new(&mut i.a); if i.op != Sym { new(&mut i.b) } new(&mut i.c) }
            for x in &mut self.pool { new(x) }
        }
        // The other values go down: a block's uses are seen before the forms they read.
        let mut need = vec![NO; self.ins.len()];
        let over = |mut a: u32, mut b: u32| { if a == NO { return b } while a != b { while a > b { a = idom[a as usize] } while b > a { b = idom[b as usize] } } a };
        let mut late: Vec<Vec<V>> = vec![Vec::new(); n];
        for k in (0..n).rev() {
            let b = self.order[k] as usize;
            for e in self.blocks[b].succ.clone() { for &x in self.args(e.args) { if x != NO { need[x as usize] = over(need[x as usize], k as u32) } } }
            let body = std::mem::take(&mut self.blocks[b].body);
            let mut keep = Vec::with_capacity(body.len());
            for &v in body.iter().rev() {
                let i = self.ins[v as usize];
                let mut to = need[v as usize];
                if to != NO && to != k as u32 && !i.acts() && !matches!(i.op, Load | Pin | Param | Const | Sym | Func | AddV | SubV | Over) && !(i.op == ToF && self.ins[i.a as usize].op == Const) {
                    // As far down as no loop is entered, and only past a way that may not be taken.
                    let (mut x, mut past) = (to, false);
                    while x != k as u32 { if around[x as usize] == x { to = idom[x as usize]; past = false } past |= preds[self.order[x as usize] as usize].len() == 1; x = idom[x as usize] }
                    if past && to != k as u32 {
                        late[to as usize].push(v);
                        for x in [i.a, i.b, i.c] { if x != NO { need[x as usize] = over(need[x as usize], to) } }
                        continue
                    }
                }
                for x in [i.a, if i.op == Sym { NO } else { i.b }, i.c] { if x != NO { need[x as usize] = over(need[x as usize], k as u32) } }
                for &x in self.args(i.args) { if x != NO { need[x as usize] = over(need[x as usize], k as u32) } }
                keep.push(v);
            }
            keep.reverse();
            self.blocks[b].body = keep;
        }
        for (k, got) in late.into_iter().enumerate() { let b = self.order[k] as usize; self.blocks[b].body.splice(0..0, got.into_iter().rev()); }
    }

    /// Gives a way of its own to what a block makes only for one of its two ways, where that way joins others.
    fn part(&mut self) {
        let mut ways = vec![0u32; self.blocks.len()];
        for &b in &self.order { for e in &self.blocks[b as usize].succ { ways[e.to as usize] += 1 } }
        for b in self.order.clone() {
            for k in 0..self.blocks[b as usize].succ.len() {
                let block = &self.blocks[b as usize];
                let e = block.succ[k];
                if block.succ.len() != 2 || ways[e.to as usize] < 2 || e.args.0 == e.args.1 || block.succ[0].to == block.succ[1].to { continue }
                let own = |&x: &V| x != NO && self.uses[x as usize] == 1 && { let i = &self.ins[x as usize]; !i.acts() && !matches!(i.op, Load | Pin | Param | Const | Sym | Func | AddV | SubV | Over) };
                if !self.args(e.args).iter().any(own) { continue }
                let cold = block.cold || self.blocks[e.to as usize].cold;
                let (jump, to) = (self.make(Ins::new(Jump, NO, NO, 0)), self.blocks.len() as u32);
                self.blocks.push(Block { params: Vec::new(), body: vec![jump], succ: vec![e], cold });
                self.blocks[b as usize].succ[k] = Edge { to, args: (0, 0) };
                if let Some(pins) = &mut self.pins { let at = pins[e.to as usize]; pins.push(at) }
            }
        }
    }

    /// A join that only tests what it is given is copied to the end of each block that comes with a truth value, which then branches by itself.
    fn thread(&mut self) {
        for _ in 0..3 {
            let mut uses = vec![0u32; self.ins.len()];
            let ops = |i: &Ins| [i.a, if i.op == Sym { NO } else { i.b }, i.c];
            for b in &self.blocks { for &v in &b.body { let i = self.ins[v as usize]; for x in ops(&i).into_iter().chain(self.args(i.args).iter().copied()) { if x != NO { uses[x as usize] += 1 } } } for e in &b.succ { for &x in self.args(e.args) { uses[x as usize] += 1 } } }
            let mut bools: Vec<bool> = self.ins.iter().map(|i| matches!(i.op, Const | Icmp | Fcmp) || i.op == Same && matches!(self.ins[i.a as usize].op, Icmp | Fcmp)).collect();
            let mut changed = false;
            for j in 0..self.blocks.len() {
                if self.blocks[j].params.is_empty() || self.blocks[j].body.len() > 8 || self.blocks[j].succ.len() != 2 { continue }
                let body = self.blocks[j].body.clone();
                // What this block makes and nobody reads is not copied; everything else must be read in it alone.
                let mut own: Map<V, u32> = Map::default();
                let mut kept = Vec::new();
                for &v in body.iter().rev() {
                    let i = self.ins[v as usize];
                    if !i.acts() && uses[v as usize] == 0 { for x in ops(&i) { if x != NO { uses[x as usize] -= 1 } } continue }
                    if !matches!(i.op, Icmp | Fcmp | Same | And | Or | Xor | Brif | Const) { kept.clear(); break }
                    for x in ops(&i) { if x != NO { *own.entry(x).or_default() += 1 } }
                    kept.push(v);
                }
                kept.reverse();
                if kept.is_empty() || kept.len() > 5 { continue }
                let succ = self.blocks[j].succ.clone();
                for e in &succ { for &x in self.args(e.args) { *own.entry(x).or_default() += 1 } }
                let params = self.blocks[j].params.clone();
                if params.iter().chain(&kept).any(|&v| uses[v as usize] != own.get(&v).copied().unwrap_or(0)) { continue }
                for p in 0..self.blocks.len() {
                    if p == j { continue }
                    for k in 0..self.blocks[p].succ.len() {
                        let e = self.blocks[p].succ[k];
                        if e.to != j as u32 { continue }
                        let args = self.args(e.args).to_vec();
                        if !params.iter().zip(&args).any(|(p, &x)| own.contains_key(p) && bools.get(x as usize) == Some(&true)) { continue }
                        let mut now: Map<V, V> = params.iter().copied().zip(args.iter().copied()).collect();
                        let into = if self.blocks[p].succ.len() == 1 { self.blocks[p].body.pop(); self.blocks[p].succ.clear(); p } else {
                            let to = self.blocks.len();
                            self.blocks[p].succ[k] = Edge { to: to as u32, args: (0, 0) };
                            let cold = self.blocks[p].cold;
                            self.blocks.push(Block { cold, ..Block::default() });
                            to
                        };
                        for &v in &kept {
                            let mut i = self.ins[v as usize];
                            for x in [&mut i.a, &mut i.b] { if let Some(&n) = now.get(x) { *x = n } }
                            let n = self.ins.len() as V;
                            self.ins.push(i);
                            uses.push(uses[v as usize]);
                            bools.push(bools[v as usize]);
                            for x in ops(&i) { if x != NO { uses[x as usize] += 1 } }
                            now.insert(v, n);
                            self.blocks[into].body.push(n);
                        }
                        for e in &succ {
                            let xs: Vec<V> = self.args(e.args).iter().map(|x| now.get(x).copied().unwrap_or(*x)).collect();
                            for &x in &xs { uses[x as usize] += 1 }
                            let from = self.pool.len() as u32;
                            self.pool.extend(xs);
                            self.blocks[into].succ.push(Edge { to: e.to, args: (from, self.pool.len() as u32) });
                        }
                        changed = true;
                    }
                }
            }
            if !changed { break }
        }
    }

    /// The number that V, a number cut to 48 bits, was cut from.
    fn cut(&self, v: V) -> Option<V> {
        let by = |i: &Ins| i.b != NO && self.ins[i.b as usize].op == Const && self.ins[i.b as usize].imm == 16;
        let i = self.ins[v as usize];
        if i.op != Sar || !by(&i) { return None }
        let k = self.ins[i.a as usize];
        if k.op == Shl && by(&k) { Some(k.a) } else { None }
    }

    /// A join that gets a 48-bit number on its usual ways and any number on an unlikely one is copied, with all that only it leads to, for the unlikely way:
    /// what is known of the number stays known on the usual ways. The other end of a test whether a number fits in 48 bits is unlikely too.
    fn split(&mut self) {
        const MOST: usize = 96;
        let mut preds = self.preds();
        // What nothing leads to does not count as a way.
        let (mut seen, mut todo) = (vec![false; self.blocks.len()], vec![0u32]);
        while let Some(b) = todo.pop() { if !std::mem::replace(&mut seen[b as usize], true) { todo.extend(self.blocks[b as usize].succ.iter().map(|e| e.to)) } }
        for ways in &mut preds { ways.retain(|w| seen[w.0 as usize]) }
        for b in 0..self.blocks.len() {
            let Some(&end) = self.blocks[b].body.last() else { continue };
            if self.ins[end as usize].op != Brif { continue }
            let t = self.ins[self.ins[end as usize].a as usize];
            if t.op != Icmp || !matches!(t.cc, EQ | NE) || self.cut(t.a) != Some(t.b) && self.cut(t.b) != Some(t.a) { continue }
            let to = self.blocks[b].succ[(t.cc == EQ) as usize].to as usize;
            if preds[to].len() == 1 { self.blocks[to].cold = true }
        }
        let mut mine = vec![false; self.blocks.len()];
        for j in 0..self.blocks.len() {
            if self.blocks[j].params.is_empty() || self.blocks[j].cold || preds[j].len() < 2 { continue }
            let ways = preds[j].clone();
            let given = |f: &Func, &(p, k): &(u32, u32), n: usize| f.pool[f.blocks[p as usize].succ[k as usize].args.0 as usize + n];
            let (rare, usual): (Vec<_>, Vec<_>) = ways.iter().partition(|w| self.blocks[w.0 as usize].cold);
            if rare.is_empty() || usual.is_empty() { continue }
            let spoilt: Vec<V> = (0..self.blocks[j].params.len()).filter(|&n| usual.iter().all(|w| self.cut(given(self, w, n)).is_some()) && rare.iter().any(|w| self.cut(given(self, w, n)).is_none())).map(|n| self.blocks[j].params[n]).collect();
            if spoilt.is_empty() { continue }
            // All that only J leads to, as long as it is small.
            let (mut own, mut size, mut k) = (vec![j as u32], 0, 0);
            mine.resize(self.blocks.len(), false);
            mine[j] = true;
            while k < own.len() && size <= 8 * MOST {
                size += self.blocks[own[k] as usize].body.len();
                for e in &self.blocks[own[k] as usize].succ { if !std::mem::replace(&mut mine[e.to as usize], true) { own.push(e.to) } }
                k += 1;
            }
            let all = own.clone();
            if size <= 8 * MOST { loop {
                let n = own.len();
                own.retain(|&b| { let stays = b == j as u32 || b != 0 && preds[b as usize].iter().all(|p| mine[p.0 as usize]); mine[b as usize] = stays; stays });
                if own.len() == n { break }
            } }
            for &b in &all { mine[b as usize] = false }
            if size > 8 * MOST { continue }
            if ways.iter().any(|w| own.contains(&w.0)) || own.iter().map(|&b| self.blocks[b as usize].body.len()).sum::<usize>() > 5 * MOST { continue }
            // Only a sum or a difference gains from it.
            let mut same = spoilt;
            loop {
                let n = same.len();
                for &b in &own { for e in &self.blocks[b as usize].succ { for (&p, &x) in self.blocks[e.to as usize].params.iter().zip(&self.pool[e.args.0 as usize..e.args.1 as usize]) { if same.contains(&x) && !same.contains(&p) && preds[e.to as usize].len() == 1 { same.push(p) } } } }
                if same.len() == n { break }
            }
            if !own.iter().any(|&b| self.blocks[b as usize].body.iter().any(|&v| { let i = self.ins[v as usize]; matches!(i.op, Add | Sub) && (same.contains(&i.a) || same.contains(&i.b)) })) { continue }
            let mut now: Map<V, V> = Map::default();
            let first = self.blocks.len() as u32;
            for &b in &own { for v in self.blocks[b as usize].params.iter().chain(&self.blocks[b as usize].body).copied().collect::<Vec<_>>() { let n = self.ins.len() as V; let i = self.ins[v as usize]; self.ins.push(i); now.insert(v, n); } }
            let to = |b: u32| own.iter().position(|&o| o == b).map_or(b, |k| first + k as u32);
            for (k, &b) in own.iter().enumerate() {
                let old = self.blocks[b as usize].clone();
                let new = |v: &V| now.get(v).copied().unwrap_or(*v);
                let list = |f: &mut Func, (from, to): (u32, u32)| { let xs: Vec<V> = f.args((from, to)).iter().map(new).collect(); let at = f.pool.len() as u32; f.pool.extend(xs); (at, f.pool.len() as u32) };
                for v in &old.body {
                    let mut i = self.ins[*v as usize];
                    i.a = new(&i.a);
                    if i.op != Sym { i.b = new(&i.b) }
                    i.c = new(&i.c);
                    if i.args.0 != i.args.1 { i.args = list(self, i.args) }
                    self.ins[now[v] as usize] = i;
                }
                let succ: Vec<Edge> = old.succ.iter().map(|e| Edge { to: to(e.to), args: list(self, e.args) }).collect();
                preds.push(Vec::new());
                self.blocks.push(Block { params: old.params.iter().map(new).collect(), body: old.body.iter().map(new).collect(), succ, cold: true });
                debug_assert_eq!(self.blocks.len(), first as usize + k + 1);
            }
            for b in first..self.blocks.len() as u32 { for k in 0..self.blocks[b as usize].succ.len() { let e = self.blocks[b as usize].succ[k]; preds[e.to as usize].push((b, k as u32)) } }
            for &(p, k) in &rare { self.blocks[p as usize].succ[k as usize].to = first; preds[first as usize].push((p, k)) }
            preds[j].retain(|w| !rare.iter().any(|r| r == w));
        }
    }

    /// The blocks a run can reach, each before the blocks it dominates and the likely way right after its branch.
    fn walk(&mut self) {
        let n = self.blocks.len();
        let (mut seen, mut post, mut stack) = (vec![false; n], Vec::with_capacity(n), vec![(0u32, 0usize)]);
        seen[0] = true;
        while let Some((b, k)) = stack.pop() {
            let s = &self.blocks[b as usize].succ;
            if k == s.len() { post.push(b); continue }
            stack.push((b, k + 1));
            // The one to lay out right after this block is visited last.
            let first = s.len() == 2 && { let (x, y) = (s[0].to, s[1].to); let (cx, cy) = (self.blocks[x as usize].cold, self.blocks[y as usize].cold); if cx != cy { cy } else { x < y } };
            let to = s[if first { 1 - k } else { k }].to;
            if !seen[to as usize] { seen[to as usize] = true; stack.push((to, 0)) }
        }
        post.reverse();
        self.at = vec![NO; n];
        for (i, &b) in post.iter().enumerate() { self.at[b as usize] = i as u32 }
        self.order = post;
    }

    /// Numbers equal values, folds constants and tests already made, reuses what memory is known to hold, and drops what nobody reads.
    fn values(&mut self, state: i64, track: bool) -> Result<(), Untracked> {
        self.walk();
        let mut o = Values::new(self, state, track);
        o.lone_params();
        o.run()?;
        o.finish();
        self.join();
        self.roots();
        self.sweep();
        self.place();
        self.sweep();
        Ok(())
    }

    /// Makes one block of two where the only way out of the first is the only way into the second.
    fn join(&mut self) {
        self.walk();
        let mut ways = vec![0u32; self.blocks.len()];
        for &b in &self.order { for e in &self.blocks[b as usize].succ { ways[e.to as usize] += 1 } }
        for &b in &self.order {
            while let [e] = self.blocks[b as usize].succ[..] && e.to != self.order[0] && ways[e.to as usize] == 1 && self.blocks[e.to as usize].params.is_empty() {
                let next = std::mem::take(&mut self.blocks[e.to as usize]);
                let block = &mut self.blocks[b as usize];
                block.body.pop();
                block.body.extend(next.body);
                block.succ = next.succ;
            }
        }
        self.walk();
    }

    /// The place among this function's roots that V reads or writes.
    fn root(&self, v: V) -> Option<u32> {
        let i = self.ins[v as usize];
        if matches!(i.op, Load | Store) && i.a != NO && i.b == NO && i.imm >= 0 && self.ins[i.a as usize].op == Pin { Some(i.imm as u32 / 8) } else { None }
    }

    /// Writes a root only where someone can look: before a call that is made while the place is below the top. Until then its value stays where it is.
    fn roots(&mut self) {
        let Some(pins) = self.pins.clone() else { return };
        self.walk();
        let (n, preds, order) = (self.blocks.len(), self.preds(), self.order.clone());
        let below = |cur: i64| if cur >= 512 { !0u64 } else { (1u64 << (cur.max(0) / 8)) - 1 };
        let mut pin = NO;
        for &b in &order {
            for &v in &self.blocks[b as usize].body {
                let i = self.ins[v as usize];
                if !matches!(i.op, Load | Store) || i.a == NO { continue }
                let a = self.ins[i.a as usize];
                if a.op == Pin && i.b == NO { pin = i.a; if i.imm >= 512 || i.imm % 8 != 0 || i.size != 8 { return } } else if a.op == Pin || a.op == Add && self.ins[a.a as usize].op == Pin { return }
            }
        }
        if pin == NO { return }
        // Which places are read before they are written again, from the start of each block.
        let mut live = vec![0u64; n];
        loop {
            let mut changed = false;
            for &b in order.iter().rev() {
                let b = b as usize;
                let (mut kills, mut reads, mut cur) = (0u64, 0u64, pins[b]);
                for &v in &self.blocks[b].body {
                    let i = self.ins[v as usize];
                    if i.calls() { reads |= below(cur) & !kills }
                    if i.op == SetPin { cur = i.imm }
                    if let Some(s) = self.root(v) { if i.op == Store { kills |= 1 << s } else { reads |= 1 << s & !kills } }
                }
                let now = reads | self.blocks[b].succ.iter().fold(0, |l, e| l | live[e.to as usize]) & !kills;
                if now != live[b] { live[b] = now; changed = true }
            }
            if !changed { break }
        }
        // What each place should hold, and whether memory is behind.
        type State = Vec<(u32, V, bool)>;
        let (mut at_in, mut at_out): (Vec<State>, Vec<Option<State>>) = (vec![Vec::new(); n], vec![None; n]);
        let write = |f: &mut Func, s: u32, c: V| { f.ins.push(Ins { c, ..Ins::new(Store, pin, NO, 8 * s as i64) }); f.ins.len() as V - 1 };
        for (k, &b) in order.iter().enumerate() {
            let b = b as usize;
            let ways: Vec<usize> = preds[b].iter().map(|e| e.0 as usize).filter(|&p| self.at[p] != NO).collect();
            let mut now: State = ways.iter().find(|&&p| (self.at[p] as usize) < k).and_then(|&p| at_out[p].clone()).unwrap_or_default();
            now.retain(|h| live[b] >> h.0 & 1 == 1);
            for &p in ways.iter().filter(|&&p| (self.at[p] as usize) < k) {
                let o = at_out[p].as_deref().unwrap_or_default();
                now.retain_mut(|h| o.iter().any(|x| x.0 == h.0 && x.1 == h.1 && { h.2 |= x.2; true }));
            }
            if let Some(last) = ways.iter().map(|&p| self.at[p] as usize).filter(|&a| a >= k).max() {
                for &q in &order[k..=last] {
                    let mut cur = pins[q as usize];
                    now.retain(|h| below(cur) >> h.0 & 1 == 1);
                    for &v in &self.blocks[q as usize].body {
                        let i = self.ins[v as usize];
                        if i.op == SetPin { cur = i.imm; now.retain(|h| below(cur) >> h.0 & 1 == 1) }
                        if i.op == Store && let Some(s) = self.root(v) { now.retain(|h| h.0 != s || h.1 == i.c && !i.fixed) }
                    }
                }
            }
            for &p in &ways { if (self.at[p] as usize) < k { self.settle(p, &mut at_out, &now, live[b], &write) } }
            at_in[b].clone_from(&now);
            let mut cur = pins[b];
            let mut out = Vec::with_capacity(self.blocks[b].body.len());
            for v in std::mem::take(&mut self.blocks[b].body) {
                let i = self.ins[v as usize];
                match (self.root(v), i.op) {
                    (Some(s), Store) if !i.fixed => {
                        if !now.iter().any(|h| (h.0, h.1) == (s, i.c)) { now.retain(|h| h.0 != s); now.push((s, i.c, true)) }
                        continue
                    }
                    (Some(s), Store) => now.retain(|h| h.0 != s),
                    (Some(s), _) => for h in &mut now { if h.0 == s && h.2 { h.2 = false; let w = write(self, s, h.1); out.push(w) } },
                    _ if i.calls() => {
                        // A place above the top is free for the callee, so its value waits here again.
                        for h in &mut now { let seen = below(cur) >> h.0 & 1 == 1; if h.2 && seen { let w = write(self, h.0, h.1); out.push(w) } h.2 = !seen }
                    }
                    (_, SetPin) => cur = i.imm,
                    _ => {}
                }
                out.push(v);
            }
            self.blocks[b].body = out;
            at_out[b] = Some(now);
            for e in self.blocks[b].succ.clone() { let to = e.to as usize; if self.at[to] as usize <= k { let want = at_in[to].clone(); self.settle(b, &mut at_out, &want, live[to], &write) } }
        }
    }

    /// Writes at the end of block P what the next one, which expects WANT, may read and does not know to be behind.
    fn settle(&mut self, p: usize, out: &mut [Option<Vec<(u32, V, bool)>>], want: &[(u32, V, bool)], live: u64, write: &impl Fn(&mut Func, u32, V) -> V) {
        let Some(o) = &mut out[p] else { return };
        for h in o { if h.2 && live >> h.0 & 1 == 1 && !want.iter().any(|w| w.0 == h.0) { h.2 = false; let w = write(self, h.0, h.1); let at = self.blocks[p].body.len() - 1; self.blocks[p].body.insert(at, w) } }
    }

    /// Keeps what is read, directly or not, by a form that acts, and counts the reads.
    fn sweep(&mut self) {
        self.walk();
        let mut uses = vec![0u32; self.ins.len()];
        let mut todo = Vec::new();
        let preds = self.preds();
        let mut home = vec![NO; self.ins.len()];
        for &b in &self.order { for &p in &self.blocks[b as usize].params { home[p as usize] = b } for &v in &self.blocks[b as usize].body { if self.ins[v as usize].acts() { todo.push(v) } } }
        let mut seen = vec![false; self.ins.len()];
        for &v in &todo { seen[v as usize] = true }
        while let Some(v) = todo.pop() {
            let i = self.ins[v as usize];
            let mut read = |x: V, seen: &mut Vec<bool>| if x != NO { uses[x as usize] += 1; if !seen[x as usize] { seen[x as usize] = true; todo.push(x) } };
            if i.op == Param {
                let b = home[v as usize];
                if b == NO || b == self.order[0] { continue }
                for &(p, k) in &preds[b as usize] { if self.at[p as usize] != NO { let e = self.blocks[p as usize].succ[k as usize]; let x = self.pool[(e.args.0 as i64 + i.imm) as usize]; read(x, &mut seen) } }
                continue
            }
            for x in [i.a, if i.op == Sym { NO } else { i.b }, i.c] { read(x, &mut seen) }
            for k in i.args.0..i.args.1 { read(self.pool[k as usize], &mut seen) }
        }
        for b in &mut self.blocks { b.body.retain(|&v| seen[v as usize] && !matches!(self.ins[v as usize].op, Const | Sym | Func)) }
        // A run that ends in a trap, or comes only from unlikely blocks, is unlikely.
        for k in 0..self.order.len() {
            let b = self.order[k] as usize;
            let from_cold = k > 0 && preds[b].iter().all(|&(p, _)| self.at[p as usize] == NO || self.blocks[p as usize].cold);
            if from_cold || k > 0 && self.blocks[b].body.last().is_some_and(|&v| self.ins[v as usize].op == Trap) { self.blocks[b].cold = true }
        }
        self.uses = uses;
        self.tests();
    }

    /// The operands that no function of the unit FS reads are not handed over any more. NAMED gives the function of the unit that a name of function K stands for.
    pub fn spare(fs: &mut [Func], named: impl Fn(usize, u32) -> Option<usize>) {
        let to = |fs: &[Func], k: usize, i: &Ins| match i.op { Call => named(k, i.imm as u32), CallInd | Tail if fs[k].ins[i.a as usize].op == Func => named(k, fs[k].ins[i.a as usize].imm as u32), _ => None };
        let firsts: Vec<Vec<V>> = fs.iter().map(|f| f.blocks[f.order[0] as usize].params.clone()).collect();
        // Whether each operand is read, and which operands of others each is only handed on to.
        let mut read: Vec<u32> = vec![0; fs.len()];
        let mut on: Vec<(usize, usize, usize, usize)> = Vec::new();
        for (k, f) in fs.iter().enumerate() {
            let nth = |x: V| if x != NO && f.ins[x as usize].op == Param { firsts[k].iter().position(|&p| p == x) } else { None };
            for &b in &f.order {
                let b = &f.blocks[b as usize];
                for &v in &b.body {
                    let i = f.ins[v as usize];
                    for x in [i.a, if i.op == Sym { NO } else { i.b }, i.c] { if let Some(j) = nth(x) { read[k] |= 1 << (j & 31) } }
                    let g = to(fs, k, &i);
                    for (n, &x) in f.args(i.args).iter().enumerate() { if let Some(j) = nth(x) { if let Some(g) = g { on.push((k, j, g, n)) } else { read[k] |= 1 << (j & 31) } } }
                }
                for e in &b.succ { for &x in f.args(e.args) { if let Some(j) = nth(x) { read[k] |= 1 << (j & 31) } } }
            }
        }
        while { let old = read.iter().map(|r| r.count_ones()).sum::<u32>(); for &(k, j, g, n) in &on { if read[g] >> (n & 31) & 1 == 1 { read[k] |= 1 << (j & 31) } } old != read.iter().map(|r| r.count_ones()).sum() } {}
        for k in 0..fs.len() {
            let mut less = false;
            for b in 0..fs[k].order.len() {
                let b = fs[k].order[b] as usize;
                for v in 0..fs[k].blocks[b].body.len() {
                    let i = fs[k].ins[fs[k].blocks[b].body[v] as usize];
                    let Some(g) = to(fs, k, &i) else { continue };
                    for (n, x) in (i.args.0..i.args.1).enumerate() { if read[g] >> (n & 31) & 1 == 0 { fs[k].pool[x as usize] = NO; less = true } }
                }
            }
            if less { fs[k].sweep() }
        }
    }

    /// A comparison that is also read elsewhere is made again right before its branch, which needs no register for it.
    fn tests(&mut self) {
        for k in 0..self.order.len() {
            let b = self.order[k] as usize;
            let Some(&end) = self.blocks[b].body.last() else { continue };
            let t = self.ins[end as usize].a;
            if self.ins[end as usize].op != Brif || !matches!(self.ins[t as usize].op, Icmp | Fcmp) || self.uses[t as usize] == 1 { continue }
            let i = self.ins[t as usize];
            if !self.blocks[b].body.contains(&t) && (i.op == Fcmp || self.ins[i.b as usize].op != Const) { continue }
            let new = self.ins.len() as V;
            self.ins.push(i);
            self.uses.push(1);
            self.uses[t as usize] -= 1;
            for x in [i.a, i.b] { self.uses[x as usize] += 1 }
            self.ins[end as usize].a = new;
            let at = self.blocks[b].body.len() - 1;
            self.blocks[b].body.insert(at, new);
        }
    }
}

/// What memory is known to hold: the numbers of an address's parts, the size and the value, the block this holds from, and whether it never changes.
#[derive(Clone, Copy)]
struct Held { at: (V, V, u8), imm: i64, size: u8, v: V, from: u32, fixed: bool }

struct Values<'a> {
    f: &'a mut Func, state: i64, track: bool,
    preds: Vec<Vec<(u32, u32)>>, idom: Vec<u32>, home: Vec<u32>,
    /// What a value was replaced with, and its number: equal values that were made twice on purpose have one number.
    rep: Vec<V>, num: Vec<V>,
    seen: Map<(Op, u8, V, V, i64), V>, consts: Map<i64, V>, held: Vec<Held>,
    /// The tests and equalities a block was entered with, and the cut numbers that turned out whole.
    truth: Map<V, (bool, u32)>, equal: Map<V, (V, u32)>, whole: Map<V, (V, u32)>,
    /// What stands for a value from a block on.
    stand: Map<V, Vec<(V, u32)>>,
    /// The least and the greatest a value can be, as an unsigned number, from a block on.
    range: Map<V, Vec<(u64, u64, u32)>>,
    /// The same as a signed number, which tests of the number cut out of a tagged one tell.
    signed: Map<V, Vec<(i64, i64, u32)>>,
    /// The calls made so far, and before each value, in the order of the blocks.
    calls: u32, before: Vec<u32>,
    here: u32, live: Vec<bool>, pin: V, pins: Vec<Option<i64>>,
    /// The current block's forms.
    out: Vec<V>,
}

impl<'a> Values<'a> {
    fn new(f: &'a mut Func, state: i64, track: bool) -> Values<'a> {
        let (n, m) = (f.ins.len(), f.blocks.len());
        let preds = f.preds();
        let idom = f.doms(&preds);
        Values { rep: (0..n as V).collect(), num: (0..n as V).collect(), home: vec![0; n], before: vec![0; n], live: vec![false; m], pins: vec![None; m], f, state, track, preds, idom, seen: Map::default(), consts: Map::default(),
            held: Vec::new(), truth: Map::default(), equal: Map::default(), whole: Map::default(), stand: Map::default(), range: Map::default(), signed: Map::default(), calls: 0, here: 0, pin: NO, out: Vec::new() }
    }

    fn rep(&self, mut v: V) -> V { while v != NO && self.rep[v as usize] != v { v = self.rep[v as usize] } v }
    fn ins(&self, v: V) -> Ins { self.f.ins[v as usize] }
    fn number(&self, v: V) -> V { if v == NO { NO } else { self.num[v as usize] } }
    fn konst(&self, v: V) -> Option<i64> { if v != NO && self.ins(v).op == Const { Some(self.ins(v).imm) } else { None } }

    /// A parameter that every way in gives the same value is that value.
    fn lone_params(&mut self) {
        loop {
            let mut changed = false;
            for k in 1..self.f.order.len() {
                let b = self.f.order[k] as usize;
                for i in 0..self.f.blocks[b].params.len() {
                    let p = self.f.blocks[b].params[i];
                    if self.rep[p as usize] != p { continue }
                    let mut one = NO;
                    let same = self.preds[b].iter().filter(|e| self.f.at[e.0 as usize] != NO).all(|&(q, s)| {
                        let x = self.rep(self.f.pool[self.f.blocks[q as usize].succ[s as usize].args.0 as usize + i]);
                        x == p || x == one || one == NO && { one = x; true }
                    });
                    if same && one != NO { self.rep[p as usize] = one; changed = true }
                }
            }
            if !changed { break }
        }
    }

    /// Whether block A, by its place in the order, comes before every run of the current one.
    fn over(&self, a: u32) -> bool { let mut k = self.here; while k > a { k = self.idom[k as usize] } k == a }

    fn add(&mut self, i: Ins) -> V {
        let v = self.f.ins.len() as V;
        self.f.ins.push(i);
        self.rep.push(v);
        self.num.push(v);
        self.home.push(self.here);
        self.before.push(self.calls);
        v
    }

    fn int(&mut self, n: i64) -> V {
        if let Some(&v) = self.consts.get(&n) { return v }
        let v = self.add(Ins::new(Const, NO, NO, n));
        self.home[v as usize] = 0;
        self.consts.insert(n, v);
        v
    }

    fn run(&mut self) -> Result<(), Untracked> {
        self.live[self.f.order[0] as usize] = true;
        let kills: Vec<bool> = self.f.order.iter().map(|&b| self.f.blocks[b as usize].body.iter().any(|&v| { let i = &self.f.ins[v as usize]; i.op == Store || i.calls() })).collect();
        for k in 0..self.f.order.len() {
            let b = self.f.order[k] as usize;
            self.here = k as u32;
            if !self.live[b] { self.f.blocks[b].body.clear(); self.f.blocks[b].succ.clear(); continue }
            let ways: Vec<(u32, u32)> = self.preds[b].iter().copied().filter(|e| { let a = self.f.at[e.0 as usize]; a != NO && (a >= k as u32 || self.live[e.0 as usize]) }).collect();
            let back = ways.iter().map(|e| self.f.at[e.0 as usize]).filter(|&a| a >= k as u32).max();
            if let Some(end) = back { if kills[k..=end as usize].contains(&true) { self.held.clear() } } else if k > 0 {
                for i in 0..self.f.blocks[b].params.len() {
                    let p = self.f.blocks[b].params[i];
                    let mut xs = ways.iter().map(|&(q, s)| self.rep(self.f.pool[self.f.blocks[q as usize].succ[s as usize].args.0 as usize + i]));
                    if let Some(x) = xs.next() && xs.all(|y| y == x) { self.rep[p as usize] = x }
                }
            }
            let mut split = None;
            if let ([(q, s)], None) = (&ways[..], back) && self.f.blocks[*q as usize].succ.len() == 2 {
                let test = self.ins(*self.f.blocks[*q as usize].body.last().unwrap_or(&0));
                if test.op == Brif {
                    let t = self.ins(test.a);
                    if t.op == Over { self.learn(t.imm as V, *s == 0); split = Some((t, *s == 0)) } else { self.learn(test.a, *s == 0) }
                }
            }
            for &p in &self.f.blocks[b].params { self.home[p as usize] = k as u32; self.before[p as usize] = self.calls }
            let mut at = if k == 0 { Some(0) } else { self.pins[b] };
            let cold = self.f.blocks[b].cold;
            self.out = Vec::with_capacity(self.f.blocks[b].body.len());
            if let Some((t, yes)) = split { self.parted(t, yes) }
            for v in std::mem::take(&mut self.f.blocks[b].body) { self.step(v, b, cold, &mut at)? }
            self.f.blocks[b].body = std::mem::take(&mut self.out);
            for e in &self.f.blocks[b].succ {
                let to = e.to as usize;
                self.live[to] = true;
                if self.track { if self.pins[to].is_some_and(|p| Some(p) != at) { return Err(Untracked) } self.pins[to] = at }
            }
        }
        Ok(())
    }

    /// Notes that the test V came out as YES on the way to the current block.
    fn learn(&mut self, v: V, yes: bool) {
        let i = self.ins(v);
        self.truth.insert(self.number(v), (yes, self.here));
        if i.op == Icmp {
            if yes == (i.cc == EQ) && matches!(i.cc, EQ | NE) {
                if self.konst(i.b).is_some() { self.equal.insert(self.number(i.a), (i.b, self.here)); }
                // A number that was cut short and is still the same: the cut one is the number itself.
                for (cut, x) in [(i.a, i.b), (i.b, i.a)] { let (c, k) = (self.ins(cut), self.ins(self.ins(cut).a.min(self.rep.len() as V - 1))); if c.op == Sar && k.op == Shl && k.a == x { self.whole.insert(self.number(cut), (x, self.here)); } }
            }
            if let Some(k) = self.konst(i.b).map(|k| k as u64) {
                let (lo, hi) = self.bounds(i.a);
                let (from, to) = match (if yes { i.cc } else { i.cc ^ 1 }, k) { (ULT, 1..) => (0, k - 1), (ULE, _) => (0, k), (UGE, _) => (k, !0), (UGT, _) => (k.saturating_add(1), !0), (NE, 0) => (1, !0), (EQ, _) => (k, k), _ => (0, !0) };
                if from > lo || to < hi { let n = self.number(i.a); self.range.entry(n).or_default().push((from.max(lo), to.min(hi), self.here)) }
            }
            if let Some(k) = self.konst(i.b) && i.cc >= 12 {
                let (lo, hi) = self.signed(i.a);
                let (from, to) = match if yes { i.cc } else { i.cc ^ 1 } { 12 => (lo, hi.min(k.saturating_sub(1))), 13 => (lo.max(k), hi), 14 => (lo, hi.min(k)), _ => (lo.max(k.saturating_add(1)), hi) };
                self.signed.entry(self.num[i.a as usize]).or_default().push((from, to, self.here));
            }
            if let Some(&w) = self.seen.get(&(Icmp, i.cc ^ 1, self.number(i.a), self.number(i.b), 0)) { self.truth.insert(self.number(w), (!yes, self.here)); }
        }
    }

    fn known(&self, v: V) -> Option<bool> { if let Some(k) = self.konst(v) { return Some(k != 0) } self.truth.get(&self.number(v)).filter(|t| self.over(t.1)).map(|t| t.0) }

    fn step(&mut self, v: V, b: usize, cold: bool, at: &mut Option<i64>) -> Result<(), Untracked> {
        let mut i = self.ins(v);
        i.a = self.now(i.a);
        if i.op != Sym { i.b = self.now(i.b) }
        i.c = self.now(i.c);
        for k in i.args.0..i.args.1 { self.f.pool[k as usize] = self.now(self.f.pool[k as usize]) }
        for k in 0..if matches!(i.op, Jump | Brif) { self.f.blocks[b].succ.len() } else { 0 } { let (from, to) = self.f.blocks[b].succ[k].args; for k in from..to { self.f.pool[k as usize] = self.now(self.f.pool[k as usize]) } }
        match i.op {
            Pin if self.track => {
                let off = at.ok_or(Untracked)?;
                if self.pin == NO { self.pin = self.add(Ins::new(Pin, NO, NO, 0)); self.home[self.pin as usize] = 0 }
                let (pin, off) = (self.pin, self.int(off));
                self.rep[v as usize] = self.pure(Ins::new(Add, pin, off, 0), i.loc);
                return Ok(())
            }
            SetPin if self.track => {
                let x = self.ins(i.a);
                let to = if i.a == self.pin && self.pin != NO { 0 } else if x.op == Add && x.a == self.pin && let Some(n) = self.konst(x.b) { n } else { return Err(Untracked) };
                if Some(to) == *at { return Ok(()) }
                *at = Some(to);
                (i.a, i.imm) = (NO, to);
            }
            Ret | Tail if self.track && *at != Some(0) => return Err(Untracked),
            Load => {
                self.address(&mut i);
                let at = (self.number(i.a), self.number(i.b), i.cc);
                if let Some(h) = self.held.iter().rev().find(|h| (h.at, h.imm, h.size) == (at, i.imm, i.size) && self.over(h.from)) { self.rep[v as usize] = h.v; return Ok(()) }
                self.hold(Held { at, imm: i.imm, size: i.size, v, from: self.here, fixed: i.fixed });
            }
            Store => {
                self.address(&mut i);
                let at = (self.number(i.a), self.number(i.b), i.cc);
                // The machine's state is apart from every block; two places of one block are apart when their bytes are.
                let state = at.0 == NO && at.1 == NO;
                self.held.retain(|h| h.fixed || if h.at == at { h.imm + h.size as i64 <= i.imm || i.imm + i.size as i64 <= h.imm } else { (h.at.0 == NO && h.at.1 == NO) != state });
                if i.size == 8 && !self.ins(i.c).float() { self.hold(Held { at, imm: i.imm, size: 8, v: i.c, from: self.here, fixed: false }) }
            }
            Call | CallInd => {
                self.held.clear();
                if i.op == CallInd && self.ins(i.a).op == Func { (i.op, i.imm, i.a) = (Call, self.ins(i.a).imm, NO) }
                if i.conv != Conv::Keep && !cold { self.calls += 1 }
            }
            Brif => {
                if let Some(yes) = self.known(i.a) {
                    let (go, not) = (!yes as u32, yes as u32);
                    let (e, dead) = (self.f.blocks[b].succ[go as usize], self.f.blocks[b].succ[not as usize]);
                    self.preds[dead.to as usize].retain(|&p| p != (b as u32, not));
                    for p in &mut self.preds[e.to as usize] { if *p == (b as u32, go) { p.1 = 0 } }
                    self.f.blocks[b].succ = vec![e];
                    (i.op, i.a) = (Jump, NO);
                } else if let Some(o) = self.overflow(b, i.a) { i.a = o }
            }
            Tail | Ret | Jump | Trap | SetPin | Pin | Param => {}
            _ => { self.rep[v as usize] = self.simple(i, v); return Ok(()) }
        }
        self.f.ins[v as usize] = i;
        self.home[v as usize] = self.here;
        self.before[v as usize] = self.calls;
        self.out.push(v);
        Ok(())
    }

    /// What V is replaced with here.
    fn now(&self, v: V) -> V {
        if v == NO { return v }
        let v = self.rep(v);
        if self.stand.is_empty() { return v }
        self.stand.get(&v).and_then(|s| s.iter().rev().find(|s| self.over(s.1))).map_or(v, |s| s.0)
    }

    /// The number that is V with 16 zero bits below it, when that is at hand or V is a constant.
    fn raised(&self, v: V) -> Option<V> { let i = self.ins(v); if i.op == Sar && self.konst(i.b) == Some(16) && self.low_zero(i.a) { Some(i.a) } else { None } }
    fn low_zero(&self, v: V) -> bool { let i = self.ins(v); matches!(i.op, AddV | SubV) || i.op == Shl && self.konst(i.b).is_some_and(|k| (16..64).contains(&k)) }

    /// The test T whether a sum fits in 48 bits, at the end of block B, as the overflow of the same sum 16 bits higher up.
    fn overflow(&mut self, b: usize, t: V) -> Option<V> {
        let i = self.ins(t);
        if i.op != Icmp || !matches!(i.cc, EQ | NE) || self.f.blocks[b].succ.iter().any(|e| self.preds[e.to as usize].len() != 1) { return None }
        let cut = |cut: V, s: V| { let c = self.ins(cut); if c.op != Sar || self.konst(c.b) != Some(16) { return false } let k = self.ins(c.a); k.op == Shl && self.konst(k.b) == Some(16) && k.a == s };
        let s = if cut(i.a, i.b) { i.b } else if cut(i.b, i.a) { i.a } else { return None };
        let sum = self.ins(s);
        if !matches!(sum.op, Add | Sub) || self.pin != NO && (sum.a == self.pin || sum.b == self.pin) { return None }
        let high = self.konst(sum.b).map(|k| k.checked_mul(1 << 16).filter(|&k| i32::try_from(k).is_ok()));
        // Both are known to fit in 48 bits themselves.
        let (Some(x), Some(y)) = (self.raised(sum.a), match high { Some(k) => k.map(|k| self.int(k)), None => self.raised(sum.b) }) else { return None };
        let v = self.add(Ins { loc: sum.loc, ..Ins::new(if sum.op == Add { AddV } else { SubV }, x, y, s as i64) });
        let o = self.add(Ins { loc: i.loc, cc: (i.cc == EQ) as u8, ..Ins::new(Over, v, NO, t as i64) });
        self.out.extend([v, o]);
        Some(o)
    }

    /// At the start of a block behind the test O: where the sum fits it is read from the higher one, and elsewhere it is made again.
    fn parted(&mut self, o: Ins, yes: bool) {
        let s = self.ins(o.a).imm as V;
        let test = self.ins(o.imm as V);
        let cut = if test.a == s { test.b } else { test.a };
        let sixteen = self.int(16);
        let new = if yes == (o.cc == 1) {
            let v = self.pure(Ins::new(Sar, o.a, sixteen, 0), o.loc);
            self.stand.entry(cut).or_default().push((v, self.here));
            v
        } else {
            // The numbers it was made of are cut here again, so that the usual way need not keep them.
            let mut i = self.ins(s);
            // The first of them is what the sum was made from: taking the other one back gives it.
            let sum = self.ins(o.a);
            let back = self.add(Ins { loc: i.loc, ..Ins::new(if sum.op == AddV { Sub } else { Add }, o.a, sum.b, 0) });
            self.out.push(back);
            let other = self.raised(i.b);
            for (x, h) in [(&mut i.a, Some(back)), (&mut i.b, other)] { if let Some(h) = h { *x = self.add(Ins { loc: i.loc, ..Ins::new(Sar, h, sixteen, 0) }); self.out.push(*x) } }
            let v = self.add(i);
            self.out.push(v);
            v
        };
        self.stand.entry(s).or_default().push((new, self.here));
    }

    fn hold(&mut self, h: Held) { if self.held.len() > 24 { self.held.remove(0); } self.held.push(h) }

    fn address(&mut self, i: &mut Ins) {
        loop {
            let a = self.ins(i.a);
            if let Some(n) = self.konst(i.a) {
                let from = n.wrapping_add(i.imm).wrapping_sub(self.state);
                if i32::try_from(from).is_ok() { (i.a, i.imm) = (NO, from) }
                return
            }
            if a.op != Add { return }
            if let Some(n) = self.konst(a.b) {
                let Some(sum) = n.checked_add(i.imm).filter(|&n| i32::try_from(n).is_ok_and(|n| n < i32::MAX - 4096 && n > i32::MIN + 4096)) else { return };
                (i.a, i.imm) = (a.a, sum);
                continue
            }
            if i.b != NO || a.a == self.pin && self.pin != NO || a.b == self.pin && self.pin != NO { return }
            let scaled = |s: &Self, v: V| { let x = s.ins(v); if x.op == Shl && let Some(k @ 1..=3) = s.konst(x.b) { Some((x.a, k as u8)) } else { None } };
            (i.a, i.b, i.cc) = if let Some((x, k)) = scaled(self, a.b) { (a.a, x, k) } else if let Some((x, k)) = scaled(self, a.a) { (a.b, x, k) } else { (a.a, a.b, 0) };
            if self.konst(i.a).is_some() { return }
        }
    }

    /// An upper bound of a value's bits, as a mask.
    fn mask(&self, v: V) -> u64 {
        let i = self.ins(v);
        match i.op {
            Const => i.imm as u64,
            Icmp | Fcmp => 1,
            Load if i.size < 8 => (1 << (8 * i.size as u32)) - 1,
            And => self.konst(i.b).map_or(!0, |k| k as u64),
            Shr => self.konst(i.b).map_or(!0, |k| !0 >> (k & 63)),
            _ => !0,
        }
    }

    /// The least and the greatest value V can have here.
    fn bounds(&self, v: V) -> (u64, u64) {
        let i = self.ins(v);
        let own = (match i.op { Const => i.imm as u64, Or => self.konst(i.b).unwrap_or(0) as u64, _ => 0 }, self.mask(v));
        self.range.get(&self.number(v)).and_then(|r| r.iter().rev().find(|r| self.over(r.2))).map_or(own, |r| (own.0.max(r.0), own.1.min(r.1)))
    }

    /// The same as a signed number.
    fn signed(&self, v: V) -> (i64, i64) { self.signed.get(&self.number(v)).and_then(|r| r.iter().rev().find(|r| self.over(r.2))).map_or((i64::MIN, i64::MAX), |r| (r.0, r.1)) }

    /// The least and the greatest of the sum V of a number that was cut to 48 bits, given shifted up as X, and a constant, when it fits in 48 bits itself.
    fn near(&self, v: V) -> Option<(V, i64, i64)> {
        let i = self.ins(v);
        let (x, k) = (if i.op == Add { self.raised(i.a)? } else { return None }, self.konst(i.b)?);
        let (lo, hi) = self.signed(x);
        let (lo, hi) = ((lo >> 16).checked_add(k)?, (hi >> 16).checked_add(k)?);
        if lo >= -1 << 47 && hi < 1 << 47 { Some((x, lo, hi)) } else { None }
    }

    /// The value of a form without effects, made anew only when no equal one is at hand.
    fn simple(&mut self, i: Ins, v: V) -> V { self.fold(i, i.loc, Some(v)) }
    fn pure(&mut self, i: Ins, loc: u32) -> V { self.fold(i, loc, None) }

    fn fold(&mut self, mut i: Ins, loc: u32, own: Option<V>) -> V {
        macro_rules! again { ($op:expr, $a:expr, $b:expr) => {{ let (a, b) = ($a, $b); return self.pure(Ins::new($op, a, b, 0), loc) }} }
        macro_rules! int { ($n:expr) => {{ let n = $n; return self.int(n) }} }
        match i.op { Const => return self.int(i.imm), Same => return i.a, _ => {} }
        if matches!(i.op, Add | Mul | And | Or | Xor) && (self.konst(i.a).is_some() || self.konst(i.b).is_none() && self.number(i.a) > self.number(i.b)) { (i.a, i.b) = (i.b, i.a) }
        if i.op == Icmp && self.konst(i.a).is_some() && self.konst(i.b).is_none() {
            (i.a, i.b) = (i.b, i.a);
            i.cc = match i.cc { EQ | NE => i.cc, ULT => UGT, UGT => ULT, UGE => ULE, ULE => UGE, 12 => 15, 15 => 12, 13 => 14, _ => 13 };
        }
        let (ka, kb) = (self.konst(i.a), if i.op == Sym { None } else { self.konst(i.b) });
        let a = if i.a == NO { Ins::new(Trap, NO, NO, 0) } else { self.ins(i.a) };
        let inner = if i.op == Sym || a.op == Sym { None } else { self.konst(a.b) };
        if let (Some(x), Some(y)) = (ka, kb) {
            match i.op {
                Add => int!(x.wrapping_add(y)), Sub => int!(x.wrapping_sub(y)), Mul => int!(x.wrapping_mul(y)), And => int!(x & y), Or => int!(x | y), Xor => int!(x ^ y),
                Shl => int!(x << (y & 63)), Shr => int!((x as u64 >> (y & 63)) as i64), Sar => int!(x >> (y & 63)),
                Icmp => int!(match i.cc { EQ => x == y, NE => x != y, ULT => (x as u64) < y as u64, UGE => x as u64 >= y as u64, ULE => x as u64 <= y as u64, UGT => x as u64 > y as u64, 12 => x < y, 13 => x >= y, 14 => x <= y, _ => x > y } as i64),
                _ => {}
            }
        }
        if let Some(k) = kb {
            let mask = self.mask(i.a);
            match (i.op, k) {
                (Add | Or | Xor | Shl | Shr | Sar, 0) | (Mul | Div, 1) | (And, -1) => return i.a,
                (Mul | And, 0) => int!(0),
                (Sub, _) => again!(Add, i.a, self.int(k.wrapping_neg())),
                (Mul, 2..) if k & (k - 1) == 0 => again!(Shl, i.a, self.int(k.trailing_zeros() as i64)),
                // An odd one stands for the word at its address (code.rs).
                (Add, _) if a.op == Sym && a.imm & 1 == 0 => { let mut s = a; s.imm = s.imm.wrapping_add(k); return self.pure(s, loc) }
                (And, _) if mask & !(k as u64) == 0 => return i.a,
                (And, _) if matches!(a.op, Or | Xor) && inner.is_some_and(|c| c & k == 0) => again!(And, a.a, i.b),
                (Shl, 0..64) if matches!(a.op, Or | Xor) && inner.is_some_and(|c| c << k == 0) || a.op == And && inner.is_some_and(|c| c << k == -1 << k) => again!(Shl, a.a, i.b),
                (Shl, 16) if a.op == Sar && inner == Some(16) && self.low_zero(a.a) => return a.a,
                (Sar, 1..64) if a.op == Shl && inner == Some(k) && { let x = self.ins(a.a); x.op == Sar && self.konst(x.b).is_some_and(|n| (k..64).contains(&n)) } => return a.a,
                (Sar, 16) if a.op == Shl && inner == Some(16) && self.near(a.a).is_some() => return a.a,
                // A step from a tagged number that keeps its sign changes nothing but the number.
                (Or, _) if k == -1 << 48 && let Some((x, 0.., _)) = self.near(i.a) && self.signed(x).0 >= 0 && let w = self.ins(x) && w.op == Shl && self.konst(w.b) == Some(16) && self.bounds(w.a).0 >= k as u64 => again!(Add, w.a, a.b),
                // A tagged 48-bit number that was cut out and is tagged again.
                (Or, _) if k == -1 << 48 && let Some(x) = self.raised(i.a) && let w = self.ins(x) && w.op == Shl && self.konst(w.b) == Some(16) && self.bounds(w.a).0 >= k as u64 => return w.a,
                (Add | And | Or | Xor, _) if a.op == i.op && let Some(c) = inner => again!(i.op, a.a, self.int(match i.op { Add => c.wrapping_add(k), And => c & k, Or => c | k, _ => c ^ k })),
                (Icmp, _) => {
                    if matches!(i.cc, EQ | NE | 12..) && let Some(x) = self.raised(i.a) && let Some(n) = k.checked_mul(1 << 16).filter(|&n| i32::try_from(n).is_ok()) { (i.a, i.b) = (x, self.int(n)); return self.pure(i, loc) }
                    // A tagged 48-bit number is told from another by what is left once the tag is shifted out, when that is at hand.
                    if matches!(i.cc, EQ | NE) && k >> 48 == -1 && self.bounds(i.a).0 >= (-1i64 << 48) as u64 && i32::try_from(k << 16).is_ok() && let Some(&n) = self.consts.get(&16)
                        && let Some(&x) = self.seen.get(&(Shl, 0, self.number(i.a), self.number(n), 0)) && self.over(self.home[x as usize]) { (i.a, i.b) = (x, self.int(k << 16)); return self.pure(i, loc) }
                    if matches!(i.cc, EQ | NE) {
                        if let Some(&(c, at)) = self.equal.get(&self.number(i.a)) && self.over(at) { int!(((self.konst(c) == Some(k)) == (i.cc == EQ)) as i64) }
                        if mask & k as u64 != k as u64 { int!((i.cc == NE) as i64) }
                        if mask == 1 && (k == 0) == (i.cc == NE) { return i.a }
                        if mask == 1 && a.op == Icmp { let mut n = a; n.cc ^= 1; return self.pure(n, loc) }
                        // A tag over a value that has no bit of it.
                        if a.op == Or && let Some(c) = inner && self.mask(a.a) & c as u64 == 0 { if k & c != c { int!((i.cc == NE) as i64) } i.a = a.a; i.b = self.int(k ^ c); return self.pure(i, loc) }
                    }
                    if matches!(i.cc, ULT | UGE | ULE | UGT) {
                        let ((lo, hi), k) = (self.bounds(i.a), k as u64);
                        let (all, none) = if matches!(i.cc, ULT | UGE) { (hi < k, lo >= k) } else { (hi <= k, lo > k) };
                        if all || none { int!((all == matches!(i.cc, ULT | ULE)) as i64) }
                    }
                }
                _ => {}
            }
        }
        if i.op == Icmp && matches!(i.cc, EQ | NE) && a.op == Add && inner.is_some() && let y = self.ins(i.b) && y.op == Add && self.konst(y.b) == inner { return self.pure(Ins { a: a.a, b: y.a, ..i }, loc) }
        if i.op == Icmp && matches!(i.cc, EQ | NE | 12..) && i.a != i.b && let (Some(x), Some(y)) = (self.raised(i.a), self.raised(i.b)) { (i.a, i.b) = (x, y); return self.pure(i, loc) }
        if i.a == i.b { match i.op { Sub | Xor => int!(0), And | Or => return i.a, Icmp => int!(matches!(i.cc, EQ | UGE | ULE | 13 | 14) as i64), _ => {} } }
        match (i.op, a.op) { (ToF, ToI) | (ToI, ToF) => return a.a, _ => {} }
        let key = (i.op, i.cc, self.number(i.a), if i.op == Sym { i.b } else { self.number(i.b) }, i.imm);
        let old = self.seen.get(&key).copied().filter(|&w| self.over(self.home[w as usize]));
        // A step from one value and a constant is made again after a call rather than kept over it.
        let cheap = matches!(i.op, Add | And | Or | Xor | Shl | Shr | Sar | Icmp) && kb.is_some() && i.a != self.pin;
        if let Some(w) = old {
            if i.op == Sar && let Some(&(x, at)) = self.whole.get(&self.number(w)) && self.over(at) { return x }
            if !cheap || self.before[w as usize] == self.calls || matches!(i.op, Sym | Func) { return w }
            if i.op == Icmp && let Some(yes) = self.known(w) { int!(yes as i64) }
        }
        i.loc = loc;
        let v = match own { Some(v) => { self.f.ins[v as usize] = i; self.home[v as usize] = self.here; self.before[v as usize] = self.calls; v } None => self.add(i) };
        if let Some(w) = old { self.num[v as usize] = self.num[w as usize] }
        self.seen.insert(key, v);
        if !matches!(i.op, Sym | Func) { self.out.push(v) } else { self.home[v as usize] = 0 }
        v
    }

    /// Writes the replacements into every edge and drops the parameters that were replaced.
    fn finish(&mut self) {
        for x in 0..self.f.pool.len() { self.f.pool[x] = self.rep(self.f.pool[x]) }
        for b in 0..self.f.blocks.len() {
            let keep: Vec<bool> = self.f.blocks[b].params.iter().map(|&p| self.rep[p as usize] == p).collect();
            if b == self.f.order[0] as usize || !keep.contains(&false) { continue }
            for &(p, s) in &self.preds[b] {
                let Some(&e) = self.f.blocks[p as usize].succ.get(s as usize) else { continue };
                let xs: Vec<V> = self.f.args(e.args).iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
                let from = self.f.pool.len() as u32;
                self.f.pool.extend(xs);
                self.f.blocks[p as usize].succ[s as usize].args = (from, self.f.pool.len() as u32);
            }
            let mut n = 0;
            let params = std::mem::take(&mut self.f.blocks[b].params);
            self.f.blocks[b].params = params.into_iter().filter(|&p| self.rep[p as usize] == p).inspect(|&p| { self.f.ins[p as usize].imm = n; n += 1 }).collect();
        }
        let zero = self.track.then(|| self.pins.iter().map(|p| p.unwrap_or(0)).collect());
        self.f.pins = zero;
    }
}
