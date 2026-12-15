//! Conservative, syntax-owned module discovery. Unresolved edges are retained;
//! discovery never executes module initialization or promises a closed graph.

use super::{ModuleFile, SourceManifest};
use crate::host::shared_vm::commonjs;
use oxc_ast::ast::{
    CallExpression, ComputedMemberExpression, Expression, IdentifierReference, ImportExpression,
    LogicalExpression, StaticMemberExpression, UnaryExpression,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::ModuleRequest;
use quench_runtime::dense_map::FlatSet;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

mod builtins;
mod loader_bindings;
use loader_bindings::{Base, LoaderBindings};
mod discovery;
mod globals;
mod requirement;
pub(super) use discovery::discover;
pub(crate) use globals::GLOBAL_OBJECT_NAMES;
use globals::{BINDING_LOADERS, HOST_ONLY_GLOBALS, INTL_GLOBALS, INTL_METHODS};
pub use requirement::GraphRequirement;

#[derive(Clone, Copy)]
enum RequestKind {
    Resolve,
    Load,
}

#[derive(Default)]
pub struct DependencyGraph {
    pub files: BTreeMap<PathBuf, ModuleFile>,
    pub resolutions: BTreeMap<(PathBuf, String), PathBuf>,
    pub builtins: BTreeSet<String>,
    pub esm_builtins: BTreeSet<String>,
    pub host_globals: BTreeSet<String>,
    /// Unshadowed references to globals only the Node or web host provides: a program that
    /// names one keeps the Node host.
    pub host_only_globals: BTreeSet<String>,
    /// Every global the program reads by name, as an identifier or a member of `globalThis`.
    pub global_names: BTreeSet<String>,
    /// A script reads `this`, which a sloppy function call binds to the global object.
    pub script_reads_this: bool,
    /// The internal bindings the program names by literal (`process.binding('fs')`).
    pub bindings: BTreeSet<String>,
    /// The program reads a binding loader other than to call it with a literal name.
    pub dynamic_bindings: bool,
    pub requirements: Vec<GraphRequirement>,
    /// Unshadowed eval references may receive source first known at execution.
    pub dynamic_eval_sites: Vec<(PathBuf, u32)>,
    /// Calls whose possible Function-constructor identity receives nonliteral source.
    pub dynamic_function_sites: Vec<(PathBuf, u32)>,
    /// Constructor, Function, Reflect and nonliteral member reads that may reach either.
    pub dynamic_reflective_sites: Vec<(PathBuf, u32)>,
    /// `SourceDemands::requires_dynamic_source` of any module in the graph.
    pub requires_dynamic_source: bool,
    /// Whether any module names an Intl or Temporal global or a locale-sensitive method
    /// (`needs_intl`): a static image then links the intl layer and the time zone database.
    pub requires_intl: bool,
    /// The program holds an `import()`, whose module evaluates as the program runs.
    pub imports_at_run_time: bool,
    /// Each ES module file's static requests in source order, the order the engine evaluates
    /// them in (`closed_world::initialization_order`).
    pub module_requests: BTreeMap<PathBuf, Vec<ModuleRequest>>,
}

impl DependencyGraph {
    /// Whether the image must carry the intl layer and the time zone database: a module names
    /// `Intl`, `Temporal`, a locale-sensitive method, a dynamic member key, or source that may
    /// add code at run time (which could name any of them).
    pub fn needs_intl(&self) -> bool {
        self.requires_intl
            || self.requires_dynamic_source
            || !self.dynamic_eval_sites.is_empty()
            || !self.dynamic_function_sites.is_empty()
            || !self.dynamic_reflective_sites.is_empty()
    }

    /// Whether the image must carry the WebAssembly frontend: a module names `WebAssembly` or
    /// attaches a `.wasm` module. The one fact `host_operations` reads.
    pub fn needs_wasm(&self) -> bool {
        self.host_globals.contains("WebAssembly")
            || self
                .requirements
                .iter()
                .any(|requirement| matches!(requirement, GraphRequirement::Wasm { .. }))
    }

    /// The builtins the image's snapshot loads at compile time: every builtin the graph
    /// requires or imports, so a run finds them built instead of building them at startup.
    pub fn snapshot_builtins(&self) -> Vec<String> {
        let mut names: BTreeSet<String> = self
            .builtins
            .iter()
            .chain(&self.esm_builtins)
            .map(|name| name.strip_prefix("node:").unwrap_or(name).to_owned())
            .collect();
        // A CommonJS file runs through the `module` loader (`Module.runMain`), which an image
        // would otherwise build at startup.
        if self
            .files
            .values()
            .any(|file| file.kind == quench_runtime::SourceKind::Script)
        {
            names.insert("module".to_owned());
        }
        names.into_iter().collect()
    }

    /// Keep a module's literal source obligations and its offsets of sites that
    /// may receive source first known at execution, in file coordinates.
    fn record_source_demands(
        &mut self,
        manifest: &mut SourceManifest,
        demands: quench_runtime::SourceDemands,
        path: &Path,
        base: u32,
    ) {
        self.requires_dynamic_source |= demands.requires_dynamic_source();
        for key in demands.keys {
            manifest.insert_key(key);
        }
        for (sites, offsets) in [
            (&mut self.dynamic_eval_sites, demands.eval),
            (&mut self.dynamic_function_sites, demands.function),
            (&mut self.dynamic_reflective_sites, demands.reflective),
        ] {
            sites.extend(
                offsets
                    .into_iter()
                    .map(|offset| (path.to_path_buf(), offset + base)),
            );
        }
    }
}

struct Requests<'s> {
    scoping: &'s oxc_semantic::Scoping,
    loaders: &'s LoaderBindings<'s>,
    specifiers: BTreeMap<String, RequestKind>,
    classified_requires: FlatSet<u32>,
    dynamic_requires: FlatSet<u32>,
    dynamic_imports: FlatSet<u32>,
    literal_imports: BTreeSet<String>,
    host_globals: BTreeSet<String>,
    host_only_globals: BTreeSet<String>,
    /// Whether this module names an intl global or a locale-sensitive method (`needs_intl`).
    intl: bool,
    global_names: BTreeSet<String>,
    reads_this: bool,
    bindings: BTreeSet<String>,
    /// Binding loader reads that call it with a literal name, by their offsets.
    classified_bindings: BitSet,
    dynamic_bindings: bool,
}

