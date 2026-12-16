use std::cell::Cell;

use quench_lattice::{DepId, Deps, Fact, Interval, Kind, Lattice, Ty};
use quench_machine::{
    Binary, Callee, Compare, Machine, Place, Raise, Signature, Slot, Target, Unary,
};
use quench_repr::repr::Repr;

use crate::{Arena, BlockId, Facts, Language, Node, Session, representation};

/// A machine that records what the fold emits.
#[derive(Default)]
struct Record {
    values: u32,
    labels: Vec<usize>,
    log: Vec<String>,
}

impl Record {
    fn value(&mut self, what: String) -> u32 {
        self.log.push(what);
        self.values += 1;
        self.values
    }
}

impl Machine for Record {
    type Value = u32;
    type Label = u32;

    fn constant(&mut self, slot: Slot, bits: u64) -> u32 {
        self.value(format!("const {slot:?} {bits}"))
    }
    fn unary(&mut self, op: Unary, _: Slot, a: u32) -> u32 {
        self.value(format!("{op:?} v{a}"))
    }
    fn binary(&mut self, op: Binary, _: Slot, a: u32, b: u32) -> u32 {
        self.value(format!("{op:?} v{a} v{b}"))
    }
    fn compare(&mut self, op: Compare, _: Slot, a: u32, b: u32) -> u32 {
        self.value(format!("{op:?} v{a} v{b}"))
    }
    fn convert(&mut self, _: Slot, to: Slot, a: u32) -> u32 {
        self.value(format!("convert v{a} {to:?}"))
    }
    fn select(&mut self, _: Slot, c: u32, a: u32, b: u32) -> u32 {
        self.value(format!("select v{c} v{a} v{b}"))
    }
    fn allocate(&mut self, place: Place, bytes: u32) -> u32 {
        self.value(format!("allocate {place:?} {bytes}"))
    }
    fn load(&mut self, _: Place, _: Slot, base: u32, offset: i32) -> u32 {
        self.value(format!("load v{base}+{offset}"))
    }
    fn store(&mut self, _: Place, _: Slot, base: u32, offset: i32, value: u32) {
        self.log.push(format!("store v{base}+{offset} v{value}"));
    }
    fn label(&mut self, params: &[Slot]) -> u32 {
        self.labels.push(params.len());
        self.labels.len() as u32
    }
    fn enter(&mut self, label: u32) -> Vec<u32> {
        self.log.push(format!("L{label}:"));
        (0..self.labels[label as usize - 1])
            .map(|_| self.value(format!("param L{label}")))
            .collect()
    }
    fn jump(&mut self, to: Target<'_, Self>) {
        self.log.push(format!("jump L{}", to.label));
    }
    fn branch(&mut self, cond: u32, then: Target<'_, Self>, otherwise: Target<'_, Self>) {
        self.log.push(format!(
            "branch v{cond} L{} L{}",
            then.label, otherwise.label
        ));
    }
    fn switch(&mut self, _: u32, _: &[u32], _: u32) {}
    fn ret(&mut self, _: &[u32]) {}
    fn call(&mut self, callee: Callee<u32>, _: &Signature, _: &[u32]) -> Vec<u32> {
        vec![self.value(format!("call {callee:?}"))]
    }
    fn raise(&mut self, _: Raise<u32>, _: u32) {}
}

/// A toy language: integer rows, and deferred code that is a constant.
#[derive(Default)]
struct Toy {
    loads: Cell<u32>,
    specializations: Cell<u32>,
}

enum Op {
    Add,
    Less,
    Const(u64),
}

fn sig(params: &[Slot], results: &[Slot]) -> Signature {
    Signature {
        params: params.to_vec(),
        results: results.to_vec(),
    }
}

impl Language for Toy {
    type Row = Op;
    type Source = u64;
    type Error = ();

    fn lower<M: Machine>(
        &self,
        row: &Op,
        signature: &Signature,
        args: &[M::Value],
        m: &mut M,
    ) -> Vec<M::Value> {
        let slot = signature.params.first().copied().unwrap_or(Slot::I64);
        match row {
            Op::Add => vec![m.binary(Binary::Add, slot, args[0], args[1])],
            Op::Less => vec![m.compare(Compare::Less, slot, args[0], args[0]), args[0]],
            Op::Const(bits) => vec![m.constant(Slot::I64, *bits)],
        }
    }

    fn load(&self, source: &u64, arena: &mut Arena<Self>) -> Result<BlockId, ()> {
        self.loads.set(self.loads.get() + 1);
        Ok(arena.row(Op::Const(*source), sig(&[], &[Slot::I64])))
    }

