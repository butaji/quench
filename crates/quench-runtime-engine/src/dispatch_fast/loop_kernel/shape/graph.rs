//! The symbolic pass over a loop body (`Graph`): every instruction's value as a node of the
//! dataflow graph, with the body's forward branches if-converted under their paths' predicates.
use super::symbolic::shifted;
use super::*;
use quench_runtime::bytecode::OperandKind;

/// The share of a path each side of a compare-and-jump takes: a branch halves its path's share.
const BRANCH_SPLIT: f64 = 2.0;

/// Writes an instruction's `value` to its result register. Under a predicate (`guarded`), the
/// register is guarded by `path` until a later write or the path's end (`Graph::pass`).
fn write_result(
    file: &mut [Sym],
    guards: &mut Vec<(u16, Sym)>,
    instruction: WideInstruction,
    value: Sym,
    path: Sym,
    guarded: bool,
) -> Option<()> {
    let register = instruction.result_register();
    *file.get_mut(usize::from(register))? = value;
    if guarded {
        guards.retain(|&(r, _)| r != register);
        guards.push((register, path));
    }
    Some(())
}

/// Traces an instruction the pass has no model for (`Channel::LoopKernel`).
fn trace_unmodeled(instruction: WideInstruction) {
    if quench_runtime::trace::Channel::LoopKernel.on() {
        eprintln!(
            "loop-kernel:   no model for {:?} {:?}",
            instruction.op(),
            instruction.binary_operator()
        );
    }
}

/// One symbolic pass's graph.
pub(super) struct Graph<'a> {
    constants: &'a [Value],
    /// Inductions found so far (every register in the first pass).
    induction: &'a [bool],
    written: &'a [bool],
    pub(super) nodes: Vec<(SymOp, Sym, Sym)>,
    pub(super) stores: Vec<(u16, (u16, i32), Sym, u16)>,
    pub(super) loads: Vec<(u16, u16)>,
    accesses: u16,
}

impl<'a> Graph<'a> {
    pub(super) fn new(constants: &'a [Value], induction: &'a [bool], written: &'a [bool]) -> Self {
        Self {
            constants,
            induction,
            written,
            nodes: Vec::new(),
            stores: Vec::new(),
            loads: Vec::new(),
            accesses: 0,
        }
    }

    fn node(&mut self, op: SymOp, a: Sym, b: Sym) -> Option<Sym> {
        // An operator of the same operands computed before is the same column (loads, which
        // stores order, are kept apart).
        if !matches!(op, SymOp::Load { .. }) {
            if let Some(id) = self.nodes.iter().position(|&node| node == (op, a, b)) {
                return Some(Sym::Node(id as u16));
            }
        }
        lower::traced((self.nodes.len() < MAX_NODES).then_some(()), "more nodes")?;
        self.nodes.push((op, a, b));
        Some(Sym::Node((self.nodes.len() - 1) as u16))
    }

    pub(super) fn operand(
        &self,
        file: &[Sym],
        operand: quench_runtime::bytecode::Operand,
    ) -> Option<Sym> {
        match operand.kind()? {
            OperandKind::Register => file.get(usize::from(operand.payload())).copied(),
            OperandKind::Constant => self
                .constants
                .get(usize::from(operand.payload()))?
                .as_number()
                .map(Sym::Const),
            _ => None,
        }
    }

    /// An arithmetic operand: an induction's or offset register's value becomes a column.
    fn arith_operand(&mut self, sym: Sym) -> Option<Sym> {
        match sym {
            Sym::Affine(register, offset)
                if self.induction[usize::from(register)] || offset != 0 =>
            {
                self.node(
                    SymOp::Iota {
                        index: (register, offset),
                    },
                    sym,
                    sym,
                )
            }
            other => Some(other),
        }
    }

    /// A base register: unwritten, with no offset.
    fn base(&self, sym: Sym) -> Option<u16> {
        match sym {
            Sym::Affine(register, 0) if !self.written[usize::from(register)] => Some(register),
            _ => None,
        }
    }

    /// A written register plus or minus an unwritten one (`i -= height`), which only an
    /// induction's step may be.
    fn strided(&self, kind: SymOp, a: Sym, b: Sym) -> Option<Sym> {
        let (written, other, negative) = match (kind, a, b) {
            (SymOp::Arith(NumberArithmetic::Add), Sym::Affine(r, 0), Sym::Affine(h, 0))
            | (SymOp::Arith(NumberArithmetic::Add), Sym::Affine(h, 0), Sym::Affine(r, 0))
                if self.written[usize::from(r)] && !self.written[usize::from(h)] =>
            {
                (r, h, false)
            }
            (SymOp::Arith(NumberArithmetic::Subtract), Sym::Affine(r, 0), Sym::Affine(h, 0)) => {
                (r, h, true)
            }
            _ => return None,
        };
        (self.written[usize::from(written)] && !self.written[usize::from(other)])
            .then_some(Sym::Strided(written, other, negative))
    }

