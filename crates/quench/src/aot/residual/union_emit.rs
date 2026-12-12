//! The code of unions and masked indexes in a residual function (`union`): a tagged class's
//! construction stores its class word; a method call on a union compares the receiver's class
//! word with each class but the last and calls that class's closure directly (the union is the
//! exact set of classes, so the last needs no test), and a call of a closure set does the same
//! by its word's tag; an element at a masked index is one load at the literal's address plus
//! the index's words.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use super::lower::rank_type;
use super::register_emit::UNDEFINED_WORD;
use super::union::Target;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{
    self as code,
    ir::{self, types},
};
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::staged::sealed;
use quench_runtime::vm::tier_policy::ResidualDispatch;

#[path = "union_emit/closures.rs"]
mod closures;

/// The widest span of class numbers one dispatch table covers (and, shifted, the bound of its lowest class, whose
/// bias is a load displacement).
const TABLE_SPAN: u32 = 64;
/// The shift that bounds a table's lowest class: a table is not built from a class at or past `TABLE_SPAN` << this.
const TABLE_LOWEST_SHIFT: u32 = 16;

/// The value a class lacking a union's field reads, where the field's place holds an int32-or-absent word, a
/// Number (NaN), or an object word (`Word`: `undefined`'s word of the field's kind).
#[derive(Clone, Copy, PartialEq)]
enum Absent {
    Int32,
    Nan,
    Word(i64),
}

/// `undefined`'s word in a pointer kind that may hold it: a closure set's absent member is its word 0 (`conform_absent`),
/// else `UNDEFINED_WORD`, which `Nullish` and `Union` read it as.
fn undefined_word(kind: &Val) -> i64 {
    match kind {
        Val::Closures(_, true) => 0,
        _ => UNDEFINED_WORD,
    }
}

impl Emitter<'_, '_> {
    /// The words `tag` writes of a new object of `class`: its class word where the class is tagged.
    pub(super) fn tagged(&self, class: u32) -> impl Fn(usize) -> bool + use<> {
        let tagged = self.module.analysis.is_tagged(class);
        move |word| tagged && word == 0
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
        let returns = self.union_returns(&targets);
        let window = instruction.call_window();
        if let Some(held) = self.table_dispatch(pc, state, &targets, (object, window), &returns)? {
            return Ok(held);
        }
        let merge = self.merge(&returns);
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
        self.target_arms(pc, state, targets, (object, window), (&returns, merge))?;
        Ok(self.merged(merge, &returns))
    }

    /// The kind a method call on a union returns: the join of its targets' returns.
    fn union_returns(&self, targets: &[Target]) -> Val {
        targets
            .iter()
            .fold(Val::Unset, |kind, target| match target {
                Target::Call(_, function) => kind.join(&self.returns_of(*function)),
                Target::Throws(_) => kind,
            })
    }

