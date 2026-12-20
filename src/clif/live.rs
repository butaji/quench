//! Liveness of a region's registers at each cell's entry (region mode). A version of a cell is keyed
//! by the kinds of the registers live there (`Cx::version`): a register the cell's code never reads
//! before writing is dead at entry, so entries that differ only on it share one version.
//!
//! Also here: `may_point`, what a call's arguments say about the registers it may write (`Cx::call`
//! keeps the kinds of registers no pointer reaches).

use std::cell::Cell as Flag;
use std::collections::{BTreeMap, BTreeSet};
use crate::hash::FastMap;

use crate::block::{Atom, Ref};
use crate::clif::R;
use crate::clif::cx::revertible;
use crate::clif::host::Host;
use crate::clif::jit::cell;
use crate::clif::{OFFSET_OF, SIZE_OF, model::{Kind, Program}};
use crate::clif::region::RegionCell;

/// A set of registers, one bit each. Registers from 256 on are not kept apart: a set given one
/// holds every register (`all`), a frame never has that many.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct Regs([u64; 4]);

const CAP: usize = 256;

impl Regs {
    /// Every register: a dynamic exit reads them all.
    pub fn all() -> Regs {
        Regs([u64::MAX; 4])
    }

    fn one(r: usize) -> Regs {
        let mut s = Regs::default();
        s.insert(r);
        s
    }

    /// The registers from `first` on.
    fn from(first: usize) -> Regs {
        if first >= CAP {
            return Regs::all();
        }
        let mut s = Regs::default();
        for (i, w) in s.0.iter_mut().enumerate() {
            let lo = i * 64;
            if first <= lo {
                *w = u64::MAX;
            } else if first < lo + 64 {
                *w = u64::MAX << (first - lo);
            }
        }
        s
    }

    pub fn insert(&mut self, r: usize) {
        if r >= CAP {
            *self = Regs::all();
        } else {
            self.0[r / 64] |= 1 << (r % 64);
        }
    }

    pub fn contains(&self, r: usize) -> bool {
        if r >= CAP {
            return *self == Regs::all();
        }
        self.0[r / 64] >> (r % 64) & 1 == 1
    }

    /// The registers of the set, in order.
    pub fn iter(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(i, mut w)| {
            std::iter::from_fn(move || {
                (w != 0).then(|| {
                    let b = w.trailing_zeros() as usize;
                    w &= w - 1;
                    i * 64 + b
                })
            })
        })
    }

    pub fn union(self, o: Regs) -> Regs {
        Regs(std::array::from_fn(|i| self.0[i] | o.0[i]))
    }

    fn intersection(self, o: Regs) -> Regs {
        Regs(std::array::from_fn(|i| self.0[i] & o.0[i]))
    }

    /// The registers of `self` that are not in `killed`.
    fn minus(self, killed: Regs) -> Regs {
        Regs(std::array::from_fn(|i| self.0[i] & !killed.0[i]))
    }
}

/// Where a path leaves a block: on to the next cell of the sequence, to a region cell, or to a
/// dynamic continuation (a tail call, which reads every register).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Exit {
    Fall,
    Cell(u64),
    Dynamic,
}

/// What a Block does: the registers it reads before writing them (over its paths), and for each
/// exit the registers written on every path to it.
#[derive(Clone, Default)]
struct Sum {
    up: Regs,
    outs: BTreeMap<Exit, Regs>,
}

/// Records a path to `e` written `d`: two paths to one exit keep what both write.
fn put(outs: &mut BTreeMap<Exit, Regs>, e: Exit, d: Regs) {
    outs.entry(e).and_modify(|old| *old = old.intersection(d)).or_insert(d);
}

impl Sum {
    fn fall() -> Sum {
        Sum::exit(Exit::Fall)
    }

    fn exit(e: Exit) -> Sum {
        Sum { up: Regs::default(), outs: BTreeMap::from([(e, Regs::default())]) }
    }

    fn reads(up: Regs) -> Sum {
        Sum { up, ..Sum::fall() }
    }

    /// The continuation of `a` then `b`: `b` runs on the paths `a` falls through, after what they wrote.
    fn then(mut a: Sum, b: Sum) -> Sum {
        // `a` ends every path when it does not fall through: `b` is never reached.
        let Some(m) = a.outs.remove(&Exit::Fall) else { return a };
        // Writes common to every falling path are written before `b` reads: a sound under-approximation.
        a.up = a.up.union(b.up.minus(m));
        for (e, d) in b.outs {
            put(&mut a.outs, e, m.union(d));
        }
        a
    }

