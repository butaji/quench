//! Identifier case conversion shared by the macro expanders and, through a path mount, the b-jit build script.

use proc_macro2::Ident;
use quote::format_ident;

/// `MakeObject2` → `make_object2`.
pub(crate) fn snake(name: &Ident) -> String {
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
pub(crate) fn screaming(name: &Ident) -> Ident {
    format_ident!("{}", snake(name).to_ascii_uppercase())
}
