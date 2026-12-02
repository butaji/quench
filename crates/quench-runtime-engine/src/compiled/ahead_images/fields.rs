//! The field reads an ahead lane body guesses the shape of from the closed world, where a JIT body
//! reads its site's observed shapes (`Vm::unit_fields_in_lane`): a read of name `atom` guesses the
//! constructed functions whose bodies store a field of that name into `this` (`this_fields`), up to
//! `GUESSED_SHAPES` of them, each as the shape its construction makes (`ShapeRecipe`: the function's `prototype`, then those
//! fields in store order), and reads the field's slot in it. The guard names the shape by its
//! symbol (`Symbol::GuardShape`), which the loader resolves to the shape's id, or to an id no
//! record has where the VM builds none or the slot's words are not tagged values. A guess is
//! never an observation: a miss asks the VM's caches (`NativeFieldLoad::probes_misses`), so a wrong
//! guess costs a compare, never a leave. A store of the name takes the same shapes, with the one
//! class of value every store of the name in the program writes (`AotFacts::field_type`): an int32,
//! a direct object or `null`, or any tagged word. The loader admits the slot to that class, so the
//! store is one arm whose slot holds what it writes, and a miss takes the VM's store as before. A
//! read of a field of one class reads it as that class (`GuardAccess::ReadInt32`,
//! `GuardAccess::ReadReference`) under the slot's dependency, the fact proven where the slot is
//! written: its miss leaves (`NativeFieldLoad::probes_misses`), so the value it defines keeps it.
#[allow(unused_imports)]
use crate::ext_traits::*;
