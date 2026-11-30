//! error objects: call sites.

use super::*;

impl Vm {
    pub(super) fn error_call_site_array(&mut self, records: &[CallSiteRecord]) -> Result<Value, JsError> {
        let mut roots = Vec::with_capacity(records.len());
        let result = {
            let mut sites = Vec::with_capacity(records.len());
            for record in records {
                let intrinsics = self.realm.intrinsics.error_intrinsics[&self.realm.globals];
                let mut object = Self::empty_object(intrinsics.call_site_prototype);
                self.capture_constructed_name(&mut object, intrinsics.call_site_constructor, true);
                let site = self.heap.alloc_object(object);
                let root = self.heap.root(site);
                roots.push(root);
                self.object_data_mut(site)
                    .expect("CallSite is an ordinary object")
                    .set_stack_data(StackData::CallSite(record.clone()));
                sites.push(self.heap.root_value(root).unwrap());
            }
            Ok(self.heap.alloc_array(crate::heap::ArrayObject::new(
                    Self::empty_object(self.array_proto),
                    sites,
                )))
        };
        for root in roots {
            self.heap.release_root(root);
        }
        result
    }

    /// Inspect descriptor identity without invoking accessors or Proxy traps.
    pub(super) fn call_site_property_matches(
        &self,
        receiver: Value,
        key: Atom,
        function: Value,
    ) -> Option<bool> {
        let attributes = self.property_attributes(receiver, PropertyKey::string(key));
        if let Some(attributes) = attributes.filter(|attributes| attributes.accessor) {
            return Some(
                attributes.getter == Some(function) || attributes.setter == Some(function),
            );
        }
        self.own_property(receiver, key)
            .map(|value| value == function)
    }

    pub(super) fn call_site_method_name(
        &mut self,
        record: &CallSiteRecord,
    ) -> Result<Option<JsString>, JsError> {
        let CallSiteName::Callable(function) = record.name else {
            return Ok(None);
        };
        if record.this_value.is_null() || record.this_value.is_undefined() {
            return Ok(None);
        }
        let receiver = self.box_object(record.this_value)?;
        if let Some(original) = self.original_function_name(function) {
            let name = self.atom_value(original);
            let units = name.units();
            let accessor_prefix = ["get ", "set "]
                .into_iter()
                .find(|prefix| units.iter().take(prefix.len()).eq(prefix.encode_utf16()));
            let name = if let Some(prefix) = accessor_prefix {
                JsString::from_unit_run(units.slice(prefix.len()..units.len()))
            } else {
                name
            };
            if let Some(key) = self.lookup_js_atom(&name) {
                let mut current = receiver;
                while let Some(object) = self.object_data(current) {
                    if self.proxy_parts(current).is_some() {
                        break;
                    }
                    if let Some(matches) = self.call_site_property_matches(current, key, function) {
                        if matches {
                            return Ok(Some(name));
                        }
                        break;
                    }
                    current = object.proto();
                }
            }
        }
        let mut found = None;
        let mut current = receiver;
        while let Some(object) = self.object_data(current) {
            if self.proxy_parts(current).is_some() {
                break;
            }
            let prototype = object.proto();
            for key in self.own_named_keys(current) {
                if self.atom_class(key).contains(AtomClass::ARRAY_INDEX)
                    || self
                        .property_attributes(current, PropertyKey::string(key))
                        .is_some_and(|attributes| !attributes.enumerable)
                {
                    continue;
                }
                if self.call_site_property_matches(current, key, function) == Some(true) {
                    if found.is_some_and(|previous| previous != key) {
                        return Ok(None);
                    }
                    found = Some(key);
                }
            }
            current = prototype;
        }
        Ok(found.map(|name| self.atom_value(name)))
    }

