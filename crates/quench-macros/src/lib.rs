//! Generate operation entry points from the interpreter's authoritative match.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{Arm, Expr, ExprMatch, FnArg, ImplItemFn, Pat, Signature, Stmt, parse_macro_input};

#[path = "../../quench-runtime/src/fnv.rs"]
mod fnv;
#[path = "naming.rs"]
mod naming;
use naming::{screaming, snake};
#[path = "emitters.rs"]
mod emitters;
#[path = "native_exports.rs"]
mod native_exports;
#[path = "operation_kinds.rs"]
mod operation_kinds;
use native_exports::{NativeExportLayout, derive_native_exports};

/// Generate host exports from the same contiguous opcode inventory as dispatch.
/// The version owns the call-context, operand and image-table ABI; change it when
/// those layouts change. Opcode inventory changes also change the marker.
#[proc_macro_attribute]
pub fn native_operation_exports(attribute: TokenStream, input: TokenStream) -> TokenStream {
    let layout = parse_macro_input!(attribute as NativeExportLayout);
    let operations = parse_macro_input!(input as syn::ItemEnum);
    derive_native_exports(layout, operations)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// The `Emit` trait of the opcode rows: one typed constructor per row (`emitters.rs`).
#[proc_macro]
pub fn opcode_emitters(input: TokenStream) -> TokenStream {
    emitters::derive_emitters(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// The kind numbers of the staged `Operation` enum: `kinds::NAME` per variant and `kind()`, both
/// derived from the variants' order (`operation_kinds.rs`).
#[proc_macro_attribute]
pub fn operation_kinds(_attribute: TokenStream, input: TokenStream) -> TokenStream {
    let item = parse_macro_input!(input as syn::ItemEnum);
    operation_kinds::derive_operation_kinds::<true>(item).into()
}

/// Derive callable semantic operations and a selector from a method whose first
/// statement matches `Op`. The remaining statements are the common completion.
/// Interpreter dispatch calls those same bodies; native publication can resolve
/// an operation once without retaining the interpreter's whole opcode match.
#[proc_macro_attribute]
pub fn operation_semantics(attribute: TokenStream, input: TokenStream) -> TokenStream {
    let selector = parse_macro_input!(attribute as syn::Ident);
    let method = parse_macro_input!(input as ImplItemFn);
    derive_operations(selector, method)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn derive_operations(
    selector: syn::Ident,
    mut method: ImplItemFn,
) -> syn::Result<proc_macro2::TokenStream> {
    let dispatch = checked_dispatch(&method)?;
    let (arguments, types) = operand_names_and_types(&method.sig)?;
    let completion = &method.block.stmts[1..];
    let scrutinee = &dispatch.expr;
    let mut helpers = Vec::new();
    let mut dispatch_arms = Vec::new();
    let mut selector_arms = Vec::new();
    for (index, arm) in dispatch.arms.iter().enumerate() {
        let (helper, dispatch_arm, selector_arm) =
            operation_arm(&method, completion, index, arm, &arguments)?;
        helpers.push(helper);
        dispatch_arms.push(dispatch_arm);
        selector_arms.push(selector_arm);
    }
    let visibility = &method.vis;
    let output = &method.sig.output;
    let selector_method = quote! {
        #[inline(always)]
        #visibility const fn #selector(op: Op) -> fn(#(#types),*) #output {
            match op { #(#selector_arms)* }
        }
    };
    method.block = syn::parse_quote!({ match #scrutinee { #(#dispatch_arms)* } });
    Ok(quote! { #method #selector_method #(#helpers)* })
}

/// The dispatch `match` a semantic method begins with, for a synchronous, safe, non-generic method.
fn checked_dispatch(method: &ImplItemFn) -> syn::Result<&ExprMatch> {
    let Some(Stmt::Expr(Expr::Match(dispatch), _)) = method.block.stmts.first() else {
        return Err(syn::Error::new_spanned(
            &method.block,
            "semantic method must begin with an Op match",
        ));
    };
    if !method.sig.generics.params.is_empty()
        || method.sig.asyncness.is_some()
        || method.sig.unsafety.is_some()
    {
        return Err(syn::Error::new_spanned(
            &method.sig,
            "semantic method must be synchronous, safe and non-generic",
        ));
    }
    Ok(dispatch)
}

/// The operand names and types of a semantic method, its receiver first (`&mut self`).
fn operand_names_and_types(
    sig: &Signature,
) -> syn::Result<(Vec<proc_macro2::TokenStream>, Vec<proc_macro2::TokenStream>)> {
    let mut arguments = Vec::new();
    let mut types = Vec::new();
    for argument in &sig.inputs {
        match argument {
            FnArg::Receiver(receiver)
                if receiver.reference.is_some() && receiver.mutability.is_some() =>
            {
                types.push(quote!(&mut Self));
            }
            FnArg::Typed(argument) => {
                let Pat::Ident(name) = &*argument.pat else {
                    return Err(syn::Error::new_spanned(
                        argument,
                        "semantic operands must have names",
                    ));
                };
                let name = &name.ident;
                arguments.push(quote!(#name));
                let ty = &argument.ty;
                types.push(quote!(#ty));
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    argument,
                    "semantic method requires &mut self",
                ));
            }
        }
    }
    Ok((arguments, types))
}

/// The helper operation of one arm of the dispatch, with its dispatch arm and selector arm.
fn operation_arm(
    method: &ImplItemFn,
    completion: &[Stmt],
    index: usize,
    arm: &Arm,
    arguments: &[proc_macro2::TokenStream],
) -> syn::Result<(
    proc_macro2::TokenStream,
    proc_macro2::TokenStream,
    proc_macro2::TokenStream,
)> {
    if arm.guard.is_some() {
        return Err(syn::Error::new_spanned(
            arm,
            "semantic dispatch guards must live inside the operation",
        ));
    }
    let name = format_ident!("{}_operation_{}", method.sig.ident, index);
    let mut signature: Signature = method.sig.clone();
    signature.ident = name.clone();
    let body = &arm.body;
    let pattern = &arm.pat;
    let helper = quote! {
        // Every operation has the same ABI, even when it does not use
        // every operand. Abrupt completions bypass the common epilogue.
        #[allow(unused_variables, unreachable_code)]
        #[inline(always)]
        #signature { #body; #(#completion)* }
    };
    let dispatch_arm = quote!(#pattern => self.#name(#(#arguments),*),);
    let selector_arm = quote!(#pattern => Self::#name,);
    Ok((helper, dispatch_arm, selector_arm))
}

/// Turns an inherent `impl Type { .. }` into a public extension trait named by the attribute
/// and its implementation, so the methods can live in a crate other than the one that defines
/// `Type` (the runtime crate split: the VM core defines `Vm`, its layers add methods to it).
/// Callers bring the trait into scope. Calls stay static, so code generation is unchanged.
#[proc_macro_attribute]
pub fn ext(attribute: TokenStream, input: TokenStream) -> TokenStream {
    let name = parse_macro_input!(attribute as syn::Ident);
    let block = parse_macro_input!(input as syn::ItemImpl);
    derive_extension(name, block)
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// A conditional attribute can mix declaration metadata with body-only hints.
/// Keep its predicate and project each nested attribute by the same rule.
fn declaration_meta(meta: &syn::Meta) -> Option<syn::Meta> {
    let path = meta.path();
    if path.is_ident("cfg_attr") {
        let syn::Meta::List(list) = meta else { return None };
        let Ok((predicate, args)) = list.parse_args_with(|input: syn::parse::ParseStream<'_>| {
            let predicate = input.parse::<Expr>()?;
            input.parse::<syn::Token![,]>()?;
            let args = input.parse_terminated(|arg| arg.parse::<syn::Meta>(), syn::Token![,])?;
            Ok((predicate, args))
        }) else {
            // Preserve unrecognized syntax for rustc to validate on both items.
            return Some(meta.clone());
        };
        let kept: Vec<_> = args.iter().filter_map(declaration_meta).collect();
        if kept.is_empty() {
            return None;
        }
        let mut projected = list.clone();
        projected.tokens = quote!(#predicate, #(#kept),*);
        return Some(syn::Meta::List(projected));
    }
    ["cfg", "allow", "expect", "doc", "deprecated"]
        .iter()
        .any(|kept| path.is_ident(kept))
        .then(|| meta.clone())
}

fn declaration_attributes(attributes: &[syn::Attribute]) -> Vec<syn::Attribute> {
    attributes
        .iter()
        .filter_map(|attribute| {
            let meta = declaration_meta(&attribute.meta)?;
            Some(syn::Attribute { meta, ..attribute.clone() })
        })
        .collect()
}

fn derive_extension(
    name: syn::Ident,
    mut block: syn::ItemImpl,
) -> syn::Result<proc_macro2::TokenStream> {
    if block.trait_.is_some() {
        return Err(syn::Error::new_spanned(
            &block,
            "`ext` takes an inherent impl block",
        ));
    }
    let mut declarations = Vec::new();
    for item in &mut block.items {
        declarations.push(extension_declaration(item)?);
    }
    let (impl_generics, _, where_clause) = block.generics.split_for_impl();
    let self_ty = &block.self_ty;
    let attributes = &block.attrs;
    let trait_generics = trait_arguments(&block.generics.params);
    let items = &block.items;
    Ok(quote! {
        #(#attributes)*
        pub trait #name #impl_generics: ::core::marker::Sized #where_clause {
            #(#declarations)*
        }
        #(#attributes)*
        impl #impl_generics #name #trait_generics for #self_ty #where_clause {
            #(#items)*
        }
    })
}

/// The declaration an `ext` impl item leaves in its trait: a function's signature without its
/// body, or a constant's name and type. Only functions and constants are allowed.
fn extension_declaration(item: &mut syn::ImplItem) -> syn::Result<proc_macro2::TokenStream> {
    match item {
        syn::ImplItem::Fn(function) => Ok(function_declaration(function)),
        syn::ImplItem::Const(constant) => {
            constant.vis = syn::Visibility::Inherited;
            let attributes = declaration_attributes(&constant.attrs);
            let (ident, ty) = (&constant.ident, &constant.ty);
            Ok(quote! { #(#attributes)* const #ident: #ty; })
        }
        other => Err(syn::Error::new_spanned(
            other,
            "`ext` supports functions and constants",
        )),
    }
}

/// A function of an `ext` impl as the trait declares it: public, not `const` or `default`, with
/// every argument unnamed (a declaration may not bind patterns).
fn function_declaration(function: &mut ImplItemFn) -> proc_macro2::TokenStream {
    function.vis = syn::Visibility::Inherited;
    function.defaultness = None;
    function.sig.constness = None;
    let mut signature = function.sig.clone();
    for input in &mut signature.inputs {
        match input {
            FnArg::Typed(typed) => *typed.pat = syn::parse_quote!(_),
            // `mut self` is a pattern, which a declaration may not carry.
            FnArg::Receiver(receiver) if receiver.reference.is_none() => receiver.mutability = None,
            FnArg::Receiver(_) => {}
        }
    }
    let attributes = declaration_attributes(&function.attrs);
    quote! { #(#attributes)* #signature; }
}

/// The trait's generic arguments: the impl's parameters, named (`<T, 'a, N>`), or none.
fn trait_arguments(
    params: &syn::punctuated::Punctuated<syn::GenericParam, syn::Token![,]>,
) -> proc_macro2::TokenStream {
    if params.is_empty() {
        return quote! {};
    }
    let arguments = params.iter().map(|param| match param {
        syn::GenericParam::Type(ty) => {
            let ident = &ty.ident;
            quote! { #ident }
        }
        syn::GenericParam::Lifetime(lifetime) => {
            let lifetime = &lifetime.lifetime;
            quote! { #lifetime }
        }
        syn::GenericParam::Const(constant) => {
            let ident = &constant.ident;
            quote! { #ident }
        }
    });
    quote! { <#(#arguments),*> }
}

/// Makes a crate-private item public under the `test-support` feature of the crate it is in, and
/// in that crate's own tests, and leaves it as written otherwise: what a dependent crate's own
/// tests reach of this crate's internals (quench-runtime-engine's tests of quench-runtime, and the
/// engine's sources quench-runtime's library tests mount), without widening the item for any
/// production build. On a struct, its fields become public too. Works on items and impl items.
#[proc_macro_attribute]
pub fn test_visible(_attribute: TokenStream, input: TokenStream) -> TokenStream {
    let original = proc_macro2::TokenStream::from(input.clone());
    let widened = match syn::parse::<syn::Item>(input.clone()) {
        Ok(item) => widen_item(item),
        Err(_) => syn::parse::<syn::ImplItem>(input)
            .map_err(|_| "test_visible: an item or impl item")
            .and_then(widen_impl_item),
    };
    match widened {
        Ok(widened) => quote! {
            #[cfg(any(test, feature = "test-support"))]
            #widened
            #[cfg(not(any(test, feature = "test-support")))]
            #original
        }
        .into(),
        Err(message) => syn::Error::new_spanned(original, message)
            .to_compile_error()
            .into(),
    }
}

/// An item made `pub` (a struct's fields too), or why it has no visibility to widen.
fn widen_item(mut item: syn::Item) -> Result<proc_macro2::TokenStream, &'static str> {
    let vis = match &mut item {
        syn::Item::Const(item) => &mut item.vis,
        syn::Item::Enum(item) => &mut item.vis,
        syn::Item::Fn(item) => &mut item.vis,
        syn::Item::Mod(item) => &mut item.vis,
        syn::Item::Static(item) => &mut item.vis,
        syn::Item::Trait(item) => &mut item.vis,
        syn::Item::Type(item) => &mut item.vis,
        syn::Item::Use(item) => &mut item.vis,
        syn::Item::Struct(item) => {
            item.fields
                .iter_mut()
                .for_each(|field| field.vis = syn::parse_quote!(pub));
            &mut item.vis
        }
        _ => return Err("test_visible: an item with a visibility"),
    };
    *vis = syn::parse_quote!(pub);
    Ok(quote!(#item))
}

/// An impl item made `pub`, or why it has no visibility to widen.
fn widen_impl_item(mut item: syn::ImplItem) -> Result<proc_macro2::TokenStream, &'static str> {
    let vis = match &mut item {
        syn::ImplItem::Fn(item) => &mut item.vis,
        syn::ImplItem::Const(item) => &mut item.vis,
        syn::ImplItem::Type(item) => &mut item.vis,
        _ => return Err("test_visible: an impl item with a visibility"),
    };
    *vis = syn::parse_quote!(pub);
    Ok(quote!(#item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stencil_kinds_are_the_runtime_projection_without_accessors() {
        use operation_kinds::derive_operation_kinds;
        let item: syn::ItemEnum = syn::parse_quote! {
            pub enum Operation<W, P> {
                Empty,
                #[cfg(test)]
                Load(P),
                Move { source: W, proof: Option<P> },
            }
        };
        let runtime = derive_operation_kinds::<true>(item.clone());
        let stencil = derive_operation_kinds::<false>(item);
        let mut public = syn::parse2::<syn::File>(runtime).unwrap();
        let mut accessors = Vec::new();
        public.items.retain(|item| {
            if let syn::Item::Impl(block) = item
                && let [syn::ImplItem::Fn(method)] = block.items.as_slice()
                && method.sig.ident.to_string().starts_with("as_")
            {
                accessors.push(method.sig.ident.to_string());
                return false;
            }
            true
        });
        assert_eq!(accessors, ["as_empty", "as_load", "as_move"]);
        let private = syn::parse2::<syn::File>(stencil).unwrap();
        assert_eq!(quote!(#public).to_string(), quote!(#private).to_string());
    }

    #[test]
    fn native_exports_reject_non_contiguous_or_conditional_variants() {
        for enumeration in [
            syn::parse_quote!(
                enum Op {
                    First = 7,
                    Last,
                }
            ),
            syn::parse_quote!(
                enum Op {
                    First,
                    #[cfg(any())]
                    Last,
                }
            ),
            syn::parse_quote!(
                enum Op {
                    First(u32),
                    Last,
                }
            ),
        ] {
            assert!(
                derive_native_exports(
                    NativeExportLayout {
                        version: syn::parse_quote!(1),
                        prefix: syn::parse_quote!("operation_"),
                    },
                    enumeration
                )
                .is_err()
            );
        }
    }

    #[test]
    fn rejects_state_dependent_dispatch_guards() {
        let method = syn::parse_quote! {
            fn step(&mut self, i: Instruction, enabled: bool) -> Result<(), Error> {
                match i.op() {
                    Op::Call if enabled => return Ok(()),
                    _ => {}
                }
                Ok(())
            }
        };
        let error = derive_operations(syn::parse_quote!(resolve), method).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("guards must live inside the operation")
        );
    }

    #[test]
    fn rejects_a_method_without_an_authoritative_operation_match() {
        let method = syn::parse_quote! {
            fn step(&mut self) -> Result<(), Error> { Ok(()) }
        };
        let error = derive_operations(syn::parse_quote!(resolve), method).unwrap_err();
        assert!(error.to_string().contains("must begin with an Op match"));
    }
}
