//! What the rounds read of a body and copy into it: the first pass's facts, and the copies one
//! round adds to a form.

use super::*;

/// What the first pass over a body finds in it as declared.
pub(super) struct Read {
    pub(super) length: usize,
    pub(super) calls: bool,
    pub(super) disqualified: bool,
    pub(super) first_use: FirstUse,
    pub(super) memories: Vec<bool>,
    pub(super) globals: Vec<u32>,
}

impl Default for Read {
    fn default() -> Self {
        Self {
            length: 0,
            calls: false,
            disqualified: false,
            first_use: FirstUse::new(0, 0),
            memories: Vec::new(),
            globals: Vec::new(),
        }
    }
}

impl Read {
    pub(super) fn observe(&mut self, bindings: &Bindings<'_>, operator: &Operator<'_>) {
        self.length += 1;
        self.calls |= calls(operator);
        self.disqualified |= disqualifies(operator);
        self.first_use.observe(operator);
        if let Some(memory) =
            super::super::memory::direct_access_memory(bindings.memories, operator)
        {
            self.memories[memory] = true;
        }
        if let Operator::GlobalGet { global_index } | Operator::GlobalSet { global_index } =
            operator
            && (*global_index as usize) < bindings.globals
            && let Err(position) = self.globals.binary_search(global_index)
        {
            self.globals.insert(position, *global_index);
        }
    }
}

/// What one round's pass over a body copies.
#[derive(Default)]
pub(super) struct Copies {
    /// The round copied a leaf, the body itself among them.
    pub(super) any: bool,
    pub(super) itself: bool,
    /// Operators, locals (with their first writes) and accesses the copies add.
    pub(super) length: usize,
    pub(super) locals: Vec<ValType>,
    pub(super) assigned_first: Vec<bool>,
    pub(super) memories: Vec<bool>,
    pub(super) globals: Vec<u32>,
    /// A call the round keeps, and whether a later round may copy into the body.
    pub(super) kept_calls: bool,
    pub(super) later: bool,
}

impl Copies {
    /// A copy of `leaf` at a call site, at function-body nesting when `top`: the copy's
    /// parameter stores and resets are the first uses of its locals, and a local the leaf
    /// assigns first is first used inside the copy's block.
    pub(super) fn copy(&mut self, itself: bool, leaf: &Leaf, top: bool) {
        self.any = true;
        self.itself |= itself;
        // Only a body's own copy brings calls along: a leaf copied elsewhere is call-free.
        self.later |= itself;
        self.length += leaf.copy_length() - 1;
        self.locals
            .extend(leaf.params.iter().chain(&leaf.form.locals).copied());
        self.assigned_first
            .extend(std::iter::repeat_n(top, leaf.params.len()));
        self.assigned_first.extend(
            leaf.form
                .assigned_first
                .iter()
                .map(|assigned| !assigned && top),
        );
        if self.memories.len() < leaf.form.memories.len() {
            self.memories.resize(leaf.form.memories.len(), false);
        }
        for (memory, accessed) in leaf.form.memories.iter().enumerate() {
            self.memories[memory] |= *accessed;
        }
        union(&mut self.globals, &leaf.form.globals);
    }
}
