//! The code of unions and masked indexes in a residual function (`union`): a tagged class's
//! construction stores its class word; a method call on a union compares the receiver's class
//! word with each class but the last and calls that class's closure directly (the union is the
//! exact set of classes, so the last needs no test), and a call of a closure set does the same
//! by its word's tag; an element at a masked index is one load at the literal's address plus
//! the index's words.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use super::lower::rank_type;
use super::union::Target;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{
    self as code,
    ir::{self, types},
};
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::staged::sealed;
use quench_runtime::vm::tier_policy::POLYMORPHISM;

#[path = "union_emit/absent.rs"]
mod absent;
#[path = "union_emit/join.rs"]
mod join;

/// The widest span of class numbers one dispatch table covers (and, shifted, the bound of its lowest class, whose
/// bias is a load displacement).
const TABLE_SPAN: u32 = 64;

/// The shift that turns `TABLE_SPAN` into the bound of a table's lowest class.
const LOWEST_CLASS_SHIFT: u32 = 16;

impl Emitter<'_, '_> {
    /// The words `tag` writes of a new object of `class`: its class word where the class is tagged.
    pub(super) fn tagged_words(&self, class: u32) -> usize {
        usize::from(self.module.analysis.is_tagged(class))
    }

    /// Stores `class` in the class word of `object` where the class is tagged.
    pub(super) fn tag(&mut self, object: ir::Value, class: u32) {
        if self.module.analysis.is_tagged(class) {
            let word = code::constant(self.b, self.module.pointer, i64::from(class));
            closed::field_write(
                self.b,
                object,
                sealed::Place::word(0, sealed::Held::Word),
                word,
            );
        }
    }

    /// A call of method `atom` of the union the receiver register holds: one direct call per class,
    /// picked by its class word, each with the receiver as `this`; a class with no method throws (`throw_not_function`).
    pub(super) fn dispatch(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        atom: u32,
    ) -> Result<Held, String> {
        let receiver = instruction.register_c();
        let targets = super::union::targets(&self.context(), state, pc, instruction, atom)?;
        let kind = kinds::register(state, receiver)?;
        let Held::Pointer(object) = self.read(usize::from(receiver), &kind) else {
            return Err("a union in no pointer".into());
        };
        let returns = targets
            .iter()
            .fold(Val::Unset, |kind, target| match target {
                Target::Call(_, function) => kind.join(&self.returns_of(*function)),
                Target::Throws(_) => kind,
            });
        let window = instruction.call_window();
        if let Some(held) = self.table_dispatch(pc, state, &targets, (object, window), &returns)? {
            return Ok(held);
        }
        self.compare_dispatch(pc, state, &targets, (object, window), &returns)
    }

    /// The compare chain of `dispatch`: the class word is tested against each class but the last, whose target
    /// is called without a test.
    fn compare_dispatch(
        &mut self,
        pc: usize,
        state: &[Val],
        targets: &[Target],
        (object, window): (ir::Value, RegisterWindow),
        returns: &Val,
    ) -> Result<Held, String> {
        let merge = self.merge(returns);
        let word = closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
        let (last, tested) = targets
            .split_last()
            .ok_or("a union's method with no class")?;
        let arms: Vec<(u32, ir::Block)> = tested
            .iter()
            .map(|target| (target.class(), self.b.create_block()))
            .collect();
        let last_arm = self.b.create_block();
        code::dispatch(self.b, word, &arms, last_arm);
        let blocks = arms.iter().map(|(_, arm)| *arm).chain([last_arm]);
        let targets = tested.iter().chain([last]).zip(blocks);
        self.target_arms(pc, state, targets, (object, window), (returns, merge))?;
        Ok(self.merged(merge, returns))
    }

