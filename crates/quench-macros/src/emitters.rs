//! The typed instruction constructors of the opcode rows: one `emit_<op>` per row, taking the
//! fields the row's layout uses (a field of role `Unused` is not a parameter, nor the immediate of
//! meaning `Unused`), an `Operand` field as its typed operand, and encoding through the
//! implementor's one `emit_op`.

use proc_macro2::{Ident, Span, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Token, bracketed, parenthesized};

/// One opcode row as the constructors read it: its name, its three field roles and its
/// immediate's meaning, when the row states one.
struct Row {
    name: Ident,
    fields: [Ident; 3],
    meaning: Option<Ident>,
}

impl Parse for Row {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name = input.parse()?;
        let roles;
        parenthesized!(roles in input);
        let roles: Vec<Ident> = Punctuated::<Ident, Token![,]>::parse_terminated(&roles)?
            .into_iter()
            .collect();
        let fields = roles
            .try_into()
            .map_err(|_| syn::Error::new(Span::call_site(), "a row names three field roles"))?;
        let meaning;
        bracketed!(meaning in input);
        let meaning = (!meaning.is_empty()).then(|| meaning.parse()).transpose()?;
        Ok(Self {
            name,
            fields,
            meaning,
        })
    }
}

/// `MakeObject2` → `make_object2`.
fn snake(name: &Ident) -> String {
    let mut snake = String::new();
    for (index, character) in name.to_string().chars().enumerate() {
        if character.is_ascii_uppercase() {
            if index != 0 {
                snake.push('_');
            }
            snake.push(character.to_ascii_lowercase());
        } else {
            snake.push(character);
        }
    }
    snake
}

/// `MakeObject2` → `MAKE_OBJECT2`.
fn screaming(name: &Ident) -> Ident {
    format_ident!("{}", snake(name).to_ascii_uppercase())
}

/// The opcode index constant of a row: `pub const CALL: u16 = Op::Call as u16`, the row's number
/// in the list the `Op` enum is declared from.
fn index_const(row: &Row) -> TokenStream {
    let name = &row.name;
    let index = screaming(name);
    quote! { pub const #index: u16 = super::Op::#name as u16; }
}

fn is(role: &Ident, name: &str) -> bool {
    role == name
}

/// The field roles that name a register: their emitter parameter is a `Register`. Boolean flags take
/// a `bool`. Cache sites, counts and offsets take a raw `u16` word.
const REGISTER_ROLES: [&str; 6] = [
    "Register",
    "ResultRegister",
    "WriteRegister",
    "ReadWriteRegister",
    "RegisterWindowBase",
    "LoopWindowBase",
];

fn constructor(row: &Row) -> Option<TokenStream> {
    if row.fields.iter().any(|role| is(role, "WideIndexChunk")) {
        return None;
    }
    let name = &row.name;
    let method = format_ident!("emit_{}", snake(name));
    let (parameters, arguments) = signature(row);
    let doc = row_doc(row);
    Some(quote! {
        #[doc = #doc]
        #[inline]
        fn #method(&mut self, #(#parameters),*) -> Pc {
            self.emit_op(Op::#name, #(#arguments),*)
        }
    })
}

/// The emitter's parameters and the `emit_op` arguments they fill: a register or operand per used
/// field, then the immediate where the row reads one; an unused slot passes 0.
fn signature(row: &Row) -> (Vec<TokenStream>, Vec<TokenStream>) {
    let mut parameters = Vec::new();
    let mut arguments = Vec::new();
    for (role, field) in row.fields.iter().zip(["a", "b", "c"]) {
        if is(role, "Unused") {
            arguments.push(quote!(Register::from_raw(0)));
            continue;
        }
        let field = format_ident!("{field}");
        if is(role, "Operand") {
            parameters.push(quote!(#field: Operand));
            arguments.push(quote!(Register::from_raw(#field.0)));
        } else if is(role, "BooleanFlag") {
            parameters.push(quote!(#field: bool));
            arguments.push(quote!(Register::from_raw(u16::from(#field))));
        } else if is(role, "OptionalRegister") || is(role, "OptionalReadRegister") {
            parameters.push(quote!(#field: Option<Register>));
            arguments.push(quote!(encode_optional_register(#field)));
        } else if REGISTER_ROLES.iter().any(|name| is(role, name)) {
            parameters.push(quote!(#field: Register));
            arguments.push(quote!(#field));
        } else {
            parameters.push(quote!(#field: u16));
            arguments.push(quote!(Register::from_raw(#field)));
        }
    }
    let (immediate_parameters, immediate_argument) = immediate(row);
    parameters.extend(immediate_parameters);
    arguments.push(immediate_argument);
    (parameters, arguments)
}

/// The immediate's parameter (none where the row reads no immediate) and its `emit_op` argument: an
/// `AtomIndex` immediate is an `Atom`, a `BooleanFlag` a `bool`, any other a raw `u32`.
fn immediate(row: &Row) -> (Vec<TokenStream>, TokenStream) {
    match &row.meaning {
        Some(meaning) if is(meaning, "Unused") => (Vec::new(), quote!(0)),
        Some(meaning) if is(meaning, "AtomIndex") => (vec![quote!(imm: Atom)], quote!(imm.raw())),
        Some(meaning) if is(meaning, "BooleanFlag") => {
            (vec![quote!(imm: bool)], quote!(u32::from(imm)))
        }
        _ => (vec![quote!(imm: u32)], quote!(imm)),
    }
}

/// The emitter's doc line: the row's fields and what its immediate means.
fn row_doc(row: &Row) -> String {
    format!(
        "`{name}`: fields ({}), immediate {}.",
        row.fields
            .iter()
            .map(Ident::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        row.meaning
            .as_ref()
            .map_or_else(|| "layout-encoded".to_owned(), Ident::to_string),
        name = row.name,
    )
}

pub(crate) fn derive_emitters(input: TokenStream) -> syn::Result<TokenStream> {
    let rows = syn::parse::Parser::parse2(Punctuated::<Row, Token![,]>::parse_terminated, input)?;
    let constructors = rows.iter().filter_map(constructor);
    let indices = rows.iter().map(index_const);
    Ok(quote! {
        /// Code a front-end states as operations: one constructor per opcode row (`emit_<op>`),
        /// over the implementor's encoding (`emit_op`). A front-end names operations and their
        /// operands; the rows name the opcodes and field slots.
        pub trait Emit {
            /// Appends `op` with its packed fields, returning its offset.
            fn emit_op(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc;
            #(#constructors)*
        }

        /// The catalog's opcode indices, one per row: `index::CALL` is `Op::Call as u16`.
        pub mod index {
            #(#indices)*
        }
    })
}
