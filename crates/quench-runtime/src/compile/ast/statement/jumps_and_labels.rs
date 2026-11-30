//! Statement compilation: jumps and labels.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(super) fn break_statement(&mut self, item: &BreakStatement<'_>) {
        let index = if let Some(label) = &item.label {
            let label = self.owner.atom(label.name.as_str());
            self.controls
                .iter()
                .rposition(|control| control.label == Some(label))
        } else {
            self.controls.iter().rposition(|control| {
                matches!(control.kind, ControlKind::Loop | ControlKind::Switch)
            })
        };
        let Some(index) = index else {
            self.owner.reject(
                item.span,
                if item.label.is_some() {
                    "break label is not in scope"
                } else {
                    "break outside loop or switch"
                },
            );
            return;
        };
        let context_index = self.abrupt_context_index(index);
        if context_index.is_none() {
            self.close_iterators_leaving(index, 0);
            let target_depth = self.controls[index].with_depth;
            self.emit_with_exits_to(target_depth);
        }
        self.record_finalizer_abrupt_completion();
        let edge = self.emit(Op::Jump, 0, 0, 0, 0);
        if let Some(context_index) = context_index {
            let destination = Rc::new(std::cell::Cell::new(None));
            self.controls[index]
                .break_destinations
                .push(destination.clone());
            let context = &mut self.finally_contexts[context_index];
            context.abrupt_edges.push(FinallyAbrupt {
                edge,
                control: index,
                destination,
                continue_edge: false,
            });
        } else {
            self.controls[index].breaks.push(edge);
        }
    }

    pub(super) fn continue_statement(&mut self, item: &ContinueStatement<'_>) {
        let index = if let Some(label) = &item.label {
            let label = self.owner.atom(label.name.as_str());
            self.controls.iter().rposition(|control| {
                control.kind == ControlKind::Loop && control.label == Some(label)
            })
        } else {
            self.controls
                .iter()
                .rposition(|control| control.kind == ControlKind::Loop)
        };
        let Some(index) = index else {
            self.owner.reject(
                item.span,
                if item.label.is_some() {
                    "continue label does not target a loop"
                } else {
                    "continue outside loop"
                },
            );
            return;
        };
        let context_index = self.abrupt_context_index(index);
        if context_index.is_none() {
            self.close_iterators_leaving(index, 0);
            let target_depth = self.controls[index].with_depth;
            self.emit_with_exits_to(target_depth);
        }
        self.record_finalizer_abrupt_completion();
        let edge = self.emit(Op::Jump, 0, 0, 0, 0);
        if let Some(context_index) = context_index {
            let destination = Rc::new(std::cell::Cell::new(None));
            self.controls[index]
                .continue_destinations
                .push(destination.clone());
            let context = &mut self.finally_contexts[context_index];
            context.abrupt_edges.push(FinallyAbrupt {
                edge,
                control: index,
                destination,
                continue_edge: true,
            });
        } else {
            self.controls[index].continues.push(edge);
        }
    }

    pub(super) fn labeled_statement(&mut self, item: &LabeledStatement<'_>) {
        let label = self.owner.atom(item.label.name.as_str());
        match &item.body {
            Statement::WhileStatement(body) => {
                self.looping(|this| this.while_statement_labeled(body, Some(label)));
                return;
            }
            Statement::DoWhileStatement(body) => {
                self.looping(|this| this.do_while_statement_labeled(body, Some(label)));
                return;
            }
            Statement::ForStatement(body) => {
                self.looping(|this| this.for_statement_labeled(body, Some(label)));
                return;
            }
            Statement::ForInStatement(body) => {
                self.looping(|this| this.for_in_statement_labeled(body, Some(label)));
                return;
            }
            Statement::ForOfStatement(body) => {
                self.looping(|this| this.for_of_statement_labeled(body, Some(label)));
                return;
            }
            _ => {}
        }
        self.push_control(ControlKind::Label, Some(label));
        self.statement(&item.body);
        let control = self.controls.pop().unwrap();
        let end = self.code.len() as u32;
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, None);
    }

    pub(in crate::compile::ast) fn push_control(&mut self, kind: ControlKind, label: Option<Atom>) {
        self.controls.push(ControlTarget {
            kind,
            label,
            with_depth: self.with_depth,
            breaks: vec![],
            continues: vec![],
            break_destinations: vec![],
            continue_destinations: vec![],
        });
    }

    pub(in crate::compile::ast) fn resolve_control_destinations(
        &self,
        control: &ControlTarget,
        break_target: u32,
        continue_target: Option<u32>,
    ) {
        for destination in &control.break_destinations {
            destination.set(Some(break_target));
        }
        if let Some(target) = continue_target {
            for destination in &control.continue_destinations {
                destination.set(Some(target));
            }
        }
    }

    pub(in crate::compile::ast) fn patch_edges(&mut self, edges: &[usize], target: u32) {
        for edge in edges {
            self.patch_to(*edge, target);
        }
    }

    pub(in crate::compile::ast) fn patch_to(&mut self, edge: usize, target: u32) {
        self.patch_instruction(edge, target);
    }
}
