//! Which hooks a node's hook step runs, in what order, and the node that receives each.
use super::*;

/// The hooks a hook step runs and the context they receive.
pub(super) fn hooks(state: &State, id: NodeId, step: Step) -> (Vec<RootId>, NodeId) {
    let node = &state.tree[id];
    match step {
        Step::ParentBefore(_) => match node.parent {
            Some(parent) if !state.tree[parent].ran_before => {
                (state.tree[parent].hooks.before.clone(), parent)
            }
            _ => (Vec::new(), id),
        },
        Step::OwnBefore(_) if !node.ran_before => (node.hooks.before.clone(), id),
        Step::BeforeEach(_) if !node.skipped() => {
            let outermost_first = ancestors_of(state, id).collect::<Vec<_>>();
            let hooks = collect_hooks(
                state,
                outermost_first.into_iter().rev(),
                HookKind::BeforeEach,
            );
            (hooks, id)
        }
        Step::AfterEach(_) if !node.skipped() => (
            collect_hooks(state, ancestors_of(state, id), HookKind::AfterEach),
            id,
        ),
        Step::After(_) => (node.hooks.after.clone(), id),
        Step::Pending
        | Step::Build
        | Step::AwaitBefore
        | Step::OwnBefore(..)
        | Step::BeforeEach(..)
        | Step::Body
        | Step::Children
        | Step::AfterEach(..)
        | Step::Finishing
        | Step::Finished { .. } => (Vec::new(), id),
    }
}

/// The ancestors of `id`, nearest first.
fn ancestors_of(state: &State, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(state.tree[id].parent, move |parent| {
        state.tree[*parent].parent
    })
}

/// The `kind` hooks of the given ancestors, in the order the ancestors are given.
fn collect_hooks(
    state: &State,
    ancestors: impl Iterator<Item = NodeId>,
    kind: HookKind,
) -> Vec<RootId> {
    ancestors
        .flat_map(|ancestor| state.tree[ancestor].hooks.list(kind).to_vec())
        .collect()
}

pub(super) fn index(step: Step) -> Option<usize> {
    match step {
        Step::ParentBefore(index)
        | Step::OwnBefore(index)
        | Step::BeforeEach(index)
        | Step::AfterEach(index)
        | Step::After(index) => Some(index),
        Step::Pending
        | Step::Build
        | Step::AwaitBefore
        | Step::Body
        | Step::Children
        | Step::Finishing
        | Step::Finished { .. } => None,
    }
}

pub(super) fn with_index(step: Step, index: usize) -> Step {
    match step {
        Step::ParentBefore(_) => Step::ParentBefore(index),
        Step::OwnBefore(_) => Step::OwnBefore(index),
        Step::BeforeEach(_) => Step::BeforeEach(index),
        Step::AfterEach(_) => Step::AfterEach(index),
        Step::After(_) => Step::After(index),
        step => step,
    }
}