    /// A method call on a union of more than `POLYMORPHISM` classes whose methods are called alike (one signature,
    /// the same parameters and return, no record, no handler to land in): one indirect call through a table of the
    /// methods indexed by the class word, where a compare chain would test the classes one by one. The classes with
    /// no method are tested first (`throw_arms`), so the table holds only the classes that have one. `None` where the
    /// targets differ or are few, so the dispatch compares: a small union's indirect call goes to a target that
    /// alternates, which the branch predictor misses, while each compare's direct call is predicted.
    /// Where every class's method is one function, the call is that function's direct call: the class needs no table.
    fn table_dispatch(
        &mut self,
        pc: usize,
        state: &[Val],
        targets: &[Target],
        (object, window): (ir::Value, RegisterWindow),
        returns: &Val,
    ) -> Result<Option<Held>, String> {
        let Some(table) = self.uniform_targets(targets)? else {
            return Ok(None);
        };
        let direct = table.1.iter().all(|entry| *entry == table.1[0]);
        let throws = throwing_classes(targets);
        let first = table.0;
        let held = if direct && throws.is_empty() {
            self.call_function(state, first, None, Some(object), window)?
        } else {
            let word =
                closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
            self.throw_arms(pc, word, &throws)?;
            match direct {
                true => self.call_function(state, first, None, Some(object), window)?,
                false => self.table_call(state, table, (word, targets), (object, window))?,
            }
        };
        self.conform(held, &self.returns_of(first), returns)
            .map(Some)
    }

    /// One table call of a method call on a union (`table_dispatch`): the table's entries by the class word `word`.
    fn table_call(
        &mut self,
        state: &[Val],
        (first, entries, lowest): (u32, Vec<u32>, i64),
        (word, targets): (ir::Value, &[Target]),
        (object, window): (ir::Value, RegisterWindow),
    ) -> Result<Held, String> {
        self.note_call();
        let (_, signature) = self.declaration_of(first)?;
        let arguments = self.call_arguments(state, first, None, Some(object), window)?;
        let table = self.data.table(self.b, entries, self.module.pointer);
        let signature = self.b.import_signature(signature);
        let collects = self.targets_collect(targets);
        let result = code::table_call(
            self.b,
            (table, lowest),
            word,
            (signature, collects),
            &arguments,
        );
        self.reload_headers();
        self.call_held(first, &result)
    }

    /// Tests the class word `word` against each class of `classes`, which have no method: each class's arm throws
    /// (`throw_not_function`), and the other classes go on in the block after the tests.
    fn throw_arms(&mut self, pc: usize, word: ir::Value, classes: &[u32]) -> Result<(), String> {
        if classes.is_empty() {
            return Ok(());
        }
        let arms: Vec<(u32, ir::Block)> = classes
            .iter()
            .map(|class| (*class, self.b.create_block()))
            .collect();
        let rest = self.b.create_block();
        code::dispatch(self.b, word, &arms, rest);
        for (_, arm) in arms {
            self.b.switch_to_block(arm);
            self.throw_not_function(pc)?;
        }
        self.b.switch_to_block(rest);
        Ok(())
    }

    /// Whether a call of any of `targets` may collect (`collects`).
    fn targets_collect(&self, targets: &[Target]) -> bool {
        targets
            .iter()
            .any(|target| matches!(target, Target::Call(_, function) if self.collects(*function)))
    }

    /// The first method, the table's module function indices (one per class from the lowest class on) and the lowest
    /// class, where every target calls a method alike: see `table_dispatch`. A union whose calls are all one function
    /// returns that function with one entry.
    fn uniform_targets(&self, targets: &[Target]) -> Result<Option<(u32, Vec<u32>, i64)>, String> {
        let calls = class_calls(targets);
        let Some(first) = calls.first().map(|(_, function)| *function) else {
            return Ok(None);
        };
        if calls.iter().all(|(_, function)| *function == first) {
            return Ok(Some((first, vec![self.declaration_of(first)?.0], 0)));
        }
        // Every class must hold its class word: a class the union tells apart last needs none (`tag`).
        let tagged = targets
            .iter()
            .all(|target| self.module.analysis.is_tagged(target.class()));
        if targets.len() <= POLYMORPHISM
            || !tagged
            || !calls
                .iter()
                .all(|(_, function)| self.alike(first, *function))
        {
            return Ok(None);
        }
        let (lowest, highest) = class_bounds(&calls);
        if highest - lowest >= TABLE_SPAN || lowest >= TABLE_SPAN << LOWEST_CLASS_SHIFT {
            return Ok(None);
        }
        let entries = self.table_entries(first, &calls, (lowest, highest))?;
        Ok(Some((first, entries, i64::from(lowest))))
    }

    /// The table's module function indices from class `lowest` to `highest`: each class's method, and `first` for a
    /// class of the span with none (those are thrown before the table is called, `throw_arms`).
    fn table_entries(
        &self,
        first: u32,
        calls: &[(u32, u32)],
        (lowest, highest): (u32, u32),
    ) -> Result<Vec<u32>, String> {
        let mut entries = vec![self.declaration_of(first)?.0; (highest - lowest + 1) as usize];
        for &(class, function) in calls {
            entries[(class - lowest) as usize] = self.declaration_of(function)?.0;
        }
        Ok(entries)
    }

