//! Moving every position of a program's declarations by a delta: a body parsed alone takes the program's.

use super::*;

impl DeclaredTypes {
    /// Moves every position of these declarations by `delta`: a body parsed alone, whose positions
    /// are its text's, takes the program's (`ShiftSpans`). The saved names have none.
    pub(crate) fn shift(&mut self, delta: u32) {
        self.shift_declarations(delta);
        self.shift_members(delta);
    }

    /// Shifts the positions of the declared types, signatures, fields and layouts.
    fn shift_declarations(&mut self, delta: u32) {
        let at = |position: &mut u32| *position = position.wrapping_add(delta);
        for entry in &mut self.declared {
            at(&mut entry.start);
            at(&mut entry.end);
        }
        for signature in &mut self.signatures {
            at(&mut signature.start);
        }
        for field in &mut self.fields {
            at(&mut field.class_start);
        }
        for layout in &mut self.layouts {
            at(&mut layout.class_start);
        }
    }

    /// Shifts the function ids and positions of the locals, members, parameters and docs.
    fn shift_members(&mut self, delta: u32) {
        let at = |position: &mut u32| *position = position.wrapping_add(delta);
        let at_function = |function: &mut u32| {
            if *function != TOP_LEVEL {
                *function = function.wrapping_add(delta)
            }
        };
        for local in &mut self.locals {
            at_function(&mut local.function);
        }
        for member in &mut self.members {
            at(&mut member.function);
        }
        for entry in &mut self.parameter_classes {
            at(&mut entry.function);
            at(&mut entry.class);
        }
        for entry in &mut self.parameters {
            at(&mut entry.function);
        }
        for doc in &mut self.docs {
            at(&mut doc.function);
            at(&mut doc.start);
            at(&mut doc.end);
        }
        for member in &mut self.local_members {
            at_function(&mut member.function);
        }
    }
}

impl DeclaredTypes {
    /// Leaves out the head of the function a body parsed alone belongs to, keyed before
    /// `body_start`: its signature and its parameters' shapes and members, which the program's own
    /// parse already declares. The body's declarations, and the locals keyed by the function, stay.
    pub(crate) fn drop_head(&mut self, body_start: u32) {
        let in_body = |key: u32| key >= body_start;
        self.signatures.retain(|signature| in_body(signature.start));
        self.parameters.retain(|parameter| in_body(parameter.function));
        self.parameter_classes.retain(|entry| in_body(entry.function));
        self.members.retain(|member| in_body(member.function));
    }
}