    fn join(mut a: Sum, b: Sum) -> Sum {
        a.up = a.up.union(b.up);
        for (e, d) in b.outs {
            put(&mut a.outs, e, d);
        }
        a
    }
}

/// Whether a value may be a pointer into the registers' frame: the frame's base or VM, a register
/// pointer, a temporary (it may hold one a call returned), a let-bound name or a load. Any other
/// value is a word of a register, a field or a constant.
pub fn may_point(host: &Host, prog: &Program, e: Ref) -> bool {
    if let Atom::Int(_) = prog.b.atom(e) {
        return false;
    }
    if let Some(s) = prog.b.sym(e) {
        return match s {
            "vm" | "base" => true,
            "cell" | "next" => false,
            _ => host.konst(s).is_none(),
        };
    }
    let Some(items) = prog.b.list(e) else { return true };
    let Some(head) = items.first().and_then(|&h| prog.b.sym(h)) else { return true };
    match head {
        "r" | "i" | "n" | "z" | "k" | "j" | "s" | OFFSET_OF | SIZE_OF => false,
        "p" | "t" | "let" | "load" | "load32" | "frozen" | "store" | "store32" | "fill" | "copy" => true,
        _ => items[1..].iter().any(|&a| may_point(host, prog, a)),
    }
}

/// Walks one cell's Block: the registers it reads, writes and exits by.
struct Walk<'a> {
    host: &'a Host,
    prog: &'a Program,
    addr: u64,
    /// The cell's words: its end, its constant word and its head (where a jump target sits).
    words: usize,
    konst_at: usize,
    /// The cells a dispatch may enter: the region's cells that have versions.
    targets: &'a BTreeSet<u64>,
    /// A register or memory word was written, or a call made, on the walk so far.
    wrote: Flag<bool>,
    /// What the frame's memory must hold (`Liveness::frame`): a cold handler's Blocks are walked as
    /// the code they are, and a restart reads these (the op's own reads); else both leave.
    restart: Option<&'a Regs>,
    /// The function makes closures: an upvalue may reach its registers, so code that only has the
    /// VM may read them.
    captures: bool,
    /// The registers a destination names on the walk so far.
    written: std::cell::RefCell<Regs>,
    /// The names `let` binds around the form walked, innermost last.
    lets: std::cell::RefCell<Vec<(&'a str, Ref)>>,
}

