//! Two indexed Number additions below dispatch. Register roles are distinct;
//! production admission/alias analysis is deliberately not implemented here.
use super::*;
use crate::engine_prelude::operations::{
    ADDITION, immediate_number_pair, number_operator, number_value_operator,
};
use quench_runtime::heap::{ArrayStorageProofs, Heap, LaneProofScope, Object};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
#[repr(u16)]
enum Slot {
    FirstBase,
    SecondBase,
    FirstIndex,
    SecondIndex,
    FirstRead,
    SecondRead,
    Accumulator,
    Intermediate,
    Result,
}
const REGISTER_COUNT: usize = Slot::Result as usize + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    First,
    Second,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stop {
    Update(Step),
    Read(Step),
    Operator(Step),
    Complete,
}

pub fn initial(first: Value, second: Value, accumulator: Value) -> [Value; REGISTER_COUNT] {
    let mut state = [Value::UNDEFINED; REGISTER_COUNT];
    state[Slot::FirstBase as usize] = first;
    state[Slot::SecondBase as usize] = second;
    state[Slot::FirstIndex as usize] = Value::integer(-1);
    state[Slot::SecondIndex as usize] = Value::integer(-1);
    state[Slot::Accumulator as usize] = accumulator;
    state
}

#[inline(always)]
fn read(proofs: &ArrayStorageProofs, r: Registers, step: Step) -> Result<Value, Stop> {
    let (base, index, result) = match step {
        Step::First => (Slot::FirstBase, Slot::FirstIndex, Slot::FirstRead),
        Step::Second => (Slot::SecondBase, Slot::SecondIndex, Slot::SecondRead),
    };
    let next = integer_increment::<false>(r.get(Register::from_raw(index as u16))).ok_or(Stop::Update(step))?;
    r.set(Register::from_raw(index as u16), Value::integer(next));
    let value = usize::try_from(next)
        .ok()
        .and_then(|index| proofs.element(base as u16, r.get(Register::from_raw(base as u16)), index))
        .ok_or(Stop::Read(step))?;
    r.set(Register::from_raw(result as u16), value);
    Ok(value)
}

/// The first addition of `pair`: the accumulator plus `element`, forwarded as a Number pair where
/// `FORWARD`, else materialized into the intermediate register.
#[inline]
fn first_sum<const FORWARD: bool>(r: Registers, accumulator: Value, element: Value) -> Option<f64> {
    if FORWARD {
        Value::number_pair(accumulator, element)
            .or_else(|| immediate_number_pair(accumulator, element))
            .and_then(|(a, b)| number_operator::<ADDITION>(a, b))
    } else {
        let value = number_value_operator::<ADDITION>(accumulator, element)?;
        r.set(Register::from_raw(Slot::Intermediate as u16), value);
        // Unused in the materialized variant; it reads the actual register below.
        Some(0.0)
    }
}

/// The second addition of `pair`: reads the second element and adds it to the first sum, forwarded
/// as `first` where `FORWARD`, else to the materialized intermediate register.
#[inline]
fn second_sum<const FORWARD: bool>(
    proofs: &ArrayStorageProofs,
    r: Registers,
    first: f64,
) -> Result<Value, Stop> {
    let element = read(proofs, r, Step::Second)?;
    let result = if FORWARD {
        immediate_number_pair(Value::number(first), element)
            .and_then(|(a, b)| number_operator::<ADDITION>(a, b))
            .map(Value::number)
    } else {
        number_value_operator::<ADDITION>(r.get(Register::from_raw(Slot::Intermediate as u16)), element)
    };
    result.ok_or(Stop::Operator(Step::Second))
}

#[inline(always)]
fn pair<const FORWARD: bool, const LIVE: bool>(proofs: &ArrayStorageProofs, r: Registers) -> Stop {
    let element = match read(proofs, r, Step::First) {
        Ok(value) => value,
        Err(stop) => return stop,
    };
    let accumulator = r.get(Register::from_raw(Slot::Accumulator as u16));
    let Some(first) = first_sum::<FORWARD>(r, accumulator, element) else {
        return Stop::Operator(Step::First);
    };
    let second = second_sum::<FORWARD>(proofs, r, first);
    // A later fallback must observe the completed first operation, even when the
    // intermediate would be dead on successful completion of the pair.
    if FORWARD && (LIVE || second.is_err()) {
        r.set(Register::from_raw(Slot::Intermediate as u16), Value::number(first));
    }
    match second {
        Ok(value) => {
            r.set(Register::from_raw(Slot::Result as u16), value);
            Stop::Complete
        }
        Err(stop) => stop,
    }
}

fn array(heap: &mut Heap, values: &[Value]) -> Value {
    heap.alloc_array_of(Value::NULL, values)
}

