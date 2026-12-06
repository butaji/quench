//! Method calls on a union by compares of the class word (`union_emit`): the arm of each class, and the
//! TypeError of a class with no method.
use super::*;

impl Emitter<'_, '_> {
    /// A method call of `atom` on the union the receiver register holds: one direct call per class, picked by its class
    /// word, each with the receiver as `this`; a class with no method throws (`throw_not_function`).
    pub(in crate::aot::residual) fn dispatch(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        atom: u32,
    ) -> Result<Held, String> {
        let receiver = instruction.register_c();
        let targets = super::super::union::targets(&self.context(), state, pc, instruction, atom)?;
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

    /// A method call on a union dispatched by compares of its class word: each class but the last is tested, the last
    /// needs no test (the union is the exact set of classes), and each arm calls its class's closure.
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

    /// Tests the class word `word` against each class of `classes`, which have no method: each class's arm throws
    /// (`throw_not_function`), and the other classes go on in the block after the tests.
    pub(in crate::aot::residual) fn throw_arms(
        &mut self,
        pc: usize,
        word: ir::Value,
        classes: &[u32],
    ) -> Result<(), String> {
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

    /// Emits each target's arm of a method call at `pc`, in its block: a call of its closure, or the throw of a class
    /// with no method.
    pub(in crate::aot::residual) fn target_arms<'t>(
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
    pub(in crate::aot::residual) fn throw_not_function(&mut self, pc: usize) -> Result<(), String> {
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
        let record = self.error_record(pc, super::super::host::unwind::TYPE_ERROR, bytes, length);
        self.throw(pc, record)
    }
}
