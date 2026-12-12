//! The symbolic pass over a loop body (`Graph`): every instruction's value as a node of the
//! dataflow graph, with the body's forward branches if-converted under their paths' predicates.
use super::symbolic::shifted;
use super::*;
use quench_runtime::bytecode::OperandKind;
use quench_runtime::staged::meaning_facts::{self as facts, FileStep};

#[path = "graph/unstaged.rs"]
mod unstaged;

#[path = "graph/paths.rs"]
mod paths;

/// The share of a path each side of a compare-and-jump takes: a branch halves its path's share.
const BRANCH_SPLIT: f64 = 2.0;

/// A path that is taken on every iteration: its predicate is always 1.
const TRUE: Sym = Sym::Const(1.0);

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

/// One symbolic pass's graph.
pub(super) struct Graph<'a> {
    constants: &'a [Value],
    /// Inductions found so far (every register in the first pass).
    induction: &'a BitSet,
    written: &'a BitSet,
    pub(super) nodes: Vec<(SymOp, Sym, Sym)>,
    pub(super) stores: Vec<(u16, (u16, i32), Sym, u16)>,
    pub(super) loads: Vec<(u16, u16)>,
    pub(super) bailouts: Vec<(NumberRelation, Sym, Sym)>,
    accesses: u16,
    pub(super) exact: bool,
}

impl<'a> Graph<'a> {
    pub(super) fn new(constants: &'a [Value], induction: &'a BitSet, written: &'a BitSet) -> Self {
        Self {
            constants,
            induction,
            written,
            nodes: Vec::new(),
            stores: Vec::new(),
            loads: Vec::new(),
            bailouts: Vec::new(),
            accesses: 0,
            exact: false,
        }
    }

    fn node(&mut self, op: SymOp, a: Sym, b: Sym) -> Option<Sym> {
        // An operator of the same operands computed before is the same column (loads, which
        // stores order, are kept apart).
        if !matches!(op, SymOp::Load { .. })
            && let Some(id) = self.nodes.iter().position(|&node| node == (op, a, b))
        {
            return Some(Sym::Node(id as u16));
        }
        (self.nodes.len() < MAX_NODES).then_some(())?;
        self.nodes.push((op, a, b));
        Some(Sym::Node((self.nodes.len() - 1) as u16))
    }

    pub(super) fn constant_sym(&self, index: usize) -> Option<Sym> {
        let value = *self.constants.get(index)?;
        let number = value.as_number()?;
        Some(if value.as_int().is_none() {
            Sym::FloatConst(number)
        } else {
            Sym::Const(number)
        })
    }

    pub(super) fn operand(
        &self,
        file: &[Sym],
        operand: quench_runtime::bytecode::Operand,
    ) -> Option<Sym> {
        match operand.kind()? {
            OperandKind::Register => file.get(usize::from(operand.payload())).copied(),
            OperandKind::Constant => self.constant_sym(usize::from(operand.payload())),
            _ => None,
        }
    }

    /// An arithmetic operand: an induction's or offset register's value becomes a column.
    fn arith_operand(&mut self, sym: Sym) -> Option<Sym> {
        match sym {
            Sym::Affine(register, offset)
                if self.induction.contains(usize::from(register)) || offset != 0 =>
            {
                self.node(SymOp::Iota { index: (register, offset) }, sym, sym)
            }
            other => Some(other),
        }
    }

    /// A base register: unwritten, with no offset.
    fn base(&self, sym: Sym) -> Option<u16> {
        match sym {
            Sym::Affine(register, 0) if !self.written.contains(usize::from(register)) => {
                Some(register)
            }
            _ => None,
        }
    }