    fn index(sym: Sym) -> Option<(u16, i32)> {
        match sym {
            Sym::Affine(register, offset) => Some((register, offset)),
            _ => None,
        }
    }

    fn access(&mut self) -> u16 {
        self.accesses += 1;
        self.accesses - 1
    }

    /// `source ± 1` (`IncDec`, `Number(IncDec)` of the staged row).
    fn inc_dec(&mut self, source: Register, decrement: bool, file: &[Sym]) -> Option<Sym> {
        let step = if decrement { -1 } else { 1 };
        Some(match *file.get(usize::from(source))? {
            Sym::Affine(register, offset) => Sym::Affine(register, offset.checked_add(step)?),
            Sym::Const(value) => Sym::Const(value + f64::from(step)),
            other => self.node(
                SymOp::Arith(NumberArithmetic::Add),
                other,
                Sym::Const(f64::from(step)),
            )?,
        })
    }

    fn binary(&mut self, instruction: WideInstruction, file: &[Sym]) -> Option<Sym> {
        let kind =
            match quench_runtime::staged::BinaryClass::of_operator(instruction.binary_operator()) {
                quench_runtime::staged::BinaryClass::Arithmetic(arith) => SymOp::Arith(arith),
                quench_runtime::staged::BinaryClass::Bitwise(bits) => SymOp::Bits(bits),
                _ => return None,
            };
        let a = self.operand(file, instruction.operand_b())?;
        let b = self.operand(file, instruction.operand_c())?;
        // An induction stepped by a constant (`i += 4`) stays affine, as `inc_dec` steps it.
        if let Some(affine) = shifted(kind, a, b)
            .filter(|&sym| matches!(sym, Sym::Affine(r, _) if self.written[usize::from(r)]))
        {
            return Some(affine);
        }
        if let Some(strided) = self.strided(kind, a, b) {
            return Some(strided);
        }
        let (a, b) = (self.arith_operand(a)?, self.arith_operand(b)?);
        self.node(kind, a, b)
    }

