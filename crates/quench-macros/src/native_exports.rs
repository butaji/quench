//! Derives the native host exports, ABI marker and export macro from one opcode inventory.

use quote::quote;

/// The `native_operation_exports` attribute: the ABI version and the export symbol prefix.
pub(super) struct NativeExportLayout {
    pub(super) version: syn::LitInt,
    pub(super) prefix: syn::LitStr,
}

impl syn::parse::Parse for NativeExportLayout {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let version = input.parse()?;
        input.parse::<syn::Token![,]>()?;
        Ok(Self {
            version,
            prefix: input.parse()?,
        })
    }
}

const FNV1A_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_PRIME: u64 = 0x100_0000_01b3;
/// Ends each opcode name in the fingerprint, so ordered names stay unambiguous.
const OPCODE_NAME_TERMINATOR: u8 = 0;

pub(super) fn derive_native_exports(
    layout: NativeExportLayout,
    operations: syn::ItemEnum,
) -> syn::Result<proc_macro2::TokenStream> {
    let version = layout.version.base10_parse::<u32>()?;
    let prefix = layout.prefix;
    let mut hash = FNV1A_OFFSET_BASIS;
    let mut exports = Vec::new();
    let mut export_arms = Vec::new();
    for (index, variant) in operations.variants.iter().enumerate() {
        check_native_opcode(variant)?;
        let symbol = format!("{}{}", prefix.value(), variant.ident);
        hash = fold_abi_fingerprint(hash, &symbol);
        let export = native_operation_export(&variant.ident, &symbol, index);
        export_arms.push(quote! { (@operation $host:ty, #symbol) => { #export }; });
        exports.push(export);
    }
    let lane_helpers_symbol = format!("{}LaneHelpers_v{version}", prefix.value());
    let marker = format!("quench_native_js_abi_v{version}_{hash:016x}");
    Ok(native_export_module(
        &operations,
        &prefix,
        &marker,
        &lane_helpers_symbol,
        &exports,
        &export_arms,
    ))
}

/// Rejects anything that is not a contiguous, unconditional, fieldless opcode.
fn check_native_opcode(variant: &syn::Variant) -> syn::Result<()> {
    if !matches!(variant.fields, syn::Fields::Unit) || variant.discriminant.is_some() {
        return Err(syn::Error::new_spanned(
            variant,
            "native opcodes must be contiguous fieldless variants",
        ));
    }
    if variant
        .attrs
        .iter()
        .any(|attribute| attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr"))
    {
        return Err(syn::Error::new_spanned(
            variant,
            "native opcode inventory cannot have conditional variants",
        ));
    }
    Ok(())
}

/// Folds one ordered export name into the ABI fingerprint. The delimiter makes ordered
/// opcode names unambiguous. This is an ABI compatibility fingerprint, not an adversarial
/// integrity check.
fn fold_abi_fingerprint(hash: u64, symbol: &str) -> u64 {
    symbol
        .bytes()
        .chain(std::iter::once(OPCODE_NAME_TERMINATOR))
        .fold(hash, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(FNV1A_PRIME)
        })
}

/// The host entry point of one opcode, forwarding to the generic operation entry.
fn native_operation_export(
    name: &syn::Ident,
    symbol: &str,
    index: usize,
) -> proc_macro2::TokenStream {
    quote! {
        #[unsafe(export_name = #symbol)]
        pub unsafe extern "C" fn #name(
            context: *mut ::std::ffi::c_void, pc: u64,
            operands: *const u64, result: *mut u64,
        ) -> i64 {
            // SAFETY: forwarded from the generated native entry ABI.
            unsafe { $crate::native_js_operation_entry::<$host, #index>(context, pc, operands, result) }
        }
    }
}

fn native_lane_helpers_export(symbol: &str) -> proc_macro2::TokenStream {
    quote! {
        #[unsafe(export_name = #symbol)]
        pub extern "C" fn native_js_lane_helpers_export() -> *const () {
            $crate::native_js_lane_helpers::<$host>()
        }
    }
}

fn native_export_module(
    operations: &syn::ItemEnum,
    prefix: &syn::LitStr,
    marker: &str,
    lane_helpers_symbol: &str,
    exports: &[proc_macro2::TokenStream],
    export_arms: &[proc_macro2::TokenStream],
) -> proc_macro2::TokenStream {
    let lane_helpers_export = native_lane_helpers_export(lane_helpers_symbol);
    let definition = export_macro(
        marker,
        lane_helpers_symbol,
        &lane_helpers_export,
        exports,
        export_arms,
    );
    quote! {
        #operations
        #[cfg(feature = "native-execution")]
        pub const NATIVE_JS_OPERATION_PREFIX: &str = #prefix;
        #[cfg(feature = "native-execution")]
        pub const NATIVE_JS_ABI_SYMBOL: &str = #marker;
        #[cfg(feature = "native-execution")]
        pub const NATIVE_JS_LANE_HELPERS_SYMBOL: &str = #lane_helpers_symbol;
        /// The header contains the ABI marker.
        #[cfg(feature = "native-execution")]
        pub const NATIVE_JS_IMAGE_HEADER_WORDS: usize = 1;

        #definition
    }
}

/// The `export_native_js_operations!` macro: one module per host, holding the ABI marker,
/// the lane helpers and every opcode export.
fn export_macro(
    marker: &str,
    lane_helpers_symbol: &str,
    lane_helpers_export: &proc_macro2::TokenStream,
    exports: &[proc_macro2::TokenStream],
    export_arms: &[proc_macro2::TokenStream],
) -> proc_macro2::TokenStream {
    let module_arms = module_export_arms(marker, lane_helpers_export, exports);
    let operation_arms = operation_export_arms(
        marker,
        lane_helpers_symbol,
        lane_helpers_export,
        export_arms,
    );
    quote! {
        /// Export the derived semantic helpers for one host in an executable.
        /// Invoke once, using a host type path and a module name for the exports.
        #[cfg(feature = "native-execution")]
        #[macro_export]
        macro_rules! export_native_js_operations {
            #module_arms
            #operation_arms
        }
    }
}

fn module_export_arms(
    marker: &str,
    lane_helpers_export: &proc_macro2::TokenStream,
    exports: &[proc_macro2::TokenStream],
) -> proc_macro2::TokenStream {
    quote! {
        ($host:ty, $module:ident) => {
            #[allow(non_snake_case)]
            mod $module {
                #[allow(unused_imports)]
                use super::*;
                #[unsafe(export_name = #marker)]
                pub extern "C" fn abi_marker() {}
                #lane_helpers_export
                #(#exports)*
            }
        };
        ($host:ty, $module:ident, [$($operation:tt),* $(,)?]) => {
            #[allow(non_snake_case)]
            mod $module {
                #[allow(unused_imports)]
                use super::*;
                $( $crate::export_native_js_operations!(@operation $host, $operation); )*
            }
        };
    }
}

fn operation_export_arms(
    marker: &str,
    lane_helpers_symbol: &str,
    lane_helpers_export: &proc_macro2::TokenStream,
    export_arms: &[proc_macro2::TokenStream],
) -> proc_macro2::TokenStream {
    quote! {
        (@operation $host:ty, #marker) => {
            #[unsafe(export_name = #marker)]
            pub extern "C" fn abi_marker() {}
        };
        (@operation $host:ty, #lane_helpers_symbol) => { #lane_helpers_export };
        // The lane helpers an ahead image's object names one by one (`quench_lane_helper_<Name>`):
        // instantiating their definitions for the host defines every one.
        (@operation $host:ty, "quench_lane_helper_symbols") => {
            #[unsafe(export_name = "quench_lane_helper_symbols")]
            pub extern "C" fn export_lane_helper_symbols() { $crate::define_lane_helper_symbols() }
        };
        #(#export_arms)*
    }
}
