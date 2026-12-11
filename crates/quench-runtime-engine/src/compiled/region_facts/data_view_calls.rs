//! The DataView getters and setters of fixed-width elements a body calls by identity (`native_calls`), run inline on
//! their staged rows (`staged::data_view`) over the view's bytes. Each call proves its receiver's view from the record
//! (`prove_data_view`), and a record the VM has not published is published on the call's slow arm, as a typed array's
//! is (`LaneHelper::TypedArrayView`). Anything the rows leave to the VM (a range error, a detached buffer, a big-endian
//! float, a value that is no Number, an endianness that is no Boolean) leaves at the call before it changes anything.

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::tier_surface::Native;

/// The arguments a DataView setter takes: its offset and its value.
const SETTER_ARGUMENTS: u16 = 2;

/// Each DataView getter and setter of a fixed-width element (not Float16 or BigInt), with whether it sets.
const CALLS: [(Native, bool); 16] = [
    (Native::DataViewGetInt8, false),
    (Native::DataViewGetUint8, false),
    (Native::DataViewGetInt16, false),
    (Native::DataViewGetUint16, false),
    (Native::DataViewGetInt32, false),
    (Native::DataViewGetUint32, false),
    (Native::DataViewGetFloat32, false),
    (Native::DataViewGetFloat64, false),
    (Native::DataViewSetInt8, true),
    (Native::DataViewSetUint8, true),
    (Native::DataViewSetInt16, true),
    (Native::DataViewSetUint16, true),
    (Native::DataViewSetInt32, true),
    (Native::DataViewSetUint32, true),
    (Native::DataViewSetFloat32, true),
    (Native::DataViewSetFloat64, true),
];

/// A DataView getter or setter of a fixed-width element, by its element kind and direction.
#[derive(Clone, Copy)]
pub(crate) struct DataViewCall {
    setter: bool,
}

impl DataViewCall {
    /// The getter or setter `native` is, where it reads or writes a fixed-width element (not Float16 or BigInt).
    pub(crate) fn of(native: Native) -> Option<Self> {
        CALLS
            .iter()
            .find(|(call, _)| *call == native)
            .map(|&(_, setter)| Self { setter })
    }

    /// The arguments the call takes at least: an offset, and for a setter the value after it.
    pub(crate) const fn required(self) -> u16 {
        if self.setter { SETTER_ARGUMENTS } else { 1 }
    }

    /// Whether a call passing `count` arguments runs inline: the required ones, and the endianness flag after them.
    pub(crate) const fn accepts(self, count: u16) -> bool {
        count == self.required() || count == self.required() + 1
    }
}
