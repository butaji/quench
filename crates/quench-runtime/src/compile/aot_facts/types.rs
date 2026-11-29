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

use super::census::Census;
use super::flow::FunctionFlow;
use super::value::{Class, Fact, Key, Origin};
use super::AotFacts;
use crate::typed_ir::Type;
use crate::ValueType;
use std::collections::BTreeMap;

/// The most passes the solve takes. Each pass is one whole-program flow over the types the one before found,
/// and the types only climb, each through a lattice of bounded height, so the solve settles; a chain of fields
/// that feed one another (richards' task queue: `blocks` → `currentTcb` → `link` → `queue`) climbs one link a pass.
pub(super) const TYPE_PASSES: usize = 64;

/// The types one pass found, which the next pass reads.
#[derive(PartialEq, Eq)]
pub(crate) struct Types {
    /// Per field name, the join of the values every store of it writes.
    pub(crate) fields: BTreeMap<u32, Type>,
    /// Per function, the join of the values its returns return.
    returns: BTreeMap<u32, Type>,
    /// Per call `(function, pc)`, the join of the returns of every function it may call.
    calls: BTreeMap<(u32, u32), Type>,
    /// Per function, the join of the arguments each parameter takes (`parameters`).
    params: BTreeMap<u32, Vec<Type>>,
    /// Per function, the join of the `this` its calls pass (`Call::receiver`).
    receivers: BTreeMap<u32, Type>,
    /// Per global or slot binding, the join of the values its writes store. A write the analysis does
    /// not see (sloppy-mode global code, a builtin writing through the global object) may store anything:
    /// the binding types only feed the field types, a guess held under the fields' slot dependencies.
    pub(crate) bindings: BTreeMap<Key, Type>,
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
    receiver_classes: BTreeMap<u32, Class>,
    /// Per function, the join of the classes of each parameter's arguments, beside `params`.
    param_classes: BTreeMap<u32, Vec<Class>>,
    /// Per class and field name (its instances' fields, or its static object's), the join of the
    /// values its own stores write: a read off an instance takes it before the name's other classes.
    member_on: BTreeMap<(u32, bool, u32), Type>,
    /// Per field or array site, the fixed array its stores write (the length its allocation fixed).
    arrays: BTreeMap<Key, super::value::FixedArray>,
    /// Per function, the array each parameter takes (`ArrayJoin`).
    param_arrays: BTreeMap<u32, Vec<super::value::ArrayJoin>>,
}

/// Whether a write of `key` has a class to join (a field, return, element, array or binding).
fn tracked(key: Key) -> bool {
    matches!(key, Key::Member(_) | Key::MemberOn { .. } | Key::Return(_) | Key::Global(_) | Key::Slot { .. }
        | Key::Element(_) | Key::Array { .. } | Key::SlotElement { .. } | Key::GlobalElement(_))
}

impl Types {
    /// The types `flows` store and return, with each call typed by the callees `facts` prove or
    /// guess for it, the parameters of each function, and the bindings.
    pub(super) fn of(flows: &[FunctionFlow], facts: &AotFacts, census: &Census) -> Self {
        let mut types = Self::empty();
        types.join_writes(flows);
        types.join_calls(flows, facts, census);
        (types.params, types.param_classes, types.param_arrays) = parameters(flows, facts, census);
        seed_parameters(&mut types);
        types.join_receivers(flows, facts, census);
        types
    }

    /// The empty type maps: no fact yet, and any value for a key no write names.
    fn empty() -> Self {
        Self { fields: BTreeMap::new(), returns: BTreeMap::new(), calls: BTreeMap::new(), params: BTreeMap::new(), receivers: BTreeMap::new(),
            bindings: BTreeMap::new(), unseen: Type::ANY, classes: BTreeMap::new(), call_classes: BTreeMap::new(), unseen_class: Class::Many,
            receiver_classes: BTreeMap::new(), param_classes: BTreeMap::new(), member_on: BTreeMap::new(), arrays: BTreeMap::new(), param_arrays: BTreeMap::new() }
    }

    /// Joins the fact of every binding write into its field, return or binding key.
    fn join_writes(&mut self, flows: &[FunctionFlow]) {
        for flow in flows {
            for &(key, fact) in &flow.writes {
                if tracked(key) { let class = self.classes.entry(key).or_insert(Class::Never); *class = class.join(fact.class); }
                if let Key::MemberOn { class, instance, atom } = key {
                    let joined = self.member_on.entry((class, instance, atom)).or_insert(Type::NEVER);
                    *joined = joined.join(fact.ty);
                }
                if let Some(array) = fact.array { self.join_array(key, fact, array); }
                let Some(joined) = self.value_slot(key) else { continue };
                *joined = joined.join(fact.ty);
            }
        }
    }

