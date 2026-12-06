//! The value types of the program: what every store of a field name writes (`Key::Member`), what
//! every return of a function returns (`Key::Return`), what every write of a global or slot binding
//! stores, and what the arguments of each function's calls pass its parameters (`parameters`), joined
//! in the one fact lattice (`typed_ir::Type`).
//!
//! The types are the least solution of one system: a store's type is the type of the value it writes,
//! which may be a read of a field or binding, a parameter, or the result of a call, typed in turn by the
//! types of their writes and of the callee's returns. The solve starts from the bottom (`Types::bottom`):
//! each pass reads the types the one before found, and the first pass that changes nothing is the least
//! solution, which a self-dependent field (`this.n = this.n | 1`) reaches where a solve from the top
//! stays at any value. A solve that does not settle keeps no type.
//!
//! The types are a guess, not a proof: a write the analysis does not see (a callback a builtin makes,
//! a store through a computed key, sloppy global code) may store anything. A tier holds a field type
//! only as the slot's type under the slot's own dependency (`SlotDependency`), so a store of anything
//! else, by any tier, widens the slot and retires the code: the fact is proven where the slot is
//! written, never at the read.

use super::AotFacts;
use super::census::Census;
use super::flow::FunctionFlow;
use super::value::{Class, Key, Origin};
use crate::ValueType;
use crate::bitset::BitSet;
use crate::dense_map::DenseMap;
use crate::typed_ir::Type;
use std::collections::BTreeMap;

/// The most passes the solve takes. Each pass is one whole-program flow over the types the one before found,
/// and the types only climb, each through a lattice of bounded height, so the solve settles; a chain of fields
/// that feed one another (richards' task queue: `blocks` → `currentTcb` → `link` → `queue`) climbs one link a pass.
pub(super) const TYPE_PASSES: usize = 64;

/// The types one pass found, which the next pass reads.
#[derive(PartialEq, Eq)]
pub(crate) struct Types {
    /// Per field name, the join of the values every store of it writes.
    pub(crate) fields: DenseMap<Type>,
    /// Per function, the join of the values its returns return.
    returns: DenseMap<Type>,
    /// Per call `(function, pc)`, the join of the returns of every function it may call.
    calls: BTreeMap<(u32, u32), Type>,
    /// Per function, the join of the arguments each parameter takes (`parameters`).
    params: DenseMap<Vec<Type>>,
    /// Per function, the join of the `this` its calls pass (`Call::receiver`).
    receivers: DenseMap<Type>,
    /// Per global or slot binding, the join of the values its writes store. A write the analysis does
    /// not see (sloppy-mode global code, a builtin writing through the global object) may store anything:
    /// the binding types only feed the field types, a guess held under the fields' slot dependencies.
    bindings: BTreeMap<Key, Type>,
    /// The type of a field, binding or return no write of has been seen yet: none (`Type::NEVER`) in the
    /// solve's first pass (`bottom`), any value once the passes stop.
    unseen: Type,
    /// Per field, return, element or binding, the class of the objects its writes store (`Class`), joined
    /// beside its type: what a read of it holds, as a guess (`Class::guessed`).
    classes: BTreeMap<Key, Class>,
    /// Per call `(function, pc)`, the join of the classes of every function it may call's returns.
    call_classes: BTreeMap<(u32, u32), Class>,
    /// The class of a key no write of has been seen yet, as `unseen` is its type.
    unseen_class: Class,
    /// Per function, the join of the classes of the `this` its calls pass, beside `receivers`.
    receiver_classes: DenseMap<Class>,
    /// Per function, the join of the classes of each parameter's arguments, beside `params`.
    param_classes: DenseMap<Vec<Class>>,
}

impl Types {
    /// The types `flows` store and return, with each call typed by the callees `facts` prove or
    /// guess for it, the parameters of each function, and the bindings.
    pub(super) fn of(flows: &[FunctionFlow], facts: &AotFacts, census: &Census) -> Self {
        let mut types = Self {
            fields: DenseMap::default(),
            returns: DenseMap::default(),
            calls: BTreeMap::new(),
            params: DenseMap::default(),
            receivers: DenseMap::default(),
            bindings: BTreeMap::new(),
            unseen: Type::ANY,
            classes: BTreeMap::new(),
            call_classes: BTreeMap::new(),
            unseen_class: Class::Many,
            receiver_classes: DenseMap::default(),
            param_classes: DenseMap::default(),
        };
        fold_writes(&mut types, flows);
        type_calls(&mut types, flows, facts, census);
        (types.params, types.param_classes) = parameters(flows, facts, census);
        record_receivers(&mut types, flows, facts, census);
        types
    }

