use super::*;

/// `inductive_int32` for the header contract `required`: an int32, or a Number (an
/// accumulator that enters as an int32 or a double and every definition keeps a Number).
#[allow(clippy::too_many_arguments)]
pub(crate) fn inductive(
    initial: &mut [Type],
    mut candidates: quench_runtime::dataflow::BitSet,
    required: Type,
    body: std::ops::RangeInclusive<usize>,
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    native_calls: bool,
    raises: &[Raise],
    observed: Observed<'_>,
) -> Option<Facts> {
    // Each unsuccessful iteration removes at least one candidate. Compile
    // work is bounded by candidate count, without a semantic iteration cap.
    while !candidates.is_empty() {
        let mut inputs = initial.to_vec();
        for register in candidates.iter() {
            inputs[register] = required;
        }
        let facts = analyze(
            *body.start(),
            &inputs,
            instructions,
            leaders,
            constants,
            written,
            own_shape,
            native_calls,
            raises,
            Seeds::observing(observed),
        );
        let rejected = rejections(
            &facts,
            &candidates,
            required,
            initial.len(),
            instructions,
            leaders,
            constants,
            written,
            native_calls,
            body.clone(),
        );
        if rejected.is_empty() {
            initial.copy_from_slice(&inputs);
            return Some(facts);
        }
        for register in rejected.iter() {
            candidates.remove(register);
        }
    }
    None
}

fn rejections(
    facts: &Facts,
    candidates: &quench_runtime::dataflow::BitSet,
    required: Type,
    len: usize,
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    native_calls: bool,
    body: std::ops::RangeInclusive<usize>,
) -> quench_runtime::dataflow::BitSet {
    let mut rejected: quench_runtime::dataflow::BitSet =
        quench_runtime::dataflow::BitSet::with_capacity(len);
    for register in candidates.iter() {
        if !facts
            .backedge()
            .get(register)
            .is_some_and(|ty| ty.is_subtype(required))
        {
            rejected.insert(register);
        }
    }
    facts.for_each_definition(
        instructions,
        leaders,
        constants,
        written,
        native_calls,
        body.clone(),
        |pc, register, ty| {
            let index = usize::from(register);
            if body.contains(&pc) && candidates.contains(index) && !ty.is_subtype(required) {
                rejected.insert(index);
            }
        },
    );
    rejected
}

/// Prove int32 header contracts of inner loops by induction: each candidate (a loop header
/// and a register) holds an int32 there when every definition in its loop's body yields one
/// under all the contracts. Rejecting one removes it from the next iteration's hypothesis.
#[allow(clippy::too_many_arguments)]
pub(crate) fn loop_int32(
    entry: usize,
    initial: &[Type],
    mut candidates: Vec<(Contract, std::ops::RangeInclusive<usize>)>,
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    native_calls: bool,
    raises: &[Raise],
    observed: Observed<'_>,
) -> Option<Facts> {
    while !candidates.is_empty() {
        let contracts: Vec<Contract> = candidates.iter().map(|(contract, _)| *contract).collect();
        let seeds = Seeds {
            contracts: &contracts,
            ..Seeds::observing(observed)
        };
        let facts = analyze(
            entry,
            initial,
            instructions,
            leaders,
            constants,
            written,
            own_shape,
            native_calls,
            raises,
            seeds,
        );
        let rejected = rejected_contracts(
            entry,
            &candidates,
            &facts,
            instructions,
            leaders,
            constants,
            written,
            native_calls,
        );
        if !rejected.contains(&true) {
            return Some(facts);
        }
        let mut index = 0;
        candidates.retain(|_| {
            index += 1;
            !rejected[index - 1]
        });
    }
    None
}

fn rejected_contracts(
    entry: usize,
    candidates: &[(Contract, std::ops::RangeInclusive<usize>)],
    facts: &Facts,
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    native_calls: bool,
) -> Vec<bool> {
    let mut rejected = vec![false; candidates.len()];
    let span = candidates.iter().map(|(_, body)| body);
    let (first, last) = (
        span.clone()
            .map(|body| *body.start())
            .min()
            .unwrap_or(entry),
        span.map(|body| *body.end()).max().unwrap_or(entry),
    );
    facts.for_each_definition(
        instructions,
        leaders,
        constants,
        written,
        native_calls,
        first..=last,
        |pc, register, ty| {
            for (index, ((_, candidate, required), body)) in candidates.iter().enumerate() {
                if *candidate == register && body.contains(&pc) && !ty.is_subtype(*required) {
                    rejected[index] = true;
                }
            }
        },
    );
    rejected
}
