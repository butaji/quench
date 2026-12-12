//! One concept, one definition (AGENTS.md redundancy laws): each engine concept outside opcode
//! meaning (value word tests, number conversions, string order, typeof, decoders) has one home,
//! and every tier calls it. Two measures join the shrink-only list in `oversized.txt`:
//! - `concept_twin <concept>`: definitions of the concept outside its homes, found by the names
//!   its definitions take or by the code that spells it out (whitespace-free token text). The
//!   stencil crate's copies, which cannot import the runtime and are held to it by layout tests,
//!   are homes.
//! - `concept_runs <analysis>`: production call sites that run a program analysis from scratch
//!   (a liveness solve, a successor table, a back-edge scan). Each is a recomputation of a fact
//!   that should be derived once per function and read everywhere else.
//!
//! - The projection layers (`call-row`, `inliner`, `specializer`, `hand-clif`, `hand-stencil`, `stitch`):
//!   the interpreter defines WHAT, b-jit (rustc/LLVM) and u-jit (Cranelift) define HOW and share
//!   every layer but the last, so a second call path, inliner or specializer, or semantics
//!   lowered by hand for one backend, is a twin.
//!
//! A stage's implementation of a trait the staged interface declares (`quench-runtime/src/staged/`,
//! `impl NumericStage for Guided<S>`) is no twin: the trait is the concept's one definition and
//! each stage is a projection of it (Futamura), so its methods are not counted. A free function
//! or an inherent method of the same name still is.
//!
//! A merge that removes a twin or a run shrinks the measure; a new one fails the lint.
//!
//! Boundary: a concept defined outside its homes is found by definition name and spelled text,
//! not whole-body identity, so a near-copy counts here; identical bodies are `duplicates`'.

use std::{fs, path::PathBuf};

use quote::ToTokens;
use syn::visit::Visit;

use crate::shape::{Measures, is_test};
use crate::token_text;

/// How a definition of a concept is recognized.
enum Mark {
    /// A function item of this name.
    Function(&'static str),
    /// A function item of this name with a parameter of this type: a name too common to mark a
    /// concept alone (`widened` of a packed `Instr`, not of a range or a lane exit).
    Taking(&'static str, &'static str),
    /// This token text (whitespace removed) in a production item.
    Spelled(&'static str),
    /// A function item whose name holds one of these parts naming the act (`names_act`).
    Named(&'static [&'static str]),
}

/// A concept, the files that may define it, and how its definitions are recognized.
struct Concept {
    name: &'static str,
    homes: &'static [&'static str],
    marks: &'static [Mark],
}

/// The stencil sources, which compile without the runtime and so keep checked copies.
const STENCILS: &str = "quench-bjit/stencils/";
/// The staged interface: the traits declared here are the semantics every stage projects.
const STAGED: &str = "quench-runtime/src/staged/";
/// This lint's own sources, which spell every mark as data.
const LINT_SOURCES: &str = "quench-lint/src/";

