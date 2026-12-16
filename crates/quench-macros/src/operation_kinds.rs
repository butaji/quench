//! The kind numbers of the staged `Operation` enum: each variant's place in the enum, counted from 1.
//! The enum is the one list of operations; its kinds, the `kinds` constants and `kind()` derive from it.
//! Each variant also types its operation: a marker `kind_types::V_` implements `OpKind`, its fields are
//! `kind_types::VFields`, and `Operation::as_v` extracts them.

use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote};
use syn::{Fields, Ident, ItemEnum, Variant};

use crate::{screaming, snake};

/// Every identifier in `tokens`, nested groups included.
fn idents(tokens: TokenStream, out: &mut Vec<Ident>) {
    for tree in tokens {
        match tree {
            TokenTree::Ident(ident) => out.push(ident),
            TokenTree::Group(group) => idents(group.stream(), out),
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

/// The enum's type parameters that a variant's field types mention, in declaration order.
fn used_params<'a>(variant: &Variant, params: &[&'a Ident]) -> Vec<&'a Ident> {
    let mut mentioned = Vec::new();
    for field in variant.fields.iter() {
        idents(field.ty.to_token_stream(), &mut mentioned);
    }
    params
        .iter()
        .copied()
        .filter(|param| mentioned.contains(param))
        .collect()
}

/// `<A, B>` for the parameters, or nothing when there are none.
fn angled(params: &[&Ident]) -> TokenStream {
    if params.is_empty() {
        TokenStream::new()
    } else {
        quote! { <#(#params),*> }
    }
}

/// Facts shared by the marker, its fields and the consuming methods.
struct Kind<'a> {
    variant: &'a Variant,
    number: u16,
    cfg: TokenStream,
    generics: TokenStream,
    marker: Ident,
    fields: Ident,
    method: Ident,
    split: Ident,
}