    /// A named field of a register the loop does not write.
    fn field(&self, instruction: WideInstruction) -> Option<Sym> {
        let quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. } =
            instruction.field_lookup()?
        else {
            return None;
        };
        let register = base.register_index()?;
        (!*self.written.get(usize::from(register))?).then_some(Sym::Field(register, atom))
    }

    /// `base[key]` (`ElementRead` of the staged row).
    fn get_index(
        &mut self,
        base: Register,
        key: quench_runtime::bytecode::Operand,
        file: &[Sym],
    ) -> Option<Sym> {
        let base = self.base(*file.get(usize::from(base))?)?;
        let index = Self::index(self.operand(file, key)?)?;
        // A second read of an element no store came between reads the first's column.
        let same = |&&(id, order): &&(u16, u16)| {
            matches!(self.nodes[usize::from(id)].0, SymOp::Load { base: b, index: i } if b == base && i == index)
                && self.stores.iter().all(|store| store.3 < order)
        };
        if let Some(&(id, _)) = self.loads.iter().find(same) {
            return Some(Sym::Node(id));
        }
        let order = self.access();
        let node = self.node(
            SymOp::Load { base, index },
            Sym::Const(0.0),
            Sym::Const(0.0),
        )?;
        let Sym::Node(id) = node else { return None };
        self.loads.push((id, order));
        Some(node)
    }

    /// `base[key] = stored` (`ElementWrite` of the staged row).
    fn set_index(
        &mut self,
        stored: Register,
        base: Register,
        key: Register,
        file: &[Sym],
    ) -> Option<()> {
        let value = self.arith_operand(*file.get(usize::from(stored))?)?;
        let base = self.base(*file.get(usize::from(base))?)?;
        let index = Self::index(*file.get(usize::from(key))?)?;
        let order = self.access();
        self.stores.push((base, index, value, order));
        Some(())
    }

    /// The value `instruction` writes to its result register, or `Ok(None)` for one that
    /// writes none; `Err` for an instruction a kernel does not run.
    // HAND-WRITTEN [Operation ElementRead; Operation ElementWrite; Operation GetField; Operation LoadCapture; Operation Move; Operation Number; dispatches per opcode or row]
    // Why: dispatches per opcode in step, deciding Move, LoadCapture, GetField and Number meaning by hand for file symbols.
    // Delete by: the staged row (staged/effects.rs) answers each instruction's value, so these opcode arms are deleted.
    fn step(&mut self, instruction: WideInstruction, file: &[Sym]) -> Result<Option<Sym>, ()> {
        if writes_local(instruction) {
            return Err(());
        }
        // The staged row decides what the instruction means where it has one; the opcode arms
        // below are the operations the staged decoder does not yet express (`LoadConst` needs the
        // tier's typed constants, `Binary` decodes register operands only, `NumericAdd` and
        // `NumericMultiply` have no staged decoder, `Nop` decodes to nothing).
        let value = match staged_operation(instruction) {
            Some(quench_runtime::staged::Operation::Move { source, .. }) => {
                file.get(usize::from(source)).copied()
            }
            Some(quench_runtime::staged::Operation::LoadCapture { .. }) => {
                Some(Sym::Capture(instruction.imm()))
            }
            Some(quench_runtime::staged::Operation::GetField { .. }) => self.field(instruction),
            Some(quench_runtime::staged::Operation::Number(
                quench_runtime::staged::NumberOperation::IncDec {
                    source, decrement, ..
                },
            )) => self.inc_dec(source, decrement, file),
            Some(quench_runtime::staged::Operation::ElementRead { base, key, .. }) => {
                self.get_index(base, key, file)
            }
            Some(quench_runtime::staged::Operation::ElementWrite {
                value, base, key, ..
            }) => {
                return self
                    .set_index(value, base, key, file)
                    .map(|()| None)
                    .ok_or(());
            }
            _ => return self.by_opcode(instruction, file),
        };
        value.map(Some).ok_or(())
    }

    /// The value of an instruction the staged decoder has no operation for, by its opcode.
    fn by_opcode(&mut self, instruction: WideInstruction, file: &[Sym]) -> Result<Option<Sym>, ()> {
        let op = instruction.op();
        let value = if quench_runtime::staged::loads_constant(op) {
            self.constants
                .get(instruction.constant_index())
                .and_then(|v| v.as_number())
                .map(Sym::Const)
        } else if quench_runtime::staged::computes_arithmetic(op) {
            self.binary(instruction, file)
        } else if quench_runtime::staged::does_nothing(op) {
            return Ok(None);
        } else {
            None
        };
        value.map(Some).ok_or(())
    }

    /// One pass over `body`, whose first instruction is at `start`, from the register file
    /// `file`. Forward branches inside the body are if-converted: every instruction runs under
    /// its path's predicate (a 1-or-0 node; paths into a join are exclusive, so the join's
    /// predicate is their sum). A write under a predicate is `r = r ± k` as a select
    /// (`r - (0 - p * k)`, which keeps `-0` where `p` is 0), or a write to a register only
    /// that path reads (`Sym::Poison` past it).
    // HAND-WRITTEN [Operation ElementWrite]
    // Why: matches the ElementWrite record by hand to decide which register a predicated write sets.
    // Delete by: a writes query on the staged ElementWrite row (staged/effects.rs) answers this, replacing the match.
    pub(super) fn pass(
        &mut self,
        body: &[WideInstruction],
        start: usize,
        file: &mut [Sym],
    ) -> Option<()> {
        const TRUE: Sym = Sym::Const(1.0);
        // Each path also carries its share of the iterations' paths: a branch halves its path's
        // share, a join adds the shares, and a join of every path (share 1) runs under `TRUE`.
        let mut paths: Vec<Option<(Sym, f64)>> = vec![None; body.len() + 1];
        paths[0] = Some((TRUE, 1.0));
        let mut guards: Vec<(u16, Sym)> = Vec::new();
        for (k, &instruction) in body.iter().enumerate() {
            let Some((path, share)) = paths[k] else {
                continue;
            };
            Self::poison(&mut guards, file, path)?;
            if instruction.op().control_flow_layout().jumps() {
                self.branch(
                    instruction,
                    (k, start, body.len()),
                    file,
                    &mut paths,
                    (path, share),
                )?;
                continue;
            }
            if path != TRUE {
                if let Some(step) = Self::stepped(instruction, file) {
                    self.select_step(file, step, path)?;
                    self.join(&mut paths[k + 1], (path, share))?;
                    continue;
                }
                if matches!(
                    staged_operation(instruction),
                    Some(quench_runtime::staged::Operation::ElementWrite { .. })
                ) {
                    trace_unmodeled(instruction);
                    return None;
                }
            }
            let Ok(value) = self.step(instruction, file) else {
                trace_unmodeled(instruction);
                return None;
            };
            if let Some(value) = value {
                write_result(file, &mut guards, instruction, value, path, path != TRUE)?;
            }
            self.join(&mut paths[k + 1], (path, share))?;
        }
        let (end, _) = paths[body.len()]?;
        Self::poison(&mut guards, file, end)
    }

    /// The write `register = register ± delta` under the predicate `path`, as a select: the old
    /// value less `path * -delta`, which keeps `-0` where the path is not taken (`pass`).
    fn select_step(
        &mut self,
        file: &mut [Sym],
        (register, delta): (u16, f64),
        path: Sym,
    ) -> Option<()> {
        let old = self.arith_operand(*file.get(usize::from(register))?)?;
        let product = if delta == 1.0 {
            path
        } else {
            self.node(
                SymOp::Arith(NumberArithmetic::Multiply),
                path,
                Sym::Const(delta),
            )?
        };
        let negated = self.node(
            SymOp::Arith(NumberArithmetic::Subtract),
            Sym::Const(0.0),
            product,
        )?;
        *file.get_mut(usize::from(register))? =
            self.node(SymOp::Arith(NumberArithmetic::Subtract), old, negated)?;
        Some(())
    }

    /// The jump at `k` of the body (`(k, start, end)`: its index, the body's first instruction's
    /// index and the body's length): a forward jump to a join, or a compare-and-jump whose two
    /// paths split the share of `path`.
    // HAND-WRITTEN [Meaning CompareJump; Operation Jump]
    // Why: matches the Jump record and the CompareJump meaning by hand to pick the join or comparison path.
    // Delete by: a control query on the staged Jump row (staged/ rows) decides the edge, so this meaning check goes away.
    fn branch(
        &mut self,
        instruction: WideInstruction,
        (k, start, end): (usize, usize, usize),
        file: &[Sym],
        paths: &mut [Option<(Sym, f64)>],
        (path, share): (Sym, f64),
    ) -> Option<()> {
        let target = (instruction.jump_target() as usize).checked_sub(start)?;
        if target <= k || target > end {
            trace_unmodeled(instruction);
            return None;
        }
        if matches!(
            staged_operation(instruction),
            Some(quench_runtime::staged::Operation::Jump)
        ) {
            return self.join(&mut paths[target], (path, share));
        }
        if !quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::CompareJump,
        ) {
            trace_unmodeled(instruction);
            return None;
        }
        let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
        let a = self.operand(file, instruction.operand_b())?;
        let b = self.operand(file, instruction.operand_c())?;
        let (a, b) = (self.arith_operand(a)?, self.arith_operand(b)?);
        let holds = self.node(SymOp::Cmp(relation), a, b)?;
        let fails = self.node(
            SymOp::Arith(NumberArithmetic::Subtract),
            Sym::Const(1.0),
            holds,
        )?;
        let (through, jumped) = (self.and(path, holds)?, self.and(path, fails)?);
        self.join(&mut paths[k + 1], (through, share / BRANCH_SPLIT))?;
        self.join(&mut paths[target], (jumped, share / BRANCH_SPLIT))
    }

    /// Poisons the registers written under a predicate other than `path`.
    fn poison(guards: &mut Vec<(u16, Sym)>, file: &mut [Sym], path: Sym) -> Option<()> {
        let mut result = Some(());
        guards.retain(|&(register, written)| {
            if written == path {
                return true;
            }
            match file.get_mut(usize::from(register)) {
                Some(slot) => *slot = Sym::Poison,
                None => result = None,
            }
            false
        });
        result
    }

    /// `path && condition` of two 1-or-0 values.
    fn and(&mut self, path: Sym, condition: Sym) -> Option<Sym> {
        if path == Sym::Const(1.0) {
            Some(condition)
        } else {
            self.node(SymOp::Arith(NumberArithmetic::Multiply), path, condition)
        }
    }

    /// Adds the exclusive path `path`, with its share, into a join.
    fn join(&mut self, slot: &mut Option<(Sym, f64)>, (path, share): (Sym, f64)) -> Option<()> {
        *slot = Some(match *slot {
            None => (path, share),
            Some((_, other)) if other + share == 1.0 => (Sym::Const(1.0), 1.0),
            Some((other, other_share)) => (
                self.node(SymOp::Arith(NumberArithmetic::Add), other, path)?,
                other_share + share,
            ),
        });
        Some(())
    }

    /// `(register, k)` for an instruction that is `register = register ± k`, `k` a finite
    /// constant: an increment, or an add or subtract of a constant into its own operand.
    // HAND-WRITTEN [Operation Number]
    // Why: matches an IncDec Number row by hand to read its step as plus or minus one.
    // Delete by: a delta query on the staged IncDec row (staged/numeric) returns the signed step, replacing this match.
    fn stepped(instruction: WideInstruction, file: &[Sym]) -> Option<(u16, f64)> {
        let _ = file;
        match staged_operation(instruction) {
            Some(quench_runtime::staged::Operation::Number(
                quench_runtime::staged::NumberOperation::IncDec {
                    source, decrement, ..
                },
            )) => (source == instruction.result_register())
                .then_some((source, if decrement { -1.0 } else { 1.0 })),
            _ => None,
        }
    }
}
