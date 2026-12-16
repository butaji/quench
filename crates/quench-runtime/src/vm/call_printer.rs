//! The callee a failed call names in its TypeError, as V8's `CallPrinter` renders it
//! ("o.a.b is not a function", "(0 , f) is not a function"): the call at the throwing
//! position is found in source on the dynamic error path. Native images freeze the same
//! descriptions before publication, so their error path needs no syntax frontend.

use oxc_ast::ast::{CallExpression, Comment, Expression, NewExpression};
use oxc_parser::{ParseOptions, Parser, config::TokensParserConfig};
use oxc_span::SourceType;

use super::Vm;
use crate::bytecode::{Register, ResidualProgram, WideInstruction};
use crate::heap::Cell;
use crate::value::Value;
use expression_spans::freeze_expressions;
use rendering::find;
use std::collections::BTreeMap;
mod expression_spans;
pub mod function_sites;
mod rendering;
#[cfg(feature = "source")]
pub(crate) use function_sites::unfrozen_call_sites;

/// The message templates (V8 `kCalledNonCallable`, `kNotConstructor`).
const NOT_A_FUNCTION: &str = " is not a function";
const NOT_A_CONSTRUCTOR: &str = " is not a constructor";
const CALL_SOURCE_GOALS: [SourceType; 2] = [SourceType::script(), SourceType::mjs()];

/// The messages the call paths give a non-callable callee before its call site is known.
pub const NOT_CALLABLE_MESSAGE: &str = "value is not callable";
pub const NOT_CONSTRUCTOR_MESSAGE: &str = "value is not a constructor";

/// How a call instruction names its callee.
enum Callee {
    /// The callee is this value.
    Value(Value),
    /// The callee is the receiver's `atom` property, read without running guest code.
    Method {
        receiver: Value,
        atom: crate::bytecode::Atom,
    },
}

impl Vm {
    /// `error` with the callee named when it is the call paths' failure to call or construct
    /// the callee of the call at `pc` (`NOT_CALLABLE_MESSAGE`, `NOT_CONSTRUCTOR_MESSAGE`):
    /// the TypeError V8 throws there. Any other error is returned as it is.
    pub(super) fn name_non_callable_callee(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
        function: usize,
        pc: u32,
        error: super::JsError,
    ) -> super::JsError {
        let construct = if error.has_message(NOT_CALLABLE_MESSAGE) {
            false
        } else if error.has_message(NOT_CONSTRUCTOR_MESSAGE) {
            true
        } else {
            return error;
        };
        match self.non_callable_call_site_message(program, frame, function, pc, construct) {
            Some(message) => self.type_error(program, message),
            None => error,
        }
    }

    /// The message for calling (or, with `construct`, constructing) a non-callable callee at
    /// `pc` of `function`, the instruction `frame` runs: `None` when that instruction is not a
    /// call whose own callee is not callable, so the failure is from inside the call.
    pub(super) fn non_callable_call_site_message(
        &self,
        program: &ResidualProgram,
        frame: usize,
        function: usize,
        pc: u32,
        construct: bool,
    ) -> Option<String> {
        let instruction = program.function(function).instructions().nth(pc as usize)?;
        let callee = self.call_instruction_callee(program, frame, instruction, construct)?;
        let value = match callee {
            Callee::Value(value) => Some(value),
            Callee::Method { receiver, atom } => {
                self.data_property_value_without_getters(receiver, atom)
            }
        };
        // An accessor or proxy hides the callee: the failure may be anywhere, so keep the
        // generic message.
        let value = value?;
        let callable = if construct {
            self.is_constructable(value)
        } else {
            self.is_function(value)
        };
        if callable {
            return None;
        }
        let template = if construct {
            NOT_A_CONSTRUCTOR
        } else {
            NOT_A_FUNCTION
        };
        let rendered = self.rendered_callee(program, function, pc, construct, value);
        Some(rendered + template)
    }

    /// The callee text of the call at `pc` of `function`: the text its source gives, else V8's default for `value`.
    fn rendered_callee(
        &self,
        program: &ResidualProgram,
        function: usize,
        pc: u32,
        construct: bool,
        value: Value,
    ) -> String {
        program
            .source_offset(function as u32, pc)
            .and_then(|offset| {
                let source = program.source.as_ref()?;
                let span = program.functions[function].header().source_span;
                function_sites::call_site_callee(source, span, (offset, construct))
            })
            .unwrap_or_else(|| self.default_call_site(value))
    }

