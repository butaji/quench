use super::*;
use crate::heap::BufferState;

pub(crate) mod buffer_views;
mod species;

const BYTE_OFFSET_ARGUMENT: usize = 1;
const LENGTH_ARGUMENT: usize = 2;

enum TypedArrayInitialization {
    Length(usize),
    ArrayLike(usize),
    TypedArray(usize),
    List(Vec<RootId>),
}

/// The roots one typed array constructor call holds, released when it returns.
struct ConstructRoots {
    source_root: RootId,
    offset: Option<RootId>,
    requested_length: Option<RootId>,
    new_target_root: Option<RootId>,
    initialization: Option<TypedArrayInitialization>,
    backing: Option<RootId>,
    target: Option<RootId>,
    prototype_root: Option<RootId>,
}

impl Vm {
    pub(super) fn validate_typed_array_result(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        minimum_length: usize,
        for_writing: bool,
    ) -> Result<(), JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(target) else {
            return Err(
                self.expected_error(p, Expected::TypedArrayConstructorReturnedInvalidResult)
            );
        };
        let immutable = matches!(
            self.heap.get(*buffer),
            Some(Cell::ArrayBuffer {
                state: BufferState::Immutable,
                ..
            })
        );
        if self.typed_array_out_of_bounds(target)
            || self.array_buffer_detached(*buffer)
            || (for_writing && immutable)
            || self
                .typed_array_length(target)
                .is_none_or(|length| length < minimum_length)
        {
            return Err(self.expected_error(p, Expected::TypedArrayConstructorResultIsNotWritable));
        }
        Ok(())
    }

    #[quench_macros::test_visible]
    pub(super) fn construct_typed_array_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        kind: TypedArrayKind,
        name: &str,
    ) -> Result<Value, JsError> {
        self.construct_typed_array_with_new_target(p, args, kind, name, None)
    }

    pub(super) fn construct_typed_array_with_new_target(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        kind: TypedArrayKind,
        name: &str,
        new_target: Option<Value>,
    ) -> Result<Value, JsError> {
        let source_root = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let source = self.heap.root_value(source_root).unwrap();
        let buffer_source = matches!(self.heap.get(source), Some(Cell::ArrayBuffer { .. }));
        let (offset, requested_length) = self.buffer_view_arguments(args, buffer_source);
        let new_target_root = new_target.map(|value| self.heap.root(value));
        let mut roots = ConstructRoots {
            source_root,
            offset,
            requested_length,
            new_target_root,
            initialization: None,
            backing: None,
            target: None,
            prototype_root: None,
        };
        let outcome = self.construct_with_roots(p, kind, name, buffer_source, &mut roots);
        self.release_construct_roots(roots);
        outcome
    }

    /// The constructor's work once its arguments are rooted: the source's initialization, the
    /// prototype, then the buffer view or the fresh view, recording what it roots in `roots`.
    fn construct_with_roots(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        name: &str,
        buffer_source: bool,
        roots: &mut ConstructRoots,
    ) -> Result<Value, JsError> {
        let source_root = roots.source_root;
        let source = self.heap.root_value(source_root).unwrap();
        if !self.is_object_like(source) {
            roots.initialization = Some(self.typed_array_initialization(p, source_root)?);
        }
        let prototype = self.constructed_prototype(p, kind, roots.new_target_root)?;
        let prototype = self.heap.root(prototype);
        roots.prototype_root = Some(prototype);
        if buffer_source {
            return self.construct_from_buffer(
                p,
                name,
                kind,
                source_root,
                roots.offset,
                roots.requested_length,
                prototype,
            );
        }
        self.construct_from_values(
            p,
            kind,
            source_root,
            prototype,
            &mut roots.initialization,
            &mut roots.backing,
            &mut roots.target,
        )
    }

    /// The prototype a constructed view takes: the new target's for `new`, else the kind's.
    fn constructed_prototype(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        new_target_root: Option<RootId>,
    ) -> Result<Value, JsError> {
        let Some(root) = new_target_root else {
            return Ok(self.typed_array_proto(kind));
        };
        let new_target = self.heap.root_value(root).unwrap();
        let native = kind.native();
        Ok(self
            .native_constructor_prototype(p, new_target, native)?
            .expect("typed array constructors have intrinsic prototypes"))
    }

    /// Releases the roots a constructor call took, then the values of a list initialization.
    fn release_construct_roots(&mut self, roots: ConstructRoots) {
        let rooted = [
            Some(roots.source_root),
            roots.offset,
            roots.requested_length,
            roots.backing,
            roots.target,
            roots.prototype_root,
            roots.new_target_root,
        ];
        for root in rooted.into_iter().flatten() {
            self.heap.release_root(root);
        }
        if let Some(TypedArrayInitialization::List(values)) = roots.initialization {
            for value in values {
                self.heap.release_root(value);
            }
        }
    }

    /// A typed array constructor's fresh form: a new buffer of the length the source gives, filled
    /// from the source's elements (`initialization`), with `backing`, `target` rooted for release.
    fn construct_from_values(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        source_root: RootId,
        prototype_root: RootId,
        initialization: &mut Option<TypedArrayInitialization>,
        backing: &mut Option<RootId>,
        target: &mut Option<RootId>,
    ) -> Result<Value, JsError> {
        let (length, byte_length, copied) =
            self.initial_elements(p, source_root, kind, initialization)?;
        let source_copied = copied.is_some();
        let (buffer_root, target_root) =
            self.new_constructed_view(p, kind, prototype_root, length, byte_length, copied)?;
        *backing = Some(buffer_root);
        *target = Some(target_root);
        if !source_copied {
            self.fill_constructed_elements(p, source_root, target_root, length, initialization)?;
        }
        Ok(self.heap.root_value(target_root).unwrap())
    }

    /// Read an iterable completely before any effectful conversion. A dense
    /// Number list has neither observable steps nor effectful conversions.
    fn initial_elements(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        kind: TypedArrayKind,
        initialization: &mut Option<TypedArrayInitialization>,
    ) -> Result<(usize, usize, Option<Vec<u8>>), JsError> {
        if initialization.is_none() {
            let object = self.heap.root_value(source).unwrap();
            if let Some((length, bytes)) = self.dense_number_bytes(object, kind) {
                return Ok((length, bytes.len(), Some(bytes)));
            }
            *initialization = Some(self.typed_array_initialization(p, source)?);
        }
        let length = initialization_length(initialization.as_ref().unwrap());
        let byte_length = kind
            .byte_length(length)
            .ok_or_else(|| self.range_error(p, "typed array byte length is out of range".into()))?;
        let copied = self.same_kind_source_bytes(source, kind, byte_length, initialization);
        Ok((length, byte_length, copied))
    }

    /// Speculative bytes stay private. On the first non-number discard
    /// them and let the iterator snapshot the whole input before coercion.
    fn dense_number_bytes(
        &mut self,
        source: Value,
        kind: TypedArrayKind,
    ) -> Option<(usize, Vec<u8>)> {
        if kind.is_bigint() {
            return None;
        }
        let length = self.intact_spread_length(source)?;
        let array = self.heap.array(source)?;
        let extras = self.heap.extras_arena();
        let arena = self.heap.element_arena();
        if array.origin(extras, arena) != 0 {
            return None;
        }
        let values = array.elements(extras).iter(arena);
        let mut bytes = super::array_buffer::zeroed_byte_vec(kind.byte_length(length)?)?;
        for (field, value) in bytes.chunks_exact_mut(kind.width()).zip(values) {
            let word = crate::staged::typed_elements::element_word(kind, value.as_number()?);
            field.copy_from_slice(&word[..field.len()]);
        }
        Some((length, bytes))
    }

    /// The bytes of a same-kind typed array source, copied straight into a new backing store
    /// instead of zeroing it first; `None` for any other source.
    fn same_kind_source_bytes(
        &mut self,
        source_root: RootId,
        kind: TypedArrayKind,
        byte_length: usize,
        initialization: &Option<TypedArrayInitialization>,
    ) -> Option<Vec<u8>> {
        matches!(initialization, Some(TypedArrayInitialization::TypedArray(_)))
            .then(|| self.heap.root_value(source_root).unwrap())
            .filter(|source| {
                matches!(self.heap.get(*source), Some(Cell::TypedArray { object, .. }) if object.native.kind() == kind)
            })
            .and_then(|source| self.embedding_with_view_bytes(source, |bytes| bytes.get(..byte_length).map(<[u8]>::to_vec))?)
    }

    /// A new view of `length` elements over a new buffer of `byte_length` bytes (`copied` when given),
    /// returning the buffer and the view rooted.
    fn new_constructed_view(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        prototype_root: RootId,
        length: usize,
        byte_length: usize,
        copied: Option<Vec<u8>>,
    ) -> Result<(RootId, RootId), JsError> {
        let buffer = match copied {
            Some(bytes) => self.fixed_array_buffer_from(bytes.into(), false),
            None => self.new_fixed_array_buffer(p, byte_length, false)?,
        };
        let buffer_root = self.heap.root(buffer);
        let typed_array = self.heap.alloc(Cell::TypedArray {
            object: Box::new(crate::heap::BufferViewObject {
                native: crate::heap::NativeView::typed(kind),
                object: Self::empty_object(self.heap.root_value(prototype_root).unwrap()),
                offset: 0,
            }),
            buffer: self.heap.root_value(buffer_root).unwrap(),
            length: crate::heap::ViewLength::fixed(length),
        });
        Ok((buffer_root, self.heap.root(typed_array)))
    }

    /// Fills the new view `target_root` with the source's elements: a typed source's unless its
    /// bytes were copied (`source_copied`), otherwise each listed or array-like element.
    fn fill_constructed_elements(
        &mut self,
        p: &ResidualProgram,
        source_root: RootId,
        target_root: RootId,
        length: usize,
        initialization: &Option<TypedArrayInitialization>,
    ) -> Result<(), JsError> {
        if matches!(
            initialization,
            Some(TypedArrayInitialization::TypedArray(_))
        ) {
            let source = self.heap.root_value(source_root).unwrap();
            let target = self.heap.root_value(target_root).unwrap();
            return self.typed_array_copy_elements(p, source, target, 0, length);
        }
        self.fill_listed_or_array_like(p, source_root, target_root, length, initialization)
    }

    /// Sets each of the first `length` elements of the new view `target_root` from its list, or from its array-like source.
    fn fill_listed_or_array_like(
        &mut self,
        p: &ResidualProgram,
        source_root: RootId,
        target_root: RootId,
        length: usize,
        initialization: &Option<TypedArrayInitialization>,
    ) -> Result<(), JsError> {
        for index in 0..length {
            let value = match initialization.as_ref().unwrap() {
                TypedArrayInitialization::Length(_) => break,
                TypedArrayInitialization::TypedArray(_) => {
                    unreachable!("typed sources use buffer copying")
                }
                TypedArrayInitialization::List(values) => {
                    self.heap.root_value(values[index]).unwrap()
                }
                TypedArrayInitialization::ArrayLike(_) => {
                    let source = self.heap.root_value(source_root).unwrap();
                    self.get_index(p, source, Value::number(index as f64))?
                }
            };
            let target = self.heap.root_value(target_root).unwrap();
            self.typed_array_set(p, target, index, value)?;
        }
        Ok(())
    }

    fn typed_array_initialization(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
    ) -> Result<TypedArrayInitialization, JsError> {
        let object = self.heap.root_value(source).unwrap();
        if let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(object) {
            if self.typed_array_out_of_bounds(object) || self.array_buffer_detached(*buffer) {
                return Err(self.expected_error(p, Expected::TypedArraySourceIsNotValid));
            }
            let length = self.typed_array_length(object).unwrap_or_default();
            return Ok(TypedArrayInitialization::TypedArray(length));
        }
        if !self.is_object_like(object) {
            return self.length_initialization(p, object);
        }
        if let Some(values) = self.iterable_initialization(p, source, object)? {
            return Ok(values);
        }
        let object = self.heap.root_value(source).unwrap();
        let length = self.array_like_length(p, object)?;
        let object = self.heap.root_value(source).unwrap();
        self.prepare_array_like_reads(object, length);
        Ok(TypedArrayInitialization::ArrayLike(length))
    }

    /// The length a non-object source gives: its ToIndex, with its own diagnostic.
    fn length_initialization(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<TypedArrayInitialization, JsError> {
        // TypedArray length failures have a distinct diagnostic from
        // ArrayBuffer length failures. Keep ToIndex's conversion rules,
        // but preserve the original number for Node's constructor error.
        let number = self.to_number(p, object)?;
        let Some(length) = crate::units::to_index(number) else {
            return Err(self.range_error(
                p,
                format!(
                    "Invalid typed array length: {}",
                    crate::number_to_string::format(number)
                ),
            ));
        };
        Ok(TypedArrayInitialization::Length(length))
    }

    /// The elements of an iterable source, listed through its iterator method; `None` when the
    /// source has no iterator method.
    fn iterable_initialization(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        object: Value,
    ) -> Result<Option<TypedArrayInitialization>, JsError> {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::Iterator) else {
            return Ok(None);
        };
        let method = self.get_index(p, object, symbol)?;
        if method.is_undefined() || method.is_null() {
            return Ok(None);
        }
        if !self.is_function(method) {
            return Err(self.expected_error(p, Expected::IteratorMethodIsNotCallable));
        }
        let object = self.heap.root_value(source).unwrap();
        let values = self.rooted_iterator_list(p, object, method)?;
        Ok(Some(TypedArrayInitialization::List(values)))
    }

    /// Prepares the derived lookup for repeated array-like element reads of `object`, when it has
    /// more than one element. Getters still run normally; mutations select a new immutable shape.
    fn prepare_array_like_reads(&mut self, object: Value, length: usize) {
        if length > 1
            && let Some(shape) = self.object_data(object).map(Object::shape)
        {
            self.shape_entry_count(shape);
        }
    }
}

/// The element count a typed array initialization gives the new array.
fn initialization_length(initialization: &TypedArrayInitialization) -> usize {
    match initialization {
        TypedArrayInitialization::Length(length)
        | TypedArrayInitialization::ArrayLike(length)
        | TypedArrayInitialization::TypedArray(length) => *length,
        TypedArrayInitialization::List(values) => values.len(),
    }
}