    /// The solve's first guess (`aot_facts::analyze_as`): every type these types name, none of it yet.
    /// The passes from it climb to the least solution, which a self-dependent field (`this.n = this.n | 1`)
    /// reaches where passes from the top stay at any value; a solve that stops short of a fixpoint keeps
    /// no type.
    pub(super) fn bottom(mut self) -> Self {
        let never = |ty: &mut Type| *ty = Type::NEVER;
        let never_at = |(_, ty): (u32, &mut Type)| *ty = Type::NEVER;
        self.fields.iter_mut().for_each(never_at);
        self.returns.iter_mut().for_each(never_at);
        self.calls.values_mut().for_each(never);
        self.bindings.values_mut().for_each(never);
        self.receivers.iter_mut().for_each(never_at);
        self.params
            .iter_mut()
            .flat_map(|(_, types)| types)
            .for_each(never);
        self.unseen = Type::NEVER;
        self.classes
            .values_mut()
            .for_each(|class| *class = Class::Never);
        self.call_classes
            .values_mut()
            .for_each(|class| *class = Class::Never);
        self.unseen_class = Class::Never;
        self.receiver_classes
            .iter_mut()
            .for_each(|(_, class)| *class = Class::Never);
        self.param_classes
            .iter_mut()
            .flat_map(|(_, classes)| classes)
            .for_each(|class| *class = Class::Never);
        self
    }

    /// The class of `this` in `function`, a guess: the join of its receivers' (`this`), any where no
    /// recorded call reaches it.
    pub(super) fn this_class(&self, function: u32) -> Class {
        self.receiver_classes
            .get(&function)
            .copied()
            .unwrap_or(Class::Many)
            .guessed()
    }

    /// The class parameter `index` of `function` takes at entry, a guess (`param`).
    pub(super) fn param_class(&self, function: u32, index: u16) -> Class {
        self.param_classes
            .get(&function)
            .and_then(|classes| classes.get(usize::from(index)))
            .copied()
            .unwrap_or(Class::Many)
            .guessed()
    }

    /// The class a read of `key` holds (a field, return, element or binding): the join of its writes', a
    /// guess; `unseen_class` where none is seen.
    pub(super) fn class(&self, key: Key) -> Class {
        self.classes
            .get(&key)
            .copied()
            .unwrap_or(self.unseen_class)
            .guessed()
    }

    /// The classes the solve found, for the trace.
    pub(super) fn class_trace(&self) -> Vec<(Key, Class)> {
        self.classes
            .iter()
            .filter(|(_, class)| **class != Class::Many)
            .map(|(key, class)| (*key, *class))
            .chain(self.receiver_classes.iter().map(|(function, class)| {
                (
                    Key::Slot {
                        owner: function,
                        slot: u16::MAX,
                    },
                    *class,
                )
            }))
            .collect()
    }

    /// The class a read of field `atom` off class `class`'s instances (`instance`) or static object holds, a
    /// guess: the join of that class's stores of it (`Key::MemberOn`), none where none is seen.
    pub(super) fn class_on(&self, class: u32, instance: bool, atom: u32) -> Option<Class> {
        self.classes
            .get(&Key::MemberOn {
                class,
                instance,
                atom,
            })
            .map(|class| class.guessed())
    }

    /// The class the call at `pc` of `function` returns, a guess: any where its callees are not known.
    pub(super) fn call_class(&self, function: u32, pc: u32) -> Class {
        self.call_classes
            .get(&(function, pc))
            .copied()
            .unwrap_or(Class::Many)
            .guessed()
    }

    /// The type a read of field `atom` takes: the join of its stores, `unseen` where none is seen.
    pub(super) fn field(&self, atom: u32) -> Type {
        self.fields.get(&atom).copied().unwrap_or(self.unseen)
    }

    /// The type the call at `pc` of `function` returns: any value where its callees are not known.
    pub(super) fn call(&self, function: u32, pc: u32) -> Option<Type> {
        self.calls.get(&(function, pc)).copied()
    }

    /// The type a load of binding `key` takes: the join of its writes, `unseen` where none is seen.
    pub(super) fn binding(&self, key: Key) -> Type {
        self.bindings.get(&key).copied().unwrap_or(self.unseen)
    }

    /// The type of `this` in `function`: the join of the receivers its calls pass, any value where no
    /// recorded call reaches it.
    pub(super) fn this(&self, function: u32) -> Type {
        self.receivers.get(&function).copied().unwrap_or(Type::ANY)
    }

