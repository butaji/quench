//! The bindings a closure created at a position of a function can capture, derived once
//! per lexical state, per local count and per lexical scope.
use super::super::capture_scope::{
    BaseBindings, CaptureBase, CaptureLayer, CaptureScope, ScopeChain,
};
use super::{FunctionCompiler, LexicalBinding, LexicalBindingKind};
use crate::bytecode::Atom;
use std::rc::Rc;

/// The state a capture scope is derived from. Locals and lexical pushes only grow, so equal
/// states name the same locals and lexical stack.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CaptureScopeState {
    local_count: usize,
    lexical_depth: usize,
    lexical_pushes: usize,
    parameter_context: bool,
    folds: usize,
}

/// The facts capture scopes and lexical slot sets are derived from, kept between positions.
#[derive(Default)]
pub(super) struct CaptureMemos {
    /// The capture scope of one lexical state: closures created in the same state (hoisted
    /// declarations, sibling callbacks) share it.
    scope: Option<(CaptureScopeState, Rc<CaptureScope>)>,
    /// The capture base as of a local count and parameter context (`capture_base`).
    base: Option<((usize, bool), Rc<BaseBindings>)>,
    /// Lexical targets a cached layer or slot set found without a local slot; one gaining a
    /// slot advances `unslotted_epoch`, retiring every cached layer and slot set.
    pub(super) unslotted_targets: crate::bitset::BitSet,
    pub(super) unslotted_epoch: u32,
}