const CONCEPTS: &[Concept] = &[
    Concept {
        name: "value-tag-test",
        homes: &[
            "quench-runtime/src/value.rs",
            "quench-runtime/src/staged/value.rs",
            STENCILS,
        ],
        marks: &[
            Mark::Spelled("ValueLayout::INT_TAG"),
            Mark::Spelled("ValueLayout::TAG_MASK"),
            Mark::Spelled("ValueLayout::HEAP_TAG"),
        ],
    },
    Concept {
        name: "to-int32",
        homes: &[
            "quench-runtime/src/value/number_conversion.rs",
            "quench-runtime/src/lib.rs",
            // The numeric stage: its module root and the files it splits into.
            "quench-runtime/src/staged/numeric",
            "quench-runtime-engine/src/compiled/object_slots/emit.rs",
            STENCILS,
        ],
        marks: &[
            Mark::Function("to_int32"),
            Mark::Function("to_uint32"),
            Mark::Function("number_to_u32"),
            Mark::Function("number_to_i32"),
            Mark::Function("value_to_int32"),
        ],
    },
    Concept {
        name: "to-uint8-clamp",
        homes: &[
            "quench-runtime/src/value/number_conversion.rs",
            "quench-runtime/src/staged/",
            "quench-runtime-engine/src/compiled/object_slots/emit/stage.rs",
            STENCILS,
        ],
        marks: &[
            Mark::Function("clamp_u8"),
            Mark::Function("uint8_clamped_from_value"),
            Mark::Function("number_to_uint8_clamp"),
            Mark::Spelled("round_ties_even()asu8"),
        ],
    },
    Concept {
        name: "string-order",
        homes: &["quench-runtime/src/vm/wtf16"],
        marks: &[Mark::Spelled(".units().cmp(")],
    },
    Concept {
        name: "typeof-classifier",
        homes: &[
            "quench-runtime/src/staged/value.rs",
            "quench-runtime/src/bytecode/typeof_names.rs",
            STENCILS,
        ],
        marks: &[
            Mark::Spelled("Value::TRUE.to_bits()&ValueLayout::TAG_MASK"),
            Mark::Function("typeof_name_index"),
        ],
    },
    Concept {
        name: "length-int32-guard",
        homes: &["quench-runtime/src/staged/value.rs"],
        marks: &[Mark::Function("length_value")],
    },
    Concept {
        name: "math-imul",
        homes: &["quench-runtime/src/staged/int_math.rs"],
        marks: &[
            Mark::Function("int_multiply"),
            Mark::Spelled("asi32).wrapping_mul("),
        ],
    },
    Concept {
        name: "packed-instruction-decode",
        homes: &[
            "quench-runtime/src/bytecode/control_flow.rs",
            "quench-runtime/src/bytecode/function_activation.rs",
            "quench-runtime/src/bytecode.rs",
        ],
        marks: &[
            Mark::Function("decoded_instruction"),
            Mark::Function("instruction_at"),
            Mark::Taking("widened", "Instr"),
            Mark::Spelled(".wide_index()]"),
        ],
    },
    // The projection design (Linear "Projection design: interpreter → b-jit (rustc/LLVM) → u-jit
    // (Cranelift)"): the interpreter's staged rows define WHAT, the JITs define HOW, and both JITs
    // share every layer but the last. Each concept below is a layer that must have one home; every
    // other definition is a second copy, held shrink-only so none can be added.
    Concept {
        // One call row: `staged::invoke` and the protocol it composes. Every other function that
        // makes an activation is a second call path.
        name: "call-row",
        homes: &[
            "quench-runtime/src/staged/invoke.rs",
            "quench-runtime/src/staged/invoke/",
            "quench-runtime/src/staged/protocol.rs",
            "quench-runtime/src/staged/protocol/",
            "quench-runtime/src/staged/call_body.rs",
        ],
        marks: &[Mark::Named(&[
            "activate",
            "push_frame",
            "push_plain",
            "push_activation",
            "push_callback",
            "push_body_header",
            "push_native",
            "construct_frame",
            "call_user",
        ])],
    },
    Concept {
        // One inliner, over staged `invoke` and `ret`, whose spliced unit both JITs consume.
        name: "inliner",
        homes: &["quench-runtime/src/staged/inline"],
        marks: &[Mark::Named(&[
            "inline_call",
            "inline_callee",
            "inline_body",
            "inlined_unit",
            "inline_unit",
            "splice_callee",
        ])],
    },
    Concept {
        // One specializer driver over staged operations, shared by both JITs.
        name: "specializer",
        homes: &[
            "quench-runtime/src/vm/specializer.rs",
            "quench-runtime-engine/src/compiled/admission.rs",
        ],
        marks: &[Mark::Named(&["specialize"])],
    },
    Concept {
        // One reading of the JIT mode: the specializer decides what each tier may do
        // (`admission::tier_runs`, `stencil_only`); a tier that reads the mode itself decides again.
        name: "mode-read",
        homes: &[
            "quench-runtime-engine/src/compiled/admission.rs",
            "quench-runtime/src/jit_mode.rs",
        ],
        marks: &[Mark::Spelled("jit_mode::")],
    },
    Concept {
        // u-jit HOW is the Cranelift stage of the staged rows; CLIF built by hand elsewhere is
        // semantics the rows do not define.
        name: "hand-clif",
        homes: &["quench-runtime/src/staged/"],
        marks: &[Mark::Spelled(".ins().")],
    },
    Concept {
        // b-jit HOW is rustc/LLVM compiling the staged rows; a stencil entry written by hand is
        // semantics the rows do not define.
        name: "hand-stencil",
        homes: &[
            "quench-bjit/stencils/staged.rs",
            "quench-bjit/stencils/staged_rows.rs",
            "quench-bjit/stencils/entry",
        ],
        marks: &[Mark::Spelled("extern\"rust-preserve-none\"fn")],
    },
    Concept {
        // One stitcher places every b-jit family's rows (JS, Wasm, RegExp): a family that copies
        // and patches stencils itself places them a second way.
        name: "stitch",
        homes: &[
            "quench-runtime-engine/src/compiled/stitcher.rs",
            "quench-bjit/src/",
        ],
        marks: &[
            Mark::Spelled("copy_patch("),
            Mark::Spelled("patch_successor("),
        ],
    },
];

