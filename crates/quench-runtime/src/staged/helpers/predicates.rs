//! The predicates a chain's `when TEST` reads, inventoried against the staged rows they project.
//!
//! A predicate that is a pure check over words or shape facts already has its staged row, and the
//! interpreter's `concrete_*` wrapper is that row's Concrete body; a chain calls the row. The
//! predicates below are left in the interpreter because they read interpreter-only state (lane
//! frames, VM shape tables) or decode static bytecode, not runtime words.
//!
//! Projected (staged row → Concrete wrapper):
//! - `admit_room` / `room_fits` (`call.rs`) → `concrete_fits`, and `room_admits_in_lane`'s test
//! - `admit_construct`, `admit_construct_run` (`call_construct.rs`) → `concrete_admits_construct[_run]`
//! - `admit_activation` (`call_activation.rs`) → `concrete_admits_activation`
//! - `admit_callback` (`call_callback.rs`) → `concrete_admit_callback`
//! - `admits_returning_call` (`call_complete.rs`) → `concrete_admits_returning_call`
//! - `admits_target_program` (`call_body.rs`) → `concrete_admits_target_program`
//! - `store_admitted` (`slot_store.rs`) → the store gate of the frame's `stores` guard
//!
//! Left (interpreter-only, listed for the interpreter thread):
//! - `admits_window_in_lane`'s `activation_room_in_lane` half: reads the lane's activation stack
//! - `private_shape_cacheable` (`vm/private_slots.rs`): reads `shape_is_dictionary` and
//!   `owned_shape_edits_in_place`, VM shape tables with no staged layout
//! - `record_brand_shape` (`vm/private_site_home/site_homes.rs`): a write to the site-home table, not a guard
//! - `typed_site_kind`, `entry_kind` (`dispatch_fast/field_sites.rs`): decode of static site bytes
//! - `call_fits_in_lane`, `returned_value_fits`, `construction_fits_in_lane` (`handlers_and_fits.rs`):
//!   decode of static opcode traits
//! - `family_helpers::admits`: decodes a direct-run record's words through the engine's operation table
//! - `admits_row` (`lane_frame/fields.rs`): static opcode traits
//! - `admits_callback` (`prepared_entries.rs`): reads the lane stack's live counts
//!
//! No new staged row was added: every pure word check above already had one.
