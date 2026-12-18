//! The host's side of the class, private-name and function-naming call-out rows (`staged::protocol_classes`): each step runs
//! the interpreter's own helper for its opcode.
use super::*;
use crate::bytecode::Register;
use crate::staged::protocol_classes::ClassStep;
use crate::vm::private_slots::refusals::PrivateRefusal;
use crate::vm::private_slots::refusals::PrivateAccess;

impl Vm {
    /// The class, private-name and function-naming `step` of its operand values (`first` is the first operand register's
    /// value, `second` the second's): the value it defines, if any.
    pub(super) fn class_step(
        &mut self,
        p: &ResidualProgram,
        _site: super::call_out::CallSite,
        step: ClassStep,
        first: Option<Value>,
        second: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        match step {
            ClassStep::DefineField { .. }
            | ClassStep::DefineComputedField { .. }
            | ClassStep::DefinePrivateField { .. } => self.class_field_step(p, step, first, second),
            ClassStep::MarkPrivateName { .. }
            | ClassStep::CheckPrivate { .. }
            | ClassStep::PrivateIn { .. } => self.private_name_step(p, step, first, second),
            ClassStep::SetFunctionName { .. }
            | ClassStep::SetFunctionNameKey { .. }
            | ClassStep::SetFunctionDebugName { .. } => {
                self.function_naming_step(p, step, first, second)
            }
            ClassStep::ValidateClassHeritage
            | ClassStep::SuperCallCheck
            | ClassStep::InitializeThis => self.class_frame_step(p, step, first),
            ClassStep::LoadCallee | ClassStep::LoadImportMeta => self.frame_load_step(step),
        }
    }

    /// The field definitions: an own field, a computed-key field and a private field under its home.
    fn class_field_step(
        &mut self,
        p: &ResidualProgram,
        step: ClassStep,
        first: Option<Value>,
        second: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        match step {
            ClassStep::DefineField { atom, site } => {
                let object = second.expect("a field definition names its object");
                let value = first.expect("a field definition names its value");
                let frame = self.own_frame();
                let function = self.frames[frame].function;
                self.define_field_cached(p, object, atom, value, site, function)?;
                Ok(None)
            }
            ClassStep::DefineComputedField { key } => {
                let object = second.expect("a computed field definition names its object");
                let value = first.expect("a computed field definition names its value");
                self.define_computed_class_field(p, object, value, key)?;
                Ok(None)
            }
            ClassStep::DefinePrivateField { atom, home } => {
                let target = second.expect("a private field definition names its target");
                let value = first.expect("a private field definition names its value");
                let frame = self.own_frame();
                let home = self.owner_register(VarOwner::Frame(frame), home);
                self.initialize_private_field(p, target, home, atom, value)?;
                Ok(None)
            }
            _ => unreachable!("only the field steps define a field"),
        }
    }

    /// The field keyed by the register `key` of the frame, defined on `object` with `value` (`DefineComputedField`).
    fn define_computed_class_field(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        value: Value,
        key: Register,
    ) -> Result<(), JsError> {
        let frame = self.own_frame();
        let key = self.owner_register(VarOwner::Frame(frame), key);
        let key = self.to_property_key(p, key)?;
        let key = match self.heap.get(key) {
            _ if let Some(atom) = self.string_key_atom(key) => PropertyKey::string(atom),
            _ if self.heap.is_symbol(key) => PropertyKey::symbol(key),
            _ => return Err(JsError::validation("invalid class field key".into())),
        };
        self.define_class_field(p, object, key, value)
    }

    /// The private-name steps: branding an object with a private method name, checking a private member, and `#atom in`.
    fn private_name_step(
        &mut self,
        p: &ResidualProgram,
        step: ClassStep,
        first: Option<Value>,
        second: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        match step {
            ClassStep::MarkPrivateName { atom } => {
                let object = first.expect("a private name mark names its object");
                let home = second.expect("a private name mark names its home");
                self.mark_private_name(p, object, home, atom)?;
                Ok(None)
            }
            ClassStep::CheckPrivate { atom } => {
                let object = first.expect("a private check names its object");
                self.check_private_member(p, object, atom)?;
                Ok(None)
            }
            ClassStep::PrivateIn { atom } => {
                let object = second.expect("a private `in` names its object");
                if !self.is_object_like(object) {
                    let name = self.private_display_name(atom);
                    let value = self.detail_string(object);
                    return Err(self.type_error(p, PrivateRefusal::InNonObject { name, value }.message()));
                }
                Ok(Some(Value::boolean(
                    self.has_private_brand(p, object, atom),
                )))
            }
            _ => unreachable!("only the private-name steps check a private name"),
        }
    }

