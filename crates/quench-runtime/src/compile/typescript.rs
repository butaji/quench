//! TypeScript is a source language of the engine: the compiler admits the typed tree
//! (`admit`) and keeps its declarations. A declared type is no run-time proof (TypeScript
//! is unsound), so tiers check it once where a value enters typed code, then trust it
//! (`Function::declared_parameters`).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;

use crate::staged::value::language as bits;
use crate::typed_ir::language_bit;

mod admit;
mod ast_build;
mod checked;
mod enum_ast;
mod enum_folding;
mod enums;
mod fields;
mod imports;
mod jsdoc;
mod languages;
mod module_ast;
mod names;
mod namespace_ast;
mod signatures;
pub(super) use admit::admit;
pub(super) use checked::register as register_checked_parameters;
pub use checked::{CheckedParameters, ParameterSite};
pub(super) use checked::{lookup as checked_parameters, parameter_sites};
pub(super) use imports::{elide as elide_type_only_imports, type_only_imports};
pub(crate) use languages::DECLARED_ANY;
use languages::declared_language;
pub(super) use languages::{declared_language_in, element_languages};
#[cfg(test)]
use languages::tuple_element_languages;
pub(super) use jsdoc::annotate as annotate_jsdoc;
pub(super) use names::{Named, TypeNames};

/// Whether a lazily parsed TypeScript body (`BodyFacts::check`) holds a construct its compilation
/// rewrites into run-time code, or rejects, and so must be compiled eagerly: a decorator (rejected
/// at load), an enum or namespace or `import x = …` (lowered by admission, whose folding reads the
/// whole program's bindings), or a `declare` (which admission removes). Everything else in a body
/// has the same early errors and free names before admission as after it.
pub(super) fn needs_admission(program: &Program<'_>) -> bool {
    struct Finder(bool);
    impl<'a> Visit<'a> for Finder {
        fn visit_decorator(&mut self, _: &Decorator<'a>) {
            self.0 = true;
        }
        fn visit_ts_enum_declaration(&mut self, _: &TSEnumDeclaration<'a>) {
            self.0 = true;
        }
        fn visit_ts_module_block(&mut self, _: &TSModuleBlock<'a>) {
            self.0 = true;
        }
        fn visit_ts_import_equals_declaration(&mut self, _: &TSImportEqualsDeclaration<'a>) {
            self.0 = true;
        }
        fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
            self.0 |= declaration.declare;
            walk::walk_variable_declaration(self, declaration);
        }
        fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
            self.0 |= function.declare;
            walk::walk_function(self, function, flags);
        }
        fn visit_class(&mut self, class: &Class<'a>) {
            self.0 |= class.declare;
            walk::walk_class(self, class);
        }
    }
    let mut finder = Finder(false);
    finder.visit_program(program);
    finder.0
}

/// The language types (`crate::typed_ir::Type::language` bits) each formal parameter of
/// `formals` declares, by argument index; empty where none declares one. An undeclared or
/// structural type (an interface, a type literal, a generic) is `DECLARED_ANY`, as a
/// structural type admits primitives too. An optional parameter or one with a default may
/// enter as `undefined`. A checker's answer for the same parameters (`checked`) narrows each
/// set further: both are seeds of the same fact, so a value must fit both.
///
/// `names` are the type names the annotations resolve against: the program's own (a body compiled
/// later has its program's, with its own declarations), or none, which reads the name-free way.
pub(super) fn declared_parameters(
    formals: &FormalParameters<'_>,
    checked: Option<&CheckedParameters>,
    names: Option<&TypeNames<'_>>,
) -> Vec<u16> {
    let checked = checked
        .and_then(|checked| checked.get(formals.span.start))
        .filter(|languages| languages.len() == formals.items.len());
    if checked.is_none()
        && formals
            .items
            .iter()
            .all(|item| item.type_annotation.is_none())
    {
        return Vec::new();
    }
    let parameters: Vec<u16> = formals
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let checked = checked.map_or(DECLARED_ANY, |languages| languages[index]);
            parameter_language(item, checked, names)
        })
        .collect();
    if parameters.iter().all(|&set| set == DECLARED_ANY) {
        Vec::new()
    } else {
        parameters
    }
}

/// One parameter's language set: its annotation's declared set, narrowed by the checker's `checked`
/// set, and admitting `undefined` where it may be omitted.
fn parameter_language(
    item: &FormalParameter<'_>,
    checked: u16,
    names: Option<&TypeNames<'_>>,
) -> u16 {
    let declared = item
        .type_annotation
        .as_ref()
        .map_or(DECLARED_ANY, |annotation| match names {
            Some(names) => declared_language_in(&annotation.type_annotation, names),
            None => declared_language(&annotation.type_annotation),
        });
    // A checker answers the family bit (`OBJECT`) only; it admits an exact plain object or array.
    let checked = if checked & bits::OBJECT != 0 {
        checked | bits::OBJECT_PLAIN | bits::ARRAY
    } else {
        checked
    };
    let set = if declared & checked == 0 {
        DECLARED_ANY
    } else {
        declared & checked
    };
    if set != DECLARED_ANY && (item.optional || item.initializer.is_some()) {
        set | language_bit(crate::ValueType::Undefined)
    } else {
        set
    }
}

/// The lines a program made by `make` prints in each execution mode, which must agree.
#[cfg(test)]
fn lines_in_both_modes(make: impl Fn() -> crate::ResidualProgram) -> Vec<String> {
    let outputs = [crate::ExecutionMode::Interpreted, crate::ExecutionMode::Compiled].map(|mode| {
        let host = crate::test_host::TestHost::default();
        let view = host.clone();
        let mut runtime = crate::Runtime::new(host);
        runtime.set_execution_mode(mode);
        runtime.execute(&make()).unwrap();
        view.lines().to_vec()
    });
    let [interpreted, compiled] = outputs;
    assert_eq!(interpreted, compiled);
    interpreted
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod runtime_tests;

#[cfg(test)]
mod module_tests;