    /// A written register plus or minus an unwritten one (`i -= height`), which only an
    /// induction's step may be.
    fn strided(&self, kind: SymOp, a: Sym, b: Sym) -> Option<Sym> {
        use quench_runtime::staged::BinaryClass;
        let (written, other, negative) = match (kind, a, b) {
            (
                SymOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Add)),
                Sym::Affine(r, 0),
                Sym::Affine(h, 0),
            )
            | (
                SymOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Add)),
                Sym::Affine(h, 0),
                Sym::Affine(r, 0),
            ) if self.written.contains(usize::from(r))
                && !self.written.contains(usize::from(h)) =>
            {
                (r, h, false)
            }
            (
                SymOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Subtract)),
                Sym::Affine(r, 0),
                Sym::Affine(h, 0),
            ) => (r, h, true),
            _ => return None,
        };
        (self.written.contains(usize::from(written)) && !self.written.contains(usize::from(other)))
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
                SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                    NumberArithmetic::Add,
                )),
                other,
                Sym::Const(f64::from(step)),
            )?,
        })
    }

    fn binary(&mut self, instruction: WideInstruction, file: &[Sym]) -> Option<Sym> {
        use quench_runtime::staged::BinaryClass;
        let class = match BinaryClass::of_operator(instruction.binary_operator()) {
            BinaryClass::ExactArithmetic(op) => {
                self.exact = true;
                BinaryClass::Arithmetic(op)
            }
            class @ (BinaryClass::Arithmetic(_) | BinaryClass::Bitwise(_)) => class,
            _ => return None,
        };
        let kind = SymOp::Number(class);
        let a = self.operand(file, instruction.operand_b())?;
        let b = self.operand(file, instruction.operand_c())?;
        // An induction stepped by a constant (`i += 4`) stays affine, as `inc_dec` steps it.
        if let Some(affine) = shifted(kind, a, b).filter(
            |&sym| matches!(sym, Sym::Affine(r, _) if self.written.contains(usize::from(r))),
        ) {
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
        let index = usize::from(register);
        (index < self.written.len() && !self.written.contains(index))
            .then_some(Sym::Field(register, atom))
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
        let value = match *file.get(usize::from(stored))? {
            Sym::ConstBits(bits) => Sym::ConstBits(bits),
            sym => self.arith_operand(sym)?,
        };
        let base = self.base(*file.get(usize::from(base))?)?;
        let index = Self::index(*file.get(usize::from(key))?)?;
        let order = self.access();
        self.stores.push((base, index, value, order));
        Some(())
    }

    /// The value `instruction` writes to its result register, or `Ok(None)` for one that
    /// writes none; `Err` for an instruction a kernel does not run.
    fn step(&mut self, instruction: WideInstruction, file: &[Sym]) -> Result<Option<Sym>, ()> {
        if writes_local(instruction) {
            return Err(());
        }
        // The staged row decides an instruction's meaning where it has one; the arms below are
        // the operations the staged decoder does not express yet (`LoadConst`, `Binary`, `Nop`, ...).
        let value = match facts::file_step(crate::compiled::decoded(instruction)) {
            FileStep::Copy { source } => file.get(usize::from(source)).copied(),
            FileStep::Capture => Some(Sym::Capture(instruction.imm())),
            FileStep::Field => self.field(instruction),
            FileStep::Increment { source, decrement } => self.inc_dec(source, decrement, file),
            FileStep::ElementRead { base, key } => self.get_index(base, key, file),
            FileStep::ElementWrite { value, base, key } => {
                return self
                    .set_index(value, base, key, file)
                    .map(|()| None)
                    .ok_or(());
            }
            FileStep::Other => return self.by_opcode(instruction, file),
        };
        value.map(Some).ok_or(())
    }

    /// One pass over `body`, whose first instruction is at `start`, from the register file
    /// `file`. Forward branches inside the body are if-converted: every instruction runs under
    /// its path's predicate (a 1-or-0 node; paths into a join are exclusive, so the join's
    /// predicate is their sum). A write under a predicate is `r = r ± k` as a select
    /// (`r - (0 - p * k)`, which keeps `-0` where `p` is 0), or a write to a register only
    /// that path reads (`Sym::Poison` past it).
    pub(super) fn pass(
        &mut self,
        body: &[WideInstruction],
        start: usize,
        file: &mut [Sym],
        bailout_spans: &[(usize, usize)],
    ) -> Option<()> {
        let mut paths: Vec<Option<(Sym, f64)>> = vec![None; body.len() + 1];
        paths[0] = Some((TRUE, 1.0));
        let mut guards: Vec<(u16, Sym)> = Vec::new();
        for (k, &instruction) in body.iter().enumerate() {
            let Some((path, share)) = paths[k] else { continue; };
            Self::poison(&mut guards, file, path)?;
            if path == TRUE && let Some(&(_, target)) = bailout_spans.iter().find(|&&(s, _)| s == k) {
                self.record_bailout(instruction, file)?;
                self.join(&mut paths[target], (TRUE, 1.0))?;
            } else {
                self.step_instruction(instruction, (k, start, body.len()), file, (&mut guards, &mut paths), (path, share))?;
            }
        }
        Self::poison(&mut guards, file, paths[body.len()]?.0)
    }

    fn step_instruction(
        &mut self,
        instruction: WideInstruction,
        split: (usize, usize, usize),
        file: &mut [Sym],
        (guards, paths): (&mut Vec<(u16, Sym)>, &mut [Option<(Sym, f64)>]),
        predicate: (Sym, f64),
    ) -> Option<()> {
        if instruction.op().control_flow_layout().jumps() {
            self.branch(instruction, split, file, paths, predicate)
        } else {
            self.predicated(instruction, file, guards, paths, split.0, predicate)
        }
    }

    fn record_bailout(&mut self, instruction: WideInstruction, file: &[Sym]) -> Option<()> {
        let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
        let a = self.arith_operand(self.operand(file, instruction.operand_b())?)?;
        let b = self.arith_operand(self.operand(file, instruction.operand_c())?)?;
        self.bailouts.push((relation, a, b));
        Some(())
    }

    /// One instruction that is no jump, under its path's predicate (`pass`): a register's step as
    /// a select, or the instruction's value written to its result register.
    fn predicated(
        &mut self,
        instruction: WideInstruction,
        file: &mut [Sym],
        guards: &mut Vec<(u16, Sym)>,
        paths: &mut [Option<(Sym, f64)>],
        k: usize,
        (path, share): (Sym, f64),
    ) -> Option<()> {
        if path != TRUE {
            if let Some(step) = Self::stepped(instruction, file) {
                self.select_step(file, step, path)?;
                return self.join(&mut paths[k + 1], (path, share));
            }
            if facts::is_element_write_operation(crate::compiled::decoded(instruction).as_ref()) {
                return None;
            }
        }
        let Ok(value) = self.step(instruction, file) else {
            return None;
        };
        if let Some(value) = value {
            write_result(file, guards, instruction, value, path, path != TRUE)?;
        }
        self.join(&mut paths[k + 1], (path, share))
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
                SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                    NumberArithmetic::Multiply,
                )),
                path,
                Sym::Const(delta),
            )?
        };
        let negated = self.node(
            SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                NumberArithmetic::Subtract,
            )),
            Sym::Const(0.0),
            product,
        )?;
        *file.get_mut(usize::from(register))? = self.node(
            SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                NumberArithmetic::Subtract,
            )),
            old,
            negated,
        )?;
        Some(())
    }

    /// The jump at `k` of the body (`(k, start, end)`: its index, the body's first instruction's
    /// index and the body's length): a forward jump to a join, or a compare-and-jump whose two
    /// paths split the share of `path`.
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
            return None;
        }
        if facts::is_jump_operation(crate::compiled::decoded(instruction).as_ref()) {
            return self.join(&mut paths[target], (path, share));
        }
        if !facts::is_compare_jump(instruction) {
            return None;
        }
        let (holds, fails) = self.holds_and_fails(instruction, file)?;
        let (through, jumped) = (self.and(path, holds)?, self.and(path, fails)?);
        self.join(&mut paths[k + 1], (through, share / BRANCH_SPLIT))?;
        self.join(&mut paths[target], (jumped, share / BRANCH_SPLIT))
    }

    /// The comparison of a compare-and-jump as two 1-or-0 values: its relation holds, or it fails.
    fn holds_and_fails(
        &mut self,
        instruction: WideInstruction,
        file: &[Sym],
    ) -> Option<(Sym, Sym)> {
        let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
        let a = self.operand(file, instruction.operand_b())?;
        let b = self.operand(file, instruction.operand_c())?;
        let (a, b) = (self.arith_operand(a)?, self.arith_operand(b)?);
        let holds = self.node(
            SymOp::Number(quench_runtime::staged::BinaryClass::Relation(relation)),
            a,
            b,
        )?;
        let fails = self.node(
            SymOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(
                NumberArithmetic::Subtract,
            )),
            Sym::Const(1.0),
            holds,
        )?;
        Some((holds, fails))
    }

    /// `(register, k)` for an instruction that is `register = register ± k`, `k` a finite
    /// constant: an increment, or an add or subtract of a constant into its own operand.
    fn stepped(instruction: WideInstruction, file: &[Sym]) -> Option<(u16, f64)> {
        let _ = file;
        match facts::file_step(crate::compiled::decoded(instruction)) {
            FileStep::Increment { source, decrement } => (source == instruction.result_register())
                .then_some((source, if decrement { -1.0 } else { 1.0 })),
            _ => None,
        }
    }
}