impl Walk<'_> {
    fn word(&self, w: usize) -> u64 {
        // SAFETY: the cell lies in the function's threaded code, final and alive for the region's
        // compilation; the word lies inside it.
        unsafe { *((self.addr as usize + w * size_of::<u64>()) as *const u64) }
    }

    /// A cell field read as `Cx::read_field` reads it in region mode, plus the leaf's offset.
    fn field(&self, items: &[Ref], signed: bool) -> Option<i64> {
        let p = self.prog;
        let f = self.host.field(p.sym(items[1]).ok()?)?;
        let at = (self.addr as i64 + f.offset as i64) as usize;
        // SAFETY: as `word`; the field lies inside the cell.
        let v = unsafe {
            match (f.bytes, signed) {
                (1, false) => *(at as *const u8) as i64,
                (1, true) => *(at as *const i8) as i64,
                (_, false) => (at as *const u16).read_unaligned() as i64,
                (_, true) => (at as *const i16).read_unaligned() as i64,
            }
        };
        Some(match items.get(2).map(|&o| p.b.atom(o)) {
            Some(Atom::Int(off)) => v.wrapping_add(off),
            _ => v,
        })
    }

    /// The register a `(r X [OFF])` or `(p X [OFF])` leaf names.
    fn reg(&self, items: &[Ref]) -> Option<usize> {
        self.field(items, false).map(|v| v as usize)
    }

    /// The constant a dispatch's pc is, when it is one a region can route.
    fn pc_const(&self, e: Ref) -> Option<u64> {
        let p = self.prog;
        if let Atom::Int(n) = p.b.atom(e) {
            return Some(n as u64);
        }
        if let Some(s) = p.b.sym(e) {
            return match s {
                "next" => Some(self.addr + (self.words * size_of::<u64>()) as u64),
                "cell" => Some(self.addr),
                _ => self.host.konst(s),
            };
        }
        let items = p.b.list(e)?;
        match p.b.sym(*items.first()?)? {
            "j" => Some(self.word(self.host.layout.head)),
            "k" => Some(self.word(self.konst_at)),
            "s" => Some(self.addr),
            _ => None,
        }
    }

    fn kind(&self, name: &str) -> Option<Kind> {
        self.prog.prims.get(name).map(|p| p.kind)
    }

    /// `walk` with the binding `(NAME EXPR)` in scope.
    fn bound(&self, binding: Ref, walk: impl FnOnce() -> Sum) -> Sum {
        let p = self.prog;
        let named = p.b.list(binding).and_then(|b| Some((p.b.sym(*b.first()?)?, *b.get(1)?)));
        if let Some(n) = named {
            self.lets.borrow_mut().push(n);
        }
        let s = walk();
        if named.is_some() {
            self.lets.borrow_mut().pop();
        }
        s
    }

    /// The register whose word the address `e` is, when it is a constant one into the frame.
    fn frame_reg(&self, e: Ref) -> Option<usize> {
        match self.value(e)? {
            (true, off) if off >= 0 && off % size_of::<u64>() as i64 == 0 => Some(off as usize / size_of::<u64>()),
            _ => None,
        }
    }

    /// The value of a static word expression: an offset from the frame's base (`true`) or an integer.
    fn value(&self, e: Ref) -> Option<(bool, i64)> {
        let p = self.prog;
        if let Atom::Int(n) = p.b.atom(e) {
            return Some((false, n));
        }
        if let Some(s) = p.b.sym(e) {
            // A bound name is its expression, in the scope it was bound in.
            let at = self.lets.borrow().iter().rposition(|(n, _)| *n == s);
            return match at {
                Some(i) => {
                    let inner = self.lets.borrow_mut().split_off(i);
                    let v = self.value(inner[0].1);
                    self.lets.borrow_mut().extend(inner);
                    v
                }
                None if s == "base" => Some((true, 0)),
                None => self.host.konst(s).map(|k| (false, k as i64)),
            };
        }
        let items = p.b.list(e)?;
        let head = p.b.sym(*items.first()?)?;
        match head {
            "n" => self.field(items, false).map(|v| (false, v)),
            "let" if items.len() == 3 => {
                let mut out = None;
                self.bound(items[1], || {
                    out = self.value(items[2]);
                    Sum::fall()
                });
                out
            }
            OFFSET_OF | SIZE_OF => {
                let key = items.iter().map(|&i| p.b.sym(i)).collect::<Option<Vec<_>>>()?.join(" ");
                self.host.konst(&key).map(|k| (false, k as i64))
            }
            "iadd" | "imul" if items.len() == 3 => {
                let ((fx, x), (fy, y)) = (self.value(items[1])?, self.value(items[2])?);
                match (head, fx, fy) {
                    ("iadd", _, _) if !(fx && fy) => Some((fx || fy, x.wrapping_add(y))),
                    ("imul", false, false) => Some((false, x.wrapping_mul(y))),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The writes of a destination leaf: its register, when it names one.
    fn def(&self, dst: Ref) -> Sum {
        self.wrote.set(true);
        let p = self.prog;
        let Some(items) = p.b.list(dst) else { return Sum::fall() };
        match (p.b.sym(items[0]), self.reg(items)) {
            (Some("r"), Some(r)) => Sum {
                outs: {
                    self.written.borrow_mut().insert(r);
                    BTreeMap::from([(Exit::Fall, Regs::one(r))])
                },
                ..Sum::default()
            },
            _ => Sum::fall(),
        }
    }

    /// A value's reads: its registers, the registers a pointer in it reaches.
    fn expr(&self, e: Ref, failed: bool) -> Sum {
        let p = self.prog;
        if let Atom::Int(_) = p.b.atom(e) {
            return Sum::fall();
        }
        if let Some(s) = p.b.sym(e) {
            return Sum::reads(if s == "base" || s == "vm" && self.vm_reads() { Regs::all() } else { Regs::default() });
        }
        let Some(items) = p.b.list(e) else { return Sum::exit(Exit::Dynamic) };
        let Some(head) = items.first().and_then(|&h| p.b.sym(h)) else { return Sum::exit(Exit::Dynamic) };
        match head {
            "prim" => match p.b.sym(items[1]) {
                Some(_) => self.call(&items[2..], failed),
                None => Sum::exit(Exit::Dynamic),
            },
            "let" => {
                let bound = p.b.list(items[1]).and_then(|b| b.get(1).copied());
                let v = bound.map_or_else(Sum::fall, |v| self.expr(v, failed));
                Sum::then(v, self.bound(items[1], || self.expr(items[2], failed)))
            }
            // A word stored at a constant offset into the frame is a write of its register.
            "store" if let Some(r) = self.frame_reg(items[1]) => {
                let s = items.get(2).map_or_else(Sum::fall, |&v| self.expr(v, failed));
                self.wrote.set(true);
                self.written.borrow_mut().insert(r);
                Sum::then(s, Sum { outs: BTreeMap::from([(Exit::Fall, Regs::one(r))]), ..Sum::default() })
            }
            // A word loaded at a constant offset into the frame is a read of its register.
            "load" if let Some(r) = self.frame_reg(items[1]) => Sum::reads(Regs::one(r)),
            OFFSET_OF | SIZE_OF => Sum::fall(),
            h if h.len() == 1 => match (h, self.reg(items)) {
                ("r", Some(r)) => Sum::reads(Regs::one(r)),
                ("r", None) => Sum::reads(Regs::all()),
                ("p", r) => Sum::reads(Regs::from(r.unwrap_or(0))),
                _ => Sum::fall(),
            },
            _ => self.all(&items[1..], failed),
        }
    }

    /// The reads of values evaluated in order.
    fn all(&self, es: &[Ref], failed: bool) -> Sum {
        es.iter().fold(Sum::fall(), |s, &e| Sum::then(s, self.expr(e, failed)))
    }

    /// A call of shim `name` on `args`: a restart in its `_full` copy when a guard failed and
    /// nothing was written (a tail call), then the reads of its arguments, and the registers a
    /// pointer argument reaches (read and written, the written ones not killed).
    fn call(&self, args: &[Ref], failed: bool) -> Sum {
        let mut s = Sum::fall();
        if failed && !self.wrote.get() {
            match self.restart {
                Some(up) => s = Sum::reads(*up),
                None => {
                    s.outs.insert(Exit::Dynamic, Regs::default());
                }
            }
        }
        s = Sum::then(s, self.all(args, failed));
        let low = args.iter().filter(|&&a| may_point(self.host, self.prog, a) && (self.vm_reads() || self.prog.b.sym(a) != Some("vm"))).map(|&a| self.low(a)).min();
        if let Some(low) = low {
            s = Sum::then(s, Sum::reads(Regs::from(low)));
        }
        self.wrote.set(true);
        s
    }

    /// Whether code given the VM alone may read or write the registers: only where an upvalue may
    /// point into the frame (`captures`).
    fn vm_reads(&self) -> bool {
        self.captures
    }

    /// The lowest register a pointer value reaches: its `(p X)` leaves, else the frame's start.
    fn low(&self, e: Ref) -> usize {
        let p = self.prog;
        match p.b.list(e) {
            Some(items) if p.b.sym(items[0]) == Some("p") => self.reg(items).unwrap_or(0),
            Some(items) => items[1..].iter().filter(|&&a| may_point(self.host, p, a)).map(|&a| self.low(a)).min().unwrap_or(0),
            None => 0,
        }
    }

    /// A Block: its statements in order, its guards and their arms.
    fn block(&self, b: Ref, failed: bool) -> Sum {
        let p = self.prog;
        let Some(items) = p.b.list(b) else { return Sum::exit(Exit::Dynamic) };
        let Some(head) = items.first().and_then(|&h| p.b.sym(h)) else { return Sum::exit(Exit::Dynamic) };
        match head {
            "seq" => items[1..].iter().fold(Sum::fall(), |s, &x| Sum::then(s, self.block(x, failed))),
            "if" | "or" => {
                let (then, other) = if head == "if" { (items.get(2), items.get(3)) } else { (None, items.get(2)) };
                let guard = self.guard(items[1], failed);
                let t = then.map_or_else(Sum::fall, |&x| self.block(x, failed));
                let e = other.map_or_else(Sum::fall, |&x| self.block(x, true));
                Sum::then(guard, Sum::join(t, e))
            }
            "rt" if self.restart.is_some() => items[1..].iter().fold(Sum::fall(), |s, &x| Sum::then(s, self.block(x, true))),
            "rt" => Sum::exit(Exit::Dynamic),
            "prim" => self.stmt(&items[1..], failed),
            "let" => {
                let bound = p.b.list(items[1]).and_then(|b| b.get(1).copied());
                let v = bound.map_or_else(Sum::fall, |v| self.expr(v, failed));
                Sum::then(v, self.bound(items[1], || self.block(items[2], failed)))
            }
            "set" => {
                let v = self.expr(items[2], failed);
                let w1 = items.get(3).map_or_else(Sum::fall, |&e| self.expr(e, failed));
                Sum::then(Sum::then(v, w1), self.def(items[1]))
            }
            "do" => self.expr(items[1], failed),
            _ => Sum::exit(Exit::Dynamic),
        }
    }

    /// The reads of a guard: a test's or an option's call (an option's destination is written on
    /// one arm only, not killed), or a value's.
    fn guard(&self, g: Ref, failed: bool) -> Sum {
        let p = self.prog;
        if p.head(g) != Some("prim") {
            return self.expr(g, failed);
        }
        let Some(items) = p.b.list(g) else { return Sum::exit(Exit::Dynamic) };
        let Some(name) = p.b.sym(items[1]) else { return Sum::exit(Exit::Dynamic) };
        match self.kind(name) {
            Some(Kind::Test) => self.call(&items[2..], failed),
            Some(Kind::Opt) => self.call(&items[3..], failed),
            Some(Kind::Refine) => Sum::fall(),
            _ => Sum::exit(Exit::Dynamic),
        }
    }

    /// A `prim` statement: its arguments and destination as `Cx::prim` reads them.
    fn stmt(&self, items: &[Ref], failed: bool) -> Sum {
        let p = self.prog;
        let Some(name) = p.b.sym(items[0]) else { return Sum::exit(Exit::Dynamic) };
        let args = &items[1..];
        match self.kind(name) {
            Some(Kind::Val | Kind::Try | Kind::Frame) => match args.first() {
                Some(&dst) => Sum::then(self.call(&args[1..], failed), self.def(dst)),
                None => Sum::exit(Exit::Dynamic),
            },
            Some(Kind::Act | Kind::Sync | Kind::TryAct) => self.call(args, failed),
            Some(Kind::End) => self.end(name, args, failed),
            _ => Sum::exit(Exit::Dynamic),
        }
    }

    /// `goto PC` (a region cell's entry when its pc is a constant of the region), `enter` (a dynamic
    /// continuation), and `done` or `leave` (the chain ends; after `leave`, the frame returned).
    fn end(&self, name: &str, args: &[Ref], failed: bool) -> Sum {
        // No register is read after: the handler returns.
        if let "done" | "leave" = name {
            return Sum { outs: BTreeMap::new(), ..Sum::default() };
        }
        let Some(&pc) = args.first() else { return Sum::exit(Exit::Dynamic) };
        let reads = self.expr(pc, failed);
        let exits = match name {
            "goto" => self.pcs(pc, &[]).map_or_else(|| Sum::exit(Exit::Dynamic), |pcs| {
                pcs.into_iter().map(|a| Sum::exit(if self.targets.contains(&a) { Exit::Cell(a) } else { Exit::Dynamic })).reduce(Sum::join).unwrap_or_else(|| Sum::exit(Exit::Dynamic))
            }),
            _ => Sum::exit(Exit::Dynamic),
        };
        Sum::then(reads, exits)
    }

    /// The constant pcs a jump target may be: its own, or each one a select between targets
    /// chooses (a conditional jump's taken and fall-through cells), through the names `let` binds.
    fn pcs(&self, e: Ref, names: &[(&str, Ref)]) -> Option<Vec<u64>> {
        let p = self.prog;
        if let Some(s) = p.b.sym(e)
            && let Some(&(_, v)) = names.iter().rev().find(|(n, _)| *n == s)
        {
            return self.pcs(v, names);
        }
        if let Some(a) = self.pc_const(e) {
            return Some(vec![a]);
        }
        let items = p.b.list(e)?;
        match (p.b.sym(*items.first()?)?, items.len()) {
            ("select", 4) => {
                let mut x = self.pcs(items[2], names)?;
                x.extend(self.pcs(items[3], names)?);
                Some(x)
            }
            ("let", 3) => {
                let bind = p.b.list(items[1])?;
                let mut inner = names.to_vec();
                inner.push((p.b.sym(*bind.first()?)?, *bind.get(1)?));
                self.pcs(items[2], &inner)
            }
            _ => None,
        }
    }
}

/// The registers live at each region cell's entry, two ways.
pub struct Liveness {
    /// Read before written by the region's own code: what a version's kinds and Variables are
    /// keyed by. Any register dropped from a key is checked or loaded as before, so an
    /// approximation costs versions, not correctness.
    pub kinds: FastMap<u64, Regs>,
    /// Read before written by anything, the code after a dynamic exit reading every register: a
    /// dirty register (`cx::Frame`) not live here is never read again, and its store is dropped.
    pub frame: FastMap<u64, Regs>,
    /// The registers some destination of the region names: the ones its code may hold dirty.
    pub written: Regs,
    /// The cells entered from outside the region's code, besides the function's first: the loop
    /// heads (the running frame enters its loop there).
    pub entries: BTreeSet<u64>,
    /// The function makes closures: an upvalue may reach its registers.
    pub captures: bool,
}

/// Both liveness maps of a region's cells (`Liveness`).
pub fn analyze(host: &Host, prog: &Program, cells: &[RegionCell]) -> R<Liveness> {
    let (written, entries) = (std::cell::RefCell::new(Regs::default()), std::cell::RefCell::new(BTreeSet::new()));
    let kinds = fixpoint(host, prog, cells, false, &written, &entries)?;
    let frame = fixpoint(host, prog, cells, true, &written, &entries)?;
    let captures = cells.iter().any(|c| c.op.starts_with("Closure"));
    let written = written.into_inner();
    Ok(Liveness { kinds, frame, written, entries: entries.into_inner(), captures })
}

/// The registers each cell of a region may read before writing, live at its entry: a fixed point
/// over the region's dispatches (a cell's exits are the cells its Block dispatches to, and the
/// dynamic continuations, which read every register when `memory`, else none).
fn fixpoint(host: &Host, prog: &Program, cells: &[RegionCell], memory: bool, written: &std::cell::RefCell<Regs>, entries: &std::cell::RefCell<BTreeSet<u64>>) -> R<FastMap<u64, Regs>> {
    let targets: BTreeSet<u64> = cells.iter().filter(|c| !revertible(&c.op)).map(|c| c.addr as u64).collect();
    let captures = cells.iter().any(|c| c.op.starts_with("Closure"));
    let mut sums: Vec<(u64, Sum)> = Vec::with_capacity(cells.len());
    for c in cells {
        let body = prog.op(&c.op).ok_or_else(|| format!("no Block for {}", c.op))?;
        let cl = cell(host, prog, body);
        let walk = |restart: Option<&Regs>| {
            let w = Walk { host, prog, addr: c.addr as u64, words: c.words, konst_at: cl.konst_at, targets: &targets, wrote: Flag::new(false), restart, captures, written: std::cell::RefCell::new(Regs::default()), lets: std::cell::RefCell::new(Vec::new()) };
            let s = w.block(body, false);
            let wrote = w.written.into_inner();
            let mut all = written.borrow_mut();
            *all = all.union(wrote);
            s
        };
        // A restart runs the op again from its start: it reads what the op reads.
        let mut s = match memory {
            true => {
                let up = walk(Some(&Regs::default())).up;
                walk(Some(&up))
            }
            false => walk(None),
        };
        // Falling off a cell dispatches the next one, which is a region cell or a tail call.
        if let Some(fall) = s.outs.remove(&Exit::Fall) {
            let next = c.addr as u64 + (c.words * size_of::<u64>()) as u64;
            let e = if targets.contains(&next) { Exit::Cell(next) } else { Exit::Dynamic };
            put(&mut s.outs, e, fall);
        }
        let at = c.addr as u64;
        entries.borrow_mut().extend(s.outs.keys().filter_map(|e| match e {
            Exit::Cell(a) if *a <= at => Some(*a),
            _ => None,
        }));
        sums.push((at, s));
    }
    let mut live: FastMap<u64, Regs> = sums.iter().map(|(a, _)| (*a, Regs::default())).collect();
    loop {
        let mut changed = false;
        for (addr, s) in &sums {
            let mut next = s.up;
            for (e, killed) in &s.outs {
                let at = match e {
                    // Kinds matter only to the region's own code: what runs after a dynamic exit
                    // (or at a cell outside the region) re-enters through the switch with no
                    // kinds assumed, so it reads none of them.
                    Exit::Cell(a) => live.get(a).copied().unwrap_or_default(),
                    Exit::Dynamic if memory => Regs::all(),
                    Exit::Dynamic | Exit::Fall => Regs::default(),
                };
                next = next.union(at.minus(*killed));
            }
            if live.get(addr) != Some(&next) {
                live.insert(*addr, next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(live)
}
