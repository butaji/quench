//! Iterator, generator, and iterator-helper natives of the collection dispatch: the protocol methods, the Iterator.prototype accessors, and the generator completions.

use super::*;

impl Vm {
    pub(super) fn collection_iterator_native(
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
            IteratorNative::IteratorMap
            | IteratorNative::IteratorFilter
            | IteratorNative::IteratorTake
            | IteratorNative::IteratorDrop
            | IteratorNative::IteratorFlatMap
            | IteratorNative::IteratorReduce
            | IteratorNative::IteratorToArray
            | IteratorNative::IteratorForEach
            | IteratorNative::IteratorEvery
            | IteratorNative::IteratorFind
            | IteratorNative::IteratorSome => {
                self.iterator_prototype_method(p, native, this, args)
            }
            IteratorNative::IteratorConcat
            | IteratorNative::IteratorZip
            | IteratorNative::IteratorZipKeyed => {
                self.iterator_static_method(p, native, args)
            }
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
        }
    }
}
