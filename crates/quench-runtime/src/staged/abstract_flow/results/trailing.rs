//! A trailing window is owned by its adjacent producer. Pending counts
//! cannot publish the primary word, even when its register already exists.
use super::*;
use crate::staged::abstract_objects::undefined;

impl AbstractFrame {
    /// Bind a complete call window at the edge. The row pattern determines
    /// its arity, including when the arguments come from a register list.
    pub(in crate::staged) fn arguments<const N: usize>(
        &self,
        args: Arguments,
        records: &[Register],
    ) -> Option<[Slot; N]> {
        if usize::from(args.count()) != N {
            return None;
        }
        let mut slots = [Slot::UNSET; N];
        let mut registers = args.registers(records);
        for slot in &mut slots {
            *slot = self.slot(registers.next()?);
        }
        Some(slots)
    }
}

impl Invocation {
    /// The producer must immediately precede this call in the same block.
    pub(in crate::staged) fn trailing_input(
        self,
        producer: WideInstruction,
    ) -> Option<(Register, u16)> {
        let Arguments::Window { first, count } = self.arguments else {
            return None;
        };
        let last = Register::from_raw(first.raw().checked_add(count.checked_sub(1)?)?);
        if self.forwards
            || self.receiver == Receiver::Allocated
            || (first..=last).contains(&self.result)
            || producer.defined_register() != Some(last)
        {
            return None;
        }
        Some((first, count))
    }
}

impl Flow<'_> {
    pub(super) fn trailing(
        &mut self,
        pc: usize,
        frame: &mut AbstractFrame,
        site: Invocation,
    ) -> Option<Effect> {
        let Callee::Register(reg) = site.callee else {
            return None;
        };
        let callee = frame.slot(reg);
        let HostObject::Operation(_, row) = self.stage.get_mut().host_value(callee)? else {
            return None;
        };
        let (first, count) = site.trailing_input(self.code[pc - 1])?;
        let producer = self.call_count(pc - 1);
        let (effect, output) = match row {
            HostRow::PackTrailingReturns if self.transient(pc, frame.at.0, site.result) => {
                (pack(first, count, producer)?, Slot::UNSET)
            }
            HostRow::AppendTrailing => {
                let (program, _, _) = self.program.as_ref()?;
                let [target, key, value] = frame.arguments(
                    site.arguments,
                    &program.function(frame.at.0).0.method_arguments,
                )?;
                self.append(frame, callee, (target, key, value), producer)?
            }
            _ => return None,
        };
        frame.write(
            &mut **self.stage.get_mut(),
            site.result,
            output.value,
            output.ty,
        );
        Some(effect)
    }

    /// The store stays observable. Track its payload and aliases with
    /// the ordinary keyed store, without releasing the table to a host.
    fn append(
        &mut self,
        frame: &AbstractFrame,
        callee: Slot,
        (target, key, value): (Slot, Slot, Slot),
        producer: Count,
    ) -> Option<(Effect, Slot)> {
        let stage = self.stage.get_mut();
        let site = stage.local_record(target)?;
        if !stage.typed_table(site) || !key.ty.is_int32() {
            return None;
        }
        match producer {
            Count::Pending => return Some((Effect::Callee(Slot::UNSET), Slot::UNSET)),
            Count::Zero => return Some((Effect::Constant(crate::Value::UNDEFINED), undefined())),
            Count::One => stage.writing(frame.at.1, |s| s.keyed_store(target, key, value)),
            Count::Dynamic | Count::Multiple(_) => return None,
        }
        Some((Effect::Callee(callee), undefined()))
    }
}

/// A scalar tail is already in the last register. Zero results remove
/// that register, even though its primary word would also represent nil.
fn pack(first: Register, count: u16, producer: Count) -> Option<Effect> {
    let returns = match producer {
        Count::Zero => 0,
        Count::One => 1,
        Count::Pending => return Some(Effect::Pack(None)),
        Count::Multiple(_) | Count::Dynamic => return None,
    };
    let count = u16::try_from(trailing_window(usize::from(count), returns)?).ok()?;
    Some(Effect::Pack(Some(Arguments::Window { first, count })))
}