    /// The parameter types of every function they type, for the solve's trace.
    pub(super) fn parameter_types(&self) -> &DenseMap<Vec<Type>> {
        &self.params
    }

    /// The type parameter `index` of `function` takes at entry: the join of the arguments its calls
    /// pass (`parameters`); any value where the function's parameters are not typed.
    pub(super) fn param(&self, function: u32, index: u16) -> Type {
        self.params
            .get(&function)
            .and_then(|types| types.get(usize::from(index)))
            .copied()
            .unwrap_or(Type::ANY)
    }
}

/// Joins the values every write of every function stores into the types and classes of the fields,
/// returns and bindings it writes.
fn fold_writes(types: &mut Types, flows: &[FunctionFlow]) {
    static PASS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let pass = PASS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    for (fid, flow) in flows.iter().enumerate() {
        for &(key, fact) in &flow.writes {
            if matches!(
                key,
                Key::Member(_)
                    | Key::MemberOn { .. }
                    | Key::Return(_)
                    | Key::Global(_)
                    | Key::Slot { .. }
                    | Key::Element(_)
            ) {
                join_write_class(types, key, fact.class, pass, fid);
            }
            join_write_type(types, key, fact.ty);
        }
    }
}

/// Joins the class a write stores into the class of `key`, reporting a join that goes to `Many` when
/// `QUENCH_CLASS_DEBUG` is set.
fn join_write_class(types: &mut Types, key: Key, stored: Class, pass: usize, fid: usize) {
    let class = types.classes.entry(key).or_insert(Class::Never);
    if std::env::var_os("QUENCH_CLASS_DEBUG").is_some()
        && *class != Class::Many
        && class.join(stored) == Class::Many
    {
        eprintln!(
            "CLASSDBG pass {pass} f{fid} {key:?} {:?} <- {stored:?}",
            *class
        );
    }
    *class = class.join(stored);
}

/// Joins the type a write stores into the field, return or binding `key` names; other keys store nothing.
fn join_write_type(types: &mut Types, key: Key, stored: Type) {
    let joined = match key {
        Key::Member(atom) => types.fields.get_or_insert_with(atom, || Type::NEVER),
        Key::Return(function) => types.returns.get_or_insert_with(function, || Type::NEVER),
        Key::Global(_) | Key::Slot { .. } | Key::Element(_) => {
            types.bindings.entry(key).or_insert(Type::NEVER)
        }
        _ => return,
    };
    *joined = joined.join(stored);
}

/// Types each call that may reach a callee by the returns of its callees, and classes it by their return classes.
fn type_calls(types: &mut Types, flows: &[FunctionFlow], facts: &AotFacts, census: &Census) {
    for (id, flow) in flows.iter().enumerate() {
        let id = id as u32;
        for call in flow.calls.iter().filter(|call| !call.construct) {
            let callees = targets(id, call, facts, census);
            if callees.is_empty() {
                continue;
            }
            // A callee no return of reaches never returns: it adds nothing to the join.
            let ty = callees.iter().fold(Type::NEVER, |ty, callee| {
                ty.join(types.returns.get(callee).copied().unwrap_or(Type::NEVER))
            });
            types.calls.insert((id, call.pc), ty);
            let class = callees.iter().fold(Class::Never, |class, callee| {
                class.join(
                    types
                        .classes
                        .get(&Key::Return(*callee))
                        .copied()
                        .unwrap_or(Class::Never),
                )
            });
            types.call_classes.insert((id, call.pc), class);
        }
    }
}

/// Joins the `this` each call passes, and its class, into every function the call may reach.
fn record_receivers(types: &mut Types, flows: &[FunctionFlow], facts: &AotFacts, census: &Census) {
    for (id, flow) in flows.iter().enumerate() {
        for call in &flow.calls {
            let receiver = receiver_type(call);
            for target in targets(id as u32, call, facts, census) {
                let joined = types.receivers.get_or_insert_with(target, || Type::NEVER);
                *joined = joined.join(receiver);
                let class = types
                    .receiver_classes
                    .get_or_insert_with(target, || Class::Never);
                *class = class.join(call.receiver.class);
            }
        }
    }
}

/// The `this` call `call` passes. A method call (`o.m()`, its callee read off its receiver) passes an object:
/// the read of `m` off `null` or `undefined` throws before the call, and a method the closed world stores on a
/// class's prototype is found on an object's chain. A primitive receiver reaches such a method only where a
/// builtin prototype's chain was rewritten, a write the analysis does not see: the guess is held under the
/// slot dependencies, as every type here is.
fn receiver_type(call: &super::flow::Call) -> Type {
    use super::flow::Target;
    let method = matches!(call.target, Target::Method(_))
        || matches!(
            call.callee.origin,
            Some(Origin::Member(_) | Origin::MemberOn { .. })
        ) && !call.construct;
    if !method || call.receiver.ty == Type::NEVER {
        return call.receiver.ty;
    }
    let ty = call.receiver.ty;
    if ty.is_subtype(Type::DIRECT_OBJECT_FAMILY) {
        ty
    } else {
        Type::DIRECT_OBJECT_FAMILY
    }
}

