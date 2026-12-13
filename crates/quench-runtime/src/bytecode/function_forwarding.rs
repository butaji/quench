//! Initializer stores, super forwarding, and the forwarded `this.method` call of a function.

use super::*;

impl Function {
    /// The stores of a body whose whole effect is storing parameters and primitive constants
    /// into fields of `this`, then returning `undefined`, in order; `None` for any other body.
    /// A constant store is the `SetThisField` of a temporary a primitive constant's
    /// `LoadConst` wrote, which writes nothing else. A parameter store's value is a parameter as passed (`SetThisField` of
    /// the parameter's register), or a Number
    /// constant in its place where the parameter is falsy: `this.f = (p ? p : k)` (a
    /// `JumpFalse` of the parameter over its `Move` into a temporary, else the constant's
    /// `LoadConst` into it, then the temporary's `SetThisField`) or `if (!p) p = k` before
    /// the parameter's stores (a `JumpTrue` of the parameter over the constant's `LoadConst`
    /// into it). The body completes with the return of an undefined constant or of a
    /// register nothing writes. In a plain activation, where parameter `k` lives in
    /// register `k` (`CallPlan::registers_only`), these stores are its whole effect.
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: matches LoadConst and parameter loads to recognize initializer stores and their fallback numbers.
    // Delete by: a staged fusion row for initializer stores, built at decode, replaces this pattern recognition.
    pub(super) fn derive_initializer_stores(
        &self,
        constants: &[Constant],
    ) -> Option<Box<[InitializerStore]>> {
        if !self.handlers.is_empty() {
            return None;
        }
        let instructions = self.instructions().collect::<Vec<_>>();
        let mut scan = InitializerScan {
            fallbacks: smallvec::smallvec![None; usize::from(self.params)],
            stores: Vec::new(),
            temporaries: initializer_stores::Temporaries::default(),
            receiver: None,
            home: None,
        };
        let end = self.scan_initializer_records(&instructions, constants, &mut scan)?;
        let completes = self.completes_with_undefined(&instructions[end..], constants, &scan);
        // A private field's add cannot be made again by the body, so a body's private stores are
        // added all or none (`add_private_stores_in_lane`): a body that mixes them with public
        // ones, whose cached adds may miss partway, keeps its stores.
        let mixed = scan.stores.iter().any(|store| store.home.is_some())
            && scan.stores.iter().any(|store| store.home.is_none());
        (completes && scan.defaults_are_read() && !scan.stores.is_empty() && !mixed)
            .then(|| scan.stores.into_boxed_slice())
    }

    /// Runs `scan` over the records from the first on, up to the record where the initializer
    /// stores end; `None` when the body has no record there.
    fn scan_initializer_records(
        &self,
        instructions: &[WideInstruction],
        constants: &[Constant],
        scan: &mut InitializerScan,
    ) -> Option<usize> {
        let mut pc = 0;
        loop {
            let cursor = ScanCursor {
                instructions,
                pc,
                constants,
                params: self.params,
            };
            cursor.window::<1>()?;
            match scan.step(cursor) {
                Some(length) => pc += length,
                None => return Some(pc),
            }
        }
    }

    /// Whether the records from the end of the initializer stores return `undefined` from the
    /// body: a constant load of `undefined` that returns, or the return of a register that is
    /// `undefined` in the body's start or by its temporary's constant.
    pub(super) fn completes_with_undefined(
        &self,
        tail: &[WideInstruction],
        constants: &[Constant],
        scan: &InitializerScan,
    ) -> bool {
        match tail {
            [completion] => self.completion_returns_undefined(completion, constants, scan),
            [load, completion] => {
                loads_undefined_constant(load, constants)
                    && !load.returns_from_frame()
                    && completion.op() == Op::Return
                    && !completion.returns_no_values()
                    && completion.register_a() == load.result_register()
            }
            _ => false,
        }
    }

