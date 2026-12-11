//! `x instanceof F` of a residual value and a program constructor `F`: whether a link of `x`'s prototype chain is the
//! prototype `F` constructs with (`heap::Facts::find_link`), which an object's class decides, so a kind of known
//! classes answers in the build, or, where it may hold a value that is no object too (`null`, a dynamic word), by
//! whether its word addresses an object (`residual_word::is_tagged`). The branch where it holds keeps only the classes
//! it holds for.
use super::heap::Facts;
use super::kinds::{Intrinsic, Val};
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::staged::residual_word as word;

/// How an `instanceof` answers.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Instance {
    Decided(bool),
    /// Where the word holds an address of this tag (`residual_word`): each value of it the kind may hold is an
    /// instance (an object of the classes that are, an array literal), and it may hold others.
    Tagged(i64),
}

/// The classes of a union of objects (never absent) whose class word answers an `instanceof`: those it holds for.
pub(super) fn by_class(facts: &Facts, operator: u32, left: &Val, right: &Val) -> Option<Vec<u32>> {
    let (Val::Union(classes, false), Val::Closure(function)) = (left, right) else {
        return None;
    };
    if operator != B::Instanceof as u32 || instance(facts, operator, left, right).is_some() {
        return None;
    }
    Some(
        classes
            .get()
            .iter()
            .copied()
            .filter(|class| instance_of(facts, *class, *function))
            .collect(),
    )
}

/// Whether an object of `class` is an instance of the constructor `function`.
fn instance_of(facts: &Facts, class: u32, function: u32) -> bool {
    let prototype = facts.prototype(function);
    facts
        .find_link(class, |link, _| (link == prototype).then_some(()))
        .is_some()
}

/// The classes an object `kind` may hold is of, and whether it holds one of them always; `None` for a kind that holds
/// no object, or one of no known class.
fn objects(kind: &Val) -> Option<(Vec<u32>, bool)> {
    Some(match kind {
        Val::Object(class) => (vec![*class], true),
        Val::Union(classes, false) => (classes.get().to_vec(), true),
        Val::Union(classes, true) | Val::Dynamic(classes, _) => (classes.get().to_vec(), false),
        Val::Ref(class) | Val::Nullish(Some(class)) => (vec![*class], false),
        _ => return None,
    })
}

/// Whether `kind` holds no object: a Number, a boolean, a string, `null` or `undefined`.
fn primitive(kind: &Val) -> bool {
    kind.rank().is_some()
        || kind.string()
        || matches!(
            kind,
            Val::Null | Val::Undefined | Val::Bool(_) | Val::Boolean
        )
}

/// How `left instanceof right` answers, where `operator` is `instanceof`, `right` a program constructor, and `left`'s
/// classes agree; `None` otherwise.
pub(super) fn instance(facts: &Facts, operator: u32, left: &Val, right: &Val) -> Option<Instance> {
    if operator != B::Instanceof as u32 {
        return None;
    }
    if *right == Val::Constructor(Intrinsic::Array) {
        return array_instance(left);
    }
    let Val::Closure(function) = right else {
        return None;
    };
    if primitive(left) {
        return Some(Instance::Decided(false));
    }
    let (classes, always) = objects(left)?;
    let (all, any) = classes.iter().fold((true, false), |(all, any), class| {
        let holds = instance_of(facts, *class, *function);
        (all && holds, any || holds)
    });
    match (all, any) {
        (true, _) if always => Some(Instance::Decided(true)),
        (true, _) => Some(Instance::Tagged(word::OBJECT_TAG)),
        (false, false) => Some(Instance::Decided(false)),
        (false, true) => None,
    }
}

/// How `left instanceof Array` answers: an array literal's word is tagged as one (`residual_word::ARRAY_TAG`), and no
/// object of a class is one.
fn array_instance(left: &Val) -> Option<Instance> {
    Some(match left {
        Val::Array(..) | Val::Arrays(_) => Instance::Decided(true),
        Val::Dynamic(_, sites) if !sites.get().is_empty() => Instance::Tagged(word::ARRAY_TAG),
        kind if primitive(kind) || objects(kind).is_some() => Instance::Decided(false),
        _ => return None,
    })
}

/// `left` on the edge where `left instanceof right` holds: an object of the classes it holds for, where an object
/// test answers it (`Instance::Object`); `None` for any other comparison.
pub(super) fn held(facts: &Facts, operator: u32, left: &Val, right: &Val) -> Option<Val> {
    match instance(facts, operator, left, right)? {
        Instance::Tagged(word::ARRAY_TAG) => return super::dynamic::as_array(left),
        Instance::Tagged(_) => {}
        Instance::Decided(_) => return None,
    }
    let (classes, _) = objects(left)?;
    Some(match classes[..] {
        [] => return None,
        [class] => Val::Object(class),
        _ => Val::Union(classes.into(), false),
    })
}

/// The answer of an `instanceof` the classes decide (`Instance::Decided`).
pub(super) fn decided(facts: &Facts, operator: u32, left: &Val, right: &Val) -> Option<bool> {
    match instance(facts, operator, left, right)? {
        Instance::Decided(holds) => Some(holds),
        Instance::Tagged(_) => None,
    }
}
