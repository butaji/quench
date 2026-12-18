//! The typed-array kinds and what each one is.

use super::Native;

pub use crate::staged::typed_array_catalog::TypedArrayKind;

/// The typed-array kinds, one row each: `(Kind, NativeVariant, "Name", width)`, in
/// [`TypedArrayKind`] order. `$m` is a callback called as `$m! { rows }`; the snapshot kind
/// encoding is generated from this list.
macro_rules! for_each_typed_array {
    ($m:ident) => {
        $m! {
            (Uint8, Uint8Array, "Uint8Array", 1),
            (Uint8Clamped, Uint8ClampedArray, "Uint8ClampedArray", 1),
            (Uint16, Uint16Array, "Uint16Array", 2),
            (Uint32, Uint32Array, "Uint32Array", 4),
            (Int8, Int8Array, "Int8Array", 1),
            (Int16, Int16Array, "Int16Array", 2),
            (Int32, Int32Array, "Int32Array", 4),
            (BigInt64, BigInt64Array, "BigInt64Array", 8),
            (BigUint64, BigUint64Array, "BigUint64Array", 8),
            (Float16, Float16Array, "Float16Array", 2),
            (Float32, Float32Array, "Float32Array", 4),
            (Float64, Float64Array, "Float64Array", 8),
        }
    };
}
pub(crate) use for_each_typed_array;

#[quench_macros::test_visible]
/// What one typed-array kind is: its constructor intrinsic, its embedder brand, that
/// constructor's name and the element width in bytes.
pub struct TypedArrayRow {
    pub(crate) kind: TypedArrayKind,
    pub(crate) native: Native,
    pub(crate) brand: crate::BuiltinBrand,
    pub(crate) name: crate::bytecode::Atom,
    pub(crate) width: usize,
}

/// `TYPED_ARRAYS` and the constructor predicate, generated from [`for_each_typed_array`].
macro_rules! typed_array_rows {
    ($(($kind:ident, $native:ident, $name:literal, $width:literal)),* $(,)?) => {
        /// The typed-array kinds, one row each, in [`TypedArrayKind`] order.
        pub const TYPED_ARRAYS: [TypedArrayRow; TypedArrayKind::COUNT] = [$(
            TypedArrayRow {
                kind: TypedArrayKind::$kind,
                native: Native::$native,
                brand: crate::BuiltinBrand::$native,
                name: crate::vm::static_atoms::atom($name),
                width: $width,
            },
        )*];

        impl Native {
            /// Whether this is the constructor of one typed-array kind (not `%TypedArray%`).
            #[inline]
            pub(crate) const fn is_typed_array_kind_constructor(self) -> bool {
                matches!(self, $(Self::$native)|*)
            }
        }
    };
}
for_each_typed_array!(typed_array_rows);

const _: () = {
    let mut index = 0;
    while index < TypedArrayKind::COUNT {
        assert!(
            TYPED_ARRAYS[index].kind as usize == index,
            "typed-array rows follow kind order"
        );
        assert!(
            TYPED_ARRAYS[index].width == TYPED_ARRAYS[index].kind.width(),
            "typed-array row widths match the kind's"
        );
        index += 1;
    }
};

impl TypedArrayKind {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn is_bigint(self) -> bool {
        matches!(self, Self::BigInt64 | Self::BigUint64)
    }

    /// Element copies and species results must stay within one content type.
    pub(crate) const fn same_content_type(self, other: Self) -> bool {
        self.is_bigint() == other.is_bigint()
    }

    pub(crate) const fn byte_length(self, length: usize) -> Option<usize> {
        length.checked_mul(self.width())
    }

    /// For a kind of 8-, 16- or 32-bit integers, whether they are signed: a Number such a
    /// kind stores is reduced modulo its width (except Uint8Clamped's, which clamps), so an
    /// integer of another such kind converts to its low bytes. `None` for the others.
    pub(crate) const fn integer_signed(self) -> Option<bool> {
        match self {
            Self::Uint8 | Self::Uint8Clamped | Self::Uint16 | Self::Uint32 => Some(false),
            Self::Int8 | Self::Int16 | Self::Int32 => Some(true),
            Self::BigInt64 | Self::BigUint64 | Self::Float16 | Self::Float32 | Self::Float64 => {
                None
            }
        }
    }

    /// Whether `Atomics.wait` and `Atomics.notify` accept the kind.
    pub(crate) const fn is_waitable(self) -> bool {
        matches!(self, Self::Int32 | Self::BigInt64)
    }

    /// The constructor's name, which is also the kind's class name.
    pub(crate) const fn name(self) -> crate::bytecode::Atom {
        TYPED_ARRAYS[self as usize].name
    }

    /// The constructor intrinsic.
    pub(crate) const fn native(self) -> Native {
        TYPED_ARRAYS[self as usize].native
    }

    /// The kind whose constructor intrinsic is `native`.
    pub(crate) fn of_constructor(native: Native) -> Option<Self> {
        TYPED_ARRAYS
            .iter()
            .find(|row| row.native == native)
            .map(|row| row.kind)
    }
}