    /// Whether the one record left returns `undefined` from the body.
    pub(super) fn completion_returns_undefined(
        &self,
        completion: &WideInstruction,
        constants: &[Constant],
        scan: &InitializerScan,
    ) -> bool {
        (loads_undefined_constant(completion, constants) && completion.returns_from_frame())
            || (completion.op() == Op::Return
                && !completion.returns_no_values()
                && completion.register_a() >= self.params
                && match scan.temporaries.value(completion.register_a()) {
                    Some(value) => {
                        value == InitializerValue::Constant(InitializerConstant::Undefined)
                    }
                    None => self.initial_register == InitialRegister::Undefined,
                })
    }

    /// Whether the body reaches its `arguments` binding only by reading its length or an
    /// element (`ArgumentsLength`, `ArgumentGet`), with no closure capturing the binding, so
    /// the values passed and the parameters answer every read: an element a parameter
    /// aliases (`arguments_alias_parameters`) is that parameter's local, which no closure
    /// captures, and any other the value passed. An environment activation then keeps those
    /// values after its locals.
    pub fn reads_passed_arguments_only(&self) -> bool {
        let Some(slot) = self.arguments_slot else {
            return false;
        };
        !self.is_generator
            && !self.is_async
            && (!self.arguments_alias_parameters()
                || (0..usize::from(self.params))
                    .all(|parameter| !self.local_slot_uses_environment(parameter)))
            && !self.local_slot_uses_environment(usize::from(slot))
            && !self.has_dynamic_scope_access()
            && self.instructions().all(|instruction| {
                instruction.op().reads_arguments()
                    || !instruction
                        .addressed_local_slots()
                        .any(|addressed| addressed == slot)
            })
    }

    /// What a derived constructor whose whole body constructs its parent and returns the
    /// receiver passes on (`SuperForwarded`): the implicit `constructor(...args) {
    /// super(...args); }`, or `constructor(a, b) { super(a, b); }` with its parameters in
    /// order. Each reads the active function's parent (`SUPER_BASE_BINDING` of the
    /// `\0quench:super` binding) and makes the `super` construction, then binds the
    /// receiver. Without fields or private elements of its own (`instance_initializer`), its
    /// construction is the parent's with the class as `new.target`.
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: counts records and matches the forwarded-parameter frame shape to recognize a super forwarding body.
    // Delete by: move the pattern into a staged fusion row so decode emits the forwarding row directly.
    pub fn super_forwarding(
        &self,
        atoms: &AtomTable,
        constants: &[Constant],
    ) -> Option<SuperForwarded> {
        if !self.may_forward_super() {
            return None;
        }
        let (records, copied) = self.forwarding_records(self.forwarding_record_count())?;
        let parent_of = parent_construction_check(atoms, constants, copied);
        if self.rest {
            let shaped = self.rest_forwarding_shaped(&records, &parent_of);
            return shaped.then_some(SuperForwarded::Passed);
        }
        if !self.simple_parameters {
            return None;
        }
        let shaped = self.parameter_forwarding_shaped(&records, constants, &parent_of);
        shaped.then_some(SuperForwarded::Parameters(self.params))
    }

    /// The records a forwarding body's shape has. Each shape has a fixed number of records, so
    /// the record count rejects any other body before a record decodes: the implicit constructor
    /// reads its first eight (its tail is unreachable), the parameter form is exactly
    /// `FORWARDED_PARAMETERS_FRAME` around its parameter loads.
    fn forwarding_record_count(&self) -> usize {
        if self.rest {
            FORWARDED_REST_RECORDS
        } else {
            FORWARDED_PARAMETERS_FRAME + usize::from(self.params)
        }
    }

    /// Whether the body can be a forwarding constructor at all: a derived constructor with no
    /// handlers, no `arguments` binding, no instance initializer, and neither async nor a
    /// generator.
    #[inline]
    pub(super) fn may_forward_super(&self) -> bool {
        self.derived_constructor
            && self.handlers.is_empty()
            && self.arguments_slot.is_none()
            && self.instance_initializer().is_none()
            && !self.is_async
            && !self.is_generator
    }

