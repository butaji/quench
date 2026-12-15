//! Receivers proved direct objects once per value. A field access whose site proves one own flat entry
//! (`Decoded::ic`) leaves its receiver register holding a direct object on every edge out of it: its
//! inline-cache row's hit proved it, and a miss runs the site row and then the proof row, which leaves
//! the code unless the receiver is one (`plan::ic_plan`). A register keeps the value until it is written, so
//! a later access of it, or of a copy of it (`dst = src`), reached on every path through such an access,
//! needs neither the family test nor the record table test: one compare of the record's auxiliary word with
//! the entry's shape proves the shape and flat plain values (`Heap::IcKnownGet`, `Heap::IcKnownSet`), as a C
//! struct access over a tagged union costs. A loop's header joins the entry, where nothing is proved, and the
//! code is not resumed at a row a proof the body established reaches (`Decoded::relies`): a resume skips the
//! access. A proof the entry seed alone reaches needs no such gate: a resume stub re-runs the declared entry rows.

use super::*;
use super::arg_facts::{self, ArgFact, ArgFacts, ExactShape, Forget};
use quench_rows::guard::{Assumes, Cons, Nil, Shape};
use quench_rows::SiteFact;
use quench_runtime::bitset::BitSet;
use quench_runtime::staged::Form;
use quench_runtime::staged::ic::{form_of_layout, layout_shape};
use quench_runtime::typed_ir::LayoutSet;
use quench_facts::call_facts::ReturnFact;
use quench_rows::Lattice;

mod keys;
mod returns;
mod witness;
mod state;
mod transfer;
mod stores;
mod fixpoint;
mod settle;
use state::*;
use transfer::*;
use stores::*;
use settle::*;

pub use fixpoint::prove;
pub use transfer::receiver;
pub use transfer::surviving_receiver;

