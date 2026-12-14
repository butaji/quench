//! Module bindings in the abstract solver: what a body's import read and export write touch today, and
//! what a cell for an exported `let`/`var` must join. Investigation only; not yet a module item.
//!
//! Compiler (crates/quench-runtime/src/compile):
//! - An import's local is linked by the module, not by a binding in the body. `module_link_plan`
//!   (compile/static_module_analysis.rs:277-300) splits the import locals that are re-exported into
//!   `ModuleLinkPlan::reexports`; the rest stay locals. The plan and the imports are carried as
//!   `ModuleImportBinding { source, phase, imported, local }` and `ModuleLinkPlan { locals, reexports,
//!   hoisted_functions }` (bytecode/module_records.rs:10-24).
//! - `Function::module_environment_slots` (bytecode/function_globals.rs:120-132) names the environment
//!   slots that the link plan and the imports' local names take. `finish.rs:253` calls it when a module
//!   is finished, so those locals live in the module environment and are not frame registers.
//! - No opcode is named for an import read. The emitted read is a plain identifier load: an
//!   environment slot (`LoadEnvLocal` / `StoreEnvLocal`, bytecode/opcode_rows.rs:49-50) or, from a nested
//!   function, a script-top-level lexical by declaration index (`LoadGlobalLexical` /
//!   `StoreGlobalLexical`, opcode_rows.rs:62-63; compile/ast/expression/atom_loads.rs:56-75). Which of the
//!   two an import read takes was not confirmed in this pass; the root-lexical path is the likelier one
//!   for a module body's top-level names. `LoadImportMeta` (opcode_rows.rs:67) is the only module-specific
//!   opcode found.
//!
//! Solver (crates/quench-runtime/src/staged):
//! - `effects.rs:273` gives `LoadEnvLocal` / `StoreEnvLocal` and `effects.rs:278` gives
//!   `GlobalLexicalLoad` / `GlobalLexicalStore` `Effects::ANY`. An opcode with no row in the solver is
//!   therefore an unknown read: its result is not a fact, and every heap cell it could reach is clobbered.
//! - `abstract_prefix.rs:31-32` lists `LoadCapture` and `LoadEnvLocal` as prefix operations.
//! - `names/globals.rs:111-145`: `global_lexical_load` answers from the frame only when
//!   `GlobalFrame::global_lexical_declared` proves the declaration initialized; otherwise it falls back to
//!   the VM's by-name read (`host_name`). `global_lexical_store` writes through
//!   `global_lexical_assign` only for an initialized, mutable binding; a declaration's own initialization
//!   and every other store go to the VM.
//! - `abstract_bindings.rs:19-22`: `Binding { Slot { owner, slot }, Name(Atom) }` is the cell identity.
//!   `abstract_bindings.rs:26-35`: `Stored { Binding, Local(u16), Captured(Binding), Field }` is what a read
//!   may use as its address. `Stored::shared` (abstract_bindings.rs:41-44) keeps `Binding` and `Field`
//!   across a synchronous call; `Local` and `Captured` expire there.
//! - `abstract_bindings/scopes.rs:109` builds `Binding::Slot`, and `scopes.rs:123` matches it.
//!
//! What a module binding needs (the design for the following steps):
//! - A new `Binding::Module { file, slot }` whose cell joins every store from the exporting body. Its
//!   import reads return the cell's contents. A read through another file's import is a `Stored::Binding`
//!   of that cell when the exporting body must-store the slot before its exit, which the body's exit
//!   frame `stored` records. Otherwise the read is not definitely initialized.
//! - Re-runs are meant to use the solver's `watch` / `changed` to re-solve a body when a joined cell changes.
//!   Those names were not read in this pass; confirm them before relying on them.
//! - Resolved (coordinator read): `module_environment_slots` puts imports and exported locals in the
//!   module environment, so a body reads them as environment slots (`LoadEnvLocal`/`StoreEnvLocal`),
//!   and the linker makes an importer slot and its exporter slot one cell (a live binding).
//! - Gaps: the compiler does not say which environment-or-lexical opcode an import read takes (above),
//!   so the solver row for that opcode must be chosen from the compiled code, not assumed.
