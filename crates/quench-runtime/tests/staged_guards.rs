//! The one-semantics guards, as an integration test so they run against the built layers
//! (`quench-layers`): which opcodes the staged layer decodes and that every tier derives from it
//! (`coverage`), and that the staged rows and the typed IR observe no host (`projection_purity`).
//! Each reads source text; no count is held to a recorded baseline.
extern crate quench_layers;

#[path = "../../build_input.rs"]
mod build_input;
#[path = "staged_guards/coverage.rs"]
mod coverage;
#[path = "staged_guards/knob_fact.rs"]
mod knob_fact;
#[path = "staged_guards/projection_purity.rs"]
mod projection_purity;