    fn call_instruction_callee(
        &self,
        program: &ResidualProgram,
        frame: usize,
        instruction: WideInstruction,
        construct: bool,
    ) -> Option<Callee> {
        let register = |index: Register| {
            self.frames
                .get(frame)?
                .registers
                .get(index.index())
                .copied()
        };
        if call_kind(instruction)? != construct {
            return None;
        }
        Some(if crate::staged::calls_method_site(instruction.op()) {
            Callee::Method {
                receiver: register(instruction.register_b())?,
                atom: program
                    .method_sites
                    .get(instruction.method_site_index())?
                    .atom,
            }
        } else {
            Callee::Value(register(instruction.register_b())?)
        })
    }

    /// `receiver[atom]` when every object on its prototype chain answers it with a data
    /// property or nothing (undefined); `None` when an accessor or proxy would run code.
    fn data_property_value_without_getters(
        &self,
        receiver: Value,
        atom: crate::bytecode::Atom,
    ) -> Option<Value> {
        let key = crate::vm::PropertyKey::string(atom);
        let mut holder = self.primitive_prototype(receiver).unwrap_or(receiver);
        loop {
            if holder.is_null() || holder.is_undefined() {
                return Some(Value::UNDEFINED);
            }
            if matches!(self.heap.get(holder), Some(Cell::Proxy { .. })) {
                return None;
            }
            if let Some(attributes) = self.property_attributes(holder, key) {
                return (!attributes.accessor)
                    .then(|| self.own_property(holder, atom))
                    .flatten();
            }
            holder = match self.object_data(holder) {
                Some(object) => object.proto(),
                None => return Some(Value::UNDEFINED),
            };
        }
    }

    /// V8's `BuildDefaultCallSite`: the callee's type and, for a primitive, its value.
    fn default_call_site(&self, value: Value) -> String {
        let kind = super::coercion::typeof_text(self.typeof_kind(value));
        if let Some(text) = self.heap.string(value) {
            return format!("{kind} \"{text}\"");
        }
        if value.is_null() {
            return format!("{kind} null");
        }
        if let Some(flag) = value.as_bool() {
            return format!("{kind} {flag}");
        }
        if let Some(number) = value.as_number() {
            return format!("{kind} {}", crate::number_to_string::format(number));
        }
        kind.to_owned()
    }
}

fn call_kind(instruction: WideInstruction) -> Option<bool> {
    // merge: HEAD's named_callee_is_construction is replaced by the derivation's construction and makes_call tests.
    if crate::staged::Operation::<u64, ()>::is_construction(instruction)
        && !crate::staged::meaning_facts::is_super_call_operation(
            crate::staged::Operation::<u64, ()>::of(instruction).as_ref(),
        )
    {
        Some(true)
    } else if crate::staged::makes_call(instruction.op()) {
        Some(false)
    } else {
        None
    }
}

/// Freeze source-derived descriptions without opening or compiling lazy function bodies.
/// A native-only build freezes them as it compiles; a dynamic one on their first read
/// (`frozen_call_sites`) or before writing the program, so a load that raises no error
/// parses its source once.
pub fn freeze_call_sites(program: &ResidualProgram) {
    if let Some(source) = &program.source {
        freeze_source_call_sites(source);
    }
}

/// The call-site descriptions of `source`: frozen ones, or, in a dynamic build, those its
/// text gives now. Native-only execution never reconstructs syntax on a diagnostic path.
fn frozen_call_sites(
    source: &crate::bytecode::ProgramSource,
) -> Option<&[crate::bytecode::CallSiteDescription]> {
    if crate::DYNAMIC_EXECUTION_ENABLED
        && let Some(routes) = crate::compile::source_routes::routes()
    {
        (routes.freeze_call_sites)(source);
    }
    source.call_sites.get().map(|sites| &sites[..])
}

pub fn freeze_source_call_sites(source: &crate::bytecode::ProgramSource) {
    source.call_sites.get_or_init(|| {
        let mut found = CallSites::new();
        for goal in CALL_SOURCE_GOALS.map(|goal| goal.with_typescript(source.typescript)) {
            match parse_call_sites(source.text.as_ref(), goal, found) {
                Ok((next, valid)) => {
                    found = next;
                    if valid {
                        break;
                    }
                }
                Err(previous) => {
                    found = previous;
                    break;
                }
            }
        }
        found.into_values().collect::<Vec<_>>().into()
    });
}

