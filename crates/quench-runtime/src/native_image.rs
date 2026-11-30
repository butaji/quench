//! Compiler-owned linked program catalogs, independent of the embedding host.

/// One compiler-owned UTF-8 pool; all ranges retain their exact original text.
#[macro_export]
macro_rules! linked_source_pool {
    ($lookup:ident, $path:literal) => {
        const fn $lookup(start: usize, len: usize) -> &'static str {
            const TEXT: &str = include_str!($path);
            TEXT.split_at(start).1.split_at(len).0
        }
    };
}

/// Bind the compiler's metadata and static entry tables for an explicit host. The
/// generated invocation contains only data; this macro owns the loading rules.
#[macro_export]
macro_rules! linked_native_sources {
    (host $host:ty; entry $entry:ident: $entry_symbol:ident => ($entry_link:literal, $entry_metadata:literal);
     resolver $resolve:ident {
         $($symbol:ident => ($link:literal, $metadata:literal, $name:literal, [$($part:expr),*] $(, source $source:expr)?),)*
     } $(errors {
         $(($error_name:literal, [$($error_part:expr),*]) => $message:expr,)*
     })?) => {
        pub const NATIVE_SOURCE_COUNT: usize = (&[$(stringify!($symbol)),*] as &[&str]).len()
            + (&[$($(stringify!($error_name)),*)?] as &[&str]).len();
        /// # Safety
        /// Metadata, host ABI and all entry tables must be emitted together by
        /// this compiler, linked unmodified, and kept alive for the process.
        pub unsafe fn $entry() -> Result<$crate::NativeJsProgram, String> {
            unsafe extern "C" { #[link_name = $entry_link] static $entry_symbol: u8; }
            let bytes: $crate::KeptBytes = std::rc::Rc::new(&include_bytes!($entry_metadata)[..]);
            let program = $crate::ResidualProgram::from_binary_bytes(bytes)?;
            // SAFETY: the compiler emits the metadata and this linked table together.
            unsafe { $crate::NativeJsProgram::from_linked_image(program, std::ptr::addr_of!($entry_symbol)) }
        }
        /// # Safety
        /// Every catalog record must meet the linked-image contract above.
        pub unsafe fn $resolve(namespace: &$crate::NativeProgramNamespace, name: &str, parts: &[&str]) -> Result<Option<$crate::NativeJsProgram>, $crate::NativeSourceError> {
            $(if name == $name && parts == (&[$($part),*] as &[&str]) {
                unsafe extern "C" { #[link_name = $link] static $symbol: u8; }
                let bytes: $crate::KeptBytes = std::rc::Rc::new(&include_bytes!($metadata)[..]);
                let program = $crate::linked_native_sources!(@decode namespace, bytes $(, $source)?)?;
                // SAFETY: as above, including the compiler-wide atom namespace.
                return unsafe { $crate::NativeJsProgram::from_linked_image(program, std::ptr::addr_of!($symbol)) }.map(Some).map_err(Into::into);
            })*
            $($(if name == $error_name && parts == (&[$($error_part),*] as &[&str]) {
                return Err($crate::NativeSourceError::Syntax($message.to_owned()));
            })*)?
            Ok(None)
        }
    };
    (@decode $namespace:ident, $bytes:ident) => { $namespace.decode($bytes) };
    (@decode $namespace:ident, $bytes:ident, $source:expr) => { $namespace.decode_with_static_source($bytes, $source) };
}

/// The module texts a host that implements builtin modules in JavaScript resolves with: each
/// module's name and compiled source, and the edge each importer's specifier resolves by. The
/// resolver answers exactly the names the compiler linked, so a module's program key is the
/// same text at compile time and at run time.
#[macro_export]
macro_rules! linked_module_texts {
    (entry $entry:expr; modules {
        $($name:literal => ($source:literal, $typescript:expr),)*
    } edges {
        $(($parent:literal, $specifier:literal) => $target:literal,)*
    }) => {
        /// The linked module texts, with the one lookup rule each host reads.
        pub struct LinkedModuleTexts {
            pub entry: &'static str,
            pub modules: &'static [(&'static str, &'static str, bool)],
            pub edges: &'static [(&'static str, &'static str, &'static str)],
        }
        impl LinkedModuleTexts {
            /// The compiled text of the module `name`, if the image holds one.
            pub fn module(&self, name: &str) -> Option<$crate::ModuleSource> {
                self.modules.iter().find(|(module, _, _)| *module == name).map(|(_, source, typescript)|
                    $crate::ModuleSource::text(name, *source).with_typescript(*typescript))
            }
            /// The module `parent`'s `specifier` names, if the image holds one.
            pub fn resolve(&self, parent: &str, specifier: &str) -> Option<$crate::ModuleSource> {
                self.edges.iter().find(|(referrer, request, _)| *referrer == parent && *request == specifier)
                    .and_then(|(_, _, target)| self.module(target))
            }
        }
        pub static LINKED_MODULE_TEXTS: LinkedModuleTexts = LinkedModuleTexts {
            entry: $entry,
            modules: &[$(($name, $source, $typescript),)*],
            edges: &[$(($parent, $specifier, $target),)*],
        };
    };
}

/// Support selected by the compiler for a linked image. Static roots use the
/// same native entries in both policies; only dynamic source execution differs.
#[cfg(feature = "native-execution")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeImageSupport {
    #[default]
    Static,
    DynamicSource,
}

#[cfg(feature = "native-execution")]
impl From<bool> for NativeImageSupport {
    fn from(dynamic_source: bool) -> Self {
        if dynamic_source { Self::DynamicSource } else { Self::Static }
    }
}

#[cfg(feature = "native-execution")]
impl NativeImageSupport {
    /// An explicit choice wins; otherwise a program that can reach dynamic source
    /// (`SourceDemands::requires_dynamic_source`) keeps the interpreter and JIT.
    pub const fn select(explicit: Option<Self>, requires_dynamic_source: bool) -> Self {
        match explicit {
            Some(support) => support,
            None if requires_dynamic_source => Self::DynamicSource,
            None => Self::Static,
        }
    }

    pub const fn allows_dynamic_source(self) -> bool {
        matches!(self, Self::DynamicSource)
    }

    pub const fn execution_mode(self) -> crate::ExecutionMode {
        match self {
            Self::Static => crate::ExecutionMode::NativeOnly,
            Self::DynamicSource => crate::ExecutionMode::Compiled,
        }
    }

    /// Generated drivers check the actual SDK, independently of producer flags.
    pub const fn is_available(self) -> bool {
        match self {
            Self::Static => crate::NATIVE_SUPPORT_IS_EXECUTION_ONLY,
            Self::DynamicSource => cfg!(feature = "jit") && crate::DYNAMIC_EXECUTION_ENABLED,
        }
    }
}
