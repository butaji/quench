//! Whether a program can receive source first known at execution. This is the
//! one decision for every producer (Node AOT, the test262 emitter): a program
//! that can reach dynamic source needs the interpreter and JIT linked beside its
//! native code, and one that cannot is linked execution-only.

mod hazards;

use super::{NativeSourceKey, constructors};
use crate::Engine;
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstMask, AstVisitor, WalkControl};
use oxc_ast::ast::{
    AssignmentExpression, BindingIdentifier, BindingPattern, Expression, Program,
    SimpleAssignmentTarget, UpdateExpression, VariableDeclarator,
};
use oxc_semantic::{Scoping, SymbolId};
use oxc_syntax::operator::AssignmentOperator;
use std::collections::{HashMap, HashSet};

const EVAL: &str = "eval";

/// Source obligations of one program: literal constructor sources to precompile,
/// and the offsets of every site that may receive other source at execution.
///
/// A program requires dynamic source when `eval`, `function` or `reflective` is
/// nonempty; `computed` records index-like reads for diagnostics alone. Sites:
/// - `eval`: an unshadowed global `eval` identifier in any position (direct or
///   indirect call, alias, `typeof`), a member named `eval` on any object
///   (`globalThis.eval`, `globalThis["eval"]`), or a destructured `eval` key.
/// - `function`: a call or `new` whose callee may be a Function-family
///   constructor (`Function` and the async/generator constructors reached
///   through a function's `constructor`) and whose arguments are not all string
///   literals, found by constructor flow through bindings, arrays and `for-of`.
/// - `reflective`: any other way to reach those values without a name the flow
///   follows: an unshadowed global `Function` or `Reflect` identifier (so
///   `Reflect.construct/apply` of them), except as the right operand of
///   `instanceof`; any member or destructured key named `constructor` or
///   `Function`; any object-literal computed key whose name is not a literal; and
///   a computed member read only where it is called (`o[k]()`), since a read
///   alone (`a[c]`) is an index, not a name the program proves dynamic. A key
///   that only ever holds numbers (`NumericBindings`) is an index even where
///   the read is called.
///
/// Forms outside this list (for example `Object.getOwnPropertyDescriptor` with
/// a computed name) are not detected: an image linked execution-only keeps the
/// runtime rejection of dynamic source for them.
#[derive(Debug, Default)]
pub struct SourceDemands {
    pub keys: Vec<NativeSourceKey>,
    pub eval: Vec<u32>,
    pub function: Vec<u32>,
    pub reflective: Vec<u32>,
    /// Computed member reads whose key is no literal (`a[c]`): an index, not a name the
    /// program proves dynamic. They become a hazard only where the read is called.
    pub computed: Vec<u32>,
}

impl SourceDemands {
    pub fn requires_dynamic_source(&self) -> bool {
        !(self.eval.is_empty() && self.function.is_empty() && self.reflective.is_empty())
    }
}

/// Bindings that only ever hold numbers, so a member read keyed by one names an index, never
/// `constructor`, `eval` or a method. A binding qualifies when it has exactly one declaration, a
/// variable declarator initialized with a numeric literal, and every write to it keeps a number:
/// `++`/`--`, an arithmetic or bitwise compound assignment other than `+=`, or `=`/`+=` of a
/// numeric literal. A program with `with` proves nothing (a name may resolve to an object's member).
struct NumericBindings<'s> {
    scoping: &'s Scoping,
    declarations: HashMap<SymbolId, usize>,
    numeric_init: HashSet<SymbolId>,
    numeric_writes: HashMap<SymbolId, usize>,
}

fn numeric_literal(expression: &Expression<'_>) -> bool {
    matches!(
        expression.get_inner_expression(),
        Expression::NumericLiteral(_)
    )
}

