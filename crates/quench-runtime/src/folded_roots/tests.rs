use super::*;
use std::cell::Cell;

struct Code(Cell<bool>, FoldedRoots);
impl RootedCode for Code {
    fn is_published(&self) -> bool {
        self.0.get()
    }
    fn extend_roots(&self, roots: &mut Vec<Value>) {
        self.1.extend_roots(roots)
    }
}

#[test]
fn embedding_registers_heap_values_once_and_passes_immediates_through() {
    let (mut roots, object) = (FoldedRoots::default(), Value::heap(7));
    assert_eq!(
        roots.embed_heap_identity(Value::integer(3)),
        Value::integer(3).to_bits()
    );
    assert!(roots.is_empty(), "an immediate names no heap record");
    assert_eq!(roots.embed_heap_identity(object), object.to_bits());
    roots.embed_heap_identity(object);
    let mut rooted = Vec::new();
    roots.extend_roots(&mut rooted);
    assert_eq!(rooted, [object]);
}

#[test]
fn a_registry_roots_published_code_and_forgets_retired_and_dropped_code() {
    let mut roots = FoldedRoots::default();
    let object = Value::heap(9);
    roots.embed_heap_identity(object);
    let (live, retired, dropped) = (
        Rc::new(Code(Cell::new(true), roots.clone())),
        Rc::new(Code(Cell::new(false), roots.clone())),
        Rc::new(Code(Cell::new(true), roots)),
    );
    let mut registry = FoldedRegistry::default();
    for code in [live.clone() as Rc<dyn RootedCode>, retired, dropped.clone()] {
        registry.register(&code);
    }
    drop(dropped);
    let mut rooted = Vec::new();
    registry.extend_roots(&mut rooted);
    assert_eq!(
        rooted,
        [object],
        "only the published, held code roots its identities"
    );
    assert_eq!(registry.0.len(), 1);
    live.0.set(false);
    registry.extend_roots(&mut rooted);
    assert!(registry.0.is_empty());
}

struct LeasedCode(Rc<()>, Rc<std::cell::RefCell<FoldedRoots>>);
impl RootedCode for LeasedCode {
    fn is_published(&self) -> bool {
        true
    }
    fn extend_roots(&self, roots: &mut Vec<Value>) {
        self.1.borrow().extend_roots(roots)
    }
    fn leased_roots(
        &self,
    ) -> Option<(Weak<dyn std::any::Any>, Rc<std::cell::RefCell<FoldedRoots>>)> {
        Some((
            Rc::downgrade(&self.0) as Weak<dyn std::any::Any>,
            Rc::clone(&self.1),
        ))
    }
}

#[test]
fn a_registry_retains_leased_roots_until_the_last_lease_drops() {
    let mut roots = FoldedRoots::default();
    let object = Value::heap(11);
    roots.embed_heap_identity(object);
    let lease = Rc::new(());
    let owner: Rc<dyn RootedCode> = Rc::new(LeasedCode(
        Rc::clone(&lease),
        Rc::new(std::cell::RefCell::new(roots)),
    ));
    let mut registry = FoldedRegistry::default();
    registry.register(&owner);
    drop(owner);
    let mut rooted = Vec::new();
    registry.extend_roots(&mut rooted);
    assert_eq!(rooted, [object]);
    assert_eq!(registry.0.len(), 1);
    drop(lease);
    rooted.clear();
    registry.extend_roots(&mut rooted);
    assert!(rooted.is_empty());
    assert!(registry.0.is_empty());
}
