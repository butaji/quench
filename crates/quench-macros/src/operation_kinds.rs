//! The kind numbers of the staged `Operation` enum: each variant's place in the enum, counted from 1.
//! The enum is the one list of operations; its kinds, the `kinds` constants and `kind()` derive from it.
//! Each variant also types its operation: a marker `kind_types::V_` implements `OpKind`, its fields are
//! `kind_types::VFields`, and `Operation::as_v` extracts them.

use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote};
use syn::{Fields, Ident, ItemEnum, Variant};

use super::{screaming, snake};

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
}

impl<'a> Kind<'a> {
    fn new(variant: &'a Variant, number: u16, params: &[&Ident]) -> Self {
        let attrs = variant.attrs.iter().filter(|attr| attr.path().is_ident("cfg"));
        let name = &variant.ident;
        Self {
            variant,
            number,
            cfg: quote! { #(#attrs)* },
            generics: angled(&used_params(variant, params)),
            marker: format_ident!("{}_", name),
            fields: format_ident!("{}Fields", name),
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
                quote! { #fields_name { #(#names),* } },
            )
        }
        Fields::Unnamed(unnamed) => {
            let bindings: Vec<Ident> = (0..unnamed.unnamed.len())
                .map(|index| format_ident!("field{index}"))
                .collect();
            (
                quote! { #name::#variant_name(#(#bindings),*) },
                quote! { #fields_name(#(#bindings),*) },
            )
        }
        Fields::Unit => (
            quote! { #name::#variant_name },
            quote! { #fields_name },
        ),
    }
}

/// The public accessor delegates to the same marker as row dispatch.
fn as_method(name: &Ident, impl_generics: &TokenStream, kind: &Kind<'_>) -> TokenStream {
    let Kind { cfg, marker, fields, generics, variant, .. } = kind;
    let method = format_ident!("as_{}", snake(&variant.ident));
    quote! {
        #cfg
        impl #impl_generics #name #impl_generics {
            /// The fields of this operation where it is `#variant_name`, else `None`.
            pub fn #method(self) -> Option<kind_types::#fields #generics> {
                <kind_types::#marker as super::kind::OpKind #impl_generics>::split(self).ok()
            }
        }
    }
}

/// The marker, the fields struct and the `OpKind` impl of one variant.
fn kind_type(name: &Ident, all_generics: &TokenStream, kind: &Kind<'_>) -> TokenStream {
    let Kind { cfg, number, marker, fields: fields_name, generics, variant } = kind;
    let (pattern, value) = variant_pattern(name, variant, fields_name);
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
                match op {
                    #pattern => Ok(#value),
                    other => Err(other),
                }
            }
        }
        #cfg
        impl KindGroup for #marker {
            const MASK: u128 = 1u128 << #number;
        }
    }
}

pub(crate) fn derive_operation_kinds<const ACCESSORS: bool>(item: ItemEnum) -> TokenStream {
    let name = &item.ident;
    let params: Vec<_> = item.generics.type_params().map(|param| &param.ident).collect();
    let generics = angled(&params);
    let numbered: Vec<_> = item.variants.iter().zip(1u16..)
        .map(|(variant, number)| Kind::new(variant, number, &params))
        .collect();
    let kinds = kind_items(name, &numbered, &generics);
    let mut output = quote! { #item #kinds };
    // Stencil dispatch uses the typed markers directly.
    if ACCESSORS {
        output.extend(bind_words(name, &numbered, params[0]));
        for kind in &numbered {
            output.extend(as_method(name, &generics, kind));
        }
    }
    output
}

/// Bytecode names registers. A decoded row cannot carry a loaded stage word.
/// Reconstruct each word-free variant with its original fields. The exhaustive
/// match forces new inhabited word containers to supply a projection too.
fn bind_words(name: &Ident, kinds: &[Kind<'_>], word: &Ident) -> TokenStream {
    let arms = kinds.iter().filter_map(|kind| {
        let Kind { variant, cfg, fields, .. } = kind;
        if !used_params(variant, &[word]).is_empty() {
            return None;
        }
        let (row, _) = variant_pattern(name, variant, fields);
        Some(quote! { #cfg #row => #row, })
    });
    quote! {
        #[cfg(not(stencil_build))]
        impl<P> #name<::core::convert::Infallible, P> {
            /// Bind the stage's word type only at the execution boundary.
            #[inline(always)]
            pub(crate) fn bind_words<W>(self) -> #name<W, P> {
                match self {
                    #(#arms)*
                    #name::Call(CallOperation::Site(site)) =>
                        #name::Call(CallOperation::Site(site)),
                }
            }
        }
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
