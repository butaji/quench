//! The one frame's unit tests: the lane's script activations as headers and records, read as views, popped and spilled.

use super::*;

fn script(
    function: u32,
    caller_registers: *mut Value,
    completion: Completion,
    kept: u16,
) -> Activation {
    Activation::of_parts(
        function,
        std::ptr::null(),
        std::ptr::null(),
        Registers(caller_registers),
        ProgramId::MAIN,
        ActivationKind::Script(ScriptActivation {
            callee: Value::UNDEFINED,
            argc: 1,
            completion,
            forwards: kept != 0,
            kept,
            environment: false,
            record: std::ptr::null_mut(),
        }),
    )
}

/// Pushes four script activations into the lane's windows, each calling the one before it,
/// and returns the windows.
fn push_script_activations(stack: &mut LaneStack) -> [*mut Value; 4] {
    let base = stack.values.as_mut_ptr();
    let windows = [16, 48, 80, 112].map(|at| base.wrapping_add(at));
    let shapes = [
        (Completion::Plain, 0),
        (Completion::Plain, 5),
        (Completion::Cross, 0),
        (Completion::Constructs, 0),
    ];
    for (index, (&window, &(completion, kept))) in windows.iter().zip(&shapes).enumerate() {
        let caller = if index == 0 {
            std::ptr::null_mut()
        } else {
            windows[index - 1]
        };
        // SAFETY: the windows lie in the values' reservation, each past the context words.
        unsafe { stack.push_activation(script(index as u32, caller, completion, kept), window) };
    }
    windows
}

/// The four frames read as their headers: the views list them outermost first with their completions and kept counts,
/// the innermost is the top frame, and the completions run innermost first.
fn assert_headers_read_as_frames(stack: &LaneStack) {
    let viewed: Vec<(u32, Completion, u16)> = stack
        .frames()
        .map(|frame| {
            let script = frame.script().unwrap();
            (frame.function(), script.completion, script.kept)
        })
        .collect();
    assert!(
        viewed
            == vec![
                (0, Completion::Plain, 0),
                (1, Completion::Plain, 5),
                (2, Completion::Cross, 0),
                (3, Completion::Constructs, 0)
            ]
    );
    assert!(stack.top_frame().unwrap().script().unwrap().completion == Completion::Constructs);
    assert!(stack.top_frame().unwrap().completion() == Some(Completion::Constructs));
    let returns: Vec<Option<Completion>> = stack
        .frames_innermost()
        .map(|frame| frame.completion())
        .collect();
    assert!(
        returns
            == vec![
                Some(Completion::Constructs),
                Some(Completion::Cross),
                Some(Completion::Plain),
                Some(Completion::Plain)
            ]
    );
}

/// One-frame-one-call.md F4: every script activation of the lane's windows is a header, its
/// side record pushed beside it where its flags name one; the view, the header pop and the
/// spill read the same records a record push would have held.
#[test]
fn a_side_record_rides_with_its_header_and_spills_into_its_record() {
    let mut stack = LaneStack::default();
    let windows = push_script_activations(&mut stack);
    assert_eq!(stack.activation_count(), 4);
    // SAFETY: no walk runs.
    assert_eq!(
        unsafe { (*stack.sides.get()).len() },
        3,
        "the plain one carries no side record"
    );
    assert_headers_read_as_frames(&stack);
    let popped = stack.pop_activation().unwrap();
    assert!(popped.completion() == Some(Completion::Constructs));
    assert_eq!(popped.window_ptr(), windows[3]);
    assert_eq!(popped.caller_registers().0, windows[2]);
    assert_eq!(stack.plain.registers.get(), windows[2]);
    // The rest spill into the records a record push would have written.
    let records = stack.activations();
    assert_eq!(records.len(), 3);
    assert_eq!(records[1].script().unwrap().kept, 5);
    assert!(records[1].script().unwrap().forwards);
    assert!(records[2].script().unwrap().completion == Completion::Cross);
    assert_eq!(records[2].window_ptr(), windows[2]);
    assert_eq!(stack.plain.depth.get(), 0);
    // SAFETY: no walk runs.
    assert!(
        unsafe { (*stack.sides.get()).is_empty() },
        "a spill takes every side record into its record"
    );
}
