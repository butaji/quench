//! Reads a loop's preheader hoisted (`Lowering::hoist_reads`): each use defines its
//! register from the hoisted variable, with the read's facts.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

impl Lowering<'_, '_> {
    /// `instruction`, whose value `read` holds since the loop's preheader: its register
    /// takes the held value and facts, and the receiver the facts the read proved.
    // HAND-WRITTEN [Operation GetField; Operation LoadCapture; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn hoisted_read(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        read: LoopRead,
    ) {
        let LoopRead {
            value: variable,
            ty,
            representation,
            receiver,
            header,
            ..
        } = read;
        if let Some(receiver) = receiver {
            prove_receiver(state, instruction, receiver, header);
        }
        let raw = self.builder.use_var(variable);
        if representation == Representation::Int64 {
            // An integer operation's word, evaluated once for the loop (`hoist_pure`), or advanced by its counter's steps.
            self.define(
                state,
                instruction.result_register(),
                raw,
                RegisterFact::definition(ty, Representation::Int64),
            );
            self.effects.native += 1;
            return;
        }
        if representation == Representation::Float64 {
            // A field carried as a raw double (`carries_number`): the register takes the word.
            self.set_number(state, instruction.result_register(), raw);
            self.effects.native += 1;
            return;
        }
        if representation == Representation::Int32
            && matches!(
                crate::compiled::performed(instruction),
                Some(quench_runtime::staged::Operation::LoadCapture { .. })
            )
        {
            // Captures have no tagged field-cache consumer. Preserve the
            // admitted view; recovery or a tagged use boxes it on demand.
            self.set_int(state, instruction.result_register(), raw);
            self.effects.native += 1;
            return;
        }
        let destination = instruction.result_register();
        let value = match field_lookup(instruction) {
            Some(lookup @ FieldLookup::Atom { .. })
                if matches!(
                    crate::compiled::performed(instruction),
                    Some(quench_runtime::staged::Operation::GetField { .. })
                ) =>
            {
                self.hoisted_field(state, pc, lookup, read)
            }
            _ if representation == Representation::Int32 => int_tagged(&mut self.builder, raw),
            _ => raw,
        };
        self.define(
            state,
            destination,
            value,
            RegisterFact::definition(ty, Representation::Tagged),
        );
        if ty == Type::INT32 {
            let int = if representation == Representation::Int32 {
                raw
            } else {
                self.raw_unary(Unary::Narrow(Lane::I32), value)
            };
            self.define_int_view(state, destination, value, int);
        }
        self.effects.native += 1;
    }

    /// The value of the field read `lookup` at `pc`, which `read` holds since the preheader: the
    /// field value the receiver's register proves from here on.
    fn hoisted_field(
        &mut self,
        state: &mut State,
        pc: usize,
        lookup: FieldLookup,
        read: LoopRead,
    ) -> ir::Value {
        let FieldLookup::Atom {
            atom,
            base,
            cache_site,
        } = lookup
        else {
            unreachable!("a hoisted field read names an atom")
        };
        let exit = self.guard_exit_for(state, pc as u32, ExitFact::Element);
        let held = HeldRead {
            hoisted: Some(read),
            ..HeldRead::default()
        };
        let value = self
            .field_value(state, (base, lookup), &[], held, exit)
            .expect("a hoisted read answers from its variable");
        #[cfg(test)]
        record_hoisted_field(cache_site, read.representation);
        #[cfg(not(test))]
        let _ = cache_site;
        state.proofs.fields.push(FieldValue {
            owner: base.register_index(),
            atom,
            value,
            ty: read.ty,
        });
        value
    }
}

/// The field `instruction` reads, where it reads one: a hoisted capture read names none.
fn field_lookup(instruction: WideInstruction) -> Option<FieldLookup> {
    (instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup)
        .then(|| instruction.field_lookup())
        .flatten()
}

/// The receiver `instruction` reads takes the type, and the header, its hoisted read proved.
fn prove_receiver(
    state: &mut State,
    instruction: WideInstruction,
    (owner, ty): (Register, Type),
    header: Option<ObjectHeader>,
) {
    let owner = match field_lookup(instruction) {
        Some(FieldLookup::Atom { base, .. }) => base.register_index().unwrap_or(owner),
        _ => owner,
    };
    let fact = &mut state.values[usize::from(owner)];
    // An unboxed register has no tagged view to keep (`headers::object_header`).
    if fact.tagged.current() {
        *fact = RegisterFact {
            tagged: fact.tagged,
            ..RegisterFact::definition(ty, Representation::Tagged)
        };
    }
    if let Some(header) = header {
        state.proofs.headers[usize::from(owner)] = Some(header);
    }
}

/// Counts the forwarded read at `cache_site`, and an int32 one at the watched site.
#[cfg(test)]
fn record_hoisted_field(cache_site: u16, representation: Representation) {
    record_field_forward(cache_site);
    if representation == Representation::Int32 {
        LOOP_INT32_READ_SITE.with(|site| {
            if let Some((expected, count)) = site.get()
                && expected == cache_site
            {
                site.set(Some((expected, count + 1)));
            }
        });
    }
}
