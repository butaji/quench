use crate::wasm::unsupported::WasmUnsupported;
use super::*;

/// One round's pass over a body: what the first pass reads of the body as declared, and
/// what the round's copies add.
struct RoundPass<'r> {
    index: usize,
    round: usize,
    /// Whether the round copies leaves: past the last round the pass only reads.
    applies: bool,
    /// The round after this one, whose leaves a kept call may enter.
    next: Option<&'r Round>,
    budget: Option<usize>,
    read: Option<Read>,
    copied: Copies,
    nesting: usize,
}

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
        // The first pass reads the body as declared; each round then copies into its form.
        let (mut form, mut read) = self.declared_form(index)?;
        for round in 0..rounds.max(1) {
            let mut pass = RoundPass {
                index,
                round,
                applies: round < rounds,
                next: self.rounds.get(round + 1).filter(|_| round + 1 < rounds),
                budget,
                read: read.take(),
                copied: Copies::default(),
                nesting: 0,
            };
            let flow = self.scan_round(&form, &mut pass);
            if let Some(read) = pass.read {
                adopt_read(&mut form, read);
            }
            match flow {
                Ok(()) => {}
                Err(Halt::Enough) => return Ok(form),
                Err(Halt::Failed(diagnostic)) => return Err(diagnostic),
            }
            if !pass.applies || !(pass.copied.any || pass.copied.later) {
                break;
            }
            if !absorb_copies(&mut form, pass.copied) {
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
            return self.declared_operators(index, sink);
        };
        // The round's first copied local follows the locals that stood when it started.
        let mut next = self.param_count(index)? + form.counts[round];
        self.stream(round, index, form, &mut |operator| {
            let Some((callee, leaf)) = self.leaf_call(&operator, index, round) else {
                return sink(operator);
            };
            let Leaf::Body(leaf) = leaf.as_ref() else { return Ok(()) };
            let base = u32::try_from(next).map_err(|_| self.local_overflow())?;
            next += leaf.params.len() + leaf.form.locals.len();
            self.copy_call(sink, round, callee, leaf, base)
        })
    }

    /// The body at defined `index` as the frontend declared it, its declared locals and
    /// the read the first pass makes of it.
    fn declared_form(&self, index: usize) -> Result<(Form, Option<Read>), Diagnostic> {
        let params = self.param_count(index)?;
        let params = u16::try_from(params).map_err(|_| self.error(WasmUnsupported::TooManyParameters))?;
        let declared = self.sources.locals(index)?;
        let form = Form {
            counts: vec![declared.len()],
            assigned_first: BitSet::default(),
            memories: BitSet::default(),
            globals: Vec::new(),
            locals: declared,
            length: 0,
            calls: false,
            disqualified: false,
        };
        let read = Read {
            first_use: FirstUse::new(params, form.locals.len()),
            memories: BitSet::new(self.bindings.memories.len()),
            ..Read::default()
        };
        Ok((form, Some(read)))
    }

    /// The number of parameters of the defined function at `index`.
    fn param_count(&self, index: usize) -> Result<usize, Diagnostic> {
        let signature = self
            .signatures
            .defined_signature(index)
            .ok_or_else(|| self.error(WasmUnsupported::MissingFunctionSignature))?;
        Ok(signature.params.len())
    }

    /// The error for a body whose locals outgrow the local index space.
    fn local_overflow(&self) -> Diagnostic {
        self.error(WasmUnsupported::TooManyLocals)
    }

    /// The body at defined `index` as declared, its operators streamed unchanged.
    fn declared_operators(&self, index: usize, sink: &mut Receiver<'_, 'a>) -> Result<(), Halt> {
        for operator in self.sources.operators(index)? {
            sink(operator.map_err(|error| self.error(WasmUnsupported::Foreign(error.to_string())))?)?;
        }
        Ok(())
    }

    /// Streams the body at `pass.index` as round `pass.round` sees it, through `scan_operator`.
    fn scan_round(&self, form: &Form, pass: &mut RoundPass<'_>) -> Result<(), Halt> {
        self.stream(pass.round, pass.index, form, &mut |operator| {
            self.scan_operator(pass, operator)
        })
    }

    /// Reads `operator` in the first pass and copies the leaf it calls, if any.
    fn scan_operator(&self, pass: &mut RoundPass<'_>, operator: Operator<'a>) -> Result<(), Halt> {
        if let Some(read) = pass.read.as_mut() {
            read.observe(&self.bindings, &operator);
            // A body past the budget, or one it may not copy, is no leaf: the rest
            // of it decides nothing for a leaf check.
            if pass
                .budget
                .is_some_and(|budget| read.length > budget || read.disqualified)
            {
                return Err(Halt::Enough);
            }
        }
        if pass.applies {
            self.copy_leaf_call(pass, &operator);
        }
        pass.nesting = nesting_after(pass.nesting, &operator);
        Ok(())
    }

    /// Copies the leaf `operator` calls into the round, or keeps the call for a later round.
    fn copy_leaf_call(&self, pass: &mut RoundPass<'_>, operator: &Operator<'_>) {
        match self.leaf_call(operator, pass.index, pass.round) {
            Some((callee, leaf)) => {
                pass.copied
                    .copy(callee == pass.index, &leaf, pass.nesting == 0);
            }
            None => {
                pass.copied.kept_calls |= calls(operator);
                // A kept call can be inlined by the next round only if it
                // enters one of that round's leaves.
                pass.copied.later |= matches!(operator, Operator::Call { function_index }
                    if pass.next.is_some_and(|next| self.signatures.defined_index(*function_index)
                        .is_some_and(|callee| next.kinds[callee] != LeafKind::None)));
            }
        }
    }

    /// Streams the copy of `callee`, a leaf of `round`, that stands for a call: its
    /// arguments stored into the locals from `base`, its other locals reset, and its body
    /// in a block.
    fn copy_call(
        &self,
        sink: &mut Receiver<'_, 'a>,
        round: usize,
        callee: usize,
        leaf: &LeafBody,
        base: u32,
    ) -> Result<(), Halt> {
        let parameters = u32::try_from(leaf.params.len()).map_err(|_| self.local_overflow())?;
        for parameter in (0..parameters).rev() {
            sink(Operator::LocalSet {
                local_index: base + parameter,
            })?;
        }
        for (offset, ty) in leaf.form.locals.iter().enumerate() {
            if leaf.form.assigned_first.contains(offset) {
                continue;
            }
            sink(default_value(*ty))?;
            sink(Operator::LocalSet {
                local_index: base
                    + parameters
                    + u32::try_from(offset).map_err(|_| self.local_overflow())?,
            })?;
        }
        sink(Operator::Block {
            blockty: leaf.result.map_or(BlockType::Empty, BlockType::Type),
        })?;
        let mut depth = 0_u32;
        self.stream(round, callee, &leaf.form, &mut |operator| {
            sink(relocate_operator(operator, base, &mut depth))
        })
    }
}

