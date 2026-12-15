//! The kind numbers of the staged `Operation` enum: each variant's place in the enum, counted from 1.
//! The enum is the one list of operations; its kinds, the `kinds` constants and `kind()` derive from it.
//! Each variant also types its operation: a marker `kind_types::V_` implements `OpKind`, its fields are
//! `kind_types::VFields`, and `Operation::as_v` extracts them.

use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote};
use syn::{Attribute, Fields, Ident, ItemEnum, Variant};

/// `MakeObject2` → `MAKE_OBJECT2`.
fn screaming(name: &Ident) -> Ident {
    let mut out = String::new();
    for (index, character) in name.to_string().chars().enumerate() {
        if character.is_ascii_uppercase() && index != 0 {
            out.push('_');
        }
        out.push(character.to_ascii_uppercase());
    }
    format_ident!("{out}")
}

/// `MakeObject2` → `make_object2`.
fn snake(name: &Ident) -> Ident {
    let mut out = String::new();
    for (index, character) in name.to_string().chars().enumerate() {
        if character.is_ascii_uppercase() && index != 0 {
            out.push('_');
        }
        out.push(character.to_ascii_lowercase());
    }
    format_ident!("{out}")
}

/// Every identifier in `tokens`, nested groups included.
fn idents(tokens: TokenStream, out: &mut Vec<String>) {
    for tree in tokens {
        match tree {
            TokenTree::Ident(ident) => out.push(ident.to_string()),
            TokenTree::Group(group) => idents(group.stream(), out),
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

/// The enum's type parameters that a variant's field types mention, in declaration order.
fn used_params<'a>(variant: &Variant, params: &'a [Ident]) -> Vec<&'a Ident> {
    let mut mentioned = Vec::new();
    for field in variant.fields.iter() {
        idents(field.ty.to_token_stream(), &mut mentioned);
    }
    params
        .iter()
        .filter(|param| mentioned.contains(&param.to_string()))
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

/// The `#[cfg]` attributes of a variant, which its generated items carry too.
fn cfgs(variant: &Variant) -> Vec<&Attribute> {
    variant
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("cfg"))
        .collect()
}

/// The fields struct of a variant, named, tuple or unit as the variant is: `pub struct VFields { pub a: A }`.
fn fields_struct(variant: &Variant, name: &Ident, used: &[&Ident]) -> TokenStream {
    let generics = angled(used);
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
fn as_method(name: &Ident, variant: &Variant, params: &[Ident], used: &[&Ident]) -> TokenStream {
    let (cfg, variant_name) = (cfgs(variant), &variant.ident);
    let method = format_ident!("as_{}", snake(variant_name));
    let split = format_ident!("split_{}", snake(variant_name));
    let fields_name = format_ident!("{}Fields", variant_name);
    let impl_generics = angled(&params.iter().collect::<Vec<_>>());
    let generics = angled(used);
    let (pattern, value) = variant_pattern(name, variant, &fields_name);
    quote! {
        #(#cfg)*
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
fn kind_type(name: &Ident, variant: &Variant, number: u16, params: &[Ident]) -> TokenStream {
    let cfg = cfgs(variant);
    let used = used_params(variant, params);
    let generics = angled(&used);
    let all: Vec<&Ident> = params.iter().collect();
    let all_generics = angled(&all);
    let marker = format_ident!("{}_", variant.ident);
    let fields_name = format_ident!("{}Fields", variant.ident);
    let fields = fields_struct(variant, &fields_name, &used);
    let split = format_ident!("split_{}", snake(&variant.ident));
    quote! {
        #(#cfg)*
        pub struct #marker;
        #(#cfg)*
        #fields
        #(#cfg)*
        impl #all_generics OpKind #all_generics for #marker {
            const KIND: u16 = #number;
            type Fields = #fields_name #generics;
            #[inline(always)]
            fn split(op: #name #all_generics) -> Result<Self::Fields, #name #all_generics> {
                op.#split()
            }
        }
        #(#cfg)*
        impl KindGroup for #marker {
            const MASK: u128 = 1u128 << #number;
        }
    }
}

pub(crate) fn derive_operation_kinds(item: ItemEnum) -> TokenStream {
    let name = &item.ident;
    let params: Vec<Ident> = item.generics.type_params().map(|param| param.ident.clone()).collect();
    let numbered: Vec<(&Variant, u16)> = item.variants.iter().zip(1u16..).collect();
    let kinds = kind_items(name, &numbered, &params);
    let methods = item.variants.iter().map(|variant| {
        let used = used_params(variant, &params);
        as_method(name, variant, &params, &used)
    });
    quote! {
        #item

        #kinds

        #(#methods)*
    }
}

/// The kind items of an operation enum `name`: its `kinds` numbers, its `kind` method, its `kind_types`
/// markers and the `for_each_kind_marker` list, over its variants numbered from 1 in `numbered`.
fn kind_items(name: &Ident, numbered: &[(&Variant, u16)], params: &[Ident]) -> TokenStream {
    let generics = angled(&params.iter().collect::<Vec<_>>());
    let consts = numbered.iter().map(|(variant, number)| {
        let (cfg, constant) = (cfgs(variant), screaming(&variant.ident));
        quote! { #(#cfg)* pub const #constant: u16 = #number; }
    });
    let arms = numbered.iter().map(|(variant, number)| {
        let (cfg, variant_name) = (cfgs(variant), &variant.ident);
        quote! { #(#cfg)* #name::#variant_name { .. } => #number, }
    });
    let kind_types = numbered
        .iter()
        .map(|(variant, number)| kind_type(name, variant, *number, params));
    let markers = numbered.iter().map(|(variant, _)| {
        let (cfg, marker) = (cfgs(variant), format_ident!("{}_", variant.ident));
        quote! { #(#cfg)* #marker }
    });
    quote! {
        /// The kind of each `Operation` variant: its number in the enum, counted from 1.
        pub mod kinds {
            #(#consts)*
        }

        impl #generics #name #generics {
            /// The operation's kind (`kinds`): the variant's place in the enum, counted from 1.
            pub const fn kind(&self) -> u16 {
                match self {
                    #(#arms)*
                }
            }
        }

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
