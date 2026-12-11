//! Lane activation storage and general-pop accounting, not a whole call/return cost.
//! Script fast returns bypass `pop_activation`; guest compositions cover that path.

use super::*;

const ACTIVATIONS: usize = 64;
const WASM_REGISTERS: usize = 7;
const WASM_STORAGE_BYTES: usize = WASM_REGISTERS * size_of::<Value>();

#[derive(Clone, Copy)]
enum Kinds {
    Script,
    Wasm,
    Mixed,
}

/// The window of activation `index`: each past the context words its header takes below it
/// (`staged::protocol`), and past the previous window's registers.
fn window(stack: &mut LaneStack, index: usize) -> *mut Value {
    let context = quench_runtime::vm::lane_values::CONTEXT;
    stack
        .values
        .as_mut_ptr()
        .wrapping_add(context + index * (WASM_REGISTERS + context))
}

/// Activation `index` of a batch of `kinds`, called from the window `caller` (null for the first).
fn activation(kinds: Kinds, index: usize, caller: *mut Value) -> Activation {
    let wasm = match kinds {
        Kinds::Script => false,
        Kinds::Wasm => true,
        Kinds::Mixed => !index.is_multiple_of(2),
    };
    Activation {
        callee: std::ptr::null(),
        this: 0,
        body: 0,
        window: 0,
        function: index as u32,
        call: std::ptr::null(),
        caller_base: std::ptr::null(),
        caller_registers: Registers(caller),
        caller_program: ProgramId::MAIN,
        kind: if wasm {
            ActivationKind::Wasm {
                memory: MemoryView::NONE,
                frame_storage_bytes: WASM_STORAGE_BYTES,
                program: ProgramId::MAIN,
                pc: 0,
            }
        } else {
            ActivationKind::Script(ScriptActivation {
                callee: Value::UNDEFINED,
                argc: 0,
                completion: Completion::Plain,
                forwards: false,
                kept: 0,
                environment: false,
                record: std::ptr::null_mut(),
            })
        },
    }
}

#[test]
fn activation_storage_tracks_mixed_push_pop_and_empty_stack() {
    println!(
        "Activation={} align={} ActivationKind={} ScriptActivation={} MemoryView={} reserved_batch_bytes={}",
        size_of::<Activation>(),
        align_of::<Activation>(),
        size_of::<ActivationKind>(),
        size_of::<ScriptActivation>(),
        size_of::<MemoryView>(),
        ACTIVATIONS * size_of::<Activation>()
    );
    for kinds in [Kinds::Script, Kinds::Wasm, Kinds::Mixed] {
        let mut stack = LaneStack::default();
        stack.activations_mut().reserve(ACTIVATIONS);
        let expected = push_batch(&mut stack, kinds);
        pop_batch(&mut stack, expected);
    }
}

/// Pushes a full batch of `kinds` onto `stack`, checking the storage each push books; returns the
/// frame storage the batch holds.
fn push_batch(stack: &mut LaneStack, kinds: Kinds) -> usize {
    let mut expected = 0;
    for index in 0..ACTIVATIONS {
        let caller = if index == 0 {
            std::ptr::null_mut()
        } else {
            window(stack, index - 1)
        };
        let entry = activation(kinds, index, caller);
        let bytes = if entry.script().is_some() {
            0
        } else {
            WASM_STORAGE_BYTES
        };
        expected += bytes;
        // SAFETY: capacity was reserved for the complete batch.
        let at = window(stack, index);
        unsafe { stack.push_activation(entry, at) };
        assert_eq!(stack.wasm_storage_bytes, expected);
    }
    expected
}

/// Pops the batch that `push_batch` pushed, from `expected` frame storage down to none.
fn pop_batch(stack: &mut LaneStack, mut expected: usize) {
    for index in (0..ACTIVATIONS).rev() {
        let entry = stack.pop_activation().unwrap();
        assert_eq!(entry.function(), index as u32);
        assert_eq!(entry.window_ptr(), window(stack, index));
        assert_eq!(entry.caller_program(), ProgramId::MAIN);
        let bytes = if entry.completion().is_some() {
            0
        } else {
            WASM_STORAGE_BYTES
        };
        expected -= bytes;
        assert_eq!(stack.wasm_storage_bytes, expected);
    }
    assert!(stack.pop_activation().is_none());
    assert_eq!(stack.wasm_storage_bytes, 0);
}
