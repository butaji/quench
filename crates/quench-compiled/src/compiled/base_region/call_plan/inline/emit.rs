//! The callee's body unfolded at a call site, laid out as the site's rows (`Emitter`): each instruction renamed into
//! the callee's window, with its live registers and the rows its receiver and element reads become.

use super::*;

/// The callee unfolded at the site (`quench_runtime::bytecode::unfold`), its instructions laid out as the site's rows:
/// one row per unfolded instruction, or a nested lookup's two (`nested_rows`), with the unfolding's local jump targets
/// made the rows' (`retarget`).
#[quench_macros::test_visible]
pub(super) struct Emitter<'a> {
    pub(super) callee: &'a Callee<'a>,
    /// The call's receiver register, the callee's `this` (`CallShape::this`).
    pub(super) this: Register,
    pub(super) base: Register,
    /// Each parameter register the callee never writes, with the argument register it reads.
    pub(super) aliases: Vec<(Register, Register)>,
    pub(super) rows: Vec<SiteRow>,
}

impl Emitter<'_> {
    fn register(&self, register: Register) -> Register {
        quench_runtime::bytecode::unfold::renamed_register(self.base, &self.aliases, register)
    }

    /// The callee's live registers before `pc`, renamed, and `value` where a row reads one the
    /// instruction at `pc` defines.
    fn live_at(&self, pc: u32, value: Option<Register>) -> Vec<Register> {
        let live = (0..self.callee.registers)
            .map(Register::from_raw)
            .filter(|register| self.callee.live.is_live(pc as usize, *register));
        live.map(|register| self.register(register))
            .chain(value)
            .collect()
    }

    /// A depth-0 capture read of the closure's own environment: the slot's address, which the closure's
    /// identity fixes (`Heap::CalleeCapture`). A slot past the run is the interpreter's.
    fn capture_row(&self, instruction: WideInstruction) -> Option<Decoded> {
        let (values, len) = self.callee.captures;
        let capture = quench_runtime::staged::meaning_facts::is_load_capture_operation(
            crate::compiled::decoded_completed(instruction).as_ref(),
        );
        if !capture {
            return None;
        }
        let slot = usize::from(instruction.capture_slot());
        (instruction.capture_depth() == 0 && values != 0 && slot < len).then(|| Decoded {
            hole: (values + slot * std::mem::size_of::<Value>()) as u64,
            ..Decoded::heap(
                Heap::CalleeCapture,
                Some(instruction.result_register()),
                None,
                None,
            )
        })
    }

    /// A dense element read through a register (`reads_plain_element`), its index a register or a Number constant.
    fn element_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        if !reads_plain_element(renamed) {
            return None;
        }
        let base = renamed.operand_b().register_index()?;
        let index = match renamed.operand_c().register_index() {
            Some(register) => Source::Register(register),
            None => {
                let at = renamed.operand_c().constant_index()?;
                Source::Constant(Value::number((self.callee.numbers)(usize::from(at))?).to_bits())
            }
        };
        Some(Decoded::heap(
            Heap::Index,
            Some(renamed.result_register()),
            Some(Source::Register(base)),
            Some(index),
        ))
    }

    /// A loose test of a register against `null` or `undefined` that jumps where it fails (`x == null`, `x != null`): the
    /// nullish jump row, as a function's own does (`decode::test_row`).
    fn nullish_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        let (_, left, right) = quench_runtime::staged::meaning_facts::compared_operands(
            crate::compiled::decoded(renamed).as_ref(),
        )?;
        let nullish = |operand: quench_runtime::bytecode::Operand| {
            operand
                .constant_index()
                .and_then(|index| self.callee.values.get(usize::from(index)).copied().flatten())
                .filter(|value| value.is_null() || value.is_undefined())
        };
        let source = nullish(right)
            .and_then(|_| left.register_index())
            .or_else(|| nullish(left).and_then(|_| right.register_index()))?;
        let (strict, negated) =
            quench_runtime::vm::operations::equality_operator(renamed.binary_operator_field())?;
        let kind = if negated {
            Kind::NullishNe
        } else {
            Kind::NullishEq
        };
        (!strict).then(|| {
            Decoded::number(
                kind,
                None,
                Some(Source::Register(source)),
                None,
                Some(renamed.jump_target()),
            )
        })
    }

    /// A load of an immediate constant that is no Number (`null`, `undefined`, a boolean): a move of its word.
    fn value_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        let (destination, index) =
            quench_runtime::staged::Operation::<(), ()>::decode_constant_load(renamed)?;
        let value = self.callee.values.get(index).copied().flatten()?;
        (renamed.result_flags() == 0).then(|| {
            Decoded::number(
                Kind::Move,
                Some(destination),
                Some(Source::Value(value.to_bits())),
                None,
                None,
            )
        })
    }

    /// A relation or an equality as its value (`(s & 4) !== 0`): the staged row over a register left operand and a
    /// register or Number-constant right one, its miss the leave at the callee's instruction (`Step::Guard`), which the
    /// interpreter resumes in the materialized frame. No helper runs behind it, so it names no caller record.
    fn compare_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        let (code, left, right) =
            crate::compiled::base_region::steps::lowering::staged_binary_row(renamed, |operand| {
                if let Some(register) = operand.register_index() {
                    return Some(Source::Register(register));
                }
                let index = operand.constant_index()?;
                let number = (self.callee.numbers)(usize::from(index))?;
                Some(Source::Constant(Value::number(number).to_bits()))
            })?;
        Some(Decoded {
            a: Some(left),
            b: Some(right),
            ..Decoded::step(
                crate::compiled::base_region::steps::Step::Guard(Heap::Staged(code)),
                Some(renamed.result_register()),
            )
        })
    }

    /// A plain named field read through a register (a `this` base the unfolding made the receiver register): the site
    /// read with what the callee's cache site proves (`Callee::reads`). A nested lookup is two such reads (`nested_rows`).
    fn field_row(&self, instruction: WideInstruction) -> Option<Decoded> {
        if instruction.result_flags() != 0 {
            return None;
        }
        match quench_runtime::staged::meaning_facts::read_field_lookup(
            crate::compiled::decoded(instruction).as_ref(),
        )? {
            FieldLookup::Atom {
                base, cache_site, ..
            } => Some(site_read_row(
                self.callee.reads,
                base.register_index()?,
                cache_site,
                instruction.result_register(),
            )),
            FieldLookup::Site(_) => None,
        }
    }

    /// A nested field lookup (`this.output.mark`, kept by the unfolding with its program site) as a site read per part,
    /// each with what its cache site proves (a polymorphic first site's arms among them): the first from the site's
    /// base, renamed as the unfolding renames a register or the receiver register for `this`, into the result register,
    /// the second through it. A leave at either resumes the lookup at its instruction, which reads its base again, so a
    /// result register that is the base makes none; nor does any other instruction.
    fn nested_rows(&self, instruction: WideInstruction) -> Option<Vec<Decoded>> {
        let site = nested_site(self.callee, instruction).filter(|_| instruction.result_flags() == 0)?;
        let object = match site.base {
            FieldBase::THIS => self.this,
            base => self.register(base.register_index()?),
        };
        let dst = instruction.result_register();
        let first = site_read_row(self.callee.reads, object, site.first.1, dst);
        let Some((_, second)) = site.second else {
            return Some(vec![first]);
        };
        (dst != object).then(|| vec![first, site_read_row(self.callee.reads, dst, second, dst)])
    }

    /// The rows of the unfolded `instruction` from callee `pc`: a nested lookup's (`nested_rows`), else its one row.
    fn rows(&self, pc: u32, instruction: WideInstruction) -> Result<Vec<Decoded>, Refused> {
        match self.nested_rows(instruction) {
            Some(rows) => Ok(rows),
            None => self.row(pc, instruction).map(|row| vec![row]),
        }
    }

    /// The row of the unfolded `instruction` from callee `pc`.
    fn row(&self, pc: u32, instruction: WideInstruction) -> Result<Decoded, Refused> {
        if stores_plain_receiver(instruction) {
            let object = instruction
                .field_store_register()
                .ok_or(Refused::Unfold(unfold::Refused::Row(pc)))?;
            return Ok(site_store_row(
                self.callee.reads,
                object,
                instruction.cache_site_index(),
                instruction.atom_index(),
                instruction.register_a(),
            ));
        }
        let row = numeric_row(self.callee.numbers, instruction)
            .flatten()
            .or_else(|| self.capture_row(instruction))
            .or_else(|| self.field_row(instruction))
            .or_else(|| self.compare_row(instruction))
            .or_else(|| self.value_row(instruction))
            .or_else(|| self.nullish_row(instruction))
            .or_else(|| self.element_row(instruction))
            .ok_or(Refused::Unfold(unfold::Refused::Row(pc)))?;
        // A row behind which a step helper runs names its record by the running function's PC
        // (`Layout::record`), which an inlined callee's instruction has none of: the helper would make
        // whatever instruction of the caller sits at the row's index (a `p === 0` callee reset the
        // caller's counter, or spun its loop). Such a callee keeps its call.
        if row.step.is_some_and(|step| step.runs_helper()) {
            return Err(Refused::Unfold(unfold::Refused::Row(pc)));
        }
        Ok(row)
    }
    /// Lays out `unfolded`: a parameter copy runs before the callee with only the copies so far live; a completion's move
    /// reads the value its instruction defined, live with the rest.
    pub(super) fn lay_out(&mut self, unfolded: &unfold::Unfolded) -> Result<(), Refused> {
        let mut copied = Vec::new();
        let mut starts = Vec::with_capacity(unfolded.code.len() + 1);
        for (index, (instruction, origin)) in unfolded.code.iter().zip(&unfolded.origin).enumerate()
        {
            starts.push(self.rows.len() as u32);
            let Some(pc) = *origin else {
                self.push_copy(instruction, &mut copied)?;
                continue;
            };
            let source = self.callee.code[pc as usize];
            let first = index == 0 || unfolded.origin[index - 1] != Some(pc);
            let returning = unfold::returns_result(source);
            let completes = source.op().is_return() || (returning && !first);
            let rows = self.rows(pc, *instruction)?;
            // A leave between the computation and the return resumes at the instruction, which a row
            // reading what it wrote would apply twice.
            if returning && first && rereads(&rows[0]) {
                return Err(Refused::Unfold(unfold::Refused::Row(pc)));
            }
            for decoded in rows {
                self.push_row(pc, decoded, completes);
            }
        }
        starts.push(self.rows.len() as u32);
        self.retarget(&starts);
        Ok(())
    }

    /// Pushes `decoded`, a row of callee `pc`, live with what is live before it, and with the value it moves where it
    /// `completes` the call.
    fn push_row(&mut self, pc: u32, decoded: Decoded, completes: bool) {
        let value = (completes && decoded.kind == Kind::Move)
            .then(|| decoded.a.and_then(register_of))
            .flatten();
        let live = self.live_at(pc, value);
        self.rows.push(SiteRow {
            decoded,
            pc: Some(pc),
            live,
        });
    }

    /// Makes each row's jump target, an unfolded instruction's index, the row that instruction starts at (`starts`, by
    /// index, the continuation last).
    fn retarget(&mut self, starts: &[u32]) {
        for row in &mut self.rows {
            row.decoded.target = row.decoded.target.map(|target| starts[target as usize]);
        }
    }
}