impl<'s> Requests<'s> {
    fn new(scoping: &'s oxc_semantic::Scoping, loaders: &'s LoaderBindings<'s>) -> Self {
        Self {
            scoping,
            loaders,
            specifiers: BTreeMap::new(),
            classified_requires: loaders.transfers(),
            dynamic_requires: FlatSet::new(),
            dynamic_imports: FlatSet::new(),
            literal_imports: BTreeSet::new(),
            host_globals: BTreeSet::new(),
            host_only_globals: BTreeSet::new(),
            intl: false,
            global_names: BTreeSet::new(),
            reads_this: false,
            bindings: BTreeSet::new(),
            classified_bindings: BitSet::default(),
            dynamic_bindings: false,
        }
    }

    fn request(&mut self, specifier: String, kind: RequestKind) {
        self.specifiers
            .entry(specifier)
            .and_modify(|existing| {
                if matches!(kind, RequestKind::Load) {
                    *existing = kind;
                }
            })
            .or_insert(kind);
    }

    fn runtime_reference(
        &self,
        name: &IdentifierReference<'_>,
    ) -> Option<&oxc_syntax::reference::Reference> {
        let reference = self.scoping.get_reference(name.reference_id.get()?);
        (reference.is_value() && !reference.flags().is_value_as_type()).then_some(reference)
    }

    fn is_global_object(&self, expression: &Expression<'_>) -> bool {
        matches!(expression.get_inner_expression(), Expression::Identifier(name)
            if GLOBAL_OBJECT_NAMES.contains(&name.name.as_str()) && self.runtime_reference(name).is_some_and(|reference|reference.symbol_id().is_none()))
    }

    fn record_host_global(&mut self, name: &str) {
        if HOST_ONLY_GLOBALS.contains(&name) {
            self.host_only_globals.insert(name.to_owned());
        }
        self.global_names.insert(name.to_owned());
        if name == "console" {
            self.request("node:console".into(), RequestKind::Load);
        }
        let interfaces = commonjs::WEB_STREAM_GLOBALS
            .iter()
            .chain(commonjs::WEB_API_GLOBALS)
            .chain(commonjs::FETCH_API_GLOBALS)
            .copied()
            .chain(
                crate::modules::events_shared_vm::EVENT_GLOBALS
                    .iter()
                    .copied(),
            )
            .chain(
                crate::modules::events_shared_vm::MESSAGING_GLOBALS
                    .iter()
                    .copied(),
            )
            .chain(
                crate::modules::text_decoder_shared_vm::GLOBAL_NAMES
                    .iter()
                    .copied(),
            )
            .chain(crate::modules::util_lazy_shared_vm::lazy_global_names());
        if name == "performance"
            || name == "WebAssembly"
            || name == "crypto"
            || interfaces.into_iter().any(|global| global == name)
        {
            self.host_globals.insert(name.to_owned());
        }
    }
}