/// Analyses whose every production call recomputes a per-function fact.
const ANALYSES: &[(&str, &[&str])] = &[
    ("liveness-solve", &["liveness::analyze("]),
    ("liveness-graph-solve", &["analyze_graph("]),
    ("successor-table", &["Successors::of_code("]),
    ("back-edge-scan", &["has_backward_branch("]),
    ("lane-leaders", &["=leaders(", "::leaders("]),
];

/// Records the concept measures of the production files among `files`.
pub fn scan(files: &[PathBuf], measures: &mut Measures) {
    let parsed: Vec<(String, syn::File)> = files
        .iter()
        .filter_map(|path| {
            let file = path.display().to_string();
            if crate::in_test_path(&file) || file.contains(LINT_SOURCES) {
                return None;
            }
            let source = fs::read_to_string(path).ok()?;
            Some((file, syn::parse_file(&source).ok()?))
        })
        .collect();
    let staged_traits: Vec<String> = parsed
        .iter()
        .filter(|(file, _)| file.contains(STAGED))
        .flat_map(|(_, syntax)| trait_names(syntax))
        .collect();
    let mut found = Found::default();
    for (file, syntax) in &parsed {
        found.read(file, syntax, &staged_traits);
    }
    for (concept, count) in CONCEPTS.iter().zip(found.twins) {
        measures.insert(format!("concept_twin {}", concept.name), count);
    }
    for ((analysis, _), count) in ANALYSES.iter().zip(found.runs) {
        measures.insert(format!("concept_runs {analysis}"), count);
    }
}

/// The counts so far, in the order of `CONCEPTS` and `ANALYSES`.
struct Found {
    twins: Vec<usize>,
    runs: Vec<usize>,
}

impl Default for Found {
    fn default() -> Self {
        Self {
            twins: vec![0; CONCEPTS.len()],
            runs: vec![0; ANALYSES.len()],
        }
    }
}

impl Found {
    fn read(&mut self, file: &str, syntax: &syn::File, staged_traits: &[String]) {
        let mut items = Items {
            staged_traits,
            ..Items::default()
        };
        items.visit_file(syntax);
        for (concept, twins) in CONCEPTS.iter().zip(self.twins.iter_mut()) {
            if !concept.homes.iter().any(|home| file.contains(home)) {
                *twins += concept
                    .marks
                    .iter()
                    .map(|mark| items.count(mark))
                    .sum::<usize>();
            }
        }
        for ((_, calls), runs) in ANALYSES.iter().zip(self.runs.iter_mut()) {
            *runs += calls
                .iter()
                .map(|call| items.text.matches(call).count())
                .sum::<usize>();
        }
    }
}

/// Whether `name` holds `part` naming the act: `specialize_body` and `respecialize` name a
/// specializer, while the participle (`specialized`, `is_specialized_view`, `construct_activated`)
/// names what one made and is read, not done.
fn names_act(name: &str, part: &str) -> bool {
    name.match_indices(part)
        .any(|(at, _)| !name[at + part.len()..].starts_with('d'))
}

/// The names of the traits `syntax` declares, at any depth of modules.
fn trait_names(syntax: &syn::File) -> Vec<String> {
    #[derive(Default)]
    struct Traits(Vec<String>);
    impl<'ast> Visit<'ast> for Traits {
        fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
            self.0.push(item.ident.to_string());
        }
    }
    let mut traits = Traits::default();
    traits.visit_file(syntax);
    traits.0
}

