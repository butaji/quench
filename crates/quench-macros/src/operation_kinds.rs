//! The kind numbers of the staged `Operation` enum: each variant's place in the enum, counted from 1.
//! The enum is the one list of operations; its kinds, the `kinds` constants and `kind()` derive from it.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::ItemEnum;

/// `MakeObject2` → `MAKE_OBJECT2`.
fn screaming(name: &syn::Ident) -> syn::Ident {
    let mut out = String::new();
    for (index, character) in name.to_string().chars().enumerate() {
        if character.is_ascii_uppercase() && index != 0 {
            out.push('_');
        }
        out.push(character.to_ascii_uppercase());
    }
    format_ident!("{out}")
}

pub(crate) fn derive_operation_kinds(item: ItemEnum) -> TokenStream {
    let name = &item.ident;
    let (impl_generics, type_generics, where_clause) = item.generics.split_for_impl();
    let variants: Vec<&syn::Ident> = item.variants.iter().map(|variant| &variant.ident).collect();
    let consts = variants.iter().zip(1u16..).map(|(variant, number)| {
        let constant = screaming(variant);
        quote! { pub const #constant: u16 = #number; }
    });
    let arms = variants.iter().zip(1u16..).map(|(variant, number)| {
        quote! { #name::#variant { .. } => #number, }
    });
    quote! {
        #item

        /// The kind of each `Operation` variant: its number in the enum, counted from 1.
        pub mod kinds {
            #(#consts)*
        }

        impl #impl_generics #name #type_generics #where_clause {
            /// The operation's kind (`kinds`): the variant's place in the enum, counted from 1.
            pub const fn kind(&self) -> u16 {
                match self {
                    #(#arms)*
                }
            }
        }
    }
}
