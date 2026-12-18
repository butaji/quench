//! Iterator, generator, and iterator-helper natives of the collection dispatch: the protocol methods, the Iterator.prototype accessors, and the generator completions.

use super::*;
use super::{
    iterator_accessor_natives, iterator_generator_natives, iterator_lazy_natives,
    iterator_protocol_natives, iterator_static_natives, iterator_terminal_natives,
};

impl Vm {
    #[cfg_attr(not(stencil_build), inline(never))]
    pub(super) fn collection_iterator_native(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            iterator_lazy_natives!() | iterator_terminal_natives!() => {
                self.iterator_prototype_method(p, native, this, args)
            }
            iterator_static_natives!() => self.iterator_static_method(p, native, args),
            iterator_protocol_natives!() => self.iterator_protocol_native(p, native, this, args),
            iterator_accessor_natives!() => self.iterator_accessor_native(p, native, this, args),
            iterator_generator_natives!() => self.iterator_generator_native(p, native, this, args),
        }
    }

    /// The protocol and iterator-helper natives: `next`, `return`, `Iterator.from`, `dispose` and
    /// the helper's `next` and `return`.
    fn iterator_protocol_native(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            IteratorNative::IteratorNext | IteratorNative::IteratorProtocolNext => {
                self.iterator_next_with_args(p, this, args)
            }
            IteratorNative::StringIteratorNext => self.string_iterator_next(p, this, args),
            IteratorNative::RegExpStringIteratorNext => {
                self.regexp_string_iterator_next(p, this, args)
            }
            IteratorNative::IteratorProtocolReturn => self.iterator_protocol_return(p, this),
            IteratorNative::IteratorFrom => self.iterator_from(p, args),
            IteratorNative::IteratorDispose => self.iterator_dispose(p, this),
            IteratorNative::IteratorHelperNext => self.iterator_helper_next(p, this, args),
            IteratorNative::IteratorHelperReturn => self.iterator_helper_return(p, this),
            _ => unreachable!("not a protocol native"),
        }
    }

    /// The Iterator.prototype constructor and `@@toStringTag` accessors, and `ArrayIterator`'s next.
    fn iterator_accessor_native(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            IteratorNative::IteratorPrototypeConstructorGetter => self.iterator_prototype_getter(p),
            IteratorNative::IteratorPrototypeToStringTagGetter => {
                Ok(self.heap.alloc_string(JsString::from_text("Iterator")))
            }
            IteratorNative::IteratorPrototypeConstructorSetter => {
                self.iterator_prototype_setter(p, this, "constructor", args)
            }
            IteratorNative::IteratorPrototypeToStringTagSetter => {
                self.iterator_prototype_setter(p, this, "Symbol.toStringTag", args)
            }
            IteratorNative::ArrayIteratorNext => self.array_iterator_next(p, this, args),
            _ => unreachable!("not an accessor native"),
        }
    }

    /// The generator and async generator natives, and the iterator's close, self and completion
    /// methods that run through them.
    fn iterator_generator_native(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            IteratorNative::IteratorClose => self.iterator_close(p, this),
            IteratorNative::IteratorSelf | IteratorNative::AsyncIteratorSelf => Ok(this),
            IteratorNative::IteratorReturn => self.generator_return(p, this, args),
            IteratorNative::IteratorThrow => self.generator_throw(p, this, args),
            IteratorNative::GeneratorNext
            | IteratorNative::GeneratorReturn
            | IteratorNative::GeneratorThrow => {
                self.generator_prototype_method(p, crate::library_surface::Native::from(native), this, args)
            }
            IteratorNative::AsyncGeneratorNext
            | IteratorNative::AsyncGeneratorReturn
            | IteratorNative::AsyncGeneratorThrow => {
                self.async_generator_method(p, crate::library_surface::Native::from(native), this, args)
            }
            _ => unreachable!("not a generator native"),
        }
    }
}