    pub(super) fn call_site_type_name(
        &mut self,
        record: &CallSiteRecord,
    ) -> Result<Option<JsString>, JsError> {
        let receiver = record.this_value;
        if record.is_constructor
            || receiver.is_null()
            || receiver.is_undefined()
            || self
                .realm
                .intrinsics
                .function_constructors
                .contains_key(&(receiver, Native::Function))
        {
            return Ok(None);
        }
        let receiver = self.box_object(receiver)?;
        if self.proxy_parts(receiver).is_some() {
            return Ok(Some(JsString::from_str("Proxy")));
        }
        if matches!(self.heap.function(receiver), Some(FunctionRecord { kind, .. }) if !matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)))
            && let Some(name) = self.debug_function_name(receiver)
                && !name.units().is_empty() {
                    return Ok(Some(name));
                }
        Ok(self.constructor_name(receiver))
    }

    /// A source projection of a genuine activation, without evaluating guest hooks.
    pub(in crate::vm) fn source_call_site_record(
        &self,
        frame: &Frame,
        hide_identity: bool,
    ) -> Option<(CallSiteRecord, bool)> {
        self.source_site_record(self.frame_site(frame), hide_identity)
    }

    /// `source_call_site_record` of a frame as a stack capture reads it (`FrameSite`): a VM
    /// frame's, or a lane activation's read from the frame walk (`Vm::lane_stack_sites`).
    pub(in crate::vm) fn source_site_record(
        &self,
        frame: FrameSite,
        hide_identity: bool,
    ) -> Option<(CallSiteRecord, bool)> {
        if frame.context == CallContext::Internal && frame.function != ROOT_FUNCTION_ID {
            return None;
        }
        let residual = self.programs.get(frame.program)?;
        let function = residual.function_get(frame.function as usize)?;
        let pc = u32::try_from(frame.pc).unwrap_or(u32::MAX);
        let field_offset = frame
            .source_field
            .and_then(|(site, part)| residual.field_sites.get(site)?.source(part));
        let position = match field_offset {
            Some(offset) => residual.offset_position(offset)?,
            None => residual.source_position(frame.function, pc)?,
        };
        // A call-only closure (`Value::known_closure`) has no function object to name it.
        let name = frame.context.callable().filter(|callee| callee.as_known_closure().is_none()).map_or_else(
            || {
                function.name.map_or(CallSiteName::Anonymous, |name| {
                    CallSiteName::Static(self.atom_value(name))
                })
            },
            CallSiteName::Callable,
        );
        Some((
            CallSiteRecord {
                location: CallSiteLocation::Source {
                    file_name: residual.source_name.clone(),
                    line: position.line,
                    column: position.column,
                },
                name,
                hide_identity,
                is_constructor: frame.context.is_constructor(),
                eval_origin: self.programs.eval_origin(frame.program),
                this_value: if frame.this == Value::DELETED {
                    Value::UNDEFINED
                } else {
                    frame.this
                },
            },
            residual.kind == crate::bytecode::ProgramKind::Module,
        ))
    }

    /// Snapshot the actual compiling caller without evaluating guest name hooks.
    pub(in crate::vm) fn capture_eval_origin(
        &mut self,
        context: &ResidualProgram,
    ) -> Result<JsString, JsError> {
        let fallback = || JsString::from_str(super::super::program_store::ANONYMOUS_EVAL_ORIGIN);
        let (mut record, module, name) = {
            let Some(frame) = self.frames.last() else { return Ok(fallback()); };
            let Some((record, module)) = self.source_call_site_record(frame, false) else { return Ok(fallback()); };
            let Some(program) = self.programs.get(frame.program) else { return Ok(fallback()); };
            let Some(function) = program.function_get(frame.function as usize) else { return Ok(fallback()); };
            let primary_constructor = self.programs.is_function_constructor_body(frame.program, frame.function);
            let name = function.name.or_else(|| (!primary_constructor)
                .then(|| frame.context.callable().filter(|callee| callee.as_known_closure().is_none())
                    .and_then(|callee| self.original_function_name(callee)))
                .flatten()).map(|name| self.atom_value(name));
            (record, module, name.filter(|name| !name.units().is_empty()))
        };
        Self::map_call_site_source(&mut *self.host, &mut record, module);
        let mut text = super::super::wtf16::JsStringBuilder::default();
        text.append(&JsString::from_str("eval at "));
        text.append(&name.unwrap_or_else(|| JsString::from_str("<anonymous>")));
        text.append(&JsString::from_str(" ("));
        if let Some(origin) = &record.eval_origin {
            text.append(origin);
        } else if let CallSiteLocation::Source {
            file_name,
            line,
            column,
        } = &record.location
        {
            text.append(&JsString::from_str(&format!("{file_name}:{line}:{column}")));
        } else {
            text.append(&JsString::from_str("unknown source"));
        }
        text.append(&JsString::from_str(")"));
        self.string_build_result(context, text.finish())
    }

    pub(in crate::vm) fn map_call_site_source(host: &mut dyn crate::Host, record: &mut CallSiteRecord, module: bool) {
        if let CallSiteLocation::Source { file_name, .. } = &mut record.location {
            *file_name = host.stack_source_name(file_name, module);
        }
    }

    pub(in crate::vm) fn call_site_name(&self, record: &CallSiteRecord) -> Option<JsString> {
        let name = match &record.name {
            CallSiteName::Callable(function) => self.debug_function_name(*function),
            CallSiteName::Static(name) => Some(name.clone()),
            CallSiteName::Anonymous => None,
        };
        name.filter(|name| !name.units().is_empty()).or_else(|| {
            record
                .eval_origin
                .as_ref()
                .map(|_| JsString::from_str("eval"))
        })
    }

    pub(super) fn format_call_site(
        &mut self,
        program: &ResidualProgram,
        record: &CallSiteRecord,
    ) -> Result<JsString, JsError> {
        let location = match &record.location {
            CallSiteLocation::Source {
                file_name,
                line,
                column,
            } => {
                let mut text = super::super::wtf16::JsStringBuilder::default();
                if let Some(origin) = &record.eval_origin {
                    text.append(origin);
                    text.append(&JsString::from_str(", <anonymous>"));
                } else {
                    text.append(&JsString::from_str(file_name));
                }
                text.append(&JsString::from_str(&format!(":{line}:{column}")));
                text.finish()
            }
            CallSiteLocation::Native => Ok(JsString::from_str("native")),
        };
        let location = self.string_build_result(program, location)?;
        let name = if let Some(name) = self.call_site_name(record) {
            Some(name)
        } else if record.is_constructor {
            Some(JsString::from_str("<anonymous>"))
        } else if let Some(type_name) = self.call_site_type_name(record)? {
            // V8 displays an unnamed function called with an object receiver
            // as `Type.<anonymous>` (not just its source location). CommonJS
            // module wrappers use this shape, which Node exposes in warning
            // stacks as `Object.<anonymous>`.
            let method_name = self
                .call_site_method_name(record)?
                .unwrap_or_else(|| JsString::from_str("<anonymous>"));
            let mut text = super::super::wtf16::JsStringBuilder::default();
            text.append(&type_name);
            text.append(&JsString::from_str("."));
            text.append(&method_name);
            Some(self.string_build_result(program, text.finish())?)
        } else {
            None
        };
        let Some(name) = name else {
            return Ok(location);
        };
        let mut text = super::super::wtf16::JsStringBuilder::default();
        if record.is_constructor {
            text.append(&JsString::from_str("new "));
        }
        text.append(&name);
        text.append(&JsString::from_str(" ("));
        text.append(&location);
        text.append(&JsString::from_str(")"));
        self.string_build_result(program, text.finish())
    }

    pub(in crate::vm) fn call_site_constructor(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        let message = self.heap.alloc_string(JsString::from_str("Not supported"));
        let error = self.construct_error_native(program, Native::Error, &[message])?;
        Err(JsError::thrown(error, "Error: Not supported".into()))
    }

    pub(in crate::vm) fn call_site_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        receiver: Value,
    ) -> Result<Value, JsError> {
        let record = match self.object_data(receiver).and_then(Object::stack_data) {
            Some(StackData::CallSite(record)) => record.clone(),
            _ => {
                let method = CALL_SITE_METHODS
                    .iter()
                    .find(|(_, candidate)| *candidate == native)
                    .map(|(name, _)| *name)
                    .expect("CallSite method");
                let message = if matches!(self.heap.get(receiver), Some(Cell::Proxy { .. })) {
                    format!("Method {method} called on incompatible receiver #<Object>")
                } else if !self.is_object_like(receiver) {
                    format!(
                        "Method {method} called on incompatible receiver {}",
                        self.detail_string(receiver)
                    )
                } else {
                    format!("CallSite method {method} expects CallSite as receiver")
                };
                return Err(self.type_error(program, message));
            }
        };
        match native {
            Native::CallSiteGetFileName if record.eval_origin.is_some() => Ok(Value::UNDEFINED),
            Native::CallSiteGetFileName => Ok(match record.location {
                CallSiteLocation::Source { file_name, .. } => {
                    self.heap.alloc_string(file_name.into())
                }
                CallSiteLocation::Native => Value::NULL,
            }),
            Native::CallSiteGetThis => Ok(if record.hide_identity {
                Value::UNDEFINED
            } else {
                record.this_value
            }),
            Native::CallSiteGetFunction => Ok(match record.name {
                CallSiteName::Callable(function) if !record.hide_identity => function,
                _ => Value::UNDEFINED,
            }),
            Native::CallSiteGetMethodName => Ok(self.call_site_method_name(&record)?
                .map(|name| self.heap.alloc_string(name))
                .unwrap_or(Value::NULL)),
            Native::CallSiteGetFunctionName => Ok(self.call_site_name(&record)
                .map(|name| self.heap.alloc_string(name))
                .unwrap_or(Value::NULL)),
            Native::CallSiteGetLineNumber => Ok(match record.location {
                CallSiteLocation::Source { line, .. } => Value::number(f64::from(line)),
                CallSiteLocation::Native => Value::NULL,
            }),
            Native::CallSiteGetColumnNumber => Ok(match record.location {
                CallSiteLocation::Source { column, .. } => Value::number(f64::from(column)),
                CallSiteLocation::Native => Value::NULL,
            }),
            Native::CallSiteIsEval => Ok(if record.eval_origin.is_some() {
                Value::TRUE
            } else {
                Value::FALSE
            }),
            Native::CallSiteIsConstructor => Ok(if record.is_constructor {
                Value::TRUE
            } else {
                Value::FALSE
            }),
            Native::CallSiteIsNative => {
                Ok(if matches!(record.location, CallSiteLocation::Native) {
                    Value::TRUE
                } else {
                    Value::FALSE
                })
            }
            Native::CallSiteGetTypeName => Ok(self.call_site_type_name(&record)?
                .map(|name| self.heap.alloc_string(name))
                .unwrap_or(Value::NULL)),
            Native::CallSiteGetEvalOrigin => Ok(record.eval_origin
                .map(|origin| self.heap.alloc_string(origin)).unwrap_or(Value::UNDEFINED)),
            Native::CallSiteToString => {
                let text = self.format_call_site(program, &record)?;
                Ok(self.heap.alloc_string(text))
            },
            _ => Err(JsError::validation(
                "invalid CallSite native dispatch".into(),
            )),
        }
    }
}