impl<'a> Kind<'a> {
    fn new(variant: &'a Variant, number: u16, params: &[&Ident]) -> Self {
        let attrs = variant.attrs.iter().filter(|attr| attr.path().is_ident("cfg"));
        let name = &variant.ident;
        let stem = snake(name);
        Self {
            variant,
            number,
            cfg: quote! { #(#attrs)* },
            generics: angled(&used_params(variant, params)),
            marker: format_ident!("{}_", name),
            fields: format_ident!("{}Fields", name),
            method: format_ident!("as_{}", stem),
            split: format_ident!("split_{}", stem),
        }
    }
}

/// The fields struct of a variant, named, tuple or unit as the variant is: `pub struct VFields { pub a: A }`.
fn fields_struct(variant: &Variant, name: &Ident, generics: &TokenStream) -> TokenStream {
    match &variant.fields {
        Fields::Named(named) => {
            let names = named.named.iter().map(|field| &field.ident);
            let types = named.named.iter().map(|field| &field.ty);
            quote! { pub struct #name #generics { #(pub #names: #types,)* } }
        }
        Fields::Unnamed(unnamed) => {
            let types = unnamed.unnamed.iter().map(|field| &field.ty);
            quote! { pub struct #name #generics ( #(pub #types),* ); }
        }
        Fields::Unit => quote! { pub struct #name; },
    }
}

/// The pattern that matches a variant of `name` and the value of its `fields_name` marker type, both binding
/// the variant's fields in order.
fn variant_pattern(name: &Ident, variant: &Variant, fields_name: &Ident) -> (TokenStream, TokenStream) {
    let variant_name = &variant.ident;
    match &variant.fields {
        Fields::Named(named) => {
            let names: Vec<&Option<Ident>> = named.named.iter().map(|field| &field.ident).collect();
            (
                quote! { #name::#variant_name { #(#names),* } },
                quote! { kind_types::#fields_name { #(#names),* } },
            )
        }
        Fields::Unnamed(unnamed) => {
            let bindings: Vec<Ident> = (0..unnamed.unnamed.len())
                .map(|index| format_ident!("field{index}"))
                .collect();
            (
                quote! { #name::#variant_name(#(#bindings),*) },
                quote! { kind_types::#fields_name(#(#bindings),*) },
            )
        }
        Fields::Unit => (
            quote! { #name::#variant_name },
            quote! { kind_types::#fields_name },
        ),
    }
}

/// The `as_v` method of a variant: its fields moved out of `self`, under the variant's pattern.
fn as_method(name: &Ident, impl_generics: &TokenStream, kind: &Kind<'_>) -> TokenStream {
    let Kind { cfg, method, split, fields: fields_name, generics, variant, .. } = kind;
    let (pattern, value) = variant_pattern(name, variant, fields_name);
    quote! {
        #cfg
        impl #impl_generics #name #impl_generics {
            /// The fields of this operation where it is `#variant_name`, else `None`.
            pub fn #method(self) -> Option<kind_types::#fields_name #generics> {
                self.#split().ok()
            }

            #[inline(always)]
            fn #split(self) -> Result<kind_types::#fields_name #generics, Self> {
                match self {
                    #pattern => Ok(#value),
                    other => Err(other),
                }
            }
        }
    }
}

/// The marker, the fields struct and the `OpKind` impl of one variant.
fn kind_type(name: &Ident, all_generics: &TokenStream, kind: &Kind<'_>) -> TokenStream {
    let Kind { cfg, number, marker, fields: fields_name, generics, split, variant, .. } = kind;
    let fields = fields_struct(variant, fields_name, generics);
    quote! {
        #cfg
        pub struct #marker;
        #cfg
        #fields
        #cfg
        impl #all_generics OpKind #all_generics for #marker {
            const KIND: u16 = #number;
            type Fields = #fields_name #generics;
            #[inline(always)]
            fn split(op: #name #all_generics) -> Result<Self::Fields, #name #all_generics> {
                op.#split()
            }
        }
        #cfg
        impl KindGroup for #marker {
            const MASK: u128 = 1u128 << #number;
        }
    }
}

pub(crate) fn derive_operation_kinds(item: ItemEnum) -> TokenStream {
    let name = &item.ident;
    let params: Vec<_> = item.generics.type_params().map(|param| &param.ident).collect();
    let generics = angled(&params);
    let numbered: Vec<_> = item.variants.iter().zip(1u16..)
        .map(|(variant, number)| Kind::new(variant, number, &params))
        .collect();
    let kinds = kind_items(name, &numbered, &generics);
    let methods = numbered.iter().map(|kind| as_method(name, &generics, kind));
    quote! {
        #item

        #kinds

        #(#methods)*
    }
}

/// The `kind` method of the operation enum `name`: the number of each variant, its place counted from 1.
fn kind_method(name: &Ident, numbered: &[Kind<'_>], generics: &TokenStream) -> TokenStream {
    let arms = numbered.iter().map(|Kind { cfg, variant, number, .. }| {
        let variant_name = &variant.ident;
        quote! { #cfg #name::#variant_name { .. } => #number, }
    });
    quote! {
        impl #generics #name #generics {
            /// The operation's kind (`kinds`): the variant's place in the enum, counted from 1.
            pub const fn kind(&self) -> u16 {
                match self {
                    #(#arms)*
                }
            }
        }
    }
}

/// The kind items of an operation enum `name`: its `kinds` numbers, its `kind` method, its `kind_types`
/// markers and the `for_each_kind_marker` list, over its variants numbered from 1 in `numbered`.
fn kind_items(name: &Ident, numbered: &[Kind<'_>], generics: &TokenStream) -> TokenStream {
    let consts = numbered.iter().map(|Kind { cfg, variant, number, .. }| {
        let constant = screaming(&variant.ident);
        quote! { #cfg pub const #constant: u16 = #number; }
    });
    let kind_method = kind_method(name, numbered, generics);
    let kind_types = numbered.iter().map(|kind| kind_type(name, generics, kind));
    let markers = numbered.iter().map(|Kind { cfg, marker, .. }| quote! { #cfg #marker });
    quote! {
        /// The kind of each `Operation` variant: its number in the enum, counted from 1.
        pub mod kinds {
            #(#consts)*
        }

        #kind_method

        /// One marker per variant, its fields, and the `OpKind` and `KindGroup` impls that type and mask them.
        pub mod kind_types {
            use super::*;
            use super::super::kind::{KindGroup, OpKind};
            #(#kind_types)*
        }

        /// Calls `$callback!` with the arguments, then every variant's marker in kind order: the marker list of a
        /// dispatch table, generated from the variants so that it cannot fall out of step with the kinds.
        macro_rules! for_each_kind_marker {
            ($callback:ident $($args:tt)*) => {
                $callback! { $($args)* #(#markers)* }
            };
        }
        pub(crate) use for_each_kind_marker;
    }
}
