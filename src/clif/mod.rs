//! Cranelift: the one printer from machine forms (Cranelift IR written as Blocks) to machine code
//! (`print`), the code arena it places that code in (`code`), and the image format (`image`).

pub mod code;
pub mod image;
pub mod print;

pub type R<T> = Result<T, String>;
