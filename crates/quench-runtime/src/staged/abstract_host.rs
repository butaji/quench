//! The host objects a closed program reads its input through, as sites of the solve: `process`
//! and its `argv`, an array of the run's argument strings. They are the program's edges: what the
//! solve knows of them is what the host guarantees (each argument is a string; there are at least
//! the executable's and the entry's), so a value read from them is typed at the edge and trusted
//! past it.

use super::Allocation;
use super::abstract_frame::Slot;
use super::abstract_objects::{ELEMENTS, Position};
use super::abstract_stage::Abstract;
use super::abstract_word::AbstractWord;
use crate::ValueType;
use crate::typed_ir::{IntRange, Type};

/// A host object the solve models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostObject {
    /// `process`.
    Process,
    /// `process.argv`.
    Arguments,
}

/// The host globals, by name.
const HOST_GLOBALS: [(&str, HostObject); 1] = [("process", HostObject::Process)];

/// The fewest elements `process.argv` holds: the executable's path and the entry's.
const LEAST_ARGUMENTS: i64 = 2;

impl Abstract {
    /// The host object every record of `site` is, where its site is a host object's.
    pub fn host(&self, site: super::abstract_stage::Site) -> Option<HostObject> {
        match self.sites.get(site as usize)?.0 {
            Position::Host(object) => Some(object),
            _ => None,
        }
    }

    /// The host object global `name` names, if the host binds one there.
    pub(super) fn host_global(&mut self, name: &str) -> Option<Slot> {
        let &(_, object) = HOST_GLOBALS.iter().find(|(global, _)| *global == name)?;
        Some(self.host_object(object))
    }

    /// The host object `object` as a value: its one site's record.
    pub(super) fn host_object(&mut self, object: HostObject) -> Slot {
        let allocation = match object {
            HostObject::Process => Allocation::Empty,
            HostObject::Arguments => Allocation::Array {
                length: 0,
                numbers: false,
                one_based: false,
            },
        };
        let site = self.site_at(Position::Host(object), allocation);
        if object == HostObject::Arguments {
            let text = Slot::of_type(Type::language(ValueType::String));
            self.objects.cells.entry((site, ELEMENTS)).or_insert(text);
        }
        let value = self.record_of(site, AbstractWord::TOP);
        Slot {
            value,
            ty: Type::language(ValueType::Object),
        }
    }

    /// What host object `object` holds as `name`: `process.argv`, and `argv.length`.
    pub(super) fn host_own(&mut self, object: HostObject, name: &str) -> Option<Slot> {
        match (object, name) {
            (HostObject::Process, "argv") => Some(self.host_object(HostObject::Arguments)),
            (HostObject::Arguments, "length") => {
                IntRange::bounds(LEAST_ARGUMENTS, i64::from(i32::MAX)).map(Slot::of_ints)
            }
            _ => None,
        }
    }
}