/// `operator` as it stands in a copy whose locals start at `base`: its locals are
/// shifted, and its returns branch to the copy's block, `depth` being the blocks opened
/// inside the body so far.
fn relocate_operator<'a>(operator: Operator<'a>, base: u32, depth: &mut u32) -> Operator<'a> {
    match operator {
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
            relative_depth: *depth,
        },
        operator @ (Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. }) => {
            *depth += 1;
            operator
        }
        Operator::End => {
            // The body's final `end` closes the inline block.
            *depth = depth.saturating_sub(1);
            Operator::End
        }
        operator => operator,
    }
}

/// Takes what the first pass read of the declared body into `form`.
fn adopt_read(form: &mut Form, read: Read) {
    form.assigned_first = read.first_use.finish();
    form.memories = read.memories;
    form.globals = read.globals;
    form.length = read.length;
    form.calls = read.calls;
    form.disqualified = read.disqualified;
}

/// Adds one round's copies to `form`: the locals, first writes, accesses and length they
/// bring. Tells whether a later round may copy into the body.
fn absorb_copies(form: &mut Form, copied: Copies) -> bool {
    let later = copied.later;
    // Copies of other functions are call-free; a copy of the body itself
    // brings its own calls along.
    form.calls = copied.kept_calls || (copied.itself && form.calls);
    form.length = form.length - copied.erased + copied.length;
    form.locals.extend(copied.locals);
    form.counts.push(form.locals.len());
    form.assigned_first
        .extend_flags(copied.assigned_first.flags());
    form.memories.union_with(&copied.memories);
    union(&mut form.globals, &copied.globals);
    later
}
