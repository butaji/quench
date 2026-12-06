//! error objects: source call sites, the frame records a stack capture reads.

use super::*;

impl Vm {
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
        let residual = self.program_state.programs.get(frame.program)?;
        let function = residual.function_get(frame.function as usize)?;
        let location = frame_source_location(&residual, frame)?;
        let name = self.frame_site_name(frame.context, function);
        Some((
            CallSiteRecord {
                location,
                name,
                hide_identity,
                is_constructor: frame.context.is_constructor(),
                eval_origin: self.program_state.programs.eval_origin(frame.program),
                this_value: if frame.this == Value::DELETED {
                    Value::UNDEFINED
                } else {
                    frame.this
                },
            },
            residual.kind == crate::bytecode::ProgramKind::Module,
        ))
    }

    /// The name of a source frame's call site: its callee's, or else its function's own name.
    fn frame_site_name(
        &self,
        context: CallContext,
        function: &crate::bytecode::Function,
    ) -> CallSiteName {
        // A call-only closure (`Value::known_closure`) has no function object to name it.
        context
            .callable()
            .filter(|callee| callee.as_known_closure().is_none())
            .map_or_else(
                || {
                    function.name.map_or(CallSiteName::Anonymous, |name| {
                        CallSiteName::Static(self.atom_value(name))
                    })
                },
                CallSiteName::Callable,
            )
    }

    /// Snapshot the actual compiling caller without evaluating guest name hooks.
    pub(in crate::vm) fn capture_eval_origin(
        &mut self,
        context: &ResidualProgram,
    ) -> Result<JsString, JsError> {
        let Some((mut record, module, name)) = self.eval_origin_caller() else {
            return Ok(JsString::from_str(
                crate::vm::program_store::ANONYMOUS_EVAL_ORIGIN,
            ));
        };
        Self::map_call_site_source(&mut *self.core.host, &mut record, module);
        self.string_build_result(context, eval_origin_text(&record, name))
    }

    /// The innermost frame's call-site record, whether its program is a module, and its display
    /// name, when that frame's program and function are known.
    fn eval_origin_caller(&self) -> Option<(CallSiteRecord, bool, Option<JsString>)> {
        let frame = self.call_stack.frames.last()?;
        let (record, module) = self.source_call_site_record(frame, false)?;
        let program = self.program_state.programs.get(frame.program)?;
        let function = program.function_get(frame.function as usize)?;
        let primary_constructor = self
            .programs
            .is_function_constructor_body(frame.program, frame.function);
        let name = function
            .name
            .or_else(|| {
                (!primary_constructor)
                    .then(|| {
                        frame
                            .context
                            .callable()
                            .filter(|callee| callee.as_known_closure().is_none())
                            .and_then(|callee| self.original_function_name(callee))
                    })
                    .flatten()
            })
            .map(|name| self.atom_value(name));
        Some((record, module, name.filter(|name| !name.units().is_empty())))
    }

    pub(in crate::vm) fn map_call_site_source(
        host: &mut dyn crate::Host,
        record: &mut CallSiteRecord,
        module: bool,
    ) {
        if let CallSiteLocation::Source { file_name, .. } = &mut record.location {
            *file_name = host.stack_source_name(file_name, module);
        }
    }
}

/// A frame's source location: its field's offset when it names one, else its pc's position.
fn frame_source_location(residual: &ResidualProgram, frame: FrameSite) -> Option<CallSiteLocation> {
    let pc = u32::try_from(frame.pc).unwrap_or(u32::MAX);
    let field_offset = frame
        .source_field
        .and_then(|(site, part)| residual.field_sites.get(site)?.source(part));
    let position = field_offset.map_or_else(
        || residual.source_position(frame.function, pc),
        |offset| residual.offset_position(offset),
    )?;
    Some(CallSiteLocation::Source {
        file_name: residual.source_name.clone(),
        line: position.line,
        column: position.column,
    })
}

/// The `eval at <caller> (<origin>)` text an eval's call site reports.
fn eval_origin_text(
    record: &CallSiteRecord,
    name: Option<JsString>,
) -> Result<JsString, crate::vm::wtf16::StringBuildError> {
    let mut text = crate::vm::wtf16::JsStringBuilder::default();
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
    text.finish()
}
