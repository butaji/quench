use crate::bitset::BitSet;
use crate::bytecode::{Function, Traits};

/// The instruction counts a census reports, summed over every function.
#[derive(Default)]
struct Traffic {
    capture_loads: usize,
    capture_stores: usize,
    environment_loads: usize,
    environment_stores: usize,
    max_depth: usize,
}

pub(super) fn report(functions: &[Function]) {
    let mut captured = functions
        .iter()
        .map(|function| BitSet::new(function.locals as usize))
        .collect::<Vec<_>>();
    let mut defining_closures = vec![0usize; functions.len()];
    let Traffic {
        capture_loads,
        capture_stores,
        environment_loads,
        environment_stores,
        max_depth,
    } = scan_traffic(functions, &mut captured, &mut defining_closures);
    let promoted_slots = defining_closures
        .iter()
        .enumerate()
        .filter(|(_, closures)| **closures != 0)
        .map(|(id, _)| functions[id].locals as usize)
        .sum::<usize>();
    let captured_slots = captured
        .iter()
        .map(|slots| slots.iter().count())
        .sum::<usize>();
    let closures_without_direct_free_variables = closures_without_direct_free_variables(functions);
    eprintln!(
        "{{\"kind\":\"quench-capture-census\",\"functions\":{},\"closure_sites\":{},\"defining_functions\":{},\"promoted_slots\":{promoted_slots},\"captured_slots\":{captured_slots},\"avoidable_slots\":{},\"promoted_bytes\":{},\"captured_bytes\":{},\"environment_loads\":{environment_loads},\"environment_stores\":{environment_stores},\"capture_loads\":{capture_loads},\"capture_stores\":{capture_stores},\"max_capture_depth\":{max_depth},\"closures_without_direct_free_variables\":{closures_without_direct_free_variables}}}",
        functions.len(),
        defining_closures.iter().sum::<usize>(),
        defining_closures
            .iter()
            .filter(|count| **count != 0)
            .count(),
        promoted_slots.saturating_sub(captured_slots),
        promoted_slots * size_of::<crate::value::Value>(),
        captured_slots * size_of::<crate::value::Value>(),
    );
}

/// Counts each function's instructions by kind, marking the slots of the owners its captures address.
fn scan_traffic(
    functions: &[Function],
    captured: &mut [BitSet],
    defining_closures: &mut [usize],
) -> Traffic {
    let mut traffic = Traffic::default();
    for (id, function) in functions.iter().enumerate() {
        for instruction in &function.code {
            let traits = instruction.op().traits();
            if traits.has(Traits::MAKES_CLOSURE) {
                defining_closures[id] += 1;
            } else if traits.has(Traits::ENV_LOCAL_LOAD) {
                traffic.environment_loads += 1;
            } else if traits.has(Traits::ENV_LOCAL_STORE) {
                traffic.environment_stores += 1;
            } else if instruction.op().addresses_capture() {
                traffic.capture_loads += usize::from(traits.has(Traits::CAPTURE_LOAD));
                traffic.capture_stores += usize::from(traits.has(Traits::CAPTURE_STORE));
                let depth = usize::from(instruction.capture_depth());
                traffic.max_depth = traffic.max_depth.max(depth);
                if let Some(owner) = ancestor(functions, id, depth + 1) {
                    let slot = usize::from(instruction.capture_slot());
                    if slot < captured[owner].len() {
                        captured[owner].insert(slot);
                    }
                }
            }
        }
    }
    traffic
}

/// The functions after the first (the script) that address no capture of their own.
fn closures_without_direct_free_variables(functions: &[Function]) -> usize {
    functions
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, function)| {
            !function
                .code
                .iter()
                .any(|instruction| instruction.op().addresses_capture())
        })
        .count()
}

fn ancestor(functions: &[Function], mut function: usize, distance: usize) -> Option<usize> {
    for _ in 0..distance {
        function = functions.get(function)?.parent? as usize;
    }
    Some(function)
}
