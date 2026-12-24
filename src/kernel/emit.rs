//! Machine code for the seed: forms in blocks, printed one by one. Each value has a place on the stack while it is read, and nothing is chosen well: QS (qc/kernel/qs-*.qc) prints every program.
use super::code::Arena;

pub type V = u32;
pub const NO: V = u32::MAX;
pub const ULT: u8 = 2;
pub const UGE: u8 = 3;
pub const EQ: u8 = 4;

#[derive(Clone, Copy, PartialEq)]
pub enum Op { Param, Const, Load, Kind, Store, Icmp, Add, Sub, And, Or, Xor, Shl, Shr, Sar, Call, Tail, Ret, Jump, Brif }

pub struct Ins { pub op: Op, pub a: V, pub b: V, pub cc: u8, pub imm: i64, pub args: Vec<V> }
#[derive(Default)]
pub struct Block { pub param: Option<V>, pub body: Vec<V>, pub to: Vec<(usize, Option<V>)>, pub cold: bool }
#[derive(Default)]
pub struct Func { pub params: Vec<V>, pub ins: Vec<Ins>, pub blocks: Vec<Block> }

const RAX: u8 = 0;
const RCX: u8 = 1;
/// Where a call's operands go: rdi, rsi, rdx, rcx.
const ARGS: [u8; 4] = [7, 6, 2, 1];

struct Out<'f> { f: &'f Func, bytes: Vec<u8>, slots: Vec<u32>, frame: i32, held: V, jumps: Vec<(usize, usize)> }

impl Out<'_> {
    fn put(&mut self, b: &[u8]) { self.bytes.extend(b) }
    fn word(&mut self, n: i32) { self.put(&n.to_le_bytes()) }
    /// OP with REG and N bytes past the register BASE.
    fn at(&mut self, op: &[u8], reg: u8, base: u8, n: i32) { self.put(&[0x48]); self.put(op); self.put(&[0x80 | reg << 3 | base]); if base == 4 { self.put(&[0x24]) } self.word(n) }
    fn slot(&mut self, op: u8, reg: u8, v: V) { let n = 8 * self.slots[v as usize] as i32; self.at(&[op], reg, 4, n) }
    fn get(&mut self, reg: u8, v: V) {
        let i = &self.f.ins[v as usize];
        if i.op != Op::Const { if reg != RAX || self.held != v { self.slot(0x8b, reg, v) } }
        else if let Ok(n) = u32::try_from(i.imm) { self.put(&[0xb8 | reg]); self.put(&n.to_le_bytes()) }
        else { let n = i.imm; self.put(&[0x48, 0xb8 | reg]); self.put(&n.to_le_bytes()) }
        if reg == RAX { self.held = v }
    }
    fn set(&mut self, v: V) { if self.slots[v as usize] != NO { self.slot(0x89, RAX, v) } self.held = v }
    fn room(&mut self, kind: u8) { self.put(&[0x48, 0x81, kind]); let n = self.frame; self.word(n) }
    fn jump(&mut self, op: &[u8], to: usize) { self.put(op); self.jumps.push((self.bytes.len(), to)); self.word(0) }
    fn call(&mut self, i: &Ins) { for (&x, r) in i.args.iter().zip(ARGS) { self.get(r, x) } self.get(RAX, i.a) }
}

/// The last form that reads each value, or none when a form of another block does.
fn places(f: &Func, order: &[usize]) -> (Vec<u32>, u32) {
    let (mut home, mut last) = (vec![usize::MAX; f.ins.len()], vec![0; f.ins.len()]);
    let mut wide = vec![false; f.ins.len()];
    for &v in &f.params { home[v as usize] = 0 }
    for (k, b) in f.blocks.iter().enumerate() { for &v in b.param.iter().chain(&b.body) { home[v as usize] = k } }
    let reads = |i: &Ins| [i.a, i.b].into_iter().chain(i.args.iter().copied()).filter(|&x| x != NO).collect::<Vec<_>>();
    for (k, b) in f.blocks.iter().enumerate() {
        for (at, &v) in b.body.iter().enumerate() { for x in reads(&f.ins[v as usize]) { last[x as usize] = at + 1; wide[x as usize] |= home[x as usize] != k } }
        for x in b.to.iter().filter_map(|t| t.1) { last[x as usize] = b.body.len() + 1; wide[x as usize] |= home[x as usize] != k }
    }
    let (mut slots, mut spare, mut n) = (vec![NO; f.ins.len()], Vec::new(), 0);
    let mut take = |v: V, spare: &mut Vec<u32>, slots: &mut Vec<u32>| slots[v as usize] = spare.pop().unwrap_or_else(|| { n += 1; n - 1 });
    for &v in f.params.iter().chain(f.blocks.iter().flat_map(|b| &b.param)) { take(v, &mut spare, &mut slots) }
    for &k in order { for &v in &f.blocks[k].body { if wide[v as usize] && f.ins[v as usize].op != Op::Const { take(v, &mut spare, &mut slots) } } }
    for &k in order {
        let b = &f.blocks[k];
        for (at, &v) in b.body.iter().enumerate() {
            for x in reads(&f.ins[v as usize]) { let i = x as usize; if last[i] == at + 1 && !wide[i] && f.ins[i].op != Op::Param && slots[i] != NO && home[i] == k { spare.push(slots[i]); last[i] = usize::MAX } }
            if last[v as usize] > 0 && !wide[v as usize] && f.ins[v as usize].op != Op::Const { take(v, &mut spare, &mut slots) }
        }
        for &v in &b.body { let i = v as usize; if last[i] == b.body.len() + 1 && !wide[i] && slots[i] != NO { spare.push(slots[i]) } }
    }
    (slots, n)
}

