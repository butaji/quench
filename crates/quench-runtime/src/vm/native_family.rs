//! Native families: the sub-enums of `Native` that each dispatch routes its members through.

/// Declares a family enum of the members named by `variant => Native` pairs. The generated
/// `of` returns the member a `Native` is, or `None` for every other native; `native` gives the
/// `Native` a member is; `ALL` lists the members in declaration order.
macro_rules! native_family {
    ($(#[$meta:meta])* $vis:vis $name:ident { $($variant:ident => $native:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq)]
        $vis enum $name {
            $($variant),*
        }

        impl $name {
            /// Every member of the family, in declaration order.
            pub(in crate::vm) const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The member `native` is, if it is one of this family's natives.
            pub(in crate::vm) fn of(native: crate::heap::Native) -> Option<Self> {
                match native {
                    $(crate::heap::Native::$native => Some(Self::$variant),)*
                    _ => None,
                }
            }

            /// The `Native` this member is.
            pub(in crate::vm) fn native(self) -> crate::heap::Native {
                match self {
                    $(Self::$variant => crate::heap::Native::$native),*
                }
            }
        }
    };
}

pub(crate) use native_family;