    /// Whether a call of `function` is made as a call of `first` is: the same signature, parameters, object and
    /// return, no record, and no handler a throw of it would land in.
    fn alike(&self, first: u32, function: u32) -> bool {
        let (Ok(a), Ok(b)) = (self.callee(first), self.callee(function)) else {
            return false;
        };
        let signatures = self.declaration_of(first).ok().map(|d| d.1)
            == self.declaration_of(function).ok().map(|d| d.1);
        let landing = b.throws != Val::Unset && self.handler(self.at).is_some();
        let params = a.params.len() == b.params.len()
            && a.params
                .iter()
                .zip(&b.params)
                .all(|(x, y)| held_alike(x, y));
        signatures
            && params
            && a.this.is_pointer() == b.this.is_pointer()
            && held_alike(&a.returns, &b.returns)
            && same_return(&a.returns, &b.returns)
            && !self.module.analysis.facts.bound(function)
            && !landing
    }

    /// Emits each target's arm of a method call at `pc`, in its block: a call of its closure, or the throw of a class
    /// with no method.
    fn target_arms<'t>(
        &mut self,
        pc: usize,
        state: &[Val],
        targets: impl Iterator<Item = (&'t Target, ir::Block)>,
        (object, window): (ir::Value, RegisterWindow),
        (returns, merge): (&Val, ir::Block),
    ) -> Result<(), String> {
        for (target, block) in targets {
            self.b.switch_to_block(block);
            match target {
                Target::Call(_, function) => {
                    self.arm(state, *function, object, window, returns, merge)?
                }
                Target::Throws(_) => self.throw_not_function(pc)?,
            }
        }
        Ok(())
    }

    /// Throws the TypeError of calling the `undefined` the read of the method at `pc` gives a class with no method: the
    /// call site's text (`call_printer::not_function_message`) as the engine names it, at the call's program site.
    fn throw_not_function(&mut self, pc: usize) -> Result<(), String> {
        let (function, site) = self.module.analysis.bodies.site(self.index, pc);
        let message = quench_runtime::vm::call_printer::function_sites::not_function_message(
            self.module.program,
            function,
            site,
        )
        .ok_or("a call whose callee its source does not name")?;
        let pointer = self.module.pointer;
        let length = code::constant(self.b, pointer, message.len() as i64);
        let bytes = self.data.address(self.b, message.into_bytes(), pointer);
        let record = self.error_record(pc, super::host::unwind::TYPE_ERROR, bytes, length);
        self.throw(pc, record)
    }

    /// The value of a named read of field `atom` through a union whose classes partly lack it (`Analysis::split_field`),
    /// where `result` is the read's kind: `None` where no class lacks it. The holders' load is `absent_field`'s.
    pub(super) fn absent_union_read(
        &mut self,
        kind: &Val,
        slot: Option<usize>,
        result: &Val,
        atom: u32,
    ) -> Result<Option<(ir::Value, closed::Rep)>, String> {
        let (Val::Union(classes, _), Some(slot)) = (kind, slot) else {
            return Ok(None);
        };
        let Some((holders, _)) = self.module.analysis.split_field(classes, atom) else {
            return Ok(None);
        };
        let (offset, field) = self.module.analysis.field_place(&holders, atom)?;
        let absent_kind = absent::absent_of(result, &field)?;
        let Held::Pointer(object) = self.read(slot, kind) else {
            return Err("a union's field read of no object".into());
        };
        let place = super::object_emit::place(offset, &field)?;
        Ok(Some(self.absent_field(
            object,
            &holders,
            place,
            absent_kind,
        )))
    }

    /// A call of the closure set the callee register holds: one direct call per function, picked by the tag of
    /// the set's word (`Val::Closures`), each with its record, the word's address, where its maker keeps one.
    pub(super) fn call_closures(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        functions: &[u32],
    ) -> Result<Held, String> {
        let callee = instruction.register_b();
        let kind = kinds::register(state, callee)?;
        let Held::Pointer(word) = self.read(usize::from(callee), &kind) else {
            return Err("a closure set in no word".into());
        };
        let this = self.closure_this(state, instruction)?;
        let returns = functions.iter().fold(Val::Unset, |kind, function| {
            kind.join(&self.returns_of(*function))
        });
        let (tag, record) = self.decoded(word, functions)?;
        let merge = self.merge(&returns);
        let (last, tested) = functions
            .split_last()
            .ok_or("a closure set of no function")?;
        let arms = self.closure_arms(tested)?;
        let last_arm = self.b.create_block();
        code::dispatch(self.b, tag, &arms, last_arm);
        let window = instruction.call_window();
        let targets = tested.iter().zip(arms.iter().map(|(_, arm)| *arm));
        for (&function, arm) in targets.chain([(last, last_arm)]) {
            self.closure_arm(
                state,
                (function, arm),
                (record, this, window),
                (&returns, merge),
            )?;
        }
        Ok(self.merged(merge, &returns))
    }