impl CaptureMemos {
    /// `hidden_local` gave `atom` a slot.
    pub(super) fn slot_given(&mut self, atom: Atom) {
        if self.unslotted_targets.contains(atom as usize) {
            self.unslotted_targets.remove(atom as usize);
            self.unslotted_epoch += 1;
        }
    }
}

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile) fn capture_scopes(&mut self) -> ScopeChain {
        let state = self.capture_scope_state();
        let scope = match &self.capture_memo.scope {
            Some((memo_state, scope)) if *memo_state == state => Rc::clone(scope),
            _ => {
                let scope = Rc::new(self.current_capture_scope());
                self.capture_memo.scope = Some((state, Rc::clone(&scope)));
                scope
            }
        };
        let mut scopes = vec![scope];
        // Eval can introduce vars that shadow inherited bindings. Current lexical
        // bindings cannot be replaced by those declarations and remain capturable.
        if !self.modes.dynamic_eval {
            scopes.extend(self.scopes.levels().iter().cloned());
        } else {
            // Source eval cannot introduce compiler bindings. Keep their scope
            // depths while dropping source-name projections and capture markers.
            scopes.extend(self.scopes.levels().iter().map(|scope| {
                Rc::new(
                    scope
                        .iter()
                        .filter_map(|(atom, slot)| {
                            let name = &self.owner.atoms[atom as usize];
                            (self.is_compiler_binding(atom)
                                && !LexicalBindingKind::ALL.into_iter().any(|kind| {
                                    kind != LexicalBindingKind::PrivateName
                                        && name.starts_with(kind.capture_prefix())
                                })
                                && !name.starts_with(super::CATCH_CAPTURE_PREFIX))
                            .then_some((atom, slot))
                        })
                        .collect(),
                )
            }));
        }
        ScopeChain::new(scopes)
    }

    /// What the capture scope at this position derives from.
    fn capture_scope_state(&self) -> CaptureScopeState {
        CaptureScopeState {
            local_count: self.regs.local_slots.len(),
            lexical_depth: self.lexical.scopes.len(),
            lexical_pushes: self.lexical.pushes,
            parameter_context: self.parameters.context,
            folds: self.capture_folds.len(),
        }
    }

    /// The current function's bindings any closure created inside it sees before lexical
    /// scopes apply: its declared names and compiler bindings with local slots. Locals are
    /// only appended (`hidden_local`), so a later base is an earlier one plus the locals added
    /// since, under the same parameter context.
    fn capture_base(&mut self) -> CaptureBase {
        let (count, parameter_context) = (self.locals.len(), self.parameters.context);
        let arguments = self
            .parameters
            .arguments_slot
            .filter(|_| parameter_context)
            .map(|slot| (self.owner.atom("arguments"), slot));
        let (bindings, first_new): (Rc<BaseBindings>, _) = match self.capture_memo.base.take() {
            Some(((memo_count, context), bindings))
                if context == parameter_context && memo_count <= count =>
            {
                (bindings, memo_count)
            }
            _ => (Rc::default(), 0),
        };
        if !self.bind_new_base_locals(first_new, count, arguments, &bindings) {
            // A name rebound to another slot: earlier positions keep what they saw; start over.
            self.capture_memo.base = None;
            return self.capture_base();
        }
        self.capture_memo.base = Some(((count, parameter_context), Rc::clone(&bindings)));
        CaptureBase {
            bindings,
            visible: count as u32,
            arguments,
        }
    }

    /// Binds the locals `first_new..count` into the base; false when a name was rebound to
    /// another slot.
    fn bind_new_base_locals(
        &mut self,
        first_new: usize,
        count: usize,
        arguments: Option<(Atom, u16)>,
        bindings: &BaseBindings,
    ) -> bool {
        for index in first_new..count {
            let atom = self.locals[index];
            let Some(&slot) = self.regs.local_slots.get(&atom) else {
                continue;
            };
            let declared = !self.modes.dynamic_eval && self.function_scope.contains(atom as usize);
            let visible = !self.parameters.context
                || usize::from(slot) < self.parameters.local_count
                || Some(slot) == self.parameters.arguments_slot;
            // The parameter context's `arguments` binding is its own, whatever local shares
            // the name.
            let shadowed = arguments.is_some_and(|(name, _)| name == atom);
            if (declared || self.is_compiler_binding(atom))
                && visible
                && !shadowed
                && !bindings.bind(atom, index as u32, slot)
            {
                return false;
            }
        }
        true
    }

    /// The current function's bindings visible to a closure created at this position: the
    /// base under each lexical scope's layer, built once per scope (`capture_layer`).
    fn current_capture_scope(&mut self) -> CaptureScope {
        let mut scope = CaptureScope::new(self.capture_base());
        scope.folds = Rc::clone(&self.capture_folds);
        for index in 0..self.lexical.scopes.len() {
            let layer = match &self.lexical.scopes[index].capture_layer {
                Some((epoch, layer)) if *epoch == self.capture_memo.unslotted_epoch => {
                    Rc::clone(layer)
                }
                _ => self.capture_layer(index, &scope),
            };
            scope.push_layer(layer);
        }
        scope
    }

    /// Hides in `layer` every capture marker that `source` has, so the markers outside shadow nothing.
    fn hide_source_markers(&self, layer: &mut CaptureLayer, source: Atom) {
        for marker in LexicalBindingKind::ALL
            .map(Some)
            .into_iter()
            .chain([None])
            .filter_map(|kind| {
                self.owner
                    .names
                    .capture_markers
                    .get(&(kind, source))
                    .copied()
            })
        {
            layer.insert(marker, None);
        }
    }

    /// The bindings lexical scope `index` puts over `outer`, the scopes around it: each
    /// source at its target's slot with its kind's capture marker, hiding the markers of the
    /// same source outside. Cached unless a private name's identity reads `outer`.
    fn capture_layer(&mut self, index: usize, outer: &CaptureScope) -> Rc<CaptureLayer> {
        let mut layer = CaptureLayer::default();
        let private = self.hide_stale_private_names(index, outer, &mut layer);
        let catch_parameter = self.lexical.scopes[index].catch_parameter;
        for at in self.lexical.scopes[index].bindings.clone() {
            let &LexicalBinding {
                source,
                target,
                kind,
                ..
            } = self.lexical_binding(at);
            let Some(slot) = self.regs.local_slots.get(&target).copied() else {
                self.capture_memo
                    .unslotted_targets
                    .insert_growing(target as usize);
                continue;
            };
            layer.insert(source, Some(slot));
            // Markers exist only as `capture_marker` made them, which records each.
            self.hide_source_markers(&mut layer, source);
            layer.insert(self.owner.capture_marker(Some(kind), source), Some(slot));
            if catch_parameter {
                layer.insert(self.owner.capture_marker(None, source), Some(slot));
            }
        }
        let layer = Rc::new(layer);
        if !private {
            self.lexical.scopes[index].capture_layer =
                Some((self.capture_memo.unslotted_epoch, Rc::clone(&layer)));
        }
        layer
    }

    /// Hides every binding visible over `outer` whose private identity is that of a private
    /// name lexical scope `index` declares: an inner class's private name replaces an outer
    /// one's. One pass over `outer` against the scope's sorted labels; returns whether the
    /// scope declares a private name.
    fn hide_stale_private_names(
        &self,
        index: usize,
        outer: &CaptureScope,
        layer: &mut CaptureLayer,
    ) -> bool {
        let bindings = self.scope_bindings(index);
        let atoms = &self.owner.atoms;
        let mut labels = bindings
            .iter()
            .filter(|binding| binding.kind == LexicalBindingKind::PrivateName)
            .filter_map(|binding| {
                crate::bytecode::private_identity_label(&atoms[binding.source as usize])
            })
            .collect::<Vec<_>>();
        if labels.is_empty() {
            return bindings
                .iter()
                .any(|binding| binding.kind == LexicalBindingKind::PrivateName);
        }
        labels.sort_unstable();
        for atom in outer.keys() {
            let text: &str = atoms[atom as usize].as_ref();
            let identity = text
                .strip_prefix(LexicalBindingKind::PrivateName.capture_prefix())
                .unwrap_or(text);
            if crate::bytecode::private_identity_label(identity)
                .is_some_and(|label| labels.binary_search(&label).is_ok())
            {
                layer.insert(atom, None);
            }
        }
        true
    }
}