    /// Joins the array a write stores, taking the element type and class of the site that made it.
    fn join_array(&mut self, key: Key, fact: Fact, mut array: super::value::FixedArray) {
        if let Some(Origin::Array { function, pc }) = fact.origin {
            let site = Key::Array { function, pc };
            array.element = array.element.join(self.bindings.get(&site).copied().unwrap_or(Type::NEVER));
            array.class = array.class.join(self.classes.get(&site).copied().unwrap_or(Class::Never));
        }
        self.arrays.entry(key).and_modify(|current| *current = current.join(array)).or_insert(array);
    }

    /// The type map a write of `key` joins: a field's, a function's return, or a binding's.
    fn value_slot(&mut self, key: Key) -> Option<&mut Type> {
        match key {
            Key::Member(atom) => Some(self.fields.entry(atom).or_insert(Type::NEVER)),
            Key::Return(function) => Some(self.returns.entry(function).or_insert(Type::NEVER)),
            Key::Global(_) | Key::Slot { .. } | Key::Element(_) | Key::Array { .. } | Key::SlotElement { .. } | Key::GlobalElement(_) =>
                Some(self.bindings.entry(key).or_insert(Type::NEVER)),
            _ => None,
        }
    }

    /// Joins the return type and class of every non-construction call's callees.
    fn join_calls(&mut self, flows: &[FunctionFlow], facts: &AotFacts, census: &Census) {
        for (id, flow) in flows.iter().enumerate() {
            let id = id as u32;
            for call in flow.calls.iter().filter(|call| !call.construct) {
                if let Some(host) = call.host {
                    self.calls.insert((id, call.pc), host.result());
                    self.call_classes.insert((id, call.pc), Class::Never);
                    continue;
                }
                let callees = targets(id, call, facts, census);
                if callees.is_empty() { continue; }
                // A callee no return of reaches never returns: it adds nothing to the join.
                let ty = callees.iter().fold(Type::NEVER, |ty, callee| ty.join(self.returns.get(callee).copied().unwrap_or(Type::NEVER)));
                self.calls.insert((id, call.pc), ty);
                let class = callees.iter().fold(Class::Never, |class, callee| class.join(self.classes.get(&Key::Return(*callee)).copied().unwrap_or(Class::Never)));
                self.call_classes.insert((id, call.pc), class);
            }
        }
    }

    /// Joins the `this` each call passes into every target's receiver.
    fn join_receivers(&mut self, flows: &[FunctionFlow], facts: &AotFacts, census: &Census) {
        for (id, flow) in flows.iter().enumerate() {
            for call in &flow.calls {
                let receiver = receiver_type(call);
                // A name-guessed call with an unknown receiver (`benchmark.run`, whose name many
                // closures carry) says nothing of an arm's own `this`: its target set is every
                // closure of the name, not the object's property. Its return type still joins.
                let unknown_dispatch = call.receiver.class == Class::Many && method_guess(facts, id as u32, call);
                for target in targets(id as u32, call, facts, census) {
                    let class = self.receiver_classes.entry(target).or_insert(Class::Never);
                    if unknown_dispatch { continue; }
                    let joined = self.receivers.entry(target).or_insert(Type::NEVER);
                    *joined = joined.join(receiver);
                    *class = class.join(receiver_class(call, target, census));
                }
            }
        }
    }

    /// The solve's first guess (`aot_facts::analyze_as`): every type these types name, none of it yet.
    /// The passes from it climb to the least solution, which a self-dependent field (`this.n = this.n | 1`)
    /// reaches where passes from the top stay at any value; a solve that stops short of a fixpoint keeps
    /// no type.
    pub(super) fn bottom(mut self) -> Self {
        let never = |ty: &mut Type| *ty = Type::NEVER;
        self.fields.values_mut().for_each(never);
        self.returns.values_mut().for_each(never);
        self.calls.values_mut().for_each(never);
        self.bindings.values_mut().for_each(never);
        self.receivers.values_mut().for_each(never);
        self.params.values_mut().flatten().for_each(|ty| *ty = Type::NEVER);
        self.unseen = Type::NEVER;
        self.classes.values_mut().for_each(|class| *class = Class::Never);
        self.call_classes.values_mut().for_each(|class| *class = Class::Never);
        self.unseen_class = Class::Never;
        self.receiver_classes.values_mut().for_each(|class| *class = Class::Never);
        self.param_classes.values_mut().flatten().for_each(|class| *class = Class::Never);
        self.member_on.values_mut().for_each(|ty| *ty = Type::NEVER);
        self
    }

