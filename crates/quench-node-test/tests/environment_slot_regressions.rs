//! Captured bindings of a frame, read, written and opened in its own locals or its environment
//! (`env_frames::uncaptured_local`, `open_environment_slot_in_lane`), against Node.

mod support;

use support::matches_node;

/// Warmed reads and writes of captured `let`s before a closure is made, dead-zone reads, sloppy
/// `arguments` aliasing, assignments to a function's own name and per-iteration loop bindings print
/// what Node prints.
#[test]
fn uncaptured_environment_slots_keep_binding_semantics() {
    matches_node(include_str!("../../../tests/lanes/uncaptured-environment-slots.js"));
}

/// Captured per-iteration block bindings opened in place keep each iteration's copy, the dead zone
/// before their declaration and `const` reassignment errors.
#[test]
fn opened_environment_slots_keep_binding_semantics() {
    matches_node(include_str!("../../../tests/lanes/env-defines.js"));
}

/// A strict activation's captured block binding reopens its dead zone in the environment each
/// iteration, after the capture moved it out of the frame's locals.
#[test]
fn strict_iteration_bindings_reopen_their_dead_zone() {
    matches_node(include_str!("../../../tests/lanes/strict-iteration-tdz.js"));
}

/// Closures at different depths taking turns read and write outer captures through their linked
/// chains (`lane_reads::linked_capture`), keeping per-iteration copies and the dead zone.
#[test]
fn alternating_capture_depths_read_through_linked_chains() {
    matches_node(include_str!("../../../tests/lanes/alternating-capture-depths.js"));
}
