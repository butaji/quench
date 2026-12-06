use super::*;

const DEFAULT_FLAT_DEPTH: usize = 1;
const UNBOUNDED_FLAT_DEPTH: usize = usize::MAX;

/// One array being flattened. Its `source` stays on the call roots (`active_call_roots`)
/// while the frame is live: frames nest last in, first out, as those roots do.
struct FlattenFrame {
    source: Value,
    length: usize,
    index: usize,
    depth: usize,
}

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn array_flatten_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
        let receiver = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.with_call_roots([this, argument, receiver], |vm| {
            let source = vm.box_object_or_type_error(p, this)?;
            vm.call_stack.active_call_roots.push(source);
            let length = vm.array_like_length(p, source)?;
            let (depth, mapper) = vm.flatten_options(p, native, argument, receiver)?;
            let target = vm.array_species_create(p, source, 0)?;
            vm.call_stack.active_call_roots.push(target);
            let mut frames = vec![FlattenFrame {
                source,
                length,
                index: 0,
                depth,
            }];
            match mapper {
                Some((callback, receiver)) => {
                    vm.with_prepared_callback(callback, receiver, |vm, prepared| {
                        vm.flatten_into(p, target, &mut frames, Some(prepared))
                    })?
                }
                None => vm.flatten_into(p, target, &mut frames, None)?,
            }
            Ok(target)
        })
    }

    /// The depth and mapper of a flattening native: `flat` takes its depth from `argument`, and
    /// `flatMap` maps each element through the callback `argument`, called with `receiver`.
    fn flatten_options(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        argument: Value,
        receiver: Value,
    ) -> Result<(usize, Option<(Value, Value)>), JsError> {
        let mut depth = DEFAULT_FLAT_DEPTH;
        let mapper = if native == Native::ArrayFlatMap {
            if !self.is_function(argument) {
                return Err(self.type_error(p, "flatMap callback is not callable".into()));
            }
            Some((argument, receiver))
        } else {
            if argument != Value::UNDEFINED {
                depth = self.flatten_depth_of(p, argument)?;
            }
            None
        };
        Ok((depth, mapper))
    }

    /// The depth `flat` takes from its argument: NaN and the non-positive keep none, an infinite
    /// depth flattens without a bound, and any other truncates.
    fn flatten_depth_of(&mut self, p: &ResidualProgram, argument: Value) -> Result<usize, JsError> {
        Ok(match self.to_number(p, argument)? {
            value if value.is_nan() || value <= 0.0 => 0,
            value if value.is_infinite() => UNBOUNDED_FLAT_DEPTH,
            value => value.trunc() as usize,
        })
    }

    /// Runs `frames` to completion, appending leaves to `target`. Each nested frame pushes its
    /// source onto the call roots and pops it when done; the caller's `with_call_roots`
    /// drops whatever an error leaves.
    fn flatten_into(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        frames: &mut Vec<FlattenFrame>,
        mut mapper: Option<&mut PreparedCallback>,
    ) -> Result<(), JsError> {
        let mut target_index = 0;
        while let Some(frame) = frames.last_mut() {
            if frame.index == frame.length {
                frames.pop();
                if !frames.is_empty() {
                    self.call_stack.active_call_roots.pop();
                }
                continue;
            }
            let (source, index, depth) = (frame.source, frame.index, frame.depth);
            frame.index += 1;
            let key = Value::number(index as f64);
            if !self.has_property(p, source, key)? {
                continue;
            }
            let mut value = self.get_index(p, source, key)?;
            if frames.len() == 1
                && let Some(prepared) = mapper.as_deref_mut()
            {
                value = self.call_prepared(p, prepared, &[value, key, source])?;
            }
            self.call_stack.active_call_roots.push(value);
            if self.push_nested_frame(p, frames, value, depth)? {
                continue;
            }
            self.append_flat_leaf(p, target, target_index, value)?;
            target_index += 1;
        }
        Ok(())
    }

    /// Stores the leaf `value` at `target_index` of `target`, then drops its call root.
    fn append_flat_leaf(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        target_index: usize,
        value: Value,
    ) -> Result<(), JsError> {
        if target_index as f64 >= MAX_SAFE_INTEGER {
            return Err(self.type_error(p, "flattened array index exceeds safe integer".into()));
        }
        self.create_data_property_or_throw(p, target, target_index, value)?;
        self.call_stack.active_call_roots.pop();
        Ok(())
    }

    /// Pushes `value` as a nested frame when it is an array to flatten at `depth`, and returns
    /// true; any other value is a leaf, and returns false.
    fn push_nested_frame(
        &mut self,
        p: &ResidualProgram,
        frames: &mut Vec<FlattenFrame>,
        value: Value,
        depth: usize,
    ) -> Result<bool, JsError> {
        if depth == 0 || !self.is_array(p, value)? {
            return Ok(false);
        }
        let length = self.array_like_length(p, value)?;
        let depth = if depth == UNBOUNDED_FLAT_DEPTH {
            depth
        } else {
            depth - 1
        };
        // The pushed root stays as the nested frame's.
        frames.push(FlattenFrame {
            source: value,
            length,
            index: 0,
            depth,
        });
        Ok(true)
    }
}
