//! The guarded copies of the versioned loops (`loop_version`). A loop's span is emitted twice: its checked copy is the
//! ordinary lowering, and its fast copy lowers the covered accesses with no bounds test. Outside entries go to the
//! loop's guard (`loop_guard`), which picks one copy once; a fast copy's back edge stays in it, and both copies' exits
//! go to the same blocks, where the variables they define merge through SSA.
use super::emit::Emitter;
use super::loop_step::Steps;
use super::loop_version::Version;
use quench_layers::engine::closed_code::frontend::FunctionBuilder;
use quench_layers::engine::closed_code::ir;

/// A versioned loop as the emitter holds it: its version, its guard block, the fast copy's block of each pc of its
/// span (`pc - head`, where the checked copy has a block), and its stepped addresses (`loop_step::emit_steps`).
pub(super) struct Copy {
    pub(super) version: Version,
    pub(super) guard: ir::Block,
    pub(super) fast: Vec<Option<ir::Block>>,
    pub(super) steps: Option<Steps>,
}

impl Copy {
    /// Whether `pc` lies in the loop's span.
    fn contains(&self, pc: usize) -> bool {
        (self.version.head..=self.version.latch).contains(&pc)
    }

    /// The fast copy's block the edge to `pc` of the span enters. A back edge to the head enters past the head's captured
    /// loads (`entry`): the guard ran them once, and the fast copy reads their values.
    fn fast_at(&self, pc: usize) -> Option<ir::Block> {
        if pc == self.version.head {
            self.entry()
        } else {
            self.fast[pc - self.version.head]
        }
    }

    /// The fast copy's first block past the head's captured loads, where the guard branches to it.
    pub(super) fn entry(&self) -> Option<ir::Block> {
        self.fast[self.version.counter.test - self.version.head]
    }
}

/// The copies of the versions. A version whose head's loads (before its test) hold a block is dropped: the guard runs those
/// loads in order and falls through to the test, so none may be an entry of its own.
pub(super) fn build(
    b: &mut FunctionBuilder<'_>,
    blocks: &[Option<ir::Block>],
    versions: Vec<Version>,
) -> Vec<Copy> {
    versions
        .into_iter()
        .filter(|version| (version.head + 1..=version.counter.test).all(|pc| blocks[pc].is_none()))
        .map(|version| {
            let test = version.counter.test;
            let fast = (version.head..=version.latch)
                .map(|pc| {
                    (pc == test || (pc > test && blocks[pc].is_some())).then(|| b.create_block())
                })
                .collect();
            Copy {
                guard: b.create_block(),
                fast,
                version,
                steps: None,
            }
        })
        .collect()
}

impl Emitter<'_, '_> {
    /// The block an edge from `from` (`None` at the function's entry) to `to` enters: the fast copy's where both are in
    /// the span of the copy being emitted, the guard of a loop's head entered from outside it, else `to`'s own block
    /// (`None` where `to` is not a leader: the code goes on inline).
    pub(super) fn edge_block(&self, from: Option<usize>, to: usize) -> Option<ir::Block> {
        if let (Some(active), Some(from)) = (self.active, from) {
            let copy = &self.copies[active];
            if copy.contains(from) && copy.contains(to) {
                return copy.fast_at(to);
            }
        }
        let entered = self.copies.iter().find(|copy| copy.version.head == to);
        if let Some(copy) = entered.filter(|copy| !from.is_some_and(|from| copy.contains(from))) {
            return Some(copy.guard);
        }
        self.blocks.get(to).copied().flatten()
    }

    /// Whether `pc` is the head of a versioned loop, which no fused branch may skip its guard into.
    pub(super) fn is_copy_head(&self, pc: usize) -> bool {
        self.copies.iter().any(|copy| copy.version.head == pc)
    }

    /// Whether the access at `pc` is one a fast copy covers: its guard proves its key in bounds.
    pub(super) fn guarded(&self, pc: usize) -> bool {
        self.active.is_some_and(|active| {
            self.copies[active]
                .version
                .covered
                .binary_search(&pc)
                .is_ok()
        })
    }

    /// Emits the guard of the copy `copy`, then the fast copy of its span. The guard's head loads and stepped addresses
    /// come first, since the fast copy reads them as values of the block it is entered from; its branch closes the block.
    pub(super) fn emit_copy(&mut self, copy: usize) -> Result<(), String> {
        let (head, latch) = (
            self.copies[copy].version.head,
            self.copies[copy].version.latch,
        );
        self.b.switch_to_block(self.copies[copy].guard);
        self.emit_guard_loads(copy)?;
        self.emit_steps(copy)?;
        self.emit_guard(copy)?;
        self.active = Some(copy);
        self.skipped = None;
        let test = self.copies[copy].version.counter.test;
        for pc in head..=latch {
            if !self.kinds.states.reached(pc)
                || self.skipped == Some(pc)
                || (head..test).contains(&pc)
            {
                continue;
            }
            if let Some(block) = self.copies[copy].fast[pc - head] {
                self.enter_block(block, pc);
            }
            if self.copies[copy].version.counter.reload
                && super::loop_forms::successors(pc, self.code[pc]).contains(&head)
            {
                self.emit_guard_loads(copy)?;
            }
            self.instruction(pc)?;
        }
        self.active = None;
        self.vars.steps.clear();
        Ok(())
    }
}
