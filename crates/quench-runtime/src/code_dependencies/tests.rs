//! The dependency table's and the fuses' own tests.
use super::readers::CodeReaders;
use super::*;
use crate::typed_ir::Referent;
use crate::{Value, value_vec::ValueArena};
use std::cell::Cell;
use quench_edge::ShapeId;

#[test]
fn retirement_sets_the_invalidation_word_running_code_reads() {
    let invalidation = Invalidation::default();
    let publication = Rc::new(PublishedCode::with_invalidation((), invalidation.clone()));
    let reader: Rc<dyn DependentCode> = publication;
    let mut readers = CodeReaders::default();
    assert!(readers.subscribe(space::SLOT, 3, &reader));
    assert!(!invalidation.is_set());
    // SAFETY: the word is live while `invalidation` holds it.
    assert_eq!(unsafe { *(invalidation.address() as *const u64) }, 0);
    readers.retire_now(space::SLOT, 3);
    assert!(
        invalidation.is_set(),
        "a run already inside the code leaves at its next invalidation point"
    );
    assert_ne!(unsafe { *(invalidation.address() as *const u64) }, 0);
}

#[test]
fn retirement_unlinks_entry_but_preserves_execution_and_recovery_leases() {
    struct Body(Rc<Cell<usize>>);
    impl Drop for Body {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let drops = Rc::new(Cell::new(0));
    let publication = Rc::new(PublishedCode::new(Body(drops.clone())));
    let execution = publication.lease().unwrap();
    let recovery = execution.clone();
    let reader: Rc<dyn DependentCode> = publication.clone();
    let mut readers = CodeReaders::default();
    assert!(readers.subscribe(space::LAYOUT, 1, &reader));
    readers.retire_now(space::LAYOUT, 1);
    assert!(!publication.is_published());
    assert!(publication.lease().is_none());
    assert_eq!(drops.get(), 0);
    let replacement = PublishedCode::new(Body(drops.clone()));
    publication.retire();
    assert!(
        replacement.is_published(),
        "retiring old code does not unlink a replacement"
    );
    drop(execution);
    assert_eq!(drops.get(), 0, "recovery still owns the old code");
    drop(recovery);
    assert_eq!(drops.get(), 1);
    replacement.retire();
    assert_eq!(drops.get(), 2);
}
struct Code(Cell<bool>);
impl DependentCode for Code {
    fn is_published(&self) -> bool {
        self.0.get()
    }
    fn retire(&self) {
        self.0.set(false);
    }
}

#[test]
fn reader_sweeps_keep_live_subscribers_until_the_owner_changes() {
    let mut readers = CodeReaders::default();
    let make_code = || -> Rc<dyn DependentCode> { Rc::new(Code(Cell::new(true))) };
    let stable: Vec<_> = (0..64).map(|_| make_code()).collect();
    for reader in &stable {
        assert!(readers.subscribe(space::SLOT, 1, reader));
    }
    for _ in 0..512 {
        assert!(readers.subscribe(space::SLOT, 1, &make_code()));
        assert!(readers.subscribe(space::SLOT, 1, &stable[0]));
    }
    assert!(stable.iter().all(|code| code.is_published()));
    let retired = readers.take(space::SLOT, 1);
    assert_eq!(retired.len(), stable.len());
    retire_codes(retired);
    assert!(stable.iter().all(|code| !code.is_published()));
}

#[test]
fn readers_are_weak_selective_deduplicated_and_recycled() {
    let mut readers = CodeReaders::default();
    let first: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    let second: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    assert!(readers.subscribe(space::SLOT, 1, &first));
    assert!(readers.subscribe(space::SLOT, 1, &first));
    assert_eq!(
        Rc::strong_count(&first),
        1,
        "readers hold code weakly"
    );
    assert!(readers.subscribe(space::SLOT, 2, &second));
    assert!(readers.retire_now(space::SLOT, 1));
    assert!(!first.is_published());
    assert!(
        second.is_published(),
        "a change of another owner leaves the code standing"
    );
    assert!(!readers.retire_now(space::SLOT, 1), "an owner whose readers retired has none left");
    let third: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    let bytes = readers.memory_bytes();
    assert!(readers.subscribe(space::SLOT, 2, &third));
    assert_eq!(readers.memory_bytes(), bytes, "the retired reader's slot is reused");
    drop(second);
    let fourth: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    assert!(readers.subscribe(space::SLOT, 2, &fourth));
    assert_eq!(readers.memory_bytes(), bytes, "a dead reader is released and its slot reused");
    retire_codes(readers.take_all(space::SLOT));
    assert!(!third.is_published() && !fourth.is_published());
}

#[test]
fn slot_widening_and_census_reset_retire_owner_readers() {
    let mut arena = ValueArena::default();
    arena.track();
    arena.register_derived_shape(ShapeId::from_raw(1), 1, None);
    arena.register_derived_shape(ShapeId::from_raw(2), 2, Some((ShapeId::from_raw(1), 1)));
    arena.note_slot_value(1, 0, Value::integer(1), Referent::Unseen);
    let code: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    let dependency = SlotDependency {
        shape: ShapeId::from_raw(2),
        slot: 0,
        ty: Type::INT32,
        layout: None,
    };
    assert!(arena.subscribe_slot(dependency, &code));
    arena.note_slot_value(1, 0, Value::integer(2), Referent::Unseen);
    assert!(
        code.is_published(),
        "compatible parent-owner writes retain code"
    );
    arena.note_slot_value(2, 0, Value::number(0.5), Referent::Unseen);
    assert!(!code.is_published(), "child writes retire the shared owner");
    newer_reader_retires_on_raw_write(&mut arena, dependency);
}

/// A widened dependency admits a newer reader, which a raw writer then retires; a fresh census
/// then retires the readers it observed.
fn newer_reader_retires_on_raw_write(
    arena: &mut crate::value_vec::ValueArena,
    dependency: SlotDependency,
) {
    let newer: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    assert!(
        !arena.subscribe_slot(dependency, &newer),
        "revalidate before publication"
    );
    assert!(arena.subscribe_slot(
        SlotDependency {
            ty: Type::NUMBER,
            ..dependency
        },
        &newer
    ));
    arena.note_slot_type(1, 0, Type::ANY);
    assert!(
        !newer.is_published(),
        "raw-writer admission retires before exposing storage"
    );
    census_reset_retires_old_readers(arena, dependency);
}

/// A fresh census cannot retain the readers that the previous census observed.
fn census_reset_retires_old_readers(
    arena: &mut crate::value_vec::ValueArena,
    dependency: SlotDependency,
) {
    let reset: Rc<dyn DependentCode> = Rc::new(Code(Cell::new(true)));
    assert!(arena.subscribe_slot(
        SlotDependency {
            ty: Type::ANY,
            ..dependency
        },
        &reset
    ));
    arena.track();
    assert!(
        !reset.is_published(),
        "a fresh census cannot retain old observations' readers"
    );
}

#[test]
fn fuses_pop_on_their_slot_write_and_are_proved_again_after_a_layout_change() {
    use crate::Value;
    let (holder, other) = (Value::integer(1), Value::integer(2));
    let mut fuses = Fuses::default();
    assert_eq!(fuses.intact(IntactFuse::ArrayIterator, holder), None);
    fuses.prove(IntactFuse::ArrayIterator, holder, 4, Found::Slot(3));
    assert_eq!(fuses.intact(IntactFuse::ArrayIterator, holder), Some(true));
    assert_eq!(
        fuses.intact(IntactFuse::ArrayIterator, other),
        None,
        "another realm's holder proves its own"
    );
    assert_popped_after_layout_changes(&mut fuses, holder);
}

/// Slot writes pop the fuse only at its own slot, and a layout change asks for a new proof.
fn assert_popped_after_layout_changes(fuses: &mut Fuses, holder: crate::Value) {
    fuses.note_slot_write(4, 2);
    fuses.note_slot_write(5, 3);
    assert_eq!(
        fuses.intact(IntactFuse::ArrayIterator, holder),
        Some(true),
        "other slots and holders leave it"
    );
    fuses.note_layout_change(4);
    assert_eq!(
        fuses.intact(IntactFuse::ArrayIterator, holder),
        None,
        "a layout change asks for one proof"
    );
    fuses.prove(IntactFuse::ArrayIterator, holder, 4, Found::Slot(3));
    fuses.note_slot_write(4, 3);
    assert_eq!(fuses.intact(IntactFuse::ArrayIterator, holder), Some(false));
    fuses.note_layout_change(4);
    assert_eq!(
        fuses.intact(IntactFuse::ArrayIterator, holder),
        Some(false),
        "a popped fuse stays popped"
    );
    fuses.forget(4);
    assert_eq!(
        fuses.intact(IntactFuse::ArrayIterator, holder),
        None,
        "a dead holder's record is reused"
    );
}

#[test]
fn retirement_and_drop_skip_dead_entry_cells_and_unlink_live_ones() {
    const DEAD_ENTRY: usize = 10;
    const DEAD_STUB: usize = 1;
    const LIVE_ENTRY: usize = 20;
    const LIVE_STUB: usize = 2;
    const UNRETIRED_ENTRY: usize = 30;
    const UNRETIRED_STUB: usize = 3;
    let dead_cell = Box::new(Cell::new(DEAD_ENTRY));
    let dead_alive = Rc::new(Cell::new(true));
    let live_cell = Cell::new(LIVE_ENTRY);
    let live_alive = Rc::new(Cell::new(true));
    let publication = PublishedCode::new(());
    publication.on_retire(&dead_alive, &dead_cell, DEAD_ENTRY, DEAD_STUB);
    publication.on_retire(&live_alive, &live_cell, LIVE_ENTRY, LIVE_STUB);
    dead_alive.set(false);
    drop(dead_cell);
    publication.retire();
    assert_eq!(live_cell.get(), LIVE_STUB);

    let unretired_cell = Cell::new(UNRETIRED_ENTRY);
    let unretired_alive = Rc::new(Cell::new(true));
    let unretired = PublishedCode::new(());
    unretired.on_retire(
        &unretired_alive,
        &unretired_cell,
        UNRETIRED_ENTRY,
        UNRETIRED_STUB,
    );
    drop(unretired);
    assert_eq!(unretired_cell.get(), UNRETIRED_STUB);
}

#[test]
fn retired_and_dropped_publication_keeps_folded_roots_while_a_lease_lives() {
    use crate::{Value, folded_roots::FoldedRegistry};
    let mut roots = FoldedRoots::default();
    let object = Value::heap(13);
    roots.embed_heap_identity(object);
    let publication = Rc::new(PublishedCode::new(()));
    *publication.roots.borrow_mut() = roots.settled();
    let mut registry = FoldedRegistry::default();
    let rooted_code: Rc<dyn RootedCode> = publication.clone();
    registry.register(&rooted_code);
    drop(rooted_code);
    let lease = publication.lease().unwrap();
    publication.retire();
    drop(publication);
    let mut rooted = Vec::new();
    registry.extend_roots(&mut rooted);
    assert_eq!(rooted, [object]);
    drop(lease);
    rooted.clear();
    registry.extend_roots(&mut rooted);
    assert!(rooted.is_empty());
}

#[test]
fn replacing_a_fuse_proof_checks_both_holders_before_publication() {
    let mut fuses = Fuses::default();
    let fuse = IntactFuse::ArrayIterator;
    let (holder, other) = (crate::Value::TRUE, crate::Value::FALSE);
    assert!(!fuses.prove(fuse, holder, 4, Found::Slot(3)));
    assert!(!fuses.prove(fuse, holder, 4, Found::Slot(3)));
    assert!(fuses.prove(fuse, other, 5, Found::Slot(2)));
    assert_eq!(fuses.intact(fuse, holder), None);
    assert_eq!(fuses.intact(fuse, other), Some(true));
    assert_eq!(fuses.slot(fuse), Some(2));
    assert_eq!(fuses.note_slot_write(4, 3), 0);
    assert!(fuses.prove(fuse, other, 5, Found::Other));
    assert_eq!(fuses.intact(fuse, other), Some(false));
    assert_eq!(fuses.slot(fuse), None);
}

#[test]
fn absence_proofs_break_when_the_key_is_added_and_pop_when_it_is_found() {
    let (fuse, holder) = (IntactFuse::ObjectToPrimitiveAbsent, crate::Value::TRUE);
    let mut fuses = Fuses::default();
    fuses.prove(fuse, holder, 4, Found::Absent);
    assert_eq!(fuses.intact(fuse, holder), Some(true));
    assert_eq!(fuses.slot(fuse), None, "an absent key has no slot");
    assert_eq!(fuses.note_slot_write(4, 0), 0, "no slot write reaches an absent key");
    assert_ne!(fuses.note_layout_change(4), 0, "adding the key changes the layout");
    assert_eq!(fuses.intact(fuse, holder), None);
    assert!(
        fuses.prove(fuse, holder, 4, Found::Other),
        "a key found where none was proved pops the fuse"
    );
    assert_eq!(fuses.intact(fuse, holder), Some(false));
}

#[test]
fn plain_object_to_primitive_fuses_pop_on_their_own_bits_past_the_sixteenth() {
    let (holder, subject) = (crate::Value::TRUE, 4);
    let mut fuses = Fuses::default();
    fuses.prove(IntactFuse::ObjectToString, holder, subject, Found::Slot(1));
    fuses.prove(IntactFuse::ObjectValueOf, holder, subject, Found::Slot(2));
    fuses.prove(
        IntactFuse::ObjectToStringTagAbsent,
        holder,
        subject,
        Found::Absent,
    );
    assert_eq!(
        fuses.note_slot_write(subject, 2),
        1 << IntactFuse::ObjectValueOf as u32,
        "the fuse past the sixteenth keeps its own bit in the retirement mask"
    );
    assert_eq!(fuses.intact(IntactFuse::ObjectValueOf, holder), Some(false));
    assert_eq!(fuses.intact(IntactFuse::ObjectToString, holder), Some(true));
    assert_ne!(
        fuses.note_layout_change(subject),
        0,
        "a @@toStringTag added to the prototype"
    );
    assert_eq!(fuses.intact(IntactFuse::ObjectToStringTagAbsent, holder), None);
    assert_eq!(fuses.intact(IntactFuse::ObjectToString, holder), None);
}