    fn specialize(
        &self,
        arena: &mut Arena<Self>,
        block: BlockId,
        facts: &[Facts],
    ) -> Result<(BlockId, Deps), ()> {
        self.specializations.set(self.specializations.get() + 1);
        let params = facts.iter().map(|_| Slot::I32).collect::<Vec<_>>();
        let residual = arena.row(
            Op::Add,
            sig(&params, &arena.signature(block).results.clone()),
        );
        Ok((residual, Deps::of(DepId(5))))
    }
}

#[test]
fn compositions_fold_into_the_machine() {
    let mut arena = Arena::<Toy>::default();
    let add = arena.row(Op::Add, sig(&[Slot::I64, Slot::I64], &[Slot::I64]));
    let one = arena.row(Op::Const(1), sig(&[], &[Slot::I64]));
    let pair = arena.par(&[add, one]);
    let both = arena.seq(&[pair, add]);
    assert_eq!(arena.signature(both), &sig(&[Slot::I64; 2], &[Slot::I64]));
    let (toy, mut m) = (Toy::default(), Record::default());
    let out = Session {
        arena: &mut arena,
        language: &toy,
    }
    .fold::<Record>(both, &[10, 20], &mut m);
    assert_eq!(out, Ok(vec![3]));
    assert_eq!(m.log, ["Add v10 v20", "const I64 1", "Add v1 v2"]);
}

#[test]
fn choices_and_loops_become_labels() {
    let mut arena = Arena::<Toy>::default();
    let add = arena.row(Op::Add, sig(&[Slot::I64, Slot::I64], &[Slot::I64]));
    let choice = arena.choose(add, add);
    let less = arena.row(Op::Less, sig(&[Slot::I64], &[Slot::Bit, Slot::I64]));
    let looped = arena.repeat(less);
    let (toy, mut m) = (Toy::default(), Record::default());
    let mut session = Session {
        arena: &mut arena,
        language: &toy,
    };
    session.fold::<Record>(choice, &[0, 1, 2], &mut m).unwrap();
    session.fold::<Record>(looped, &[9], &mut m).unwrap();
    assert!(m.log.contains(&"branch v0 L2 L3".to_string()));
    assert_eq!(
        m.log
            .iter()
            .filter(|line| line.starts_with("jump L1"))
            .count(),
        2
    );
    assert!(
        m.log
            .iter()
            .any(|line| line.starts_with("branch") && line.ends_with("L4 L5"))
    );
}

#[test]
fn lazy_blocks_load_once_and_specializations_retire() {
    let mut arena = Arena::<Toy>::default();
    let deferred = arena.deferred(7, sig(&[], &[Slot::I64]));
    let add = arena.row(Op::Add, sig(&[Slot::I64, Slot::I64], &[Slot::I64]));
    let small = Facts::of(Fact::observed(Ty::int(Interval::point(1)), DepId(5)));
    let fast = arena.specialize(add, &[small.clone(), small.clone()]);
    assert_eq!(arena.specialize(add, &[small.clone(), small]), fast);
    assert_eq!(arena.signature(fast).params, [Slot::I32, Slot::I32]);
    let (toy, mut m) = (Toy::default(), Record::default());
    let mut session = Session {
        arena: &mut arena,
        language: &toy,
    };
    for _ in 0..2 {
        session.fold::<Record>(deferred, &[], &mut m).unwrap();
        session.fold::<Record>(fast, &[1, 2], &mut m).unwrap();
    }
    assert_eq!((toy.loads.get(), toy.specializations.get()), (1, 1));
    arena.retire(DepId(5));
    let Node::Lazy(lazy) = arena.node(fast) else {
        unreachable!("a specialization is lazy")
    };
    assert_eq!(arena.resolved(lazy), None);
    Session {
        arena: &mut arena,
        language: &toy,
    }
    .fold::<Record>(fast, &[1, 2], &mut m)
    .unwrap();
    assert_eq!(toy.specializations.get(), 2);
}

#[test]
fn representation_follows_the_type() {
    assert_eq!(
        representation(&Ty::int(Interval { lo: 0, hi: 99 })),
        Repr::I32
    );
    let wide = Ty::int(Interval {
        lo: 0,
        hi: i64::from(i32::MAX) + 1,
    });
    assert_eq!(representation(&wide), Repr::I64);
    let number = Ty::int(Interval::point(1)).join(&Ty::kind(Kind::Float));
    assert_eq!(representation(&number), Repr::F64);
    assert_eq!(
        representation(&number.join(&Ty::kind(Kind::Str))),
        Repr::Any
    );
    let small = Facts::of(Fact::constant(Ty::int(Interval::point(3))));
    assert_eq!((small.slot(), small.place()), (Slot::I32, Place::Heap));
}
