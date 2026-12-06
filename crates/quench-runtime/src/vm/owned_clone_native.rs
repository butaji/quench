//! No guest property access during owned clone metadata/materialization.
use super::*;
use crate::owned_clone::{Metadata, Node};
/// What an owned clone's view covers of its backing buffer, whose byte length is `bytes_len`: from
/// `offset` bytes, `length` units, or the buffer's length when `tracking` it.
#[derive(Clone, Copy)]
struct ViewSpan {
    buffer: Value,
    bytes_len: usize,
    offset: usize,
    length: usize,
    tracking: bool,
}

impl Vm {
    pub(crate) fn embedding_clone_metadata(
        &mut self,
        root: RootId,
    ) -> Result<Option<Metadata<Value>>, JsError> {
        let v = self.embedding_value(root)?;
        if self.error_is_error(v) {
            return Ok(Some(Metadata::Error(self.error_clone_kind(v).into())));
        }
        if let Some(Cell::ArrayBuffer {
            bytes,
            shared: true,
            ..
        }) = self.core.heap.get(v)
            && let Some(backing) = bytes.shared_backing()
        {
            return Ok(Some(Metadata::SharedBuffer(backing)));
        }
        Ok(self.cell_clone_metadata(v))
    }

    /// The built-in error class whose prototype `v` inherits, named as an owned clone names it.
    fn error_clone_kind(&mut self, v: Value) -> &'static str {
        let proto = self
            .object_data(v)
            .map(|o| o.proto())
            .unwrap_or(Value::NULL);
        [
            (Native::EvalError, "EvalError"),
            (Native::RangeError, "RangeError"),
            (Native::ReferenceError, "ReferenceError"),
            (Native::SyntaxError, "SyntaxError"),
            (Native::TypeError, "TypeError"),
            (Native::URIError, "URIError"),
        ]
        .into_iter()
        .find(|&(native, _)| proto == self.intrinsic_builtin_prototype(native))
        .map_or("Error", |(_, name)| name)
    }

    /// The metadata of a cell that is neither an error nor a shared buffer.
    fn cell_clone_metadata(&self, v: Value) -> Option<Metadata<Value>> {
        match self.core.heap.get(v) {
            Some(Cell::RegExp { meta, .. }) => Some(regexp_clone_metadata(meta)),
            Some(Cell::ArrayBuffer {
                bytes,
                shared,
                detached,
                max_byte_length,
                resizable,
                ..
            }) => Some(Metadata::Buffer {
                bytes: bytes.to_vec(),
                shared: *shared,
                detached: *detached,
                maximum: *max_byte_length,
                resizable: *resizable,
            }),
            Some(Cell::TypedArray {
                object,
                buffer,
                length,
            }) => Some(view_metadata(
                format!("{:?}", object.native.kind()),
                object,
                *buffer,
                length,
            )),
            Some(Cell::DataView {
                object,
                buffer,
                length,
            }) => Some(view_metadata("DataView".into(), object, *buffer, length)),
            _ => None,
        }
    }
    pub(crate) fn embedding_clone_bigint(&mut self, text: &str) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let digits = text.strip_prefix('-').unwrap_or(text);
        if digits.is_empty()
            || !digits.bytes().all(|x| x.is_ascii_digit())
            || (digits.len() > 1 && digits.starts_with('0'))
            || text == "-0"
        {
            return Err(self.type_error(&program, "Invalid owned clone BigInt".into()));
        }
        let Ok(value) = text.parse() else {
            return Err(self.type_error(&program, "Invalid owned clone BigInt".into()));
        };
        Ok(self.core.heap.alloc(Cell::bigint(value)))
    }
    pub(crate) fn embedding_clone_allocate(
        &mut self,
        node: &Node,
        operands: &[RootId],
    ) -> Result<Value, JsError> {
        let p = self.embedding_program()?;
        match node {
            Node::SharedBuffer(backing) => Ok(self.embedding_clone_shared_buffer(backing)),
            Node::Array(length, _) => self.embedding_clone_array(&p, *length),
            Node::Object(_) | Node::Map(_) | Node::Set(_) => {
                Ok(self.embedding_clone_collection(node))
            }
            Node::Date(n) => Ok(self.embedding_clone_date(*n)),
            Node::Boxed(_) => self.embedding_clone_boxed(operands),
            Node::RegExp(source, flags) => self.embedding_clone_regexp(&p, source, flags),
            Node::Buffer {
                bytes,
                maximum,
                resizable,
            } => self.embedding_clone_buffer(&p, bytes, *maximum, *resizable),
            Node::View {
                kind,
                offset,
                length,
                tracking,
                ..
            } => self.embedding_clone_view_node(&p, operands, (kind, *offset, *length, *tracking)),
            Node::Error { kind, .. } => self.embedding_clone_error(&p, kind),
        }
    }

    /// The value of the owned clone's operand `index`, read through its root in `operands`.
    fn embedding_clone_operand(&self, operands: &[RootId], index: usize) -> Result<Value, JsError> {
        let root = operands
            .get(index)
            .ok_or_else(|| JsError::validation("Missing owned clone operand".into()))?;
        self.embedding_value(*root)
    }

    /// A primitive wrapper around the owned clone's operand value.
    fn embedding_clone_boxed(&mut self, operands: &[RootId]) -> Result<Value, JsError> {
        let value = self.embedding_clone_operand(operands, 0)?;
        self.box_primitive_object(value)
    }

    /// The view described by a `Node::View`, over the owned clone's buffer operand.
    fn embedding_clone_view_node(
        &mut self,
        p: &ResidualProgram,
        operands: &[RootId],
        shape: (&str, usize, usize, bool),
    ) -> Result<Value, JsError> {
        let buffer = self.embedding_clone_operand(operands, 0)?;
        self.embedding_clone_view(p, buffer, shape)
    }

    /// A new shared buffer cell over the agent's copy of `backing`.
    fn embedding_clone_shared_buffer(
        &mut self,
        backing: &std::sync::Arc<crate::shared_backing::SharedBacking>,
    ) -> Value {
        let backing = backing.clone_for_agent();
        let proto = self.intrinsic_builtin_prototype(Native::SharedArrayBuffer);
        self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(proto)),
            bytes: crate::heap::BufferBytes::from_shared(backing.clone()),
            shared: true,
            detached: false,
            max_byte_length: backing.maximum(),
            resizable: backing.growable(),
            immutable: false,
        })
    }

    /// A new empty array whose length is `length`.
    fn embedding_clone_array(
        &mut self,
        p: &ResidualProgram,
        length: u32,
    ) -> Result<Value, JsError> {
        let prototype = self.array_prototype_for_realm(self.core.realm.globals);
        let v = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(prototype),
            Vec::new(),
        ));
        self.set_array_length(p, v, Value::number(length as f64))?;
        Ok(v)
    }

    /// The empty object, Map or Set that a container node allocates.
    fn embedding_clone_collection(&mut self, node: &Node) -> Value {
        match node {
            Node::Object(_) => self
                .heap
                .alloc_object(Self::empty_object(self.prototypes.object_proto)),
            Node::Map(_) => {
                let proto = self.intrinsic_builtin_prototype(Native::Map);
                self.core
                    .heap
                    .alloc_map(Self::empty_object(proto), Default::default())
            }
            Node::Set(_) => {
                let proto = self.intrinsic_builtin_prototype(Native::Set);
                self.core
                    .heap
                    .alloc_set(Self::empty_object(proto), Default::default())
            }
            _ => unreachable!("non-container node routed to embedding_clone_collection"),
        }
    }

    fn embedding_clone_date(&mut self, milliseconds: f64) -> Value {
        let proto = self.intrinsic_builtin_prototype(Native::Date);
        self.core.heap.alloc(Cell::Date {
            milliseconds,
            object: Box::new(Self::empty_object(proto)),
        })
    }

    fn embedding_clone_regexp(
        &mut self,
        p: &ResidualProgram,
        source: &[u16],
        flags: &str,
    ) -> Result<Value, JsError> {
        let source = self.core.heap.alloc_string(JsString::from_units(source));
        let source = self.core.heap.root(source);
        let flags = self.core.heap.alloc_string(flags.to_owned().into());
        let source_value = self.core.heap.root_value(source).unwrap();
        let result = self.regexp_create(p, source_value, flags);
        self.core.heap.release_root(source);
        result
    }

    fn embedding_clone_buffer(
        &mut self,
        p: &ResidualProgram,
        bytes: &[u8],
        maximum: usize,
        resizable: bool,
    ) -> Result<Value, JsError> {
        if bytes.len() > maximum || (!resizable && bytes.len() != maximum) {
            return Err(self.range_error(p, "Invalid owned ArrayBuffer bounds".into()));
        }
        let proto = self.intrinsic_builtin_prototype(Native::ArrayBuffer);
        Ok(self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(proto)),
            bytes: bytes.to_vec().into(),
            shared: false,
            detached: false,
            max_byte_length: maximum,
            resizable,
            immutable: false,
        }))
    }

    /// The view of kind `kind` (`DataView` or a typed array's name) over `buffer`, at `offset` bytes
    /// and `length` units, or tracking the buffer's length, as an owned clone describes it.
    fn embedding_clone_view(
        &mut self,
        p: &ResidualProgram,
        buffer: Value,
        (kind, offset, length, tracking): (&str, usize, usize, bool),
    ) -> Result<Value, JsError> {
        let Some(Cell::ArrayBuffer {
            bytes,
            detached,
            resizable,
            ..
        }) = self.core.heap.get(buffer)
        else {
            return Err(self.type_error(p, "Owned view needs ArrayBuffer".into()));
        };
        let bytes_len = bytes.len();
        if *detached || (tracking && !*resizable) {
            return Err(self.type_error(p, "Invalid owned view backing".into()));
        }
        let span = ViewSpan {
            buffer,
            bytes_len,
            offset,
            length,
            tracking,
        };
        if kind == "DataView" {
            self.embedding_clone_data_view(p, &span)
        } else {
            self.embedding_clone_typed_view(p, kind, &span)
        }
    }

    fn embedding_clone_data_view(
        &mut self,
        p: &ResidualProgram,
        span: &ViewSpan,
    ) -> Result<Value, JsError> {
        let ViewSpan {
            buffer,
            bytes_len,
            offset,
            length,
            tracking,
        } = *span;
        if offset > bytes_len || (!tracking && length > bytes_len - offset) {
            return Err(self.range_error(p, "Owned DataView out of bounds".into()));
        }
        self.materialize_global_intrinsic(p, "DataView")?;
        let proto = self.intrinsic_builtin_prototype(Native::DataView);
        Ok(self.core.heap.alloc(Cell::DataView {
            object: Box::new(crate::heap::BufferViewObject {
                native: Default::default(),
                object: Self::empty_object(proto),
                offset,
            }),
            buffer,
            length: crate::heap::ViewLength::new(length, tracking),
        }))
    }

    fn embedding_clone_typed_view(
        &mut self,
        p: &ResidualProgram,
        kind: &str,
        span: &ViewSpan,
    ) -> Result<Value, JsError> {
        let ViewSpan {
            buffer,
            offset,
            length,
            tracking,
            ..
        } = *span;
        let stem = kind.strip_suffix("Array").unwrap_or(kind);
        // The owned clone names a kind by its constructor's name without the `Array` suffix.
        let Some(kind) = crate::heap::TYPED_ARRAYS
            .iter()
            .find(|row| row.name.strip_suffix("Array") == Some(stem))
            .map(|row| row.kind)
        else {
            return Err(self.type_error(p, "Unknown owned view kind".into()));
        };
        self.embedding_clone_typed_fit(p, kind.width(), span)?;
        let proto = self.typed_array_proto(kind);
        Ok(self.core.heap.alloc(Cell::TypedArray {
            object: Box::new(crate::heap::BufferViewObject {
                native: crate::heap::NativeView::typed(kind),
                object: Self::empty_object(proto),
                offset,
            }),
            buffer,
            length: crate::heap::ViewLength::new(length, tracking),
        }))
    }

    /// Checks that a typed view of `length` units of `width` bytes at `offset` fits its buffer.
    fn embedding_clone_typed_fit(
        &mut self,
        p: &ResidualProgram,
        width: usize,
        span: &ViewSpan,
    ) -> Result<(), JsError> {
        let ViewSpan {
            bytes_len,
            offset,
            length,
            tracking,
            ..
        } = *span;
        let required = if tracking {
            0
        } else {
            length
                .checked_mul(width)
                .ok_or_else(|| self.range_error(p, "Owned view size overflow".into()))?
        };
        if offset % width != 0 || offset > bytes_len || required > bytes_len - offset {
            return Err(self.range_error(p, "Owned TypedArray out of bounds".into()));
        }
        Ok(())
    }

    /// The error object of the class named `kind`.
    fn embedding_clone_error(&mut self, p: &ResidualProgram, kind: &str) -> Result<Value, JsError> {
        let native = match kind {
            "Error" => Native::Error,
            "EvalError" => Native::EvalError,
            "RangeError" => Native::RangeError,
            "ReferenceError" => Native::ReferenceError,
            "SyntaxError" => Native::SyntaxError,
            "TypeError" => Native::TypeError,
            "URIError" => Native::URIError,
            _ => return Err(self.type_error(p, "Unknown owned Error kind".into())),
        };
        let proto = self.intrinsic_builtin_prototype(native);
        Ok(self.core.heap.alloc_object(Object::error(proto)))
    }

    pub(crate) fn embedding_clone_collection_insert(
        &mut self,
        target: RootId,
        args: &[RootId],
        map: bool,
    ) -> Result<Value, JsError> {
        let p = self.embedding_program()?;
        let target = self.embedding_value(target)?;
        let values = args
            .iter()
            .map(|r| self.embedding_value(*r))
            .collect::<Result<Vec<_>, _>>()?;
        self.call_collection_native(
            &p,
            if map { Native::MapSet } else { Native::SetAdd },
            target,
            &values,
        )
    }
}

/// The source units and flags of a regular expression, as an owned clone records them.
fn regexp_clone_metadata(meta: &crate::heap::RegExpMeta) -> Metadata<Value> {
    let units = meta.source.units();
    Metadata::RegExp(
        (0..units.len()).map(|i| units.at(i)).collect(),
        meta.flags.text(),
    )
}

/// The view metadata of a typed array or DataView cell over `buffer`.
fn view_metadata(
    kind: String,
    object: &crate::heap::BufferViewObject,
    buffer: Value,
    length: &crate::heap::ViewLength,
) -> Metadata<Value> {
    Metadata::View {
        kind,
        buffer,
        offset: object.offset,
        length: length.get().unwrap_or(0),
        tracking: length.is_tracking(),
    }
}