    /// The first `shaped_records` records of a body whose record count fits its forwarding
    /// shape, without the window copy `take_window_copy` removes, which is returned with them.
    pub(super) fn forwarding_records(
        &self,
        shaped_records: usize,
    ) -> Option<(
        SmallVec<[WideInstruction; 16]>,
        Option<(Register, Register)>,
    )> {
        let fits = |count: usize| {
            if self.rest {
                count >= shaped_records
            } else {
                count == shaped_records || count == shaped_records + FORWARDED_WINDOW_COPY
            }
        };
        if !fits(self.code.len()) {
            return None;
        }
        let mut records = self
            .instructions()
            .take(shaped_records + FORWARDED_WINDOW_COPY)
            .collect::<SmallVec<[WideInstruction; 16]>>();
        let copied = take_window_copy(&mut records);
        // A parameter form's every record is read: one longer only by the dropped copy.
        let read = self.code.len() - usize::from(copied.is_some());
        if records.len() < shaped_records || (!self.rest && read != shaped_records) {
            return None;
        }
        records.truncate(shaped_records);
        Some((records, copied))
    }

    /// The implicit constructor's records: its rest list spread into `super(...)`, then the
    /// receiver returned. The records past its return are unreachable.
    pub(super) fn rest_forwarding_shaped(
        &self,
        records: &[WideInstruction],
        parent_of: &impl Fn(
            &WideInstruction,
            &WideInstruction,
            &WideInstruction,
            &WideInstruction,
        ) -> bool,
    ) -> bool {
        let [
            list,
            active,
            base,
            receiver,
            call,
            construct,
            binds,
            completion,
            ..,
        ] = records
        else {
            return false;
        };

        self.params == 1
            && list.op() == Op::LoadLocalPlain
            && list.local_slot() == 0
            && parent_of(active, base, receiver, call)
            && rest_super_construct(construct, list, call)
            && binds_this(binds, construct)
            && completion.op() == Op::Return
            && !completion.returns_no_values()
            && completion.register_a() == construct.result_register()
    }

    /// The parameter form's records: a `super(...)` of exactly the parameter loads, then the
    /// check, the receiver binding and the `undefined` return.
    pub(super) fn parameter_forwarding_shaped(
        &self,
        records: &[WideInstruction],
        constants: &[Constant],
        parent_of: &impl Fn(
            &WideInstruction,
            &WideInstruction,
            &WideInstruction,
            &WideInstruction,
        ) -> bool,
    ) -> bool {
        let count = usize::from(self.params);
        let Some((head, tail)) = records.split_at_checked(PARAMETER_FORWARDING_HEAD_RECORDS) else {
            return false;
        };
        let Some((loads, tail)) = tail.split_at_checked(count) else {
            return false;
        };
        let (
            [active, base, receiver, parent, spare],
            [construct, check, binds, undefined, completion],
        ) = (head, tail)
        else {
            return false;
        };
        let Some(window) = parameter_forwarding_window(construct) else {
            return false;
        };
        parent_of(active, base, receiver, parent)
            && undefined_const_load(spare, constants)
            && construct.is_super_construct()
            && construct.result_flags() == 0
            && construct.b() == parent.result_register()
            && parameter_loads_forward(loads, window, count)
            && check.op() == Op::SuperCallCheck
            && binds_this(binds, construct)
            && returns_undefined(undefined, completion, constants)
    }

    /// The method a constructor body forwards its construction to, when the body is exactly
    /// `this.<method>.apply(this, arguments)` and the return of `undefined` (Prototype's
    /// `Class.create` constructor): its seven records read `this.<method>`, read `apply` from
    /// it, load `this` and the forwarded `arguments` binding into the call window, make the
    /// forwarding call, then return `undefined`. No handler covers them.
    pub fn forwarded_this_method(&self, constants: &[Constant]) -> Option<ForwardedThisMethod> {
        if !self.handlers.is_empty() {
            return None;
        }
        let arguments_slot = self.arguments_slot?;
        let records = self
            .instructions()
            .collect::<SmallVec<[WideInstruction; 8]>>();
        let [method, apply, this, arguments, call, undefined, completion] = records.as_slice()
        else {
            return None;
        };
        let shaped = forwards_this_method(method, apply, this, arguments, call, arguments_slot)
            && returns_undefined(undefined, completion, constants);
        shaped.then(|| ForwardedThisMethod {
            method: (method.imm(), method.c()),
            apply: (apply.imm(), apply.c()),
            call_pc: FORWARDED_THIS_METHOD_CALL,
            call_result: call.a(),
        })
    }
}
