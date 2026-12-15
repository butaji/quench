//! Single-authority contract generator for engine calls (`engine_calls` and `engine_calls2`).
//! Generates the `extern "Rust"` declarations and test stubs (via `layer_hooks::engine_hooks!`),
//! the checked `pub mod signatures` aliases, traits with `impl` blocks, and free forwarders from
//! one entry table.

macro_rules! define_engine_contract {
    (
        extern_only {
            $(
                $(#[$ext_meta:meta])*
                $ext_safety:ident fn $ext_sym:ident($($ext_arg:ident: $ext_ty:ty),* $(,)?) $(-> $ext_ret:ty)?
                    $(=> $ext_sig:ty)?;
            )*
        }
        traits {
            $(
                $(#[$trait_doc:meta])*
                trait $trait_name:ident for $target_ty:ty {
                    $(extra_trait { $($extra_trait:tt)* })?
                    $(extra_impl { $($extra_impl:tt)* })?
                    mut_methods {
                        $(
                            $(#[$m_doc:meta])*
                            $m_safety:ident fn $m_name:ident => $m_sym:ident($($m_arg:ident: $m_ty:ty),* $(,)?) $(-> $m_ret:ty)?;
                        )*
                    }
                    ref_methods {
                        $(
                            $(#[$r_doc:meta])*
                            $r_safety:ident fn $r_name:ident => $r_sym:ident($($r_arg:ident: $r_ty:ty),* $(,)?) $(-> $r_ret:ty)?;
                        )*
                    }
                    assoc_methods {
                        $(
                            $(#[$a_doc:meta])*
                            $a_safety:ident fn $a_name:ident => $a_sym:ident($($a_arg:ident: $a_ty:ty),* $(,)?) $(-> $a_ret:ty)?;
                        )*
                    }
                }
            )*
        }
        free {
            $(
                $(#[$f_doc:meta])*
                $f_safety:ident fn $f_name:ident => $f_sym:ident($($f_arg:ident: $f_ty:ty),* $(,)?) $(-> $f_ret:ty)?;
            )*
        }
    ) => {
        crate::vm::layer_hooks::engine_hooks! {
            $($(#[$ext_meta])* $ext_safety fn $ext_sym($($ext_arg: $ext_ty),*) $(-> $ext_ret)?;)*
            $($(
                $m_safety fn $m_sym(this: &mut $target_ty, $($m_arg: $m_ty),*) $(-> $m_ret)?;
            )*)*
            $($(
                $r_safety fn $r_sym(this: &$target_ty, $($r_arg: $r_ty),*) $(-> $r_ret)?;
            )*)*
            $($(
                $a_safety fn $a_sym($($a_arg: $a_ty),*) $(-> $a_ret)?;
            )*)*
            $($f_safety fn $f_sym($($f_arg: $f_ty),*) $(-> $f_ret)?;)*
        }

        $(
            $(#[$trait_doc])*
            pub trait $trait_name {
                $($($extra_trait)*)?
                $(
                    define_engine_contract!(@trait_sig [$(#[$m_doc])*] $m_safety $m_name (&mut self $(, $m_arg: $m_ty)*) $(-> $m_ret)?);
                )*
                $(
                    define_engine_contract!(@trait_sig [$(#[$r_doc])*] $r_safety $r_name (&self $(, $r_arg: $r_ty)*) $(-> $r_ret)?);
                )*
                $(
                    define_engine_contract!(@trait_sig [$(#[$a_doc])*] $a_safety $a_name ($($a_arg: $a_ty),*) $(-> $a_ret)?);
                )*
            }

            impl $trait_name for $target_ty {
                $($($extra_impl)*)?
                $(
                    define_engine_contract!(@impl_fn $m_safety $m_name $m_sym (&mut self $(, $m_arg: $m_ty)*) (self $(, $m_arg)*) $(-> $m_ret)?);
                )*
                $(
                    define_engine_contract!(@impl_fn $r_safety $r_name $r_sym (&self $(, $r_arg: $r_ty)*) (self $(, $r_arg)*) $(-> $r_ret)?);
                )*
                $(
                    define_engine_contract!(@impl_fn $a_safety $a_name $a_sym ($($a_arg: $a_ty),*) ($($a_arg),*) $(-> $a_ret)?);
                )*
            }
        )*

        $(
            define_engine_contract!(@free_fn [$(#[$f_doc])*] $f_safety $f_name $f_sym ($($f_arg: $f_ty),*) ($($f_arg),*) $(-> $f_ret)?);
        )*

        /// The type of each engine entry, which its definition is checked against.
        pub mod signatures {
            use super::*;
            $(
                define_engine_contract!(@ext_sig [$(#[$ext_meta])*] $ext_safety $ext_sym ($($ext_ty),*) $(-> $ext_ret)? $(=> $ext_sig)?);
            )*
            $($(
                #[allow(non_camel_case_types)]
                pub type $m_sym = define_engine_contract!(@sig_ty $m_safety (&mut $target_ty, $($m_ty),*) $(-> $m_ret)?);
                const _: signatures::$m_sym = super::$m_sym;
            )*)*
            $($(
                #[allow(non_camel_case_types)]
                pub type $r_sym = define_engine_contract!(@sig_ty $r_safety (&$target_ty, $($r_ty),*) $(-> $r_ret)?);
                const _: signatures::$r_sym = super::$r_sym;
            )*)*
            $($(
                #[allow(non_camel_case_types)]
                pub type $a_sym = define_engine_contract!(@sig_ty $a_safety ($($a_ty),*) $(-> $a_ret)?);
                const _: signatures::$a_sym = super::$a_sym;
            )*)*
            $(
                #[allow(non_camel_case_types)]
                pub type $f_sym = define_engine_contract!(@sig_ty $f_safety ($($f_ty),*) $(-> $f_ret)?);
                const _: signatures::$f_sym = super::$f_sym;
            )*
        }
    };

    (@trait_sig [$(#[$doc:meta])*] safe $name:ident ($($sig_args:tt)*) $(-> $ret:ty)?) => {
        $(#[$doc])*
        fn $name($($sig_args)*) $(-> $ret)?;
    };
    (@trait_sig [$(#[$doc:meta])*] unsafe $name:ident ($($sig_args:tt)*) $(-> $ret:ty)?) => {
        $(#[$doc])*
        unsafe fn $name($($sig_args)*) $(-> $ret)?;
    };

    (@impl_fn safe $name:ident $sym:ident ($($sig_args:tt)*) ($($call_args:tt)*) $(-> $ret:ty)?) => {
        #[inline]
        fn $name($($sig_args)*) $(-> $ret)? {
            $sym($($call_args)*)
        }
    };
    (@impl_fn unsafe $name:ident $sym:ident ($($sig_args:tt)*) ($($call_args:tt)*) $(-> $ret:ty)?) => {
        #[inline]
        unsafe fn $name($($sig_args)*) $(-> $ret)? {
            // SAFETY: the caller upholds the trait method's contract, which matches this entry's.
            unsafe { $sym($($call_args)*) }
        }
    };

    (@free_fn [$(#[$doc:meta])*] safe $name:ident $sym:ident ($($sig_args:tt)*) ($($call_args:tt)*) $(-> $ret:ty)?) => {
        $(#[$doc])*
        #[inline]
        pub fn $name($($sig_args)*) $(-> $ret)? {
            $sym($($call_args)*)
        }
    };
    (@free_fn [$(#[$doc:meta])*] unsafe $name:ident $sym:ident ($($sig_args:tt)*) ($($call_args:tt)*) $(-> $ret:ty)?) => {
        $(#[$doc])*
        #[inline]
        pub unsafe fn $name($($sig_args)*) $(-> $ret)? {
            // SAFETY: the caller upholds the forwarder's contract, which matches this entry's.
            unsafe { $sym($($call_args)*) }
        }
    };

    (@ext_sig [$(#[$m:meta])*] $safety:ident $sym:ident ($($ty:ty),*) $(-> $ret:ty)? => $sig:ty) => {
        $(#[$m])*
        #[allow(non_camel_case_types)]
        pub type $sym = $sig;
        $(#[$m])*
        const _: signatures::$sym = super::$sym;
    };
    (@ext_sig [$(#[$m:meta])*] $safety:ident $sym:ident ($($ty:ty),*) $(-> $ret:ty)?) => {
        $(#[$m])*
        #[allow(non_camel_case_types)]
        pub type $sym = define_engine_contract!(@sig_ty $safety ($($ty),*) $(-> $ret)?);
        $(#[$m])*
        const _: signatures::$sym = super::$sym;
    };

    (@sig_ty safe ($($ty:ty),* $(,)?) $(-> $ret:ty)?) => {
        fn($($ty),*) $(-> $ret)?
    };
    (@sig_ty unsafe ($($ty:ty),* $(,)?) $(-> $ret:ty)?) => {
        unsafe fn($($ty),*) $(-> $ret)?
    };
}

pub(super) use define_engine_contract;
