use super::*;

const WITH_ARGUMENT_COUNT: usize = 2;
const SPLICE_INSERT_ARGUMENT_START: usize = 2;

// A copy reads only retained source indices; replacements never invoke a getter.
enum ArrayCopyPlan<'a> {
    Reversed,
    Replaced {
        index: usize,
        value: Option<RootId>,
    },
    Spliced {
        start: usize,
        deleted: usize,
        inserted: &'a [RootId],
    },
}

enum ArrayCopyElement {
    Source(usize),
    Inserted(Option<RootId>),
}

impl ArrayCopyPlan<'_> {
    fn element(&self, index: usize, source_length: usize) -> ArrayCopyElement {
        match *self {
            Self::Reversed => ArrayCopyElement::Source(source_length - 1 - index),
            Self::Replaced {
                index: replaced,
                value,
            } if index == replaced => ArrayCopyElement::Inserted(value),
            Self::Replaced { .. } => ArrayCopyElement::Source(index),
            Self::Spliced { start, .. } if index < start => ArrayCopyElement::Source(index),
            Self::Spliced {
                start, inserted, ..
            } if index < start + inserted.len() => {
                ArrayCopyElement::Inserted(Some(inserted[index - start]))
            }
            Self::Spliced {
                deleted, inserted, ..
            } => ArrayCopyElement::Source(index - inserted.len() + deleted),
        }
    }
}

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn array_copy_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The dense body of `with` (`plain_array_with`) first, unless the in-place attempt declined it.
        if native == Native::ArrayWith
            && self.call.declined_fast.take() != Some(Native::ArrayWith)
            && let Some(with) = self.plain_array_with(this, args)
        {
            return Ok(with);
        }
        let source = self.box_object_or_type_error(p, this)?;
        let source = self.heap.root(source);
        let arguments = self.root_copy_arguments(native, args);
        let mut target = None;
        let outcome = (|| {
            let source_value = self.heap.root_value(source).unwrap();
            let length = self.array_like_length(p, source_value)?;
            let (plan, result_length) = self.copy_plan(p, native, &arguments, length)?;
            if result_length > MAX_ARRAY_LENGTH {
                return Err(self.range_error(p, "invalid array length".into()));
            }
            let result = self.new_array(Vec::with_capacity(result_length));
            let result_root = self.heap.root(result);
            target = Some(result_root);
            self.fill_copy_target(p, source, &plan, length, result_root, result_length)?;
            Ok(self.heap.root_value(result_root).unwrap())
        })();
        self.release_copy_roots(target, arguments, source);
        outcome
    }

    /// The arguments a copying native reads, rooted for the copy: `with` reads its first two,
    /// `toSpliced` all of them.
    fn root_copy_arguments(&mut self, native: Native, args: &[Value]) -> Vec<RootId> {
        let used_arguments = match native {
            Native::ArrayToReversed => &[][..],
            Native::ArrayWith => &args[..args.len().min(WITH_ARGUMENT_COUNT)],
            Native::ArrayToSpliced => args,
            _ => unreachable!("non-copying native routed to array copy dispatch"),
        };
        used_arguments
            .iter()
            .map(|value| self.heap.root(*value))
            .collect()
    }

    /// The plan of a copying native over `length` source elements, with its result's length.
    fn copy_plan<'a>(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        arguments: &'a [RootId],
        length: usize,
    ) -> Result<(ArrayCopyPlan<'a>, usize), JsError> {
        match native {
            Native::ArrayToReversed => Ok((ArrayCopyPlan::Reversed, length)),
            Native::ArrayWith => self.with_copy_plan(p, arguments, length),
            Native::ArrayToSpliced => self.spliced_copy_plan(p, arguments, length),
            _ => unreachable!("non-copying native routed to array copy dispatch"),
        }
    }

    /// `with`'s plan: the element at the relative index of its first argument becomes its second.
    fn with_copy_plan<'a>(
        &mut self,
        p: &ResidualProgram,
        arguments: &'a [RootId],
        length: usize,
    ) -> Result<(ArrayCopyPlan<'a>, usize), JsError> {
        if length > MAX_ARRAY_LENGTH {
            return Err(self.range_error(p, "invalid array length".into()));
        }
        let index = arguments
            .first()
            .map(|root| self.heap.root_value(*root).unwrap())
            .unwrap_or(Value::UNDEFINED);
        let number = self.to_number(p, index)?;
        let index = if number.is_nan() { 0.0 } else { number.trunc() };
        let actual_index = if index < 0.0 {
            length as f64 + index
        } else {
            index
        };
        if actual_index < 0.0 || actual_index >= length as f64 {
            return Err(self.range_error(p, "array index out of range".into()));
        }
        Ok((
            ArrayCopyPlan::Replaced {
                index: actual_index as usize,
                value: arguments.get(1).copied(),
            },
            length,
        ))
    }

    /// `toSpliced`'s plan: the start and deleted count clamp to the source, and the inserted
    /// items follow; a result past the safe integer throws.
    fn spliced_copy_plan<'a>(
        &mut self,
        p: &ResidualProgram,
        arguments: &'a [RootId],
        length: usize,
    ) -> Result<(ArrayCopyPlan<'a>, usize), JsError> {
        let start = arguments
            .first()
            .copied()
            .map(|root| {
                let value = self.heap.root_value(root).unwrap();
                self.coerce_relative_index(p, value, length)
            })
            .transpose()?
            .unwrap_or(0);
        let remaining = length - start;
        let deleted = self.spliced_deleted_count(p, arguments, remaining)?;
        let inserted = arguments
            .get(SPLICE_INSERT_ARGUMENT_START..)
            .unwrap_or_default();
        let result_length = length - deleted + inserted.len();
        if result_length as f64 > MAX_SAFE_INTEGER {
            return Err(self.type_error(p, "array-like length exceeds safe integer".into()));
        }
        Ok((
            ArrayCopyPlan::Spliced {
                start,
                deleted,
                inserted,
            },
            result_length,
        ))
    }

    /// `toSpliced`'s deleted count: its second argument clamped to the `remaining` elements from
    /// the start; with no arguments none, and with only the start argument all of them.
    fn spliced_deleted_count(
        &mut self,
        p: &ResidualProgram,
        arguments: &[RootId],
        remaining: usize,
    ) -> Result<usize, JsError> {
        Ok(match arguments.get(1).copied() {
            None if arguments.is_empty() => 0,
            None => remaining,
            Some(root) => {
                let value = self.heap.root_value(root).unwrap();
                let number = self.to_number(p, value)?;
                if number.is_nan() || number <= 0.0 {
                    0
                } else if number.is_infinite() {
                    remaining
                } else {
                    (number.trunc() as usize).min(remaining)
                }
            }
        })
    }

    /// Pushes each element of `plan` onto the new array `result_root`: a source element is read by
    /// [[Get]] in order, an inserted one is stored as given.
    fn fill_copy_target(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        plan: &ArrayCopyPlan<'_>,
        length: usize,
        result_root: RootId,
        result_length: usize,
    ) -> Result<(), JsError> {
        for index in 0..result_length {
            let value = match plan.element(index, length) {
                ArrayCopyElement::Source(index) => {
                    let source = self.heap.root_value(source).unwrap();
                    self.get_index(p, source, Value::number(index as f64))?
                }
                ArrayCopyElement::Inserted(root) => root
                    .map(|root| self.heap.root_value(root).unwrap())
                    .unwrap_or(Value::UNDEFINED),
            };
            let result = self.heap.root_value(result_root).unwrap();
            if self
                .heap
                .grow_array_elements(result, |elements, arena| elements.push(arena, value))
                .is_none()
            {
                unreachable!("fresh copy target remains an array");
            }
        }
        Ok(())
    }

    /// Releases the roots a copy held: its target, its arguments and its source.
    fn release_copy_roots(
        &mut self,
        target: Option<RootId>,
        arguments: Vec<RootId>,
        source: RootId,
    ) {
        if let Some(target) = target {
            self.heap.release_root(target);
        }
        for argument in arguments {
            self.heap.release_root(argument);
        }
        self.heap.release_root(source);
    }
}

impl Vm {
    /// `[...source]` appended to the empty literal `array`: an intact array without holes
    /// (`array_iteration_intact`, `present_dense_elements`) yields exactly its elements, so
    /// the literal shares their backing, copied on either's first write. `false` changes
    /// nothing.
    pub(super) fn share_spread_elements(&mut self, array: Value, source: Value) -> bool {
        if self.dense_array_length(array) != Some(0) || !self.array_iteration_intact(source) {
            return false;
        }
        let Some(length) = self
            .heap
            .array(source)
            .and_then(|object| object.elements_if_backed(self.heap.extras_arena()).map(|elements| elements.len(self.heap.element_arena())))
        else {
            return false;
        };
        if self.present_dense_elements(source, 0..length).is_none() {
            return false;
        }
        let values = self
            .heap
            .array(source)
            .expect("matched an array above")
            .elements(self.heap.extras_arena())
            .values_cow(self.heap.element_arena())
            .to_vec();
        let elements = crate::heap::ArrayElements::from_slice(self.heap.element_arena_mut(), &values);
        let (target, arena) = self
            .heap
            .array_elements_mut(array)
            .expect("matched an array above");
        std::mem::replace(target, elements).release(arena);
        true
    }
}
