//! Native families: the sub-enums of `Native` that each dispatch routes its members through.

/// Declares a family enum of the members named by `variant => Native` pairs. The generated
/// `of` returns the member a `Native` is, or `None` for every other native; `native` gives the
/// `Native` a member is.
#[macro_export]
macro_rules! native_family {
    ($(#[$meta:meta])* $vis:vis $name:ident { $($variant:ident => $native:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq)]
        $vis enum $name {
            $($variant),*
        }

        impl $name {
            /// The member `native` is, if it is one of this family's natives.
            pub fn of(native: $crate::library_surface::Native) -> Option<Self> {
                match native {
                    $($crate::library_surface::Native::$native => Some(Self::$variant),)*
                    _ => None,
                }
            }

            /// The `Native` this member is.
            pub fn native(self) -> $crate::library_surface::Native {
                match self {
                    $(Self::$variant => $crate::library_surface::Native::$native),*
                }
            }
        }
    };
}

pub(crate) use native_family;