impl NumericBindings<'_> {
    fn symbols(program: &Program<'_>, scoping: &Scoping) -> HashSet<SymbolId> {
        let mut bindings = NumericBindings {
            scoping,
            declarations: HashMap::new(),
            numeric_init: HashSet::new(),
            numeric_writes: HashMap::new(),
        };
        if ast_visit::visit_program(&mut bindings, program) {
            return HashSet::new();
        }
        bindings
            .numeric_init
            .iter()
            .copied()
            .filter(|symbol| {
                bindings.declarations.get(symbol) == Some(&1)
                    && scoping
                        .get_resolved_references(*symbol)
                        .filter(|reference| reference.is_write())
                        .count()
                        == bindings.numeric_writes.get(symbol).copied().unwrap_or(0)
            })
            .collect()
    }

    fn numeric_write(&mut self, target: &SimpleAssignmentTarget<'_>, keeps_number: bool) {
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target else {
            return;
        };
        let symbol = name
            .reference_id
            .get()
            .and_then(|id| self.scoping.get_reference(id).symbol_id());
        if let (Some(symbol), true) = (symbol, keeps_number) {
            *self.numeric_writes.entry(symbol).or_default() += 1;
        }
    }
}

impl<'a> AstVisitor<'a> for NumericBindings<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::BindingIdentifier,
            AstKind::VariableDeclarator,
            AstKind::UpdateExpression,
            AstKind::AssignmentExpression,
        ])
        .with_stop(AstMask::of(&[AstKind::WithStatement]))
    }

    fn visit_binding_identifier(&mut self, binding: &BindingIdentifier<'a>) -> WalkControl {
        if let Some(symbol) = binding.symbol_id.get() {
            *self.declarations.entry(symbol).or_default() += 1;
        }
        WalkControl::Continue
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) -> WalkControl {
        if let (BindingPattern::BindingIdentifier(binding), Some(init)) =
            (&declarator.id, &declarator.init)
            && let (Some(symbol), true) = (binding.symbol_id.get(), numeric_literal(init))
        {
            self.numeric_init.insert(symbol);
        }
        WalkControl::Continue
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) -> WalkControl {
        self.numeric_write(&update.argument, true);
        WalkControl::Continue
    }

    fn visit_assignment_expression(
        &mut self,
        assignment: &AssignmentExpression<'a>,
    ) -> WalkControl {
        let keeps_number = match assignment.operator {
            AssignmentOperator::Assign | AssignmentOperator::Addition => {
                numeric_literal(&assignment.right)
            }
            operator => operator.is_arithmetic() || operator.is_bitwise(),
        };
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.numeric_write(target, keeps_number);
        }
        WalkControl::Continue
    }
}

impl Engine {
    /// Literal constructor sources and every site that may receive source first
    /// known at execution (see [`SourceDemands`]), over the caller's authoritative scopes.
    pub fn source_demands(
        program: &Program<'_>,
        scoping: &Scoping,
        specialized: bool,
    ) -> SourceDemands {
        let (keys, function) = constructors::analyze(program, scoping, specialized);
        let numeric = NumericBindings::symbols(program, scoping);
        let hazards = hazards::Hazards::analyze(program, scoping, numeric);
        SourceDemands {
            keys,
            eval: hazards.eval,
            function,
            reflective: hazards.reflective,
            computed: hazards.computed,
        }
    }

    /// Whether a standalone Script or Module may receive source first known at
    /// execution. Source that does not parse cannot be proved closed.
    /// Without the source routes (`source_routes`) the answer is the conservative one.
    pub fn source_requires_dynamic_source(source: &str, kind: crate::SourceKind) -> bool {
        Self::standalone_source_demands(source, kind)
            .is_none_or(|demands| demands.requires_dynamic_source())
    }

    /// The demands (`source_demands`) of a standalone Script or Module; `None` where it does not
    /// parse, or without the source routes (`source_routes`), which link the parser.
    pub fn standalone_source_demands(
        source: &str,
        kind: crate::SourceKind,
    ) -> Option<SourceDemands> {
        crate::compile::source_routes::routes()
            .and_then(|routes| (routes.standalone_source_demands)(source, kind))
    }