/// A file's production items: the names of its functions and its token text. The methods of an
/// implementation of a staged trait (`staged_traits`) are projections, not definitions.
#[derive(Default)]
struct Items<'a> {
    functions: Vec<String>,
    /// Each function of `functions` with the last path segment of each parameter type.
    parameters: Vec<(String, Vec<String>)>,
    text: String,
    staged_traits: &'a [String],
}

impl Items<'_> {
    fn count(&self, mark: &Mark) -> usize {
        match mark {
            Mark::Function(name) => self
                .functions
                .iter()
                .filter(|function| function == name)
                .count(),
            Mark::Taking(name, ty) => self
                .parameters
                .iter()
                .filter(|(function, types)| function == name && types.iter().any(|t| t == ty))
                .count(),
            Mark::Spelled(text) => self.text.matches(text).count(),
            Mark::Named(parts) => self
                .functions
                .iter()
                .filter(|function| parts.iter().any(|part| names_act(function, part)))
                .count(),
        }
    }

    fn define(&mut self, signature: &syn::Signature) {
        let name = signature.ident.to_string();
        let types = signature
            .inputs
            .iter()
            .filter_map(|input| match input {
                syn::FnArg::Typed(typed) => match &*typed.ty {
                    syn::Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
                    _ => None,
                },
                syn::FnArg::Receiver(_) => None,
            })
            .collect();
        self.parameters.push((name.clone(), types));
        self.functions.push(name);
    }

    fn take(&mut self, tokens: impl ToTokens) {
        self.text.push_str(&token_text::compact(&tokens));
    }
}

impl<'ast> Visit<'ast> for Items<'_> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        let attrs = match item {
            syn::Item::Fn(function) => &function.attrs,
            syn::Item::Mod(module) => &module.attrs,
            syn::Item::Impl(block) => &block.attrs,
            _ => return self.take(item),
        };
        if is_test(attrs) {
            return;
        }
        match item {
            syn::Item::Fn(function) => {
                self.define(&function.sig);
                self.take(function);
            }
            _ => syn::visit::visit_item(self, item),
        }
    }

    fn visit_item_impl(&mut self, block: &'ast syn::ItemImpl) {
        let projects_staged = block.trait_.as_ref().is_some_and(|(_, path, _)| {
            path.segments
                .last()
                .is_some_and(|last| self.staged_traits.iter().any(|name| last.ident == name))
        });
        if projects_staged {
            return self.take(block);
        }
        syn::visit::visit_item_impl(self, block);
    }

    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        if !is_test(&function.attrs) {
            self.define(&function.sig);
            self.take(function);
        }
    }

    fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
        if function.default.is_some() {
            self.define(&function.sig);
            self.take(function);
        }
    }

    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        self.take(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items_of<'a>(source: syn::File, staged_traits: &'a [String]) -> Items<'a> {
        let mut items = Items {
            staged_traits,
            ..Items::default()
        };
        items.visit_file(&source);
        items
    }

    #[test]
    fn participles_name_no_act() {
        assert!(names_act("specialize_body", "specialize"));
        assert!(names_act("respecialize", "specialize"));
        assert!(!names_act("is_specialized_view", "specialize"));
        assert!(!names_act("construct_activated", "activate"));
    }

    #[test]
    fn staged_trait_projections_are_no_definitions() {
        let traits = vec!["NumericStage".to_string()];
        let items = items_of(
            syn::parse_quote! {
                impl NumericStage for Guided { fn to_int32(&mut self) {} }
                impl Guided { fn to_int32(&mut self) {} }
            },
            &traits,
        );
        assert_eq!(items.count(&Mark::Function("to_int32")), 1);
    }

    #[test]
    fn taking_marks_the_parameter_type() {
        let items = items_of(
            syn::parse_quote! {
                fn widened(packed: Instr) {}
                fn widened(a: IntRange, b: IntRange) {}
            },
            &[],
        );
        assert_eq!(items.count(&Mark::Taking("widened", "Instr")), 1);
    }
}