pub fn print(f: &Func, arena: &mut Arena) -> Result<usize, String> {
    let order: Vec<usize> = [false, true].into_iter().flat_map(|cold| (0..f.blocks.len()).filter(move |&k| f.blocks[k].cold == cold)).collect();
    let (slots, n) = places(f, &order);
    let mut o = Out { f, bytes: Vec::new(), slots, frame: 8 * (n | 1) as i32, held: NO, jumps: Vec::new() };
    let mut starts = vec![0; f.blocks.len()];
    o.room(0xec);
    for (&v, r) in f.params.iter().zip(ARGS) { o.slot(0x89, r, v) }
    for (at, &k) in order.iter().enumerate() {
        let (b, next) = (&f.blocks[k], order.get(at + 1).copied());
        starts[k] = o.bytes.len();
        o.held = NO;
        for (j, &v) in b.body.iter().enumerate() {
            let i = &f.ins[v as usize];
            match i.op {
                Op::Param | Op::Const => {}
                Op::Load => { o.get(RAX, i.a); o.at(&[0x8b], RAX, RAX, i.imm as i32); o.set(v) }
                Op::Kind => { o.get(RAX, i.a); o.at(&[0x0f, 0xb6], RAX, RAX, 0); o.set(v) }
                Op::Store => { o.get(RAX, i.a); o.get(RCX, i.b); o.at(&[0x89], RCX, RAX, i.imm as i32) }
                Op::Icmp => {
                    o.get(RAX, i.a);
                    o.get(RCX, i.b);
                    o.put(&[0x48, 0x39, 0xc8]);
                    if b.body.get(j + 1).is_none_or(|&n| f.ins[n as usize].op != Op::Brif) { o.put(&[0x0f, 0x90 | i.cc, 0xc0, 0x0f, 0xb6, 0xc0]); o.set(v) }
                }
                Op::Shl | Op::Shr | Op::Sar => { o.get(RAX, i.a); o.put(&[0x48, 0xc1, match i.op { Op::Shl => 0xe0, Op::Shr => 0xe8, _ => 0xf8 }, i.imm as u8]); o.set(v) }
                Op::Add | Op::Sub | Op::And | Op::Or | Op::Xor => {
                    o.get(RAX, i.a);
                    o.get(RCX, i.b);
                    o.put(&[0x48, match i.op { Op::Add => 0x01, Op::Sub => 0x29, Op::And => 0x21, Op::Or => 0x09, _ => 0x31 }, 0xc8]);
                    o.set(v)
                }
                Op::Call => { o.call(i); o.put(&[0xff, 0xd0]); o.set(v) }
                Op::Tail => { o.call(i); o.room(0xc4); o.put(&[0xff, 0xe0]) }
                Op::Ret => { o.get(RAX, i.a); o.room(0xc4); o.put(&[0xc3]) }
                Op::Jump => {
                    let (to, x) = b.to[0];
                    if let Some(x) = x { o.get(RAX, x); let p = f.blocks[to].param.expect("a parameter"); o.slot(0x89, RAX, p) }
                    if next != Some(to) { o.jump(&[0xe9], to) }
                }
                Op::Brif => {
                    let (cc, yes, no) = (f.ins[i.a as usize].cc, b.to[0].0, b.to[1].0);
                    if next == Some(yes) { o.jump(&[0x0f, 0x80 | cc ^ 1], no) } else { o.jump(&[0x0f, 0x80 | cc], yes); if next != Some(no) { o.jump(&[0xe9], no) } }
                }
            }
        }
    }
    for (at, to) in std::mem::take(&mut o.jumps) { let far = starts[to] as i32 - at as i32 - 4; o.bytes[at..at + 4].copy_from_slice(&far.to_le_bytes()) }
    arena.put(&o.bytes).map_err(|e| e.to_string())
}
