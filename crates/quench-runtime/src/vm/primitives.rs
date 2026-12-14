use super::*;

mod in_place;
mod whitespace;
pub(super) use whitespace::is_ecma_whitespace_character;

mod call_target_resolution;
mod codec_native;
mod number_native;
mod pure_string_methods;
mod string_methods;
mod string_text_units;
mod value_native;

impl crate::bytecode::Function {
    #[inline(always)]
    pub fn numeric_body(&self) -> bool {
        self.dispatch == crate::bytecode::DispatchClass::Numeric
    }
}

impl Vm {
    /// Whether function `id` of `program` has a numeric body (`DispatchClass::Numeric`).
    #[inline(always)]
    pub fn numeric_body(&self, program: super::ProgramId, id: u32) -> bool {
        self.programs
            .residual(program)
            .and_then(|code| code.function_get(id as usize))
            .is_some_and(crate::bytecode::Function::numeric_body)
    }

    pub fn call_primitive_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::BigIntValueOf
            | Native::StringToString
            | Native::StringValueOf
            | Native::NumberValueOf
            | Native::BooleanValueOf
            | Native::BooleanToString => self.wrapper_value_native(p, native, this),
            Native::StringRaw
            | Native::StringCharCodeAt
            | Native::StringCharAt
            | Native::StringSlice
            | Native::StringSubstring
            | Native::StringSubstr
            | Native::StringIndexOf
            | Native::StringLastIndexOf
            | Native::StringIncludes
            | Native::StringStartsWith
            | Native::StringEndsWith => self.string_access_native(p, native, this, args),
            _ => self.call_string_transform_native(p, native, this, args),
        }
    }

    fn argument_integer(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        index: usize,
        default: i64,
    ) -> Result<i64, JsError> {
        match args.get(index).copied() {
            Some(value) if value.is_undefined() => Ok(default),
            Some(value) => {
                let number = self.to_number(p, value)?;
                Ok(if number.is_nan() {
                    0
                } else {
                    number.trunc() as i64
                })
            }
            None => Ok(default),
        }
    }
}
