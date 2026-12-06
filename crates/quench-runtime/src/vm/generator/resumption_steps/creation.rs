//! Generator and async generator: creating the generator object of a generator function call.

use super::*;

impl Vm {
    pub fn call_generator(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallContext,
    ) -> Result<Value, JsError> {
        self.core
            .profile
            .function(self.program_state.active_program.raw(), id as usize);
        let function = &p.function(id as usize);
        let mut frame =
            self.generator_activation_frame(p, id, parent, this, args, context, function)?;
        if function.parameter_end_pc != 0 {
            frame = self.run_parameter_initialization(p, frame, function)?;
        }
        frame.with_objects = self
            .captured_with_objects_for_function(parent, function.inherited_with_scope, p.kind)
            .unwrap_or_default();
        let function_object = context.callee();
        let (generator_prototype, realm) =
            self.generator_prototype_and_realm(p, function, function_object)?;
        let mut object = Self::empty_object(generator_prototype);
        if let Some(function) = function_object {
            self.capture_constructed_name(&mut object, function, true);
        }
        self.allocate_generator(object, function.is_async, frame, realm)
    }

    /// The activation frame of generator function `id` called with `this` and `args` from `parent`, its
    /// parameters placed, which is suspended at its start (`GeneratorStart`).
    fn generator_activation_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallContext,
        function: &crate::bytecode::Function,
    ) -> Result<Box<Frame>, JsError> {
        let mut frame = self.pooled_frame();
        self.fill_generator_locals(&mut frame, function, args);
        if let Some(slot) = function.self_binding_slot {
            frame.locals[usize::from(slot)] = context.callee().unwrap_or(Value::UNDEFINED);
        }
        if let Some(slot) = function.arguments_slot {
            self.initialize_generator_arguments(&mut frame, slot, function, args, context)?;
        }
        self.initialize_frame_invocation(p, &mut frame, function, context, args);
        frame.function = id;
        frame.program = self.program_state.active_program;
        frame.pc = 0;
        frame.pc_is_resume = true;
        frame.binding_site_pc = None;
        frame.env = parent;
        frame.this = self.call_this_value(this, function.strict)?;
        self.initialize_activation_bindings(&mut frame, false, Value::UNDEFINED, true);
        frame.captured = false;
        frame.with_base = self.call_stack.with_stack.len();
        frame.reserve_suspension_window(function);
        // A generator's register file is filled whole, since its suspended registers are
        // scanned whole (`prepare_registers_for`), so a promoted parameter's register is
        // written by this fill and then by `place_parameters`, the one parameter pass here.
        frame.prepare_registers(function.registers, function.initial_register);
        frame.place_parameters(function, args);
        Ok(frame)
    }

    /// Runs the parameter initialization of generator `frame` to its end, returning the frame; on any
    /// outcome but completion the frame is pooled and the call fails.
    fn run_parameter_initialization(
        &mut self,
        p: &ResidualProgram,
        mut frame: Box<Frame>,
        function: &crate::bytecode::Function,
    ) -> Result<Box<Frame>, JsError> {
        self.call_stack.frames.push(frame);
        let result = self.run_frame_general_until::<true>(
            p,
            self.call_stack.frames.len() - 1,
            Some(function.parameter_end_pc as usize),
            None,
            None,
        );
        frame = self
            .call_stack
            .frames
            .pop()
            .expect("generator parameter frame exists");
        match result {
            Ok(FrameOutcome::ParameterInitializationComplete) => {}
            Ok(_) => {
                self.pool_frame(frame);
                return Err(JsError(
                    "generator parameter initialization suspended unexpectedly".into(),
                ));
            }
            Err(error) => {
                self.pool_frame(frame);
                return Err(error);
            }
        }
        Ok(frame)
    }

    /// Fills the locals of generator activation `frame`: every local undefined, then the fixed parameters
    /// from `args`, and the rest parameter's array.
    fn fill_generator_locals(
        &mut self,
        frame: &mut Box<Frame>,
        function: &crate::bytecode::Function,
        args: &[Value],
    ) {
        // Every local starts undefined, written once, a pooled frame's old values included.
        frame.locals.clear();
        frame
            .locals
            .resize(function.locals as usize, Value::UNDEFINED);
        let fixed = usize::from(function.params) - usize::from(function.rest);
        for index in 0..fixed {
            frame.locals[index] = args.get(index).copied().unwrap_or(Value::UNDEFINED);
        }
        if function.rest {
            frame.locals[fixed] = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
                Self::empty_object(self.prototypes.array_proto),
                args.get(fixed..).unwrap_or_default().to_vec(),
            ));
        }
    }

    /// Creates the `arguments` object of generator activation `frame` in its `slot`, and initializes it
    /// for `function` called with `args` (a mapped object when the parameters alias it).
    fn initialize_generator_arguments(
        &mut self,
        frame: &mut Box<Frame>,
        slot: u16,
        function: &crate::bytecode::Function,
        args: &[Value],
        context: CallContext,
    ) -> Result<(), JsError> {
        let mapped = function.arguments_are_mapped();
        let arguments = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.object_proto),
            args.to_vec(),
        ));
        frame.locals[usize::from(slot)] = arguments;
        self.initialize_arguments_object(arguments, context.callee(), args, mapped)?;
        if function.arguments_alias_parameters()
            && let Some(object) = self.object_data_mut(arguments)
        {
            object.set_arguments_map(crate::vm::arguments::mapped_argument_count(
                function,
                args.len(),
            ));
        }
        Ok(())
    }

    /// Allocates the generator object `object` of a generator function's activation `frame`, suspended at
    /// its start in `realm`.
    fn allocate_generator(
        &mut self,
        object: Object,
        is_async: bool,
        frame: Box<Frame>,
        realm: Value,
    ) -> Result<Value, JsError> {
        let generator = self.core.heap.alloc_iterator(IteratorRecord {
            object,
            source: Value::NULL,
            kind: if is_async {
                IteratorKind::AsyncGenerator
            } else {
                IteratorKind::Generator
            },
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt::default(),
        });
        let Some(IteratorRecord { source, ext, .. }) = self.core.heap.iterator_mut(generator)
        else {
            self.pool_frame(frame);
            return Err(JsError(
                "generator allocation lost its iterator cell".into(),
            ));
        };
        *source = generator;
        ext.generator = Some(Box::new(GeneratorRecord::new(
            Continuation::suspend(frame, Completion::GeneratorStart, None, Value::UNDEFINED),
            realm,
        )));
        Ok(generator)
    }

    /// The realm a generator function's object is created in, and the prototype it inherits: the
    /// function's own `prototype` object when it has one, else the realm's default generator prototype.
    fn generator_prototype_and_realm(
        &mut self,
        p: &ResidualProgram,
        function: &crate::bytecode::Function,
        function_object: Option<Value>,
    ) -> Result<(Value, Value), JsError> {
        let realm = function_object
            .map(|function| self.function_realm(p, function))
            .transpose()?
            .unwrap_or(self.core.realm.globals);
        let default_prototype = self.default_generator_prototype(function.is_async, realm);
        let prototype_atom = self.prototype_atom();
        // A generator function's own `prototype` is a non-configurable data property, read
        // through its shape's memo (`own_function_prototype_data`).
        let generator_prototype = function_object
            .and_then(|function| {
                self.own_function_prototype_data(function, prototype_atom)
                    .or_else(|| self.own_property(function, prototype_atom))
            })
            .filter(|prototype| self.object_data(*prototype).is_some())
            .unwrap_or(default_prototype);
        Ok((generator_prototype, realm))
    }

    /// The realm's default prototype for generator objects of `is_async` kind, which a generator
    /// object inherits when its function's `prototype` is no object.
    fn default_generator_prototype(&self, is_async: bool, realm: Value) -> Value {
        let realm_prototypes = self
            .realm
            .intrinsics
            .iterator_prototypes
            .get(&realm)
            .copied();
        realm_prototypes
            .map(|prototypes| {
                if is_async {
                    prototypes.async_generator
                } else {
                    prototypes.generator
                }
            })
            .unwrap_or(if is_async {
                self.iteration_prototypes.async_generator_proto
            } else {
                self.iteration_prototypes.generator_proto
            })
    }
}