    /// A method call on a union whose classes' methods are called alike, where the table costs less than compares
    /// (`ResidualDispatch::pick`)
    /// (one signature, the same parameters and return, no record, no handler to land in): one indirect call through a
    /// table of the methods indexed by the class word, where a compare chain would test the classes one by one. The
    /// classes with no method are tested first (`throw_arms`), so the table holds only the classes that have one.
    /// `None` where the targets differ or compares cost less, so the dispatch compares.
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
                false => self.table_call(state, table, word, (object, window))?,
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
        word: ir::Value,
        (object, window): (ir::Value, RegisterWindow),
    ) -> Result<Held, String> {
        self.note_call();
        let (_, signature) = self.declaration_of(first)?;
        let arguments = self.call_arguments(state, first, None, Some(object), window)?;
        let table = self.data.table(self.b, entries, self.module.pointer);
        let signature = self.b.import_signature(signature);
        let result = code::table_call(self.b, (table, lowest), word, signature, &arguments);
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

    /// The first method, the table's module function indices (one per class from the lowest class on) and the lowest
    /// class, where every target calls a method alike: see `table_dispatch`. A union whose calls are all one function
    /// returns that function with one entry.
    fn uniform_targets(&self, targets: &[Target]) -> Result<Option<(u32, Vec<u32>, i64)>, String> {
        let calls: Vec<(u32, u32)> = targets
            .iter()
            .filter_map(|target| match target {
                Target::Call(class, function) => Some((*class, *function)),
                Target::Throws(_) => None,
            })
            .collect();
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
        let functions = calls
            .iter()
            .map(|(_, function)| *function)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let pick = ResidualDispatch::pick(targets.len() as u64, functions as u64);
        if pick == ResidualDispatch::Compares || !tagged {
            return Ok(None);
        }
        if !calls
            .iter()
            .all(|(_, function)| self.alike(first, *function))
        {
            return Ok(None);
        }
        Ok(self
            .table_entries(first, &calls)?
            .map(|(entries, lowest)| (first, entries, lowest)))
    }

    /// The table a union's calls index by class: an entry per class from the lowest to the highest, each its function's
    /// declaration (`first` where the union holds no class there), with the lowest class. `None` where the classes span
    /// too far for a table.
    fn table_entries(
        &self,
        first: u32,
        calls: &[(u32, u32)],
    ) -> Result<Option<(Vec<u32>, i64)>, String> {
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
        if highest - lowest >= TABLE_SPAN || lowest >= TABLE_SPAN << TABLE_LOWEST_SHIFT {
            return Ok(None);
        }
        let mut entries = vec![self.declaration_of(first)?.0; (highest - lowest + 1) as usize];
        for &(class, function) in calls {
            entries[(class - lowest) as usize] = self.declaration_of(function)?.0;
        }
        Ok(Some((entries, i64::from(lowest))))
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
        let Some((holders, _)) = self.module.analysis.split_field(&classes.get(), atom) else {
            return Ok(None);
        };
        let (offset, field) = self.module.analysis.field_place(&holders, atom)?;
        let absent_kind = absent_kind(result, &field)?;
        let Held::Pointer(object) = self.read(slot, kind) else {
            return Err("a union's field read of no object".into());
        };
        let place = super::object_emit::property_place(offset, &field, atom)?;
        Ok(Some(self.absent_field(
            object,
            &holders,
            place,
            absent_kind,
        )))
    }

    /// The table the empty table constructor at `pc` builds (`bodies::is_table`): an object of its site's class whose
    /// every field holds `nil` until its first store, written as the field's nil word (`nil_word`); a field the build
    /// holds whole is no word, and nor is one the fields stored first (`table_stored_words`) store before any read.
    pub(super) fn table_at(&mut self, pc: usize) -> Result<ir::Value, String> {
        let class = self.literal_class_at(pc)?;
        let stored = self.table_stored_words(pc, class);
        let object = self.allocate_of(pc, class, &stored);
        let analysis = self.module.analysis;
        let fields: Vec<(u32, usize, Val)> = analysis
            .facts
            .classes
            .get(class as usize)
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, (_, kind))| !kind.whole())
            .map(|(index, (atom, kind))| (*atom, analysis.field_offset(class, index), *kind))
            .filter(|(_, offset, _)| !stored.contains(&(offset / super::heap::FIELD_BYTES)))
            .collect();
        for (atom, offset, kind) in fields {
            let word = self.absent_value(nil_word(&kind)?);
            let place = super::object_emit::property_place(offset, &kind, atom)?;
            closed::field_write(self.b, object, place, word);
        }
        Ok(object)
    }

    /// The word a class lacking the field reads as `absent`.
    fn absent_value(&mut self, absent: Absent) -> ir::Value {
        match absent {
            Absent::Int32 => code::constant(self.b, types::I64, code::ABSENT_INT32),
            Absent::Nan => code::number(self.b, f64::NAN),
            Absent::Word(bits) => code::constant(self.b, self.module.pointer, bits),
        }
    }

    /// A read of field `atom` through a union whose `absent` classes lack it (`Analysis::split_field`): the `holders`
    /// load the field at `place` by the object's class word, the others read `undefined` as `absent` says: the absent
    /// word of an int32-or-absent field, the NaN of a `NumberOptional` one, or `undefined`'s word of a pointer kind. The
    /// two join at a block.
    fn absent_field(
        &mut self,
        object: ir::Value,
        holders: &[u32],
        place: sealed::Place,
        absent: Absent,
    ) -> (ir::Value, closed::Rep) {
        let word = closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
        let (ty, rep) = match absent {
            Absent::Int32 => (types::I64, closed::Rep::Optional),
            Absent::Nan => (types::F64, closed::Rep::Float64),
            Absent::Word(_) => (self.module.pointer, closed::Rep::Word),
        };
        let merge = self.b.create_block();
        self.b.append_block_param(merge, ty);
        let holder = self.b.create_block();
        let missing = self.b.create_block();
        let arms: Vec<(u32, ir::Block)> = holders.iter().map(|class| (*class, holder)).collect();
        code::dispatch(self.b, word, &arms, missing);
        self.b.switch_to_block(holder);
        let value = closed::field_read(self.b, object, place);
        let value = if absent == Absent::Int32 {
            code::sign_extended(self.b, value)
        } else {
            value
        };
        code::jump(self.b, merge, &[value]);
        self.b.switch_to_block(missing);
        let none = self.absent_value(absent);
        code::jump(self.b, merge, &[none]);
        self.b.switch_to_block(merge);
        (self.b.block_params(merge)[0], rep)
    }
}

/// The word a table's field of kind `field` holds for `nil` (`Emitter::table_at`): an int32-or-absent field's absent
/// word, a `NumberOptional` one's NaN, or `undefined`'s word of a pointer kind that holds it.
fn nil_word(field: &Val) -> Result<Absent, String> {
    Ok(match field {
        Val::Optional(..) => Absent::Int32,
        Val::NumberOptional(_) => Absent::Nan,
        field if field.holds_undefined() || matches!(field, Val::Closures(_, true)) => {
            Absent::Word(undefined_word(field))
        }
        field => return Err(format!("a table field of {field:?}, which holds no nil")),
    })
}

/// The hole a read of a union's field `field` takes, past the classes lacking it, as a read of kind `result` holds it.
fn absent_kind(result: &Val, field: &Val) -> Result<Absent, String> {
    let int32 = field.held_rank() == Some(kinds::RANK_INT32);
    Ok(match (result, field) {
        (Val::Optional(..), _) if int32 => Absent::Int32,
        (Val::NumberOptional(_), field)
            if field.held_rank() == Some(kinds::RANK_NUMBER)
                || matches!(field, Val::NumberOptional(_)) =>
        {
            Absent::Nan
        }
        // A pointer field whose read joins `undefined` in: the classes lacking it read `undefined` as the kind does.
        (result, field) if field.is_pointer() && field.join(&Val::Undefined) == *result => {
            Absent::Word(undefined_word(result))
        }
        _ => return Err(format!("a union's field of {field:?} read as {result:?}")),
    })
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
