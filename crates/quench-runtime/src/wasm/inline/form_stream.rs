use super::*;

impl<'m, 'a, I: Operators<'a>> LeafPlan<'m, 'a, I> {
    /// The body at defined `index` after `rounds` rounds. A `budget` lets a body found
    /// longer than it stop at its first round (its form is then incomplete past the
    /// length that exceeds it).
    pub(super) fn form(
        &self,
        rounds: usize,
        index: usize,
        budget: Option<usize>,
    ) -> Result<Form, Diagnostic> {
        let params = self
            .signatures
            .defined_signature(index)
            .ok_or_else(|| self.error("missing Wasm function signature"))?
            .params
            .len();
        let params = u16::try_from(params).map_err(|_| self.error("too many Wasm parameters"))?;
        let declared = self.sources.locals(index)?;
        let mut form = Form {
            counts: vec![declared.len()],
            assigned_first: Vec::new(),
            memories: Vec::new(),
            globals: Vec::new(),
            locals: declared,
            length: 0,
            calls: false,
            disqualified: false,
        };
        // The first pass reads the body as declared; each pass then derives the next form
        // from the copies its round makes.
        let mut read = Some(Read {
            first_use: FirstUse::new(params, form.locals.len()),
            memories: vec![false; self.bindings.memories.len()],
            ..Read::default()
        });
        for round in 0..rounds.max(1) {
            let applies = round < rounds;
            let next = self.rounds.get(round + 1).filter(|_| round + 1 < rounds);
            let mut copied = Copies::default();
            let mut nesting = 0_usize;
            let flow = self.stream(round, index, &form, &mut |operator| {
                if let Some(read) = read.as_mut() {
                    read.observe(&self.bindings, &operator);
                    // A body past the budget, or one it may not copy, is no leaf: the rest
                    // of it decides nothing for a leaf check.
                    if budget.is_some_and(|budget| read.length > budget || read.disqualified) {
                        return Err(Halt::Enough);
                    }
                }
                if applies {
                    match self.leaf_call(&operator, index, round) {
                        Some((callee, leaf)) => copied.copy(callee == index, &leaf, nesting == 0),
                        None => {
                            copied.kept_calls |= calls(&operator);
                            // A kept call can be inlined by the next round only if it
                            // enters one of that round's leaves.
                            copied.later |= matches!(operator, Operator::Call { function_index }
                                if next.is_some_and(|next| self.signatures.defined_index(function_index)
                                    .is_some_and(|callee| next.kinds[callee] != LeafKind::None)));
                        }
                    }
                }
                nesting = nesting_after(nesting, &operator);
                Ok(())
            });
            if let Some(read) = read.take() {
                form.assigned_first = read.first_use.finish();
                form.memories = read.memories;
                form.globals = read.globals;
                form.length = read.length;
                form.calls = read.calls;
                form.disqualified = read.disqualified;
            }
            match flow {
                Ok(()) => {}
                Err(Halt::Enough) => return Ok(form),
                Err(Halt::Failed(diagnostic)) => return Err(diagnostic),
            }
            if !applies || !(copied.any || copied.later) {
                break;
            }
            // Copies of other functions are call-free; a copy of the body itself
            // brings its own calls along.
            form.calls = copied.kept_calls || (copied.itself && form.calls);
            form.length += copied.length;
            form.locals.extend(copied.locals);
            form.counts.push(form.locals.len());
            form.assigned_first.extend(copied.assigned_first);
            for (memory, accessed) in copied.memories.iter().enumerate() {
                form.memories[memory] |= *accessed;
            }
            union(&mut form.globals, &copied.globals);
            if !copied.later {
                break;
            }
        }
        Ok(form)
    }
    /// Streams the body at defined `index` after `rounds` rounds into `sink`, given its
    /// form through at least that many rounds.
    pub(super) fn stream(
        &self,
        rounds: usize,
        index: usize,
        form: &Form,
        sink: &mut Receiver<'_, 'a>,
    ) -> Result<(), Halt> {
        let Some(round) = rounds.min(form.rounds()).checked_sub(1) else {
            for operator in self.sources.operators(index)? {
                sink(operator.map_err(|error| self.error(&error.to_string()))?)?;
            }
            return Ok(());
        };
        let too_many_locals = || self.error("too many Wasm locals");
        let params = self
            .signatures
            .defined_signature(index)
            .ok_or_else(|| self.error("missing Wasm function signature"))?
            .params
            .len();
        // The round's first copied local follows the locals that stood when it started.
        let mut next = params + form.counts[round];
        self.stream(round, index, form, &mut |operator| {
            let Some((callee, leaf)) = self.leaf_call(&operator, index, round) else {
                return sink(operator);
            };
            let base = u32::try_from(next).map_err(|_| too_many_locals())?;
            next += leaf.params.len() + leaf.form.locals.len();
            let parameters = u32::try_from(leaf.params.len()).map_err(|_| too_many_locals())?;
            for parameter in (0..parameters).rev() {
                sink(Operator::LocalSet {
                    local_index: base + parameter,
                })?;
            }
            for (offset, ty) in leaf.form.locals.iter().enumerate() {
                if leaf.form.assigned_first[offset] {
                    continue;
                }
                sink(default_value(*ty))?;
                sink(Operator::LocalSet {
                    local_index: base
                        + parameters
                        + u32::try_from(offset).map_err(|_| too_many_locals())?,
                })?;
            }
            sink(Operator::Block {
                blockty: leaf.result.map_or(BlockType::Empty, BlockType::Type),
            })?;
            let mut depth = 0_u32;
            self.stream(round, callee, &leaf.form, &mut |operator| {
                sink(match operator {
                    Operator::LocalGet { local_index } => Operator::LocalGet {
                        local_index: base + local_index,
                    },
                    Operator::LocalSet { local_index } => Operator::LocalSet {
                        local_index: base + local_index,
                    },
                    Operator::LocalTee { local_index } => Operator::LocalTee {
                        local_index: base + local_index,
                    },
                    Operator::Return => Operator::Br {
                        relative_depth: depth,
                    },
                    operator @ (Operator::Block { .. }
                    | Operator::Loop { .. }
                    | Operator::If { .. }) => {
                        depth += 1;
                        operator
                    }
                    Operator::End => {
                        // The body's final `end` closes the inline block.
                        depth = depth.saturating_sub(1);
                        Operator::End
                    }
                    operator => operator,
                })
            })
        })
    }
}
