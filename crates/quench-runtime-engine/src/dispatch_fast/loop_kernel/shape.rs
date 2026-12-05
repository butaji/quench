//! A loop kernel's shape: the loop's body as a dataflow graph over columns, found by two
//! symbolic passes over the body (`Shape::of`).
use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use graph::Graph;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

/// Most operations a kernel keeps (columns of scratch).
const MAX_NODES: usize = 96;
/// Most recurrences, scalars and affine values a kernel keeps.
const MAX_SLOTS: usize = 32;
/// The largest integer constant an affine value steps by (`i + 4`, `i - 65536`).
const MAX_AFFINE_STEP: f64 = 65536.0;

/// An operand as one iteration of the kernel reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Arg {
    /// An operation's result: its column.
    Col(u16),
    /// A recurrence's value at the iteration's start.
    Phi(u8),
    /// A Number the whole run reads: a constant or an unwritten register.
    Scalar(u8),
    /// An affine value (`Affine`).
    Affine(u8),
}

impl Arg {
    /// Whether the operand is a column or a scalar: read from storage, not a recurrence or an
    /// affine value.
    pub(crate) fn is_column_or_scalar(self) -> bool {
        matches!(self, Self::Col(_) | Self::Scalar(_))
    }
}

/// `register + offset + step * k` at iteration `k`, `register` an induction (with its step)
/// or an unwritten register (step 0); the register holds an int32 at entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Affine {
    pub(crate) register: u16,
    pub(crate) offset: i32,
    pub(crate) step: Stride,
}

/// An induction's step: a constant, or an unwritten register's int32 value at entry, maybe
/// negated (`i -= height`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stride {
    Const(i32),
    Register(u16, bool),
}

