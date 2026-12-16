//! A private entry constant used solely to index the pristine argument
//! vector can hold the binding itself. The host still decides its value
//! on every run, including missing and empty strings.
use super::*;
use crate::staged::abstract_host::{Input, slices::fixed_index};

struct Binding {
    load: usize,
    key: Register,
    index: u32,
    value: Slot,
    read: usize,
}

#[cold]
pub(super) fn place(
    stage: &Abstract,
    program: &ResidualProgram,
    ctx: DecodeContext<'_>,
    s: &mut Solution,
) {
    if !stage.closed() || stage.escaped() {
        return;
    }
    let Some(body) = &mut s.solved[s.entry] else {
        return;
    };
    let Some(source) = &s.bodies[body.source as usize] else {
        return;
    };
    if !body.caught.is_empty() || source.blocks.targets.iter().any(|edges| edges.contains(&0)) {
        return;
    }
    // The first block dominates all reachable uses and cannot repeat.
    let Some(entry) = source.blocks.ranges.first() else {
        return;
    };
    let end = entry.end;
    for pc in end..body.before.len() {
        let Some(binding) = Binding::candidate(body, &source.code, ctx, pc, end) else {
            continue;
        };
        if binding.private(program, &source.code) {
            binding.install(body);
        }
    }
}

impl Binding {
    #[cold]
    fn candidate(
        body: &Solved,
        code: &[WideInstruction],
        ctx: DecodeContext<'_>,
        read: usize,
        end: usize,
    ) -> Option<Self> {
        let row = body.before[read].as_ref()?;
        let Effect::Input(Input::Argument(operand)) = row.effect? else {
            return None;
        };
        let key = operand.register_index()?;
        let Row::ElementRead {
            base,
            key: source,
            destination,
        } = Row::decode(code[read], ctx)?
        else {
            return None;
        };
        if source != operand || base == key || destination == key {
            return None;
        }
        let index = fixed_index(row.slots[key.index()])?;
        let value = body.normal_result(read, code[read], destination)?;
        let load = Self::entry_load(body, &code[..end], ctx, key, index)?;
        Some(Self {
            load,
            key,
            index,
            value,
            read,
        })
    }

    #[cold]
    fn entry_load(
        body: &Solved,
        code: &[WideInstruction],
        ctx: DecodeContext<'_>,
        key: Register,
        index: u32,
    ) -> Option<usize> {
        let load = (0..code.len()).find(|&pc| {
            matches!(Row::decode(code[pc], ctx),
            Some(Row::LoadConst { destination, constant }) if destination == key
                && constant.immediate().and_then(|v| v.as_number()) == Some(f64::from(index)))
        })?;
        if body.before[load].as_ref()?.effect.is_some() {
            return None;
        }
        Some(load)
    }

    // Check even unreachable bytecode. Neither a second definition nor
    // another observer of the numeric index can share this register.
    #[cold]
    fn private(&self, program: &ResidualProgram, code: &[WideInstruction]) -> bool {
        code.iter().enumerate().all(|(pc, &ins)| {
            let (reads, writes) = transfer(
                ins,
                program,
                &program.field_sites,
                &program.superinstructions,
            );
            reads.contains(self.key.index()) == (pc == self.read)
                && writes.contains(self.key.index()) == (pc == self.load)
        })
    }

    fn install(self, body: &mut Solved) {
        let key = self.key.index();
        for frame in body.entries.iter_mut().skip(1).flatten() {
            frame.slots[key] = self.value;
        }
        for (pc, row) in body.before.iter_mut().enumerate().skip(self.load) {
            let Some(row) = row else { continue };
            if pc == self.load {
                row.effect = Some(Effect::Input(Input::FixedArgument(self.index)));
            } else {
                row.slots[key] = self.value;
            }
            if pc == self.read {
                row.effect = Some(Effect::Alias(self.key));
            }
            if let Some(after) = row.returned.as_deref_mut() {
                after.slots[key] = self.value;
            }
        }
    }
}
