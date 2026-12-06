//! The callee's body unfolded at a call site, laid out as the site's rows (`Emitter`): each instruction renamed into
//! the callee's window, with its live registers and the rows its receiver and element reads become.

use super::*;

/// The callee unfolded at the site (`quench_runtime::bytecode::unfold`), its instructions laid out as the site's rows:
/// one row per unfolded instruction, so the unfolding's local jump targets are the rows'.
pub(super) struct Emitter<'a> {
    pub(super) callee: &'a Callee<'a>,
    pub(super) base: Register,
    /// Each parameter register the callee never writes, with the argument register it reads.
    pub(super) aliases: Vec<(Register, Register)>,
    pub(super) rows: Vec<SiteRow>,
}

impl Emitter<'_> {
    fn register(&self, register: Register) -> Register {
        self.aliases
            .iter()
            .find(|(home, _)| *home == register)
            .map_or(self.base + register, |(_, argument)| *argument)
    }

    /// The callee's live registers before `pc`, renamed, and `value` where a row reads one the
    /// instruction at `pc` defines.
    fn live_at(&self, pc: u32, value: Option<Register>) -> Vec<Register> {
        let live = (0..self.callee.registers)
            .filter(|register| self.callee.live.is_live(pc as usize, *register));
        live.map(|register| self.register(register))
            .chain(value)
            .collect()
    }

    /// A depth-0 capture read of the closure's own environment: the slot's address, which the closure's
    /// identity fixes (`Heap::CalleeCapture`). A slot past the run is the interpreter's.
    // HAND-WRITTEN [Operation LoadCapture]
    // Why: builds the callee capture Decoded by matching the LoadCapture Operation and the slot bounds itself.
    // Delete by: an edge fact for the callee's captures minted at publish should replace the bounds check, and the staged row decodes the read.
    fn capture_row(&self, instruction: WideInstruction) -> Option<Decoded> {
        let (values, len) = self.callee.captures;
        let slot = usize::from(instruction.capture_slot());
        let capture = matches!(
            crate::compiled::decoded_completed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        );
        (capture && instruction.capture_depth() == 0 && values != 0 && slot < len).then(|| {
            Decoded {
                hole: (values + slot * std::mem::size_of::<Value>()) as u64,
                ..Decoded::heap(
                    Heap::CalleeCapture,
                    Some(instruction.result_register()),
                    None,
                    None,
                )
            }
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
                let operand = renamed.operand_c();
                let at = (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
                    .then_some(operand.payload())?;
                Source::Constant(number_word((self.callee.numbers)(usize::from(at))?).to_bits())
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
        if !crate::compiled::meaning_compiled::is_jump_binary_false(renamed) {
            return None;
        }
        let nullish = |operand: quench_runtime::bytecode::Operand| {
            (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
                .then(|| {
                    self.callee
                        .values
                        .get(usize::from(operand.payload()))
                        .copied()
                        .flatten()
                })
                .flatten()
                .filter(|value| value.is_null() || value.is_undefined())
        };
        let (left, right) = (renamed.operand_b(), renamed.operand_c());
        let source = nullish(right)
            .and(left.register_index())
            .or_else(|| nullish(left).and(right.register_index()))?;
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
    // HAND-WRITTEN [Meaning Binary]
    // Why: checks the Binary meaning and builds the guarded compare row by hand, choosing the staged binary code itself.
    // Delete by: a compare row minted by the staged decode (staged/compare.rs) should replace this hand-built Guard row.
    fn compare_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        if !quench_runtime::staged::meaning::means(
            renamed,
            quench_runtime::staged::meaning::Meaning::Binary,
        ) || renamed.result_flags() != 0
        {
            return None;
        }
        let code = crate::compiled::base_region::decode::staged_binary(renamed.binary_operator())?;
        let left = renamed.operand_b().register_index()?;
        let right = match renamed.operand_c().register_index() {
            Some(register) => Source::Register(register),
            None => {
                let operand = renamed.operand_c();
                let index = (operand.kind()
                    == Some(quench_runtime::bytecode::OperandKind::Constant))
                .then_some(operand.payload())?;
                Source::Constant(number_word((self.callee.numbers)(usize::from(index))?).to_bits())
            }
        };
        let fast = Heap::Staged(code);
        Some(Decoded {
            a: Some(Source::Register(left)),
            b: Some(right),
            ..Decoded::step(
                crate::compiled::base_region::steps::Step::Guard(fast),
                Some(renamed.result_register()),
            )
        })
    }

    /// A plain named field read through a register (a `this` base the unfolding made the receiver register): the site
    /// read with no facts. A nested field lookup names the program's sites, which an inlined callee does not carry.
    fn field_row(&self, instruction: WideInstruction) -> Option<Decoded> {
        if instruction.result_flags() != 0
            || !crate::compiled::meaning_compiled::is_get_field(instruction)
        {
            return None;
        }
        match instruction.field_lookup()? {
            FieldLookup::Atom {
                base, cache_site, ..
            } => Some(site_read_row(
                base.register_index()?,
                cache_site,
                instruction.result_register(),
            )),
            FieldLookup::Site(_) => None,
        }
    }

    /// The row of the unfolded `instruction` from callee `pc`.
    fn row(&self, pc: u32, instruction: WideInstruction) -> Result<Decoded, Refused> {
        if stores_plain_receiver(instruction) {
            let object = instruction.field_store_register().ok_or(Refused::Row(pc))?;
            return Ok(site_store_row(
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
            .ok_or(Refused::Row(pc))?;
        // A row behind which a step helper runs names its record by the running function's PC
        // (`Layout::record`), which an inlined callee's instruction has none of: the helper would make
        // whatever instruction of the caller sits at the row's index (a `p === 0` callee reset the
        // caller's counter, or spun its loop). Such a callee keeps its call.
        if row.step.is_some_and(|step| step.runs_helper()) {
            return Err(Refused::Row(pc));
        }
        Ok(row)
    }
    /// Lays out `unfolded`: a parameter copy runs before the callee with only the copies so far live; a completion's move
    /// reads the value its instruction defined, live with the rest.
    // HAND-WRITTEN [op Return; dispatches per opcode or row]
    // Why: decides the Return op and call completion by hand while laying out the unfolded body, one instruction at a time.
    // Delete by: the completion fact should come from a return query on the staged row (staged/control.rs), not an opcode comparison here.
    pub(super) fn lay_out(&mut self, unfolded: &unfold::Unfolded) -> Result<(), Refused> {
        let mut copied = Vec::new();
        for (index, (instruction, origin)) in unfolded.code.iter().zip(&unfolded.origin).enumerate()
        {
            let Some(pc) = *origin else {
                self.push_copy(instruction, &mut copied);
                continue;
            };
            let source = self.callee.code[pc as usize];
            let first = index == 0 || unfolded.origin[index - 1] != Some(pc);
            let returning = unfold::returns_result(source);
            let completes =
                source.op() == quench_runtime::bytecode::Op::Return || (returning && !first);
            let decoded = self.row(pc, *instruction)?;
            // A leave between the computation and the return resumes at the instruction, which a row
            // reading what it wrote would apply twice.
            if returning && first && rereads(&decoded) {
                return Err(Refused::Row(pc));
            }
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
        Ok(())
    }
}
