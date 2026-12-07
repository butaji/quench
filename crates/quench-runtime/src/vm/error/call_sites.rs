//! error objects: call sites.

use super::*;

#[path = "call_sites/names.rs"]
mod names;
#[path = "call_sites/source.rs"]
mod source;

impl Vm {
    pub(super) fn error_call_site_array(
        &mut self,
        records: &[CallSiteRecord],
    ) -> Result<Value, JsError> {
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
                Self::empty_object(self.proto.array),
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

    pub(super) fn format_call_site(
        &mut self,
        program: &ResidualProgram,
        record: &CallSiteRecord,
    ) -> Result<JsString, JsError> {
        let location = self.call_site_location_text(program, record)?;
        let Some(name) = self.call_site_display_name(program, record)? else {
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

    /// The `file:line:column` text of a call site, or `native`, or its eval origin's text.
    fn call_site_location_text(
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
                match &record.eval_origin {
                    Some(EvalOrigin::SourceUrl(url)) => text.append(url),
                    Some(EvalOrigin::Caller(caller)) => {
                        text.append(caller);
                        text.append(&JsString::from_str(", <anonymous>"));
                    }
                    None => text.append(&JsString::from_str(file_name)),
                }
                text.append(&JsString::from_str(&format!(":{line}:{column}")));
                text.finish()
            }
            CallSiteLocation::Native => Ok(JsString::from_str("native")),
        };
        self.string_build_result(program, location)
    }

    /// The name a call site is shown with: its name, `<anonymous>` for a constructor, or
    /// `Type.method` for an unnamed call with an object receiver; `None` when it has none.
    fn call_site_display_name(
        &mut self,
        program: &ResidualProgram,
        record: &CallSiteRecord,
    ) -> Result<Option<JsString>, JsError> {
        Ok(if let Some(name) = self.call_site_name(record) {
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
        })
    }

    pub(in crate::vm) fn call_site_constructor(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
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
            _ => return Err(self.incompatible_call_site_receiver(program, native, receiver)),
        };
        match native {
            Native::CallSiteGetMethodName => Ok(self
                .call_site_method_name(&record)?
                .map(|name| self.heap.alloc_string(name))
                .unwrap_or(Value::NULL)),
            Native::CallSiteGetFunctionName => Ok(self
                .call_site_name(&record)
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
            _ => self.call_site_info_native(program, native, record),
        }
    }

    /// The TypeError a CallSite method throws for a receiver that is not a CallSite.
    fn incompatible_call_site_receiver(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        receiver: Value,
    ) -> JsError {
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
        self.type_error(program, message)
    }

    /// The CallSite methods that report where a call site is and what it is named: its file,
    /// receiver, function, or else the flags, type and text of the call.
    fn call_site_info_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        record: CallSiteRecord,
    ) -> Result<Value, JsError> {
        match native {
            Native::CallSiteGetFileName | Native::CallSiteGetScriptNameOrSourceURL => {
                Ok(self.call_site_script_name(native, record))
            }
            Native::CallSiteGetThis => Ok(if record.hide_identity {
                Value::UNDEFINED
            } else {
                record.this_value
            }),
            Native::CallSiteGetFunction => Ok(match record.name {
                CallSiteName::Callable(function) if !record.hide_identity => function,
                _ => Value::UNDEFINED,
            }),
            _ => self.call_site_flag_native(program, native, record),
        }
    }

    /// The script a call site names: its file, which eval code has none of, or for
    /// `getScriptNameOrSourceURL` eval code's own source URL (V8's `GetNameOrSourceURL`).
    fn call_site_script_name(&mut self, native: Native, record: CallSiteRecord) -> Value {
        match (record.eval_origin, record.location) {
            (Some(EvalOrigin::SourceUrl(url)), _)
                if native == Native::CallSiteGetScriptNameOrSourceURL =>
            {
                self.heap.alloc_string(url)
            }
            (Some(_), _) => Value::UNDEFINED,
            (None, CallSiteLocation::Source { file_name, .. }) => {
                self.heap.alloc_string(file_name.into())
            }
            (None, CallSiteLocation::Native) => Value::NULL,
        }
    }

    /// The CallSite methods that report the flags of a call site.
    fn call_site_flag_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        record: CallSiteRecord,
    ) -> Result<Value, JsError> {
        match native {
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
            _ => self.call_site_text_native(program, native, record),
        }
    }

    /// The CallSite methods that report the type and text of a call site.
    fn call_site_text_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        record: CallSiteRecord,
    ) -> Result<Value, JsError> {
        match native {
            Native::CallSiteGetTypeName => Ok(self
                .call_site_type_name(&record)?
                .map(|name| self.heap.alloc_string(name))
                .unwrap_or(Value::NULL)),
            Native::CallSiteGetEvalOrigin => Ok(record
                .eval_origin
                .map(|origin| self.heap.alloc_string(origin.text().clone()))
                .unwrap_or(Value::UNDEFINED)),
            Native::CallSiteToString => {
                let text = self.format_call_site(program, &record)?;
                Ok(self.heap.alloc_string(text))
            }
            _ => Err(JsError::validation(
                "invalid CallSite native dispatch".into(),
            )),
        }
    }
}