    /// Checks `object` holds the private member `atom`: a private field under its home's brand proves the brand check.
    fn check_private_member(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> Result<(), JsError> {
        if self.private_field_value(p, object, atom).is_some() {
            return Ok(());
        }
        self.check_private_brand(p, object, atom, PrivateAccess::Write)?;
        if self.private_field_value(p, object, atom).is_none()
            && self.own_property(object, atom).is_none()
            && self.property_accessor(object, atom).is_none()
        {
            return Err(self.private_access_error(p, object, atom, PrivateAccess::Write));
        }
        Ok(())
    }

    /// The function-naming steps: the name, the key-derived name and the debug name of the function.
    fn function_naming_step(
        &mut self,
        p: &ResidualProgram,
        step: ClassStep,
        first: Option<Value>,
        second: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        match step {
            ClassStep::SetFunctionName { atom, site } => {
                let function = first.expect("a function naming names its function");
                self.set_function_name(p, function, (atom, site))?;
                Ok(None)
            }
            ClassStep::SetFunctionNameKey { prefix } => {
                let function = first.expect("a function naming names its function");
                let key = second.expect("a function naming by key names its key");
                self.set_function_name_key(function, key, prefix);
                Ok(None)
            }
            ClassStep::SetFunctionDebugName { atom } => {
                let function = first.expect("a debug naming names its function");
                self.set_function_debug_name(function, atom);
                Ok(None)
            }
            _ => unreachable!("only the function-naming steps name a function"),
        }
    }

    /// The class-frame steps: the heritage check, the `super()` and `this` bindings of the frame, the callee and the
    /// import-meta object.
    fn class_frame_step(
        &mut self,
        p: &ResidualProgram,
        step: ClassStep,
        first: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        match step {
            ClassStep::ValidateClassHeritage => {
                let heritage = first.expect("a class heritage check names its heritage");
                if !heritage.is_null() && !self.is_constructable(heritage) {
                    return Err(self.expected_error(p, Expected::ClassExtendsValueIsNotAConstructorOrNull));
                }
                Ok(None)
            }
            ClassStep::SuperCallCheck => {
                self.check_super_call(p)?;
                Ok(None)
            }
            ClassStep::InitializeThis => {
                let value = first.expect("a this initialization names its value");
                let frame = self.own_frame();
                self.initialize_this_binding(p, frame, value)?;
                Ok(None)
            }
            _ => unreachable!("only the class-frame steps act on the frame"),
        }
    }

    /// The frame's function (`LoadCallee`) or the program's import-meta object (`LoadImportMeta`), as the step defines it.
    fn frame_load_step(&mut self, step: ClassStep) -> Result<Option<Value>, JsError> {
        let frame = self.own_frame();
        match step {
            ClassStep::LoadCallee => Ok(Some(
                self.frames[frame]
                    .context
                    .callee()
                    .unwrap_or(Value::UNDEFINED),
            )),
            ClassStep::LoadImportMeta => {
                let program = self.frames[frame].program;
                self.load_import_meta(program).map(Some)
            }
            _ => unreachable!("only the frame load steps load from the frame"),
        }
    }

    /// The import-meta object of `program` (`LoadImportMeta`): made on its first load, with the `url` of its source, and
    /// the `filename` and `dirname` the host gives it, then initialized by the host when it asks.
    pub(super) fn load_import_meta(&mut self, program: ProgramId) -> Result<Value, JsError> {
        if let Some(value) = self.programs.import_meta(program) {
            return Ok(value);
        }
        let value = self.heap.alloc_object(Self::empty_object(Value::NULL));
        if let Some(source_name) = self.programs.source_name(program).map(str::to_owned) {
            let url = self.host.import_meta_url(&source_name);
            let url = self.heap.alloc_string(url.into());
            let url_atom = crate::vm::static_atoms::static_atom!("url");
            self.set_property(value, url_atom, url)?;
            if let Some(filename) = self.host.import_meta_filename(&source_name) {
                let filename_value = self.heap.alloc_string(filename.as_str().into());
                let filename_atom = crate::vm::static_atoms::static_atom!("filename");
                self.set_property(value, filename_atom, filename_value)?;
                let dirname = std::path::Path::new(&filename)
                    .parent()
                    .and_then(|path| path.to_str());
                if let Some(dirname) = dirname {
                    let dirname_value = self.heap.alloc_string(dirname.into());
                    let dirname_atom = crate::vm::static_atoms::static_atom!("dirname");
                    self.set_property(value, dirname_atom, dirname_value)?;
                }
            }
            if self.host.initializes_import_meta() {
                let mut context = crate::NativeContext::new(self);
                let import_meta = context.scoped_value(value);
                (context.host_statics().initialize_import_meta)(
                    &mut context,
                    &source_name,
                    import_meta,
                )
                .map_err(|error| context.finish_error(error))?;
            }
        }
        self.programs.set_import_meta(program, value);
        Ok(value)
    }
}
