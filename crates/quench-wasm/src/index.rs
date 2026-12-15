//! Index newtypes for the module's index spaces, so a type index cannot be passed where a
//! function index is expected. Raw numbers cross into quench-runtime only at its boundary.

macro_rules! index_newtype {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub(crate) struct $name(u32);

        impl $name {
            pub(crate) const fn new(raw: u32) -> Self {
                Self(raw)
            }

            pub(crate) const fn get(self) -> u32 {
                self.0
            }
        }
    };
}

index_newtype!(FuncIndex);
index_newtype!(TypeIndex);
index_newtype!(MemoryIndex);
index_newtype!(TableIndex);