impl Stride {
    /// The constant step, if it is one.
    pub(crate) fn constant(self) -> Option<i32> {
        match self {
            Stride::Const(step) => Some(step),
            Stride::Register(..) => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]  // AUDIT(TOD-2539 #49) open work order (do it, then delete this comment; never delete it unfixed): Replace NodeOp, SymOp and WordOp with one number-op type derived from staged BinaryClass; delete their converters.
pub(crate) enum NodeOp {
    Arith(NumberArithmetic),
    Bits(NumberBitwise),
    /// `bases[base][affines[index]]`, decoded.
    Load {
        base: u8,
        index: u8,
    },
    /// An affine operand of arithmetic, as a column.
    Iota {
        index: u8,
    },
    /// A relation of two Numbers as 1 (holds) or 0: a branch's condition in the body, which
    /// the body's predicated writes read (`Graph::pass`).
    Cmp(NumberRelation),
}

impl NodeOp {
    /// Whether the node is an operator over its two operands (arithmetic, bitwise or a
    /// relation), as opposed to a load or an affine column.
    pub(crate) fn is_operator(self) -> bool {
        matches!(self, Self::Arith(_) | Self::Bits(_) | Self::Cmp(_))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Node {
    pub(crate) op: NodeOp,
    pub(crate) a: Arg,
    pub(crate) b: Arg,
    /// Reads a recurrence, directly or through another node: runs in the scalar pass.
    pub(crate) seq: bool,
    /// Reads only scalars: computed once at entry as a scalar, never as a column.
    pub(crate) hoisted: bool,
    /// No recurrence, store or final value reads it: never computed (a branch's untaken
    /// predicate, a select's unused half).
    pub(crate) dead: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Store {
    pub(crate) base: u8,
    pub(crate) index: u8,
    pub(crate) value: Arg,
    /// Its position among the body's accesses.
    pub(crate) order: u16,
}

/// Where a scalar comes from.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Scalar {
    Const(f64),
    Register(u16),
    /// A captured binding, read once at entry (`Sym::Capture`).
    Capture(u32),
    /// `register.length` when the atom is `length` and the register an array or a string,
    /// whose length no kernel body changes; any other field declines the run.
    Length {
        register: u16,
        atom: u32,
    },
    /// Loop-invariant arithmetic over earlier scalars, computed once at entry.
    Computed {
        op: NodeOp,
        a: u8,
        b: u8,
    },
}

/// A loop kernel's shape (module documentation).
pub(crate) struct Shape {
    /// `affines[counter] REL scalars[bound]` is the loop's test.
    pub(crate) counter: u8,
    pub(crate) relation: NumberRelation,
    pub(crate) bound: u8,
    pub(crate) scalars: Vec<Scalar>,
    pub(crate) affines: Vec<Affine>,
    pub(crate) bases: Vec<u16>,
    pub(crate) nodes: Vec<Node>,
    /// Which nodes depend on a recurrence, in body order: the scalar pass.
    pub(crate) seq: Vec<u16>,
    pub(crate) stores: Vec<Store>,
    /// Loads (node, access order).
    pub(crate) loads: Vec<(u16, u16)>,
    /// Recurrence registers and their values at an iteration's end.
    pub(crate) phis: Vec<(u16, Arg)>,
    /// Inductions and their steps.
    pub(crate) inductions: Vec<(u16, Stride)>,
    /// The other registers the body writes, with their values at an iteration's end.
    pub(crate) temps: Vec<(u16, Arg)>,
    /// Registers the body writes on some paths only (under a branch) and no path past it reads:
    /// they keep no final value, so the kernel holds only where they are dead past the loop.
    pub(crate) guarded: Vec<u16>,
}

impl Shape {
    /// The constant scalar `slot` holds, if it holds a constant.
    pub(crate) fn scalar_constant(&self, slot: u8) -> Option<f64> {
        match self.scalars[usize::from(slot)] {
            Scalar::Const(value) => Some(value),
            _ => None,
        }
    }
}

impl Scalar {
    /// Whether two entry reads read the same value.
    fn same_read(self, other: Self) -> bool {
        match (self, other) {
            (Self::Capture(a), Self::Capture(b)) => a == b,
            (
                Self::Length {
                    register: a,
                    atom: x,
                },
                Self::Length {
                    register: b,
                    atom: y,
                },
            ) => a == b && x == y,
            _ => false,
        }
    }
}

/// A value during the symbolic passes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sym {
    Node(u16),
    Phi(u16),
    Const(f64),
    Affine(u16, i32),
    /// An induction stepped by an unwritten register (`Stride::Register`).
    Strided(u16, u16, bool),
    /// A captured binding's value (a `LoadCapture` immediate): the body runs no code that
    /// could assign it.
    Capture(u32),
    /// A field of an unwritten register, by atom: read once at entry, which holds only for an
    /// array's or a string's `length` (`Scalar::Length`).
    Field(u16, u32),
    /// A register written on one path of the body only, read past that path: its value there is
    /// the register's on the other path, which no column holds.
    Poison,
}

/// A symbolic pass's operation, before lowering.
#[derive(Clone, Copy, Debug, PartialEq)]  // AUDIT(TOD-2539 #49) open work order (do it, then delete this comment; never delete it unfixed): Replace SymOp with the one number-op type derived from staged BinaryClass; delete its converter to and from NodeOp.
enum SymOp {
    Arith(NumberArithmetic),
    Bits(NumberBitwise),
    Load { base: u16, index: (u16, i32) },
    Iota { index: (u16, i32) },
    Cmp(NumberRelation),
}

/// Which registers pass 1 found inductions: written, and their value at the end is the register
/// itself plus a step (`i += 1`, `i -= h`).
fn inductions_found(file: &[Sym], written: &[bool]) -> Vec<bool> {
    (0..file.len())
        .map(|register| {
            written[register]
                && match file[register] {
                    Sym::Affine(r, step) => usize::from(r) == register && step != 0,
                    Sym::Strided(r, _, _) => usize::from(r) == register,
                    _ => false,
                }
        })
        .collect()
}

/// An affine value plus or minus an integer constant, as the staged int32 row computes it: the
/// row's checked result stays affine, and an overflowing one leaves the form.
fn shifted(kind: SymOp, a: Sym, b: Sym) -> Option<Sym> {
    let integer = |sym: Sym| match sym {
        Sym::Const(value) if value.fract() == 0.0 && value.abs() <= MAX_AFFINE_STEP => {
            Some(value as i32)
        }
        _ => None,
    };
    let (register, offset, other, operation) = match (kind, a, b) {
        (SymOp::Arith(operation @ NumberArithmetic::Add), Sym::Affine(register, offset), other)
        | (SymOp::Arith(operation @ NumberArithmetic::Add), other, Sym::Affine(register, offset)) => {
            (register, offset, other, operation)
        }
        (
            SymOp::Arith(operation @ NumberArithmetic::Subtract),
            Sym::Affine(register, offset),
            other,
        ) => (register, offset, other, operation),
        _ => return None,
    };
    let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
    let (word, overflowed) = quench_runtime::staged::NumericStage::int_arithmetic(
        &mut stage,
        operation,
        u64::from(offset as u32),
        u64::from(integer(other)? as u32),
    );
    (!overflowed).then(|| Sym::Affine(register, word as u32 as i32))
}

/// The staged operation `instruction` denotes, if its decoder has one (`Operation::decode`).
fn staged_operation(
    instruction: WideInstruction,
) -> Option<quench_runtime::staged::Operation<(), ()>> {
    quench_runtime::staged::Operation::decode(
        instruction,
        quench_runtime::staged::DecodeContext::EMPTY,
    )
}

/// Whether `instruction` writes a numeric local besides its result, which no kernel models.
// HAND-WRITTEN [Operation ElementWrite]
// Why: checks the ElementWrite operation to decide whether an instruction writes a local register.
// Delete by: a writes query on the staged row (staged/effects.rs) should answer, with no opcode match here.
fn writes_local(instruction: WideInstruction) -> bool {
    let stores = quench_runtime::staged::meaning_facts::is_element_write_operation(
        staged_operation(instruction).as_ref(),
    );
    !stores
        && !quench_runtime::staged::does_nothing(instruction.op())
        && instruction.numeric_local_target().is_some()
}

/// The registers `body` writes.
fn written(body: &[WideInstruction], registers: usize) -> Option<Vec<bool>> {
    let mut written = vec![false; registers];
    for instruction in body {
        for register in instruction.written_registers() {
            *written.get_mut(usize::from(register))? = true;
        }
    }
    Some(written)
}

/// The relation with its operands swapped.
fn flipped(relation: NumberRelation) -> Option<NumberRelation> {
    Some(match relation {
        NumberRelation::LessThan => NumberRelation::GreaterThan,
        NumberRelation::LessEqual => NumberRelation::GreaterEqual,
        NumberRelation::GreaterThan => NumberRelation::LessThan,
        NumberRelation::GreaterEqual => NumberRelation::LessEqual,
        _ => return None,
    })
}

impl Shape {
    /// The shape of the loop whose backward jump at `backedge` goes to `header`, if it has a
    /// kernel: `header..test` recomputes values before the test, `test` leaves the loop to
    /// just past the jump, and `test + 1..backedge` is the body.
    pub(crate) fn of(
        decoded: &[WideInstruction],
        constants: &[Value],
        registers: usize,
        header: usize,
        backedge: usize,
    ) -> Option<Self> {
        let leaves = |instruction: &WideInstruction| instruction.op().control_flow_layout().jumps();
        let test = header + decoded[header..backedge].iter().position(leaves)?;
        let (pre, body) = (&decoded[header..test], &decoded[test + 1..backedge]);
        let jump = decoded[test];
        if !quench_runtime::staged::compare_jump(jump.op())
            || jump.jump_target() as usize != backedge + 1
        {
            return None;
        }
        let relation = NumberRelation::from_operator(jump.binary_operator_field())?;
        let written = written(&decoded[header..backedge], registers)?;
        // Pass 1: every register as its own start value finds the inductions.
        let identity: Vec<Sym> = (0..registers as u16)
            .map(|register| Sym::Affine(register, 0))
            .collect();
        let all = vec![true; registers];
        let mut first = Graph::new(constants, &all, &written);
        let mut file = identity.clone();
        first.pass(pre, header, &mut file)?;
        first.pass(body, test + 1, &mut file)?;
        let induction = inductions_found(&file, &written);
        // Pass 2: recurrences start as `Phi`.
        let mut file: Vec<Sym> = identity
            .iter()
            .enumerate()
            .map(|(register, &sym)| {
                if written[register] && !induction[register] {
                    Sym::Phi(register as u16)
                } else {
                    sym
                }
            })
            .collect();
        let mut graph = Graph::new(constants, &induction, &written);
        graph.pass(pre, header, &mut file)?;
        let left = graph.operand(&file, jump.operand_b())?;
        let right = graph.operand(&file, jump.operand_c())?;
        graph.pass(body, test + 1, &mut file)?;
        Lowering::new(&induction, &written).lower(graph, &file, (left, relation, right))
    }
}

/// Lowers a pass's graph to a `Shape`: symbolic values to slots.
struct Lowering<'a> {
    induction: &'a [bool],
    written: &'a [bool],
    scalars: Vec<Scalar>,
    affines: Vec<Affine>,
    bases: Vec<u16>,
    phis: Vec<u16>,
    /// The scalar slot of each node hoisted so far.
    hoisted: Vec<Option<u8>>,
}

impl<'a> Lowering<'a> {
    fn new(induction: &'a [bool], written: &'a [bool]) -> Self {
        Self {
            induction,
            written,
            scalars: Vec::new(),
            affines: Vec::new(),
            bases: Vec::new(),
            phis: Vec::new(),
            hoisted: Vec::new(),
        }
    }

    fn slot<T: PartialEq>(list: &mut Vec<T>, item: T) -> Option<u8> {
        let index = list
            .iter()
            .position(|known| *known == item)
            .unwrap_or_else(|| {
                list.push(item);
                list.len() - 1
            });
        u8::try_from(index)
            .ok()
            .filter(|&index| usize::from(index) < MAX_SLOTS)
    }

    fn affine(&mut self, (register, offset): (u16, i32)) -> Option<u8> {
        let step = if self.induction[usize::from(register)] {
            Stride::Const(0) // filled from the inductions in `lower`
        } else if self.written[usize::from(register)] {
            return None;
        } else {
            Stride::Const(0)
        };
        Self::slot(
            &mut self.affines,
            Affine {
                register,
                offset,
                step,
            },
        )
    }

    fn base(&mut self, register: u16) -> Option<u8> {
        Self::slot(&mut self.bases, register)
    }

    fn arg(&mut self, sym: Sym) -> Option<Arg> {
        Some(match sym {
            Sym::Node(id) => match self.hoisted.get(usize::from(id)).copied().flatten() {
                Some(slot) => Arg::Scalar(slot),
                None => Arg::Col(id),
            },
            Sym::Phi(register) => Arg::Phi(Self::slot(&mut self.phis, register)?),
            Sym::Const(value) => {
                let index = self.scalars.len();
                self.scalars.push(Scalar::Const(value));
                Arg::Scalar(
                    u8::try_from(index)
                        .ok()
                        .filter(|&i| usize::from(i) < MAX_SLOTS)?,
                )
            }
            Sym::Affine(register, 0) if !self.written[usize::from(register)] => {
                let index = self
                    .scalars
                    .iter()
                    .position(|s| matches!(s, Scalar::Register(r) if *r == register));
                let index = index.unwrap_or_else(|| {
                    self.scalars.push(Scalar::Register(register));
                    self.scalars.len() - 1
                });
                Arg::Scalar(
                    u8::try_from(index)
                        .ok()
                        .filter(|&i| usize::from(i) < MAX_SLOTS)?,
                )
            }
            Sym::Affine(register, offset) => Arg::Affine(self.affine((register, offset))?),
            Sym::Capture(imm) => self.scalar(Scalar::Capture(imm))?,
            Sym::Field(register, atom) => self.scalar(Scalar::Length { register, atom })?,
            Sym::Strided(..) | Sym::Poison => return None,
        })
    }

    /// The slot of an entry-read scalar, shared by its reads.
    fn scalar(&mut self, scalar: Scalar) -> Option<Arg> {
        let index = self
            .scalars
            .iter()
            .position(|known| known.same_read(scalar))
            .unwrap_or_else(|| {
                self.scalars.push(scalar);
                self.scalars.len() - 1
            });
        Some(Arg::Scalar(
            u8::try_from(index)
                .ok()
                .filter(|&i| usize::from(i) < MAX_SLOTS)?,
        ))
    }

    fn node(&mut self, (op, a, b): (SymOp, Sym, Sym)) -> Option<Node> {
        let op = match op {
            SymOp::Arith(arith) => NodeOp::Arith(arith),
            SymOp::Bits(bits) => NodeOp::Bits(bits),
            SymOp::Load { base, index } => NodeOp::Load {
                base: self.base(base)?,
                index: self.affine(index)?,
            },
            SymOp::Iota { index } => NodeOp::Iota {
                index: self.affine(index)?,
            },
            SymOp::Cmp(relation) => NodeOp::Cmp(relation),
        };
        let (a, b) = match op {
            NodeOp::Arith(_) | NodeOp::Bits(_) | NodeOp::Cmp(_) => (self.arg(a)?, self.arg(b)?),
            _ => (Arg::Scalar(0), Arg::Scalar(0)),
        };
        // Arithmetic over scalars alone is the same every iteration: one scalar at entry.
        let hoisted = match (op, a, b) {
            (
                NodeOp::Arith(_) | NodeOp::Bits(_) | NodeOp::Cmp(_),
                Arg::Scalar(a),
                Arg::Scalar(b),
            ) => {
                self.scalars.push(Scalar::Computed { op, a, b });
                Some(
                    u8::try_from(self.scalars.len() - 1)
                        .ok()
                        .filter(|&slot| usize::from(slot) < MAX_SLOTS)?,
                )
            }
            _ => None,
        };
        self.hoisted.push(hoisted);
        Some(Node {
            op,
            a,
            b,
            seq: false,
            hoisted: hoisted.is_some(),
            dead: false,
        })
    }

    /// The test as `counter REL bound`, the counter an induction at offset 0.
    fn test(
        &mut self,
        (left, relation, right): (Sym, NumberRelation, Sym),
    ) -> Option<(u8, NumberRelation, u8)> {
        let is_counter =
            |sym: Sym| matches!(sym, Sym::Affine(r, _) if self.induction[usize::from(r)]);
        let (counter, relation, bound) = if is_counter(left) {
            (left, relation, right)
        } else if is_counter(right) {
            (right, flipped(relation)?, left)
        } else {
            return None;
        };
        let Sym::Affine(counter, offset) = counter else {
            return None;
        };
        let Arg::Scalar(bound) = self.arg(bound)? else {
            return None;
        };
        Some((self.affine((counter, offset))?, relation, bound))
    }
}

mod graph;
pub(crate) mod lower;
