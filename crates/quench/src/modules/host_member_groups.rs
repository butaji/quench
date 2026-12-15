//! Member groups: a host family's members split into narrower enums, one per handler, so each
//! handler matches only the members it implements.

/// Declare the groups of a member enum `$src`. Each group `$sub` is an enum of its members; the
/// `$group` enum wraps each group in its variant `$variant`, and `$group::of` classifies every
/// member of `$src` into exactly one group.
macro_rules! member_groups {
    (
        enum $group:ident for $src:ident {
            $($variant:ident($sub:ident) => [$($member:ident),+ $(,)?]),+ $(,)?
        }
    ) => {
        $(
            #[derive(Clone, Copy, PartialEq, Eq)]
            pub(crate) enum $sub { $($member),+ }
        )+

        #[derive(Clone, Copy)]
        pub(crate) enum $group { $($variant($sub)),+ }

        impl $group {
            /// The group `member` belongs to.
            pub(crate) fn of(member: $src) -> Self {
                match member {
                    $($($src::$member => Self::$variant($sub::$member),)+)+
                }
            }
        }
    };
}
pub(crate) use member_groups;
