use super::*;
use crate::staged::{Concrete, frame};

/// The words a test window covers: the frame context, then the largest window the tests enter.
const WINDOW_WORDS: usize = frame::CONTEXT_WORDS + 3 + ENTRY_WORDS as usize + 3 + 3;

/// Enters a window over `words`, whose first words are the frame context, for `shape` and
/// `passed`, with the context `this` 7, `env` 8, `capture` 9; returns the first local.
fn enter_window(
    words: &mut [u64; WINDOW_WORDS],
    shape: EnvironmentShape,
    passed: EnvironmentPassed<u64>,
) -> u64 {
    let registers = unsafe { words.as_mut_ptr().add(frame::CONTEXT_WORDS) } as u64;
    let context = WindowContext {
        this: 7,
        env: 8,
        capture: 9,
    };
    enter_environment(
        &mut Concrete::new(),
        registers,
        shape,
        passed,
        context,
    )
}

/// The values a test window passes: `arguments`, the first `in_registers` of them in registers,
/// the first `bound` parameters, and an optional self binding.
fn passing(
    arguments: &[u64],
    in_registers: u16,
    bound: u16,
    self_binding: Option<(u16, u64)>,
) -> EnvironmentPassed<u64> {
    EnvironmentPassed {
        arguments: arguments.as_ptr() as u64,
        count: arguments.len() as u16,
        bound,
        in_registers,
        rest: None,
        self_binding,
    }
}

#[test]
fn an_environment_window_lays_its_entries_past_its_registers() {
    const CONTEXT: usize = frame::CONTEXT_WORDS;
    let undefined = Value::UNDEFINED.to_bits();
    let passed = [11_u64, 22, 33];
    let mut words = [0_u64; WINDOW_WORDS];
    let shape = EnvironmentShape {
        registers: 2,
        live: 1,
        locals: 3,
        captured: 0b10,
    };
    let local = enter_window(&mut words, shape, passing(&passed, 0, 2, Some((2, 99))));
    let registers = unsafe { words.as_ptr().add(CONTEXT) } as u64;
    let entries = registers + 2 * 8;
    assert_eq!(local, entries + u64::from(ENTRY_WORDS) * 8);
    let w = &words[CONTEXT..];
    assert_eq!(w[0], undefined);
    assert_eq!(w[1], 0, "a register past the live ones is not written");
    let first = usize::from(shape.registers);
    let header = first + usize::from(ENTRY_STORAGE);
    let storage = w[header..].as_ptr() as u64;
    assert_eq!(&w[first..header], &[Value::DELETED.to_bits(), storage, shape.captured]);
    assert_eq!(&w[header..header + usize::from(STORAGE_WORDS)], &[u64::from(shape.locals), 0, 0]);
}

#[test]
fn an_environment_window_keeps_the_passed_values_and_its_context() {
    const CONTEXT: usize = frame::CONTEXT_WORDS;
    let passed = [11_u64, 22, 33];
    let mut words = [0_u64; WINDOW_WORDS];
    let shape = EnvironmentShape {
        registers: 2,
        live: 1,
        locals: 3,
        captured: 0b10,
    };
    enter_window(&mut words, shape, passing(&passed, 0, 2, Some((2, 99))));
    let w = &words[CONTEXT..];
    let local = usize::from(shape.registers + ENTRY_WORDS);
    let kept = local + usize::from(shape.locals);
    assert_eq!(
        &w[local..kept],
        &[11, 22, 99],
        "parameters bound, the rest undefined, then the self binding"
    );
    assert_eq!(&w[kept..kept + passed.len()], &passed, "every value kept after the locals");
    assert_eq!(
        &words[CONTEXT - 3..CONTEXT],
        &[9, 8, 7],
        "capture, env, this below register 0"
    );
}

#[test]
fn parameters_promoted_in_place_start_in_their_registers_and_leave_their_locals_undefined() {
    const CONTEXT: usize = frame::CONTEXT_WORDS;
    let undefined = Value::UNDEFINED.to_bits();
    let passed = [11_u64, 22, 33];
    let mut words = [0_u64; WINDOW_WORDS];
    let shape = EnvironmentShape {
        registers: 3,
        live: 3,
        locals: 3,
        captured: 0b100,
    };
    let local = enter_window(&mut words, shape, passing(&passed, 2, 3, None));
    let registers = unsafe { words.as_ptr().add(CONTEXT) } as u64;
    let w = &words[CONTEXT..];
    assert_eq!(
        &w[0..3],
        &[11, 22, undefined],
        "promoted parameters in registers 0 and 1, the rest `undefined`"
    );
    let locals = (local - registers) as usize / 8;
    assert_eq!(
        &w[locals..locals + 3],
        &[undefined, undefined, 33],
        "a promoted parameter's local stays `undefined`"
    );
    assert_eq!(
        &w[locals + 3..locals + 6],
        &passed,
        "every value kept after the locals"
    );
}
