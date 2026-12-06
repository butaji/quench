//! An arrow function whose block body the parser released, compiled from its source parsed
//! again alone (`lazy_bodies`), in the wrapper that gives it the `this`, `super` and
//! `new.target` it had (`replay::arrow_wrapper`): the skim leaves a body that names any of
//! them to the whole parse, so what the arrow reads of them is what its wrapper gives it.
use super::{is_stand_in, text_alone};
use crate::compile::{Compiler, LAZY_FUNCTION_BODY_NOT_ALONE, SourceOffset, replay};
use oxc_allocator::Allocator;
use oxc_ast::ast::{ArrowFunctionBody, ArrowFunctionExpression};

/// Whether the block body of `arrow` is a released body's stand-in.
pub(in crate::compile) fn is_released_arrow(arrow: &ArrowFunctionExpression<'_>) -> bool {
    matches!(&arrow.body, ArrowFunctionBody::FunctionBody(body) if is_stand_in(body))
}

impl Compiler<'_> {
    /// `arrow`, whose body was released (`is_released_arrow`), compiled from its source parsed
    /// again. A body that fails an early check alone fails the compilation, which then
    /// compiles the program eagerly; until then its stand-in compiles in its place.
    pub(in crate::compile) fn compile_released_arrow(
        &mut self,
        arrow: &ArrowFunctionExpression<'_>,
        context: &replay::ArrowContext,
    ) -> u32 {
        if let Some(id) = self.skip_replayed_child() {
            return id;
        }
        if let Some(captures) = self.nested_arrow_stub_captures(arrow, context) {
            let id = self.compile_first_call_arrow_stub(arrow, context);
            self.note_nested_stub(id, captures);
            return id;
        }
        if let ArrowFunctionBody::FunctionBody(body) = &arrow.body {
            self.lazy.lazy_compiled.push(SourceOffset(body.span.start));
        }
        let snippet = &self.text[arrow.span.start as usize..arrow.span.end as usize];
        let wrapper = replay::arrow_wrapper(context.inherited_strict || self.script.module_goal);
        let (text, offset) = text_alone(
            (self.leading_doc(arrow.span.start), snippet),
            wrapper,
            false,
            self.source_type,
        );
        let mut allocator = self
            .lazy
            .lazy_arenas
            .pop()
            .unwrap_or_else(|| super::arena(&text));
        let id = self.compile_reparsed_arrow(arrow, context, &text, offset, &allocator);
        super::release_after(&mut allocator);
        self.lazy.lazy_arenas.push(allocator);
        id
    }

    /// `arrow` compiled from its source `text` (at `offset`) parsed again alone into `allocator`;
    /// where that parse does not reproduce `arrow`, `arrow` itself compiles, and the failure is
    /// rejected.
    fn compile_reparsed_arrow(
        &mut self,
        arrow: &ArrowFunctionExpression<'_>,
        context: &replay::ArrowContext,
        text: &str,
        offset: u32,
        allocator: &Allocator,
    ) -> u32 {
        let (reparsed, names) = self.reparse_released(
            allocator,
            text,
            offset,
            arrow.span.start.wrapping_sub(offset),
        );
        let again = reparsed
            .as_ref()
            .ok()
            .and_then(|reparsed| reparsed.arrow())
            .filter(|again| again.span == arrow.span);
        match again {
            Some(again) => {
                self.with_type_names(names, |this| this.compile_arrow_function(again, context))
            }
            None => {
                self.reject(arrow.span, LAZY_FUNCTION_BODY_NOT_ALONE);
                self.compile_arrow_function(arrow, context)
            }
        }
    }
}