/// The admitted source expression at an exact call position. Native-only execution
/// consumes frozen facts; it never reconstructs syntax on a diagnostic path.
pub(super) fn source_expression(
    program: &ResidualProgram,
    line: u32,
    column: u32,
) -> Option<String> {
    let source = program.source.as_ref()?;
    let offset = source.byte_offset(crate::bytecode::SourcePosition { line, column })?;
    let sites = frozen_call_sites(source)?;
    let index = sites
        .binary_search_by_key(&offset, |site| site.offset)
        .ok()?;
    let span = sites[index].expression?;
    source
        .text
        .get(span.start as usize..span.end as usize)
        .map(str::to_owned)
}

/// The calls V8 positions at an offset, by offset and kind: a call of a name at the name, a
/// non-optional call of a named property at the property name, a construction at `new`, any
/// other call at its argument list's `(`.
type CallSites = BTreeMap<(u32, bool), crate::bytecode::CallSiteDescription>;

fn parse_call_sites(
    source: &str,
    goal: SourceType,
    found: CallSites,
) -> Result<(CallSites, bool), CallSites> {
    // Without the front end no source is parsed: the call sites stay as found.
    if !cfg!(feature = "source") {
        return Err(found);
    }
    // A data script's literal holds no call, and its tree takes several times its text: it
    // is parsed blank, as its compilation parses it (`data_literal`).
    let located = (!goal.is_typescript())
        .then(|| crate::compile::data_literal::locate(source))
        .flatten();
    match located {
        Some(literal) => parse_call_sites_in(
            source,
            &literal.substituted,
            Some(literal.start),
            goal,
            found,
        ),
        None => parse_call_sites_in(source, source, None, goal, found),
    }
}

/// `parse_call_sites` of `source` parsed as `text`, which blanks the data literal at `blank`;
/// a literal that is not a top-level value is parsed as it is.
fn parse_call_sites_in(
    source: &str,
    text: &str,
    blank: Option<u32>,
    goal: SourceType,
    found: CallSites,
) -> Result<(CallSites, bool), CallSites> {
    // The parse arena compiles share: its pages go back when it is handed back, and a
    // diagnostic's parse leaves none of the malloc heap behind.
    let allocator = crate::compile::lazy_bodies::sized_arena(text);
    let options = ParseOptions {
        allow_return_outside_function: true,
        ..ParseOptions::default()
    };
    let parsed = Parser::new(&allocator, text, goal)
        .with_options(options)
        .with_config(TokensParserConfig)
        .parse();
    if blank.is_some_and(|start| {
        !crate::compile::data_literal::is_top_level_value(&parsed.program, start)
    }) {
        drop(parsed);
        return parse_call_sites_in(source, source, None, goal, found);
    }
    if crate::compile::stack::validate_parsed(&parsed).is_err() {
        return Err(found);
    }
    let mut finder = CallFinder {
        source,
        comments: &parsed.program.comments,
        found,
    };
    crate::compile::ast_visit::visit_program(&mut finder, &parsed.program);
    let mut found = finder.found;
    freeze_expressions(source, &parsed.tokens, &mut found);
    Ok((found, parsed.diagnostics.is_empty()))
}

struct CallFinder<'s> {
    source: &'s str,
    comments: &'s [Comment],
    found: CallSites,
}

impl CallFinder<'_> {
    fn call_position(&self, call: &CallExpression<'_>) -> u32 {
        crate::compile::source_syntax::call_offset(call, self.source, self.comments)
    }

    fn observe(&mut self, offset: u32, construct: bool, callee: &Expression<'_>) {
        self.found.entry((offset, construct)).or_insert_with(|| {
            crate::bytecode::CallSiteDescription {
                offset,
                construct,
                callee: find(callee, true),
                expression: None,
            }
        });
    }
}

impl<'a> crate::compile::ast_visit::AstVisitor<'a> for CallFinder<'_> {
    fn interests(&self) -> crate::compile::ast_visit::AstInterests {
        crate::compile::ast_visit::AstInterests::visit(&[
            crate::compile::ast_visit::AstKind::CallExpression,
            crate::compile::ast_visit::AstKind::NewExpression,
        ])
    }

    fn visit_call_expression(
        &mut self,
        call: &CallExpression<'a>,
    ) -> crate::compile::ast_visit::WalkControl {
        let offset = self.call_position(call);
        self.observe(offset, false, &call.callee);
        crate::compile::ast_visit::WalkControl::Continue
    }

    fn visit_new_expression(
        &mut self,
        new: &NewExpression<'a>,
    ) -> crate::compile::ast_visit::WalkControl {
        self.observe(new.span.start, true, &new.callee);
        crate::compile::ast_visit::WalkControl::Continue
    }
}
#[cfg(test)]
mod tests;
