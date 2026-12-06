//! value serializer: encode errors.

use super::*;

impl Vm {
    /// `WriteJSError`: prototype, message and stack, then a cause that may refer back.
    pub(super) fn wire_error<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        error: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        let error_root = self.core.heap.root(error);
        let mut fields = [None, None];
        for (index, name) in ["message", "cause"].into_iter().enumerate() {
            let key = self.core.heap.alloc_string(name.into());
            let error = self.core.heap.root_value(error_root).unwrap();
            if let Some((value, attributes)) = self.ordinary_own_property(program, error, key)?
                && !attributes.accessor
            {
                fields[index] = Some(self.core.heap.root(value));
            }
        }
        let result = self.wire_error_body(program, serializer, hooks, &output, error_root, &fields);
        for root in fields.into_iter().flatten().chain([error_root]) {
            self.core.heap.release_root(root);
        }
        result
    }

    /// The written form of `WriteJSError` once its message and cause are rooted.
    fn wire_error_body<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        output: &WireOutput,
        error_root: RootId,
        fields: &[Option<RootId>; 2],
    ) -> Result<(), JsError> {
        put_tag(output, tag::ERROR);
        self.wire_error_prototype(program, output, error_root)?;
        if let Some(message) = fields[0] {
            let message = self.core.heap.root_value(message).unwrap();
            let message = self.coerce_js_string(program, message)?;
            put_varint(output, u64::from(error_tag::MESSAGE));
            put_string(output, message.units());
        }
        self.wire_error_stack(program, output, error_root)?;
        if let Some(cause) = fields[1] {
            put_varint(output, u64::from(error_tag::CAUSE));
            let cause = self.core.heap.root_value(cause).unwrap();
            self.wire_write(program, serializer, hooks, cause)?;
        }
        put_varint(output, u64::from(error_tag::END));
        Ok(())
    }

    /// The prototype tag of an error whose `name` is one of `ERROR_PROTOTYPES`.
    fn wire_error_prototype(
        &mut self,
        program: &ResidualProgram,
        output: &WireOutput,
        error_root: RootId,
    ) -> Result<(), JsError> {
        let name_atom = self.intern_atom("name");
        let error = self.core.heap.root_value(error_root).unwrap();
        let name = self.get_property(program, error, name_atom)?;
        let name = self.to_string(program, name)?;
        if let Some((_, _, prototype)) = ERROR_PROTOTYPES
            .iter()
            .find(|(candidate, _, _)| *candidate == name)
        {
            put_varint(output, u64::from(*prototype));
        }
        Ok(())
    }

    /// The `stack` of an error, when it is a string.
    fn wire_error_stack(
        &mut self,
        program: &ResidualProgram,
        output: &WireOutput,
        error_root: RootId,
    ) -> Result<(), JsError> {
        let stack_atom = self.intern_atom("stack");
        let error = self.core.heap.root_value(error_root).unwrap();
        let stack = self.get_property(program, error, stack_atom)?;
        if let Some(stack) = self.core.heap.string(stack).cloned() {
            put_varint(output, u64::from(error_tag::STACK));
            put_string(output, stack.units());
        }
        Ok(())
    }
}
