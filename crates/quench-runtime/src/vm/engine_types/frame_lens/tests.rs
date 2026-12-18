use super::*;
use quench_edge::{LayoutId, ShapeId};
use quench_rows::call_facts::{ExactShape, UNKNOWN_LANGUAGES};
use quench_rows::optics::assert_lens_laws;

const INT: u16 = 1 << 0;
const STRING: u16 = 1 << 1;

fn languages(languages: u16) -> ArgFact {
    ArgFact::new(languages, None)
}

#[test]
fn an_empty_requirement_is_met_by_every_frame() {
    let wanted = FrameFacts::default();
    assert!(FrameFacts::default().satisfies(&wanted));
    assert!(FrameFacts::of([(0, languages(INT))]).satisfies(&wanted));
}

#[test]
fn an_unproven_register_meets_only_an_unconstrained_requirement() {
    let unconstrained = FrameFacts::of([(0, ArgFact::UNKNOWN)]);
    let int = FrameFacts::of([(0, languages(INT))]);
    assert!(FrameFacts::default().satisfies(&unconstrained));
    assert!(!FrameFacts::default().satisfies(&int));
    assert!(!FrameFacts::of([(0, ArgFact::new(UNKNOWN_LANGUAGES, None))]).satisfies(&int));
}

#[test]
fn a_language_fact_must_lie_within_the_declared_languages() {
    let wanted = FrameFacts::of([(3, languages(INT | STRING))]);
    assert!(FrameFacts::of([(3, languages(STRING))]).satisfies(&wanted));
    assert!(!FrameFacts::of([(3, languages(INT | 1 << 2))]).satisfies(&wanted));
}

#[test]
fn a_shape_requirement_needs_the_same_shape_and_layout() {
    let shape = ExactShape { shape: ShapeId::from_raw(7), link: None, layout: Some(LayoutId::from_raw(9)) };
    let wanted = FrameFacts::of([(1, ArgFact::new(UNKNOWN_LANGUAGES, Some(shape)))]);
    let held = ExactShape { shape: ShapeId::from_raw(7), link: Some(2), layout: Some(LayoutId::from_raw(9)) };
    assert!(FrameFacts::of([(1, ArgFact::new(UNKNOWN_LANGUAGES, Some(held)))]).satisfies(&wanted));
    let other = ExactShape { layout: Some(LayoutId::from_raw(4)), ..held };
    assert!(!FrameFacts::of([(1, ArgFact::new(UNKNOWN_LANGUAGES, Some(other)))]).satisfies(&wanted));
}

#[test]
fn select_takes_the_first_residual_the_frame_meets_else_the_interpreter() {
    let int = FrameFacts::of([(0, languages(INT))]);
    let any = FrameFacts::default();
    let entries = [(int.clone(), 1u32), (any, 2u32)];
    assert_eq!(select(&entries, &FrameFacts::of([(0, languages(INT))])), Target::Residual(1));
    assert_eq!(select(&entries, &FrameFacts::default()), Target::Residual(2));
    assert_eq!(select::<u32>(&[(int, 1)], &FrameFacts::default()), Target::Unspecialized);
}

fn words(bits: &[u64]) -> Box<[Value]> {
    bits.iter().map(|&bits| Value::from_bits(bits)).collect()
}

/// Register 0 lives in scratch home 2 and register 2 in home 0: a leave moves the frame's homes into its registers.
fn leave_map() -> FrameMap {
    FrameMap {
        live: Box::new([
            (Register::from_raw(0), Home::Scratch(2)),
            (Register::from_raw(2), Home::Scratch(0)),
        ]),
    }
}

#[test]
fn a_frame_map_satisfies_the_lens_laws_over_its_homes_and_registers() {
    let homes = [
        (Scratch(words(&[1, 2, 3])), words(&[7, 8])),
        (Scratch(words(&[4, 5, 6])), words(&[0, 9])),
    ];
    assert_lens_laws(&leave_map(), &homes);
    let registers = [
        (Registers(words(&[1, 2, 3, 4])), words(&[7, 8])),
        (Registers(words(&[5, 6, 7, 8])), words(&[0, 9])),
    ];
    assert_lens_laws(&leave_map(), &registers);
}

#[test]
fn a_leave_transfers_its_homes_into_the_registers_it_names() {
    let map = leave_map();
    let mut scratch = Scratch(words(&[10, 20, 30]));
    let mut registers = Registers(words(&[1, 2, 3, 4]));
    let live = Lens::<Scratch, Box<[Value]>>::get(&map, &mut scratch);
    Lens::<Registers, Box<[Value]>>::put(&map, &mut registers, live);
    assert_eq!(registers, Registers(words(&[30, 2, 10, 4])));
}