    /// The object a closure call's receiver register holds, where it holds a pointer: the call's `this`.
    fn closure_this(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ir::Value>, String> {
        let receiver = instruction.register_c();
        Ok(match kinds::register(state, receiver)? {
            kind if kind.is_pointer() => match self.read(usize::from(receiver), &kind) {
                Held::Pointer(value) => Some(value),
                _ => None,
            },
            _ => None,
        })
    }

    /// One function's arm of a closure set's call (`call_closures`): its direct call, with the set's record where the
    /// function is bound, then on to `merge`.
    fn closure_arm(
        &mut self,
        state: &[Val],
        (function, arm): (u32, ir::Block),
        (record, this, window): (ir::Value, Option<ir::Value>, RegisterWindow),
        (returns, merge): (&Val, ir::Block),
    ) -> Result<(), String> {
        self.b.switch_to_block(arm);
        let environment = self.module.analysis.facts.bound(function).then_some(record);
        let held = self.call_function(state, function, environment, this, window)?;
        self.join_arm(held, &self.returns_of(function), returns, merge)
    }

    /// The tag and the record of a closure set's `word` of `functions`: a set past the tag bits holds no record (its
    /// members are unbound), so its word is the tag.
    fn decoded(
        &mut self,
        word: ir::Value,
        functions: &[u32],
    ) -> Result<(ir::Value, ir::Value), String> {
        if self.module.analysis.whole_words(functions)? {
            return Ok((word, word));
        }
        Ok(code::untagged(self.b, word))
    }

    /// One dispatch arm per function but the last: its tag, and the block the arm runs in.
    fn closure_arms(&mut self, tested: &[u32]) -> Result<Vec<(u32, ir::Block)>, String> {
        let mut arms = Vec::new();
        for function in tested {
            let tag = self.module.analysis.closure_tag(*function)?;
            arms.push((
                u32::try_from(tag).unwrap_or_default(),
                self.b.create_block(),
            ));
        }
        Ok(arms)
    }

    /// What `function` returns.
    fn returns_of(&self, function: u32) -> Val {
        self.module.analysis.functions[function as usize]
            .as_ref()
            .map_or(Val::Unset, |known| known.returns.clone())
    }
}

/// The (class, method) pairs of `targets` that call a method.
fn class_calls(targets: &[Target]) -> Vec<(u32, u32)> {
    targets
        .iter()
        .filter_map(|target| match target {
            Target::Call(class, function) => Some((*class, *function)),
            Target::Throws(_) => None,
        })
        .collect()
}

/// The lowest and the highest class of `calls`, which is not empty.
fn class_bounds(calls: &[(u32, u32)]) -> (u32, u32) {
    let lowest = calls
        .iter()
        .map(|(class, _)| *class)
        .min()
        .unwrap_or_default();
    let highest = calls
        .iter()
        .map(|(class, _)| *class)
        .max()
        .unwrap_or_default();
    (lowest, highest)
}

/// The classes of `targets` with no method.
fn throwing_classes(targets: &[Target]) -> Vec<u32> {
    targets
        .iter()
        .filter_map(|target| match target {
            Target::Throws(class) => Some(*class),
            Target::Call(..) => None,
        })
        .collect()
}

/// Whether two return kinds conform alike: the same kind, or two integers, whose ranges are no part of the word a
/// call returns (`conform` leaves an integer's held word as it is).
fn same_return(a: &Val, b: &Val) -> bool {
    a == b || matches!((a, b), (Val::Int(_), Val::Int(_)))
}

/// Whether two kinds are held in the same words: a call passes or returns one as it would the other.
fn held_alike(a: &Val, b: &Val) -> bool {
    a.held_rank() == b.held_rank()
        && a.is_pointer() == b.is_pointer()
        && (*a == Val::Boolean) == (*b == Val::Boolean)
        && a.held_pair() == b.held_pair()
}
