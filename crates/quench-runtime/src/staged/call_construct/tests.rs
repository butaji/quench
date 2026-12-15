use super::*;

#[test]
fn a_construction_is_admitted_only_where_the_run_constructs_and_nothing_is_pending() {
    assert!(concrete_admits_construct(true, true, false));
    assert!(!concrete_admits_construct(false, true, false));
    assert!(!concrete_admits_construct(true, false, false));
    assert!(!concrete_admits_construct(true, true, true));
    assert!(
        concrete_admits_construct_run(true, true) && !concrete_admits_construct_run(true, false)
    );
    assert!(concrete_unpending(false) && !concrete_unpending(true));
}

#[test]
fn the_completion_yields_an_object_else_the_receiver_in_the_context_word() {
    let mut words = [0_u64; frame::CONTEXT_WORDS + 2];
    let window = unsafe { words.as_mut_ptr().add(frame::CONTEXT_WORDS) } as u64;
    let mut stage = super::super::Concrete::new();
    super::super::protocol::write_context(
        &mut stage,
        window,
        super::super::protocol::WindowContext {
            this: 11,
            env: 12,
            capture: 13,
        },
    );
    assert_eq!(words[frame::CONTEXT_WORDS - frame::CONTEXT_THIS], 11);
    assert_eq!(words[frame::CONTEXT_WORDS - frame::CONTEXT_ENV], 12);
    assert_eq!(words[frame::CONTEXT_WORDS - frame::CONTEXT_CAPTURE], 13);
    assert_eq!(concrete_complete_construct(window, 7, true), 7);
    assert_eq!(concrete_complete_construct(window, 7, false), 11);
    assert_eq!(concrete_construct_value(7, 11, false), 11);
    assert_eq!(concrete_forwarder_value(7, 11), 11);
}