impl Requests<'_> {
    /// Classifies a call of a binding loader with one literal name (`process.binding('fs')`):
    /// the loader's read is then this call's alone.
    fn classify_binding_call(&mut self, call: &CallExpression<'_>) {
        let loader = match call.callee.get_inner_expression() {
            Expression::StaticMemberExpression(member) => {
                Some((member.property.name.as_str(), member.span.start))
            }
            Expression::Identifier(name) => Some((name.name.as_str(), name.span.start)),
            _ => None,
        };
        let Some((_, offset)) = loader.filter(|(name, _)| BINDING_LOADERS.contains(name)) else {
            return;
        };
        let literal = match call.arguments.as_slice() {
            [argument] => match argument
                .as_expression()
                .map(Expression::get_inner_expression)
            {
                Some(Expression::StringLiteral(binding)) => Some(binding.value.to_string()),
                _ => None,
            },
            _ => None,
        };
        if let Some(binding) = literal {
            self.bindings.insert(binding);
            self.classified_bindings.insert_growing(offset as usize);
        }
    }

    /// A read of a binding loader no literal call classified loads bindings by names first
    /// known as the program runs.
    fn note_binding_loader(&mut self, name: &str, offset: u32) {
        if BINDING_LOADERS.contains(&name) && !self.classified_bindings.contains(offset as usize) {
            self.dynamic_bindings = true;
        }
    }
}

impl<'a> Visit<'a> for Requests<'_> {
    fn visit_this_expression(&mut self, _: &oxc_ast::ast::ThisExpression) {
        self.reads_this = true;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.classify_binding_call(call);
        if let Some(require) = self.loaders.require_call(call) {
            if let Some(reference) = require.reference {
                self.classified_requires.insert(reference);
            }
            let kind = if require.resolve_only {
                RequestKind::Resolve
            } else {
                RequestKind::Load
            };
            match require.arguments {
                [argument] => match argument.as_expression() {
                    Some(expression) => match expression.get_inner_expression() {
                        Expression::StringLiteral(name)
                            if require.base == Base::Current
                                || commonjs::is_builtin_specifier(name.value.as_str()) =>
                        {
                            self.request(name.value.to_string(), kind);
                        }
                        _ => {
                            self.dynamic_requires.insert(call.span.start);
                        }
                    },
                    _ => {
                        self.dynamic_requires.insert(call.span.start);
                    }
                },
                _ => {
                    self.dynamic_requires.insert(call.span.start);
                }
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, name: &IdentifierReference<'a>) {
        let Some(reference) = self.runtime_reference(name) else {
            return;
        };
        let global = reference.symbol_id().is_none();
        if global {
            self.note_binding_loader(name.name.as_str(), name.span.start);
            self.record_host_global(name.name.as_str());
        }
        if global
            && (INTL_GLOBALS.contains(&name.name.as_str())
                || INTL_METHODS.contains(&name.name.as_str()))
        {
            self.intl = true;
        }
        if self.loaders.is_require_reference(name)
            && !self.classified_requires.contains(&name.span.start)
        {
            self.dynamic_requires.insert(name.span.start);
        }
    }

    // A member of the global object read by a name records that name alone: only another use
    // of the global object's name reaches its members by computed keys (`global_names`).
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.note_binding_loader(member.property.name.as_str(), member.span.start);
        if self.is_global_object(&member.object) {
            self.record_host_global(member.property.name.as_str());
            return;
        }
        if INTL_METHODS.contains(&member.property.name.as_str()) {
            self.intl = true;
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Expression::StringLiteral(name) = member.expression.get_inner_expression() {
            self.note_binding_loader(name.value.as_str(), member.span.start);
        }
        if let (true, Expression::StringLiteral(name)) = (
            self.is_global_object(&member.object),
            member.expression.get_inner_expression(),
        ) {
            self.record_host_global(name.value.as_str());
            return;
        }
        if let Expression::StringLiteral(name) = member.expression.get_inner_expression() {
            if INTL_METHODS.contains(&name.value.as_str())
                || INTL_GLOBALS.contains(&name.value.as_str())
            {
                self.intl = true;
            }
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_logical_expression(&mut self, expression: &LogicalExpression<'a>) {
        if expression.operator == oxc_syntax::operator::LogicalOperator::And {
            if let Expression::Identifier(name) = expression.left.get_inner_expression() {
                if self.loaders.is_require_reference(name) {
                    self.classified_requires.insert(name.span.start);
                }
            }
        }
        walk::walk_logical_expression(self, expression);
    }

    fn visit_unary_expression(&mut self, expression: &UnaryExpression<'a>) {
        match (
            expression.operator,
            expression.argument.get_inner_expression(),
        ) {
            (oxc_syntax::operator::UnaryOperator::Typeof, Expression::Identifier(name))
                if self.loaders.is_require_reference(name) =>
            {
                self.classified_requires.insert(name.span.start);
            }
            _ => {}
        }
        walk::walk_unary_expression(self, expression);
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        match (import.phase, import.source.get_inner_expression()) {
            (None, Expression::StringLiteral(specifier)) => {
                self.literal_imports.insert(specifier.value.to_string());
            }
            _ => {
                self.dynamic_imports.insert(import.span().start);
            }
        }
        walk::walk_import_expression(self, import);
    }
}
