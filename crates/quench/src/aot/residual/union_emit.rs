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

impl Emitter<'_, '_> {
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
        let merge = self.merge(&returns);
        let word = closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
        let window = instruction.call_window();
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
        let int32 = field.held_rank() == Some(kinds::RANK_INT32);
        let absent_kind = match (result, &field) {
            (Val::Optional(..), _) if int32 => true,
            (Val::NumberOptional(_), field)
                if field.held_rank() == Some(kinds::RANK_NUMBER)
                    || matches!(field, Val::NumberOptional(_)) =>
            {
                false
            }
            _ => return Err(format!("a union's field of {field:?} read as {result:?}")),
        };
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

    /// A read of field `atom` through a union whose `absent` classes lack it (`Analysis::split_field`): the `holders`
    /// load the field at `place` by the object's class word, the others read `undefined`: the NaN of a `NumberOptional`
    /// field, or the absent word of an int32-or-absent one (`int32`). The two join at a block.
    pub(super) fn absent_field(
        &mut self,
        object: ir::Value,
        holders: &[u32],
        place: sealed::Place,
        int32: bool,
    ) -> (ir::Value, closed::Rep) {
        let word = closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
        let ty = if int32 { types::I64 } else { types::F64 };
        let merge = self.b.create_block();
        self.b.append_block_param(merge, ty);
        let holder = self.b.create_block();
        let absent = self.b.create_block();
        let arms: Vec<(u32, ir::Block)> = holders.iter().map(|class| (*class, holder)).collect();
        code::dispatch(self.b, word, &arms, absent);
        self.b.switch_to_block(holder);
        let value = closed::field_read(self.b, object, place);
        let value = if int32 {
            code::sign_extended(self.b, value)
        } else {
            value
        };
        code::jump(self.b, merge, &[value]);
        self.b.switch_to_block(absent);
        let none = if int32 {
            code::constant(self.b, types::I64, code::ABSENT_INT32)
        } else {
            code::number(self.b, f64::NAN)
        };
        code::jump(self.b, merge, &[none]);
        self.b.switch_to_block(merge);
        let rep = if int32 {
            closed::Rep::Optional
        } else {
            closed::Rep::Float64
        };
        (self.b.block_params(merge)[0], rep)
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
        let receiver = instruction.register_c();
        let this = match kinds::register(state, receiver)? {
            kind if kind.is_pointer() => match self.read(usize::from(receiver), &kind) {
                Held::Pointer(value) => Some(value),
                _ => None,
            },
            _ => None,
        };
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
        for (function, arm) in targets.chain([(last, last_arm)]) {
            self.b.switch_to_block(arm);
            let environment = self
                .module
                .analysis
                .facts
                .bound(*function)
                .then_some(record);
            let held = self.call_function(state, *function, environment, this, window)?;
            self.join_arm(held, &self.returns_of(*function), &returns, merge)?;
        }
        Ok(self.merged(merge, &returns))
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

    /// The block a dispatch's arms join at, with a parameter for the word `returns` holds its value in.
    fn merge(&mut self, returns: &Val) -> ir::Block {
        let param = match (returns.held_rank(), returns.is_pointer(), returns) {
            (Some(rank), ..) => Some(rank_type(rank)),
            (None, true, _) => Some(self.module.pointer),
            (None, false, Val::Boolean) => Some(types::I8),
            _ => None,
        };
        let merge = self.b.create_block();
        if let Some(ty) = param {
            self.b.append_block_param(merge, ty);
        }
        if returns.held_pair() {
            self.b.append_block_param(merge, self.module.pointer);
            self.b.append_block_param(merge, self.module.pointer);
        }
        merge
    }

    /// The value a dispatch's arms joined at `merge`, as `returns` holds it.
    fn merged(&mut self, merge: ir::Block, returns: &Val) -> Held {
        self.b.switch_to_block(merge);
        if let [bytes, length] = self.b.block_params(merge)[..] {
            return Held::Bytes(bytes, length);
        }
        let value = self.b.block_params(merge).first().copied();
        match (value, returns.held_rank()) {
            (Some(value), Some(rank)) => Held::Number(value, rank),
            (Some(value), None) if returns.is_pointer() => Held::Pointer(value),
            (Some(value), None) => Held::Boolean(value),
            (None, _) => Held::Known,
        }
    }

    /// Goes on to `merge` with an arm's value `held`, of kind `kind`, as `returns` holds it.
    fn join_arm(
        &mut self,
        held: Held,
        kind: &Val,
        returns: &Val,
        merge: ir::Block,
    ) -> Result<(), String> {
        let held = self.conform(held, kind, returns)?;
        let value = match (held, returns.held_rank()) {
            (Held::Number(value, from), Some(rank)) => Some(self.widen(value, from, rank)),
            (Held::Pointer(value) | Held::Boolean(value), None) => Some(value),
            (Held::Bytes(bytes, length), None) => {
                code::jump(self.b, merge, &[bytes, length]);
                return Ok(());
            }
            (Held::Known, None) => None,
            _ => return Err("a dispatch's functions that return unlike values".into()),
        };
        code::jump(self.b, merge, &value.into_iter().collect::<Vec<_>>());
        Ok(())
    }

    /// One class's arm of a dispatch: the direct call of `function`, its value as `returns` holds it, then on to `merge`.
    fn arm(
        &mut self,
        state: &[Val],
        function: u32,
        object: ir::Value,
        window: RegisterWindow,
        returns: &Val,
        merge: ir::Block,
    ) -> Result<(), String> {
        let held = self.call_function(state, function, None, Some(object), window)?;
        let kind = self.returns_of(function);
        self.join_arm(held, &kind, returns, merge)
    }
}
