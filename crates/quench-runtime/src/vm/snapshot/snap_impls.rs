//! How the VM's identity types are written to and read from a snapshot.
use super::*;
use crate::bytecode::{Atom, Register};
use crate::snapshot::snap_via_enum;
use quench_rows::{ShapeId, SlotIndex};

mod shape_records;
pub(super) use shape_records::{SHAPE_RECORD, shape_of_record, shape_record};

/// `Snap` for an id that is one raw integer: written as `$get` of it, read back through `$make`.
macro_rules! snap_raw {
    ($($ty:ty, $int:ident, $get:ident, $make:ident;)*) => {$(
        impl Snap for $ty {
            fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
                writer.$int(self.$get());
                Ok(())
            }
            fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
                Ok(Self::$make(reader.$int()?))
            }
        }
    )*};
}

/// `Snap` for a wrapper whose only field is itself `Snap`: it snaps as that field.
macro_rules! snap_newtype {
    ($($ty:ty;)*) => {$(
        impl Snap for $ty {
            fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
                self.0.snap(writer)
            }
            fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
                Ok(Self(Snap::unsnap(reader)?))
            }
        }
    )*};
}

snap_raw! {
    ShapeId, u32, raw, from_raw;
    SlotIndex, u32, word, from_word;
    ProgramId, u32, raw, from_raw;
    Atom, u32, raw, from_raw;
    Register, u16, raw, from_raw;
}

snap_newtype! {
    WellKnownSymbols;
    IntlRealmIntrinsics;
}

impl Snap for Native {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_snapshot(writer);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Self::read_snapshot(reader)
    }
}

impl Snap for JsString {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_snapshot(writer);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Self::read_snapshot(reader)
    }
}

/// `PropertyKey` tags, in declaration order.
mod property_key_tag {
    pub(super) const STRING: u8 = 0;
    pub(super) const SYMBOL: u8 = 1;
    pub(super) const PRIVATE: u8 = 2;
}

impl Snap for property_key::PropertyKey {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        match *self {
            Self::String(atom) => {
                writer.u8(property_key_tag::STRING);
                writer.u32(atom.raw());
            }
            Self::Symbol(symbol) => {
                writer.u8(property_key_tag::SYMBOL);
                writer.value(symbol);
            }
            Self::Private(home, atom) => {
                writer.u8(property_key_tag::PRIVATE);
                writer.value(home);
                writer.u32(atom.raw());
            }
        }
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(match reader.u8()? {
            property_key_tag::STRING => Self::String(Atom::from_raw(reader.u32()?)),
            property_key_tag::SYMBOL => Self::Symbol(reader.value()?),
            property_key_tag::PRIVATE => {
                Self::Private(reader.value()?, Atom::from_raw(reader.u32()?))
            }
            _ => return Err(SnapshotError("invalid snapshot property key".into())),
        })
    }
}

crate::snapshot::snap_struct!(PropertyAttributes { [writable, enumerable, configurable, accessor]; getter, setter });
crate::snapshot::snap_struct!(ShapeAttributes { [writable, enumerable, configurable, accessor]; accessors });
crate::snapshot::snap_struct!(DataAttributes { [writable, enumerable, configurable]; });
crate::snapshot::snap_struct!(ArgumentsObjectTemplate {
    anchor,
    length_slot,
    callee_slot,
    iterator_slot
});
crate::snapshot::snap_struct!(IteratorRealmPrototypes {
    helper,
    wrapper,
    generator,
    async_generator
});
crate::snapshot::snap_struct!(ErrorRealmIntrinsics {
    host_formatter,
    constructor,
    stack_getter,
    stack_setter,
    call_sites,
});
crate::snapshot::snap_struct!(CallSiteIntrinsics { constructor, prototype });
crate::snapshot::snap_struct!(PrivateHomeKey {
    environment,
    program,
    function,
    name
});
crate::snapshot::snap_struct!(RuntimeAtoms {
    lexical_this,
    new_target,
    regexp_exec,
    regexp_flags,
    last_index,
    regexp_flag_accessors,
    then,
    constructor,
    value_of,
    to_string,
    next,
    name,
    empty,
    value,
    done,
    iterator_return,
    writable,
    enumerable,
    configurable,
    get,
    set,
    bound_target,
    bound_this,
    bound_args,
    copy_within,
    proxy_traps,
});
crate::snapshot::snap_struct!(RealmIntrinsics {
    arguments_objects,
    iterator_prototypes,
    builtin_prototypes,
    function_constructors,
    promise_constructors,
    error_intrinsics,
    regexp_intrinsics,
    intl,
});

crate::snapshot::snapshot_enum!(dictionary_trigger: DictionaryTrigger {
    PropertyCount, DeletionPattern, PrototypeUse, ModuleNamespace,
});

snap_via_enum! { DictionaryTrigger => dictionary_trigger; }

