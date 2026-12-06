//! Iterator, generator, and iterator-helper natives of the collection dispatch: the protocol methods, the Iterator.prototype accessors, and the generator completions.

use super::*;

impl Vm {
    pub(super) fn collection_iterator_protocol(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IteratorNext => self.iterator_next_with_args(p, this, args),
            Native::StringIteratorNext => self.string_iterator_next(p, this, args),
            Native::RegExpStringIteratorNext => self.regexp_string_iterator_next(p, this, args),
            Native::IteratorProtocolNext => self.iterator_next_with_args(p, this, args),
            Native::IteratorProtocolReturn => self.iterator_protocol_return(p, this),
            Native::IteratorFrom => self.iterator_from(p, args),
            Native::IteratorDispose => self.iterator_dispose(p, this),
            _ => unreachable!("collection_iterator_protocol dispatch is exhaustive"),
        }
    }

    pub(super) fn collection_iterator_helpers(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IteratorHelperNext => self.iterator_helper_next(p, this, args),
            Native::IteratorHelperReturn => self.iterator_helper_return(p, this),
            Native::IteratorMap
            | Native::IteratorFilter
            | Native::IteratorTake
            | Native::IteratorDrop
            | Native::IteratorFlatMap
            | Native::IteratorReduce
            | Native::IteratorToArray
            | Native::IteratorForEach
            | Native::IteratorEvery
            | Native::IteratorFind
            | Native::IteratorSome => self.iterator_prototype_method(p, native, this, args),
            Native::IteratorConcat | Native::IteratorZip | Native::IteratorZipKeyed => {
                self.iterator_static_method(p, native, args)
            }
            _ => unreachable!("collection_iterator_helpers dispatch is exhaustive"),
        }
    }

    pub(super) fn collection_iterator_prototype_accessors(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IteratorPrototypeConstructorGetter => self.iterator_prototype_getter(p),
            Native::IteratorPrototypeToStringTagGetter => {
                Ok(self.core.heap.alloc_string(JsString::from_str("Iterator")))
            }
            Native::IteratorPrototypeConstructorSetter => {
                self.iterator_prototype_setter(p, this, "constructor", args)
            }
            Native::IteratorPrototypeToStringTagSetter => {
                self.iterator_prototype_setter(p, this, "Symbol.toStringTag", args)
            }
            _ => unreachable!("collection_iterator_prototype_accessors dispatch is exhaustive"),
        }
    }

    pub(super) fn collection_iterator_completion(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayIteratorNext => self.array_iterator_next(p, this, args),
            Native::IteratorClose => self.iterator_close(p, this),
            Native::IteratorSelf => Ok(this),
            Native::AsyncIteratorSelf => Ok(this),
            Native::IteratorReturn => self.generator_return(p, this, args),
            Native::IteratorThrow => self.generator_throw(p, this, args),
            _ => unreachable!("collection_iterator_completion dispatch is exhaustive"),
        }
    }

    pub(super) fn collection_generator_methods(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::GeneratorNext | Native::GeneratorReturn | Native::GeneratorThrow => {
                self.generator_prototype_method(p, native, this, args)
            }
            Native::AsyncGeneratorNext
            | Native::AsyncGeneratorReturn
            | Native::AsyncGeneratorThrow => self.async_generator_method(p, native, this, args),
            _ => unreachable!("collection_generator_methods dispatch is exhaustive"),
        }
    }

    pub(super) fn collection_iterator_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IteratorNext
            | Native::StringIteratorNext
            | Native::RegExpStringIteratorNext
            | Native::IteratorProtocolNext
            | Native::IteratorProtocolReturn
            | Native::IteratorFrom
            | Native::IteratorDispose => self.collection_iterator_protocol(p, native, this, args),
            Native::IteratorHelperNext
            | Native::IteratorHelperReturn
            | Native::IteratorMap
            | Native::IteratorFilter
            | Native::IteratorTake
            | Native::IteratorDrop
            | Native::IteratorFlatMap
            | Native::IteratorReduce
            | Native::IteratorToArray
            | Native::IteratorForEach
            | Native::IteratorEvery
            | Native::IteratorFind
            | Native::IteratorSome
            | Native::IteratorConcat
            | Native::IteratorZip
            | Native::IteratorZipKeyed => self.collection_iterator_helpers(p, native, this, args),
            _ => self.collection_iterator_prototype_or_generator_native(p, native, this, args),
        }
    }

    fn collection_iterator_prototype_or_generator_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IteratorPrototypeConstructorGetter
            | Native::IteratorPrototypeToStringTagGetter
            | Native::IteratorPrototypeConstructorSetter
            | Native::IteratorPrototypeToStringTagSetter => {
                self.collection_iterator_prototype_accessors(p, native, this, args)
            }
            Native::ArrayIteratorNext
            | Native::IteratorClose
            | Native::IteratorSelf
            | Native::AsyncIteratorSelf
            | Native::IteratorReturn
            | Native::IteratorThrow => self.collection_iterator_completion(p, native, this, args),
            Native::GeneratorNext
            | Native::GeneratorReturn
            | Native::GeneratorThrow
            | Native::AsyncGeneratorNext
            | Native::AsyncGeneratorReturn
            | Native::AsyncGeneratorThrow => {
                self.collection_generator_methods(p, native, this, args)
            }
            _ => unreachable!("collection_iterator_native dispatch is exhaustive"),
        }
    }
}