fn compare(proofs: &ArrayStorageProofs, initial: [Value; REGISTER_COUNT]) -> Stop {
    let mut expected = initial;
    let stop = pair::<false, true>(proofs, Registers(expected.as_mut_ptr()));
    let mut live = initial;
    assert_eq!(
        pair::<true, true>(proofs, Registers(live.as_mut_ptr())),
        stop
    );
    assert_eq!(live, expected, "live intermediate: {stop:?}");
    let mut dead = initial;
    assert_eq!(
        pair::<true, false>(proofs, Registers(dead.as_mut_ptr())),
        stop
    );
    if stop == Stop::Complete {
        // This is the sole unobserved register under the kernel's dead-result contract.
        expected[Slot::Intermediate as usize] = initial[Slot::Intermediate as usize];
    }
    assert_eq!(dead, expected, "dead intermediate: {stop:?}");
    stop
}

fn boundary_values(object: Value) -> Vec<Value> {
    let mut values = vec![
        0.0,
        -0.0,
        0.25,
        -0.25,
        f64::from(i32::MIN),
        f64::from(i32::MAX),
        f64::from(i32::MAX) + 1.0,
        f64::MIN_POSITIVE,
        f64::MIN_POSITIVE * f64::EPSILON,
        f64::MAX,
        -f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ]
    .into_iter()
    .map(Value::number)
    .collect::<Vec<_>>();
    values.extend([
        Value::UNDEFINED,
        Value::NULL,
        Value::TRUE,
        object,
        Value::DELETED,
    ]);
    values
}

fn sweep_index_pairs(
    proofs: &ArrayStorageProofs,
    first: Value,
    second: Value,
    values: &Vec<Value>,
    reached: &mut BTreeSet<Stop>,
) {
    for &accumulator in values {
        for first_index in 0..values.len() {
            for second_index in 0..values.len() {
                let mut state = initial(first, second, accumulator);
                state[Slot::FirstIndex as usize] = Value::integer(first_index as i32 - 1);
                state[Slot::SecondIndex as usize] = Value::integer(second_index as i32 - 1);
                reached.insert(compare(proofs, state));
            }
        }
    }
}

fn sweep_indexed_slots(
    proofs: &ArrayStorageProofs,
    first: Value,
    second: Value,
    values: &[Value],
    reached: &mut BTreeSet<Stop>,
) {
    for slot in [Slot::FirstIndex, Slot::SecondIndex] {
        for index in [
            Value::integer(-2),
            Value::integer(i32::MAX),
            Value::number(0.5),
            Value::integer(values.len() as i32),
        ] {
            let mut state = initial(first, second, Value::number(0.25));
            state[slot as usize] = index;
            reached.insert(compare(proofs, state));
        }
    }
}

fn sweep_base_slots(
    proofs: &ArrayStorageProofs,
    first: Value,
    second: Value,
    object: Value,
    reached: &mut BTreeSet<Stop>,
) {
    for slot in [Slot::FirstBase, Slot::SecondBase] {
        let mut state = initial(first, second, Value::number(0.25));
        state[slot as usize] = object;
        reached.insert(compare(proofs, state));
    }
}

fn assert_all_outcomes(reached: BTreeSet<Stop>) {
    assert_eq!(
        reached,
        [
            Stop::Update(Step::First),
            Stop::Read(Step::First),
            Stop::Operator(Step::First),
            Stop::Update(Step::Second),
            Stop::Read(Step::Second),
            Stop::Operator(Step::Second),
            Stop::Complete
        ]
        .into_iter()
        .collect()
    );
}

#[test]
fn indexed_number_forwarding_restores_every_fallback_boundary() {
    let mut heap = Heap::new();
    let object = heap.alloc_object(Object::new(Value::NULL));
    let values = boundary_values(object);
    let first = array(&mut heap, &values);
    let second = array(&mut heap, &values);
    let mut proofs = ArrayStorageProofs::new();
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, Slot::FirstBase as u16, first));
    assert!(heap.prove_array_storage(&mut proofs, Slot::SecondBase as u16, second));
    let mut reached = std::collections::BTreeSet::new();
    sweep_index_pairs(&proofs, first, second, &values, &mut reached);
    sweep_indexed_slots(&proofs, first, second, &values, &mut reached);
    sweep_base_slots(&proofs, first, second, object, &mut reached);
    proofs.retire();
    assert_eq!(
        compare(&proofs, initial(first, second, Value::number(0.25))),
        Stop::Read(Step::First)
    );
    assert!(heap.prove_array_storage(&mut proofs, Slot::FirstBase as u16, first));
    assert_eq!(
        compare(&proofs, initial(first, second, Value::number(0.25))),
        Stop::Read(Step::Second)
    );
    assert_all_outcomes(reached);
}