/// The functions call `call` of `function` may reach: a register callee's one target or closed set
/// (`AotFacts::call_targets`) or construction target, a known function, or the closures stored under a
/// method call's name (`Census::method_closures`). None where the closed world names none.
fn targets(function: u32, call: &super::flow::Call, facts: &AotFacts, census: &Census) -> Vec<u32> {
    use super::flow::Target;
    let target_facts = facts.function_facts(function);
    match call.target {
        Target::Register if call.construct => {
            target_facts.construct_target(call.pc).into_iter().collect()
        }
        Target::Register => {
            let proven = target_facts.call_targets(call.pc);
            if !proven.is_empty() {
                return proven;
            }
            // A method read the census resolves no closure for (`o.m` off an instance, whose class
            // stores its methods by plain field stores): the closures stored under its name.
            match call.callee.origin {
                Some(Origin::Member(atom) | Origin::MemberOn { atom, .. }) => census
                    .method_closures(atom)
                    .map(|set| set.iter().copied().collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            }
        }
        Target::Known(callee) => vec![callee],
        Target::Method(atom) => census
            .method_closures(atom)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default(),
    }
}

/// The parameter types of every function whose parameters bind its arguments one to one (`arity`): parameter
/// `i` joins argument `i` of every call that may reach the function (`call_targets`), a missing argument passing
/// `undefined`. A function no call reaches takes any value; one a call reaches starts at `NEVER`, the solve's bottom.
fn parameters(
    flows: &[FunctionFlow],
    facts: &AotFacts,
    census: &Census,
) -> (DenseMap<Vec<Type>>, DenseMap<Vec<Class>>) {
    let undefined = Type::language(ValueType::Undefined);
    let mut params: DenseMap<Vec<Type>> = flows
        .iter()
        .enumerate()
        .filter_map(|(id, flow)| Some((id as u32, vec![Type::NEVER; usize::from(flow.arity?)])))
        .collect();
    let mut classes: DenseMap<Vec<Class>> = params
        .iter()
        .map(|(id, slots)| (id, vec![Class::Never; slots.len()]))
        .collect();
    let mut reached = BitSet::new(flows.len());
    for (target, call) in call_targets(flows, facts, census) {
        if let Some(slots) = params.get_mut(&target) {
            reached.insert(target as usize);
            join_argument_types(slots, call, undefined);
            if let Some(slots) = classes.get_mut(&target) {
                join_argument_classes(slots, call);
            }
        }
    }
    for (function, slots) in params.iter_mut() {
        if !reached.contains(function as usize) {
            slots.fill(Type::ANY);
        }
    }
    for (function, slots) in classes.iter_mut() {
        if !reached.contains(function as usize) {
            slots.fill(Class::Many);
        }
    }
    (params, classes)
}

/// Each function a call may reach, with the call: the callees `targets` finds for every call of every flow.
fn call_targets<'f>(
    flows: &'f [FunctionFlow],
    facts: &'f AotFacts,
    census: &'f Census,
) -> impl Iterator<Item = (u32, &'f super::flow::Call)> + 'f {
    flows.iter().enumerate().flat_map(move |(id, flow)| {
        flow.calls.iter().flat_map(move |call| {
            targets(id as u32, call, facts, census)
                .into_iter()
                .map(move |target| (target, call))
        })
    })
}

/// Joins into each parameter slot the type of the argument at its index; a slot past the arguments the
/// call passes takes `missing`.
fn join_argument_types(slots: &mut [Type], call: &super::flow::Call, missing: Type) {
    for (index, slot) in slots.iter_mut().enumerate() {
        *slot = slot.join(
            call.arguments
                .get(index)
                .map_or(missing, |argument| argument.ty),
        );
    }
}

/// Joins into each parameter slot the class of the argument at its index; a slot past the arguments the
/// call passes joins `Never`.
fn join_argument_classes(slots: &mut [Class], call: &super::flow::Call) {
    for (index, slot) in slots.iter_mut().enumerate() {
        *slot = slot.join(
            call.arguments
                .get(index)
                .map_or(Class::Never, |argument| argument.class),
        );
    }
}