    /// The class of `this` in `function`, a guess: the join of its receivers' (`this`), any where no
    /// recorded call reaches it.
    pub(super) fn this_class(&self, function: u32) -> Class {
        self.receiver_classes.get(&function).copied().unwrap_or(Class::Many).guessed()
    }

    /// The class parameter `index` of `function` takes at entry, a guess (`param`).
    pub(super) fn param_class(&self, function: u32, index: u16) -> Class {
        self.param_classes.get(&function).and_then(|classes| classes.get(usize::from(index))).copied().unwrap_or(Class::Many).guessed()
    }

    /// The class a read of `key` holds (a field, return, element or binding): the join of its writes', a
    /// guess; `unseen_class` where none is seen.
    pub(super) fn class(&self, key: Key) -> Class {
        self.classes.get(&key).copied().unwrap_or(self.unseen_class).guessed()
    }

    /// The classes the solve found, for the trace.
    pub(super) fn class_trace(&self) -> Vec<(Key, Class)> {
        self.classes.iter().filter(|(_, class)| **class != Class::Many).map(|(key, class)| (*key, *class))
            .chain(self.receiver_classes.iter().map(|(function, class)| (Key::Slot { owner: *function, slot: u16::MAX }, *class))).collect()
    }

    /// The class a read of field `atom` off class `class`'s instances (`instance`) or static object holds, a
    /// guess: the join of that class's stores of it (`Key::MemberOn`), none where none is seen.
    pub(super) fn class_on(&self, class: u32, instance: bool, atom: u32) -> Option<Class> {
        self.classes.get(&Key::MemberOn { class, instance, atom }).map(|class| class.guessed())
    }

    /// The class the call at `pc` of `function` returns, a guess: any where its callees are not known.
    pub(super) fn call_class(&self, function: u32, pc: u32) -> Class {
        self.call_classes.get(&(function, pc)).copied().unwrap_or(Class::Many).guessed()
    }

    /// The type class `class`'s own stores of field `atom` write (its instances', or its static
    /// object's), where it makes one: a read off that class takes it before the name's other classes.
    pub(super) fn field_on(&self, class: u32, instance: bool, atom: u32) -> Option<Type> {
        self.member_on.get(&(class, instance, atom)).copied().filter(|ty| *ty != Type::NEVER)
    }

    /// The per-class field types the solve found, for the facts' layouts.
    pub(super) fn member_on_types(&self) -> &BTreeMap<(u32, bool, u32), Type> {
        &self.member_on
    }

    /// The fixed array `key` holds: the length its stores fixed, the element type its element stores
    /// write (the field's `Key::Element`, the site's own `Key::Array`) joined with any the array
    /// allocation proved.
    pub(super) fn array(&self, key: Key) -> Option<super::value::FixedArray> {
        let array = match self.arrays.get(&key) {
            Some(array) => *array,
            // An array site's elements are stored under its key; the array value the site makes
            // carries no `arrays` entry of its own.
            None if matches!(key, Key::Array { .. }) => super::value::FixedArray::of(None),
            None => return None,
        };
        // An element key with no store is no element (a hole), not any value: read the maps
        // directly rather than through the unseen fallback.
        let element_key = match key {
            Key::Member(atom) | Key::MemberOn { atom, .. } => Key::Element(atom),
            Key::Slot { owner, slot } => Key::SlotElement { owner, slot },
            Key::Global(atom) => Key::GlobalElement(atom),
            _ => key,
        };
        let element = self.bindings.get(&element_key).copied().unwrap_or(Type::NEVER).join(array.element);
        let class = self.classes.get(&element_key).copied().unwrap_or(Class::Never);
        Some(super::value::FixedArray { element: if element == Type::NEVER { Type::language(ValueType::Undefined) } else { element },
            length: array.length, class: array.class.join(class) })
    }

    /// The fixed arrays every field or site holds (`AotFacts::arrays`).
    pub(super) fn arrays(&self) -> &BTreeMap<Key, super::value::FixedArray> {
        &self.arrays
    }

    /// The array the writes of `key` store, before its element stores join in.
    pub(super) fn stored_array(&self, key: Key) -> Option<super::value::FixedArray> {
        self.arrays.get(&key).copied()
    }