    pub(crate) fn standalone_source_demands_parsed(
        source: &str,
        kind: crate::SourceKind,
    ) -> Option<SourceDemands> {
        let allocator = oxc_allocator::Allocator::default();
        let source_type = match kind {
            crate::SourceKind::Module => oxc_span::SourceType::mjs(),
            crate::SourceKind::Script | crate::SourceKind::Eval => oxc_span::SourceType::script(),
        };
        let parsed = oxc_parser::Parser::new(&allocator, source, source_type).parse();
        if !parsed.diagnostics.is_empty() {
            return None;
        }
        let semantic = oxc_semantic::SemanticBuilder::new().build(&parsed.program);
        Some(Self::source_demands(
            &parsed.program,
            semantic.semantic.scoping(),
            true,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SourceKind;

    fn requires(source: &str) -> bool {
        Engine::source_requires_dynamic_source(source, SourceKind::Script)
    }

    #[test]
    fn dynamic_source_forms_require_the_interpreter_and_jit() {
        for source in [
            "eval('1')",
            "const e = eval; e('1')",
            "globalThis.eval('1')",
            "globalThis['eval']('1')",
            "({ eval } = globalThis)",
            "new Function('a', 'return a')",
            "Function(s)",
            "const F = Function; new F(s)",
            "(function () {}).constructor('return 1')",
            "(async () => {}).constructor(s)",
            "x.constructor(s)",
            "x?.constructor",
            "o[k]()",
            "new o[k]()",
            "o['constructor']",
            "const { constructor: C } = f",
            "const { [k]: v } = o",
            "Reflect.construct(Function, [s])",
            "Reflect.apply(f, null, [])",
            "let i = 0; i = 'constructor'; o[i]()",
            "let i = 0; i += 'x'; o[i]()",
            "var i = 0; var i = s; o[i]()",
            "let i = 0; [i] = a; o[i]()",
            "let i = 0; ({ i } = a); o[i]()",
            "let i = 0; i ||= s; o[i]()",
            "let i; o[i]()",
            "function f(i) { return o[i](); }",
            "var i = 0; with (o) { o[i](); }",
            "for (let k in o) o[k]()",
            "o[`eval`]",
        ] {
            assert!(requires(source), "{source}");
        }
    }

    #[test]
    fn computed_reads_alone_are_not_dynamic_sources() {
        // A computed read alone is an index, not a name the program proves dynamic.
        for source in ["o[k]", "o[`${k}`]", "a[i + 1]", "shapes[n].position"] {
            assert!(!requires(source), "{source}");
        }
    }

    #[test]
    fn closed_programs_stay_execution_only() {
        for source in [
            "const o = { a: 1 }; o.a + o['b'] + [1, 2][0] + o[1];",
            "function f(eval, Function) { return eval(Function); }",
            "x instanceof Function",
            "'use strict'; const { a, b: c } = o; let g = 'eval';",
            "for (let i = 1; i < a.length; i++) s += Number(a[i]);",
            "let i = 0; i += 2; i *= s; i = 3; i <<= 1; o[i]",
            "const n = 4; o[n](); let j = 0; function f() { j--; return new o[j](); }",
            "o['f']()",
        ] {
            assert!(!requires(source), "{source}");
        }
        assert!(requires("function broken("));
    }

    #[test]
    fn demands_separate_literal_sources_from_dynamic_sites() {
        let allocator = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(
            &allocator,
            "Function('return 1'); Function(s); eval(t);",
            oxc_span::SourceType::script(),
        )
        .parse();
        let semantic = oxc_semantic::SemanticBuilder::new().build(&parsed.program);
        let demands = Engine::source_demands(&parsed.program, semantic.semantic.scoping(), true);
        assert_eq!(
            (
                demands.keys.len(),
                demands.function.len(),
                demands.eval.len()
            ),
            (1, 1, 1)
        );
        assert!(demands.requires_dynamic_source());
    }
}
