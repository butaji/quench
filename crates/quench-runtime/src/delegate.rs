//! Forwarding `Deref` impls: a newtype whose view is one of its fields.

/// Implements `Deref` for `$ty` as a view of its `$field`. The `mut` form also implements
/// `DerefMut` over the same field.
#[macro_export]
macro_rules! delegate_deref {
    ($ty:ty => $target:ty, $field:tt) => {
        impl std::ops::Deref for $ty {
            type Target = $target;

            #[inline]
            fn deref(&self) -> &$target {
                &self.$field
            }
        }
    };
    (mut $ty:ty => $target:ty, $field:tt) => {
        $crate::delegate_deref!($ty => $target, $field);

        impl std::ops::DerefMut for $ty {
            #[inline]
            fn deref_mut(&mut self) -> &mut $target {
                &mut self.$field
            }
        }
    };
}