    /// The array parameter `index` of `function` takes at entry (`ArrayJoin`).
    pub(super) fn param_array(&self, function: u32, index: u16) -> Option<super::value::FixedArray> {
        self.param_arrays.get(&function).and_then(|arrays| arrays.get(usize::from(index))).and_then(|array| array.array())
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
    pub(super) fn parameter_types(&self) -> &BTreeMap<u32, Vec<Type>> {
        &self.params
    }

    /// The type parameter `index` of `function` takes at entry: the join of the arguments its calls
    /// pass (`parameters`); any value where the function's parameters are not typed.
    pub(super) fn param(&self, function: u32, index: u16) -> Type {
        self.params.get(&function).and_then(|types| types.get(usize::from(index))).copied().unwrap_or(Type::ANY)
    }
}

/// Whether `call` is a method read whose name the closed world could not prove a target set for:
/// the call falls back to every closure stored under the name, which is no object's dispatch.
fn method_guess(facts: &AotFacts, function: u32, call: &super::flow::Call) -> bool {
    use super::flow::Target;
    call.target == Target::Register && facts.function_facts(function).call_targets(call.pc).is_empty()
        && matches!(call.callee.origin, Some(Origin::Member(_)))
}

/// The class `this` takes in `target`: off a closed-set dispatch, the one class whose own method of
/// the name `target` is, so a body reads its own fields and not every arm's; else the receiver's.
fn receiver_class(call: &super::flow::Call, target: u32, census: &Census) -> Class {
    let Class::Set { classes, proven } = call.receiver.class else { return call.receiver.class };
    let Some((atom, instance)) = super::method_site(call.callee.origin) else { return call.receiver.class };
    (0..u64::BITS).filter(|bit| classes & (1 << bit) != 0)
        .find(|class| census.member_on(*class, instance, atom) == Some(target))
        .map_or(call.receiver.class, |class| Class::One { class, proven })
}

/// The frame bindings of parameters: parameter `i` is local slot `i` (or the environment slot a
/// closure reads it through), whose value the call's arguments fix (`parameters`). A frame layout
/// fills the slot at entry with no instruction the flow sees, so the parameter's type, class and
/// array seed the slot's binding.
fn seed_parameters(types: &mut Types) {
    let functions: Vec<(u32, usize)> = types.params.iter().map(|(function, params)| (*function, params.len())).collect();
    for (id, count) in functions {
        for index in 0..count {
            let Some(ty) = types.params.get(&id).and_then(|params| params.get(index)).copied() else { continue };
            let key = Key::Slot { owner: id, slot: u16::try_from(index).unwrap_or(u16::MAX) };
            let joined = types.bindings.entry(key).or_insert(Type::NEVER);
            *joined = joined.join(ty);
            let class = types.classes.entry(key).or_insert(Class::Never);
            *class = class.join(types.param_classes.get(&id).and_then(|classes| classes.get(index)).copied().unwrap_or(Class::Never));
            if let Some(array) = types.param_arrays.get(&id).and_then(|arrays| arrays.get(index)).copied()
                && let Some(array) = array.array()
            {
                types.arrays.entry(key).and_modify(|current| *current = current.join(array)).or_insert(array);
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
        || matches!(call.callee.origin, Some(Origin::Member(_) | Origin::MemberOn { .. })) && !call.construct;
    if !method || call.receiver.ty == Type::NEVER { return call.receiver.ty; }
    let ty = call.receiver.ty;
    if ty.is_subtype(Type::DIRECT_OBJECT_FAMILY) { ty } else { Type::DIRECT_OBJECT_FAMILY }
}

/// The functions call `call` of `function` may reach: a register callee's one target or closed set
/// (`AotFacts::call_targets`) or construction target, a known function, or the closures stored under a
/// method call's name (`Census::method_closures`). None where the closed world names none.
fn targets(function: u32, call: &super::flow::Call, facts: &AotFacts, census: &Census) -> Vec<u32> {
    use super::flow::Target;
    if call.host.is_some() { return Vec::new(); }
    match call.target {
        Target::Register if call.construct => facts.function_facts(function).construct_target(call.pc).into_iter().collect(),
        Target::Register => register_targets(function, call, facts, census),
        Target::Known(callee) => vec![callee],
        Target::Method(atom) => name_closures(census, atom),
    }
}

/// The functions a register callee reaches: the body it already holds, its receiver class's own
/// method, its proven target set, or the closures stored under its name.
fn register_targets(function: u32, call: &super::flow::Call, facts: &AotFacts, census: &Census) -> Vec<u32> {
    if let Some(function) = call.callee.ty.body_index() { return vec![function]; }
    if let Some(bodies) = class_bodies(call, census) { return bodies; }
    let proven = facts.function_facts(function).call_targets(call.pc);
    if !proven.is_empty() { return proven; }
    match call.callee.origin {
        Some(Origin::Member(atom) | Origin::MemberOn { atom, .. }) => name_closures(census, atom),
        _ => Vec::new(),
    }
}

/// The bodies a method read off a proven receiver class reaches: each class's own method of the name.
fn class_bodies(call: &super::flow::Call, census: &Census) -> Option<Vec<u32>> {
    let (atom, instance) = super::method_site(call.callee.origin)?;
    if let Some(classes) = call.receiver.class.set() {
        let bodies: Vec<u32> = (0..u64::BITS).filter(|bit| classes & (1 << bit) != 0)
            .filter_map(|class| census.member_on(class, instance, atom)).collect();
        return (bodies.len() == classes.count_ones() as usize).then_some(bodies);
    }
    if let Class::One { class, .. } = call.receiver.class {
        return census.member_on(class, instance, atom).map(|body| vec![body]);
    }
    None
}

/// The closures the program stores under method name `atom`, where the closed world names them.
fn name_closures(census: &Census, atom: u32) -> Vec<u32> {
    census.method_closures(atom).map(|set| set.iter().copied().collect()).unwrap_or_default()
}

/// The parameter types of every function whose parameters bind its arguments one to one
/// (`FunctionFlow::arity`). Parameter `i` joins argument `i` of every recorded call the closed world
/// proves or guesses may reach the function: the call's one target, its closed method set, or the
/// construction's target. A call that passes no `i`th argument passes `undefined` there, and a function
/// no recorded call reaches takes any value throughout. A call the analysis does not see (a callback a
/// builtin makes, a call through a computed callee) may pass anything: the types are a guess, as the
/// field types they feed are, which a tier holds only under the fields' slot dependencies, so such a call
/// that stores what it was passed widens the slot and retires the code.
fn parameters(flows: &[FunctionFlow], facts: &AotFacts, census: &Census)
    -> (BTreeMap<u32, Vec<Type>>, BTreeMap<u32, Vec<Class>>, BTreeMap<u32, Vec<super::value::ArrayJoin>>) {
    let mut params: BTreeMap<u32, Vec<Type>> = flows.iter().enumerate()
        .filter_map(|(id, flow)| Some((id as u32, vec![Type::NEVER; usize::from(flow.arity?)])))
        .collect();
    let mut classes: BTreeMap<u32, Vec<Class>> = params.iter().map(|(id, slots)| (*id, vec![Class::Never; slots.len()])).collect();
    let mut arrays: BTreeMap<u32, Vec<super::value::ArrayJoin>> = params.iter()
        .map(|(id, slots)| (*id, vec![super::value::ArrayJoin::bottom(); slots.len()])).collect();
    let mut reached = std::collections::BTreeSet::new();
    for (id, flow) in flows.iter().enumerate() {
        for call in &flow.calls {
            for target in targets(id as u32, call, facts, census) {
                let Some(slots) = params.get_mut(&target) else { continue };
                reached.insert(target);
                join_arguments(slots, classes.get_mut(&target), arrays.get_mut(&target), &call.arguments);
            }
        }
    }
    // A function no recorded call reaches takes any value throughout; one a call reaches keeps
    // `NEVER` while no value reaches its arguments yet (the solve's bottom).
    for (function, slots) in &mut params {
        if !reached.contains(function) { slots.iter_mut().for_each(|slot| *slot = Type::ANY); }
    }
    for (function, slots) in &mut classes {
        if !reached.contains(function) { slots.iter_mut().for_each(|slot| *slot = Class::Many); }
    }
    (params, classes, arrays)
}

/// Joins one call's arguments into the callee's parameter types, classes and arrays.
fn join_arguments(slots: &mut [Type], classes: Option<&mut Vec<Class>>, arrays: Option<&mut Vec<super::value::ArrayJoin>>, arguments: &[Fact]) {
    let undefined = Type::language(ValueType::Undefined);
    for (index, slot) in slots.iter_mut().enumerate() {
        *slot = slot.join(arguments.get(index).map_or(undefined, |argument| argument.ty));
    }
    if let Some(slots) = classes {
        for (index, slot) in slots.iter_mut().enumerate() {
            *slot = slot.join(arguments.get(index).map_or(Class::Never, |argument| argument.class));
        }
    }
    if let Some(slots) = arrays {
        for (index, slot) in slots.iter_mut().enumerate() {
            *slot = slot.join(arguments.get(index).map_or(None, |argument| argument.array));
        }
    }
}
