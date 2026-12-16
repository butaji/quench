//! The ids a program set numbers: a text's and a constant's, global across the files of the set. Only the set
//! (`ProgramSet`) makes one from a file's index; every other reader takes the id it is given.

use quench_edge::Id;
use quench_edge::id::{Constant, Text};

/// A string's id in the set's text table. Ids are global: only file 0's are its pool indices.
pub type TextId = Id<Text>;

/// A constant's id in the set's constant table. An id names the constant of the file that holds its pool index, so
/// it decodes under that file's context (`ProgramSet::constant_at`).
pub type ConstantId = Id<Constant>;
