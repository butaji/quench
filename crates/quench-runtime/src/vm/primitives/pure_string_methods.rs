//! primitive method dispatch: pure string methods.

use super::*;

impl Vm {
    /// A call of `callee` that `Native::is_pure_string_method` admits for `receiver` and
    /// `args`, answered without the general call path. `None` leaves the call to it: a call
    /// outside the method's admission, or one that fails, which the general path repeats
    /// to raise the same error, since the attempt had no observable effect.
    ///
    /// Inlined into each caller, so a caller with a constant native folds the admission and
    /// the body choice to that one body.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn pure_string_method_call(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        if !self.pure_string_admitted(native, receiver, args) {
            return None;
        }
        if let Some(value) = self.pure_string_in_place(native, receiver, args) {
            return Some(value);
        }
        // The general body, which tries the same in-place body first, skips it this once.
        self.call.declined_fast = Some(native);
        self.pure_string_general(p, native, receiver, args)
    }

    /// The admission of `pure_string_method_call`: a pure String method on a string receiver,
    /// with no object-like argument.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn pure_string_admitted(
        &self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> bool {
        native.is_pure_string_method()
            && self.heap.is_string(receiver)
            && !args.iter().any(|argument| self.is_object_like(*argument))
    }

    /// The one in-place body that serves `native` among the pure String methods, or `None`
    /// where that body leaves the call to `pure_string_general`. Each native belongs to one
    /// body only, so no other body is tried.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn pure_string_in_place(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        match native {
            Native::StringIndexOf
            | Native::StringLastIndexOf
            | Native::StringIncludes
            | Native::StringStartsWith
            | Native::StringEndsWith => self.string_search_in_place(native, receiver, args),
            Native::StringSlice | Native::StringSubstring | Native::StringSubstr => {
                self.substring_in_place(native, receiver, args)
            }
            Native::StringSplit => self.split_in_place(native, receiver, args),
            Native::StringToUpperCase
            | Native::StringToLowerCase
            | Native::StringTrim
            | Native::StringTrimStart
            | Native::StringTrimEnd
            | Native::StringPadStart
            | Native::StringPadEnd
            | Native::StringRepeat => self.ascii_text_method(native, receiver, args),
            _ => None,
        }
    }

    /// A pure String method's general call: `call_primitive_native`, whose result is the
    /// call's value. A string method reads its receiver as text, which it may make on demand.
    #[inline(never)]
    pub(super) fn pure_string_general(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        let result = self.call_primitive_native(p, native, receiver, args).ok();
        self.heap.charge_materialized_text();
        result
    }
}
