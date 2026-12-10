//! embedding API: error stack.

use super::*;

impl Vm {
    pub(crate) fn embedding_push_native_stack_frame(&mut self, name: &str) {
        self.native
            .stack_frames
            .push((self.frames.len(), name.to_owned()));
    }

    pub(crate) fn embedding_pop_native_stack_frame(&mut self) {
        self.native
            .stack_frames
            .pop()
            .expect("balanced native stack scope");
    }

    pub(crate) fn embedding_source_stack_frames(
        &mut self,
        limit: usize,
    ) -> Vec<crate::SourceStackFrame> {
        self.materialize_deferred_lane();
        let records: Vec<_> = self
            .frames
            .iter()
            .rev()
            .filter_map(|frame| {
                let (record, module) = self.source_call_site_record(frame, false)?;
                let script_id = u64::from(self.programs.source_identity(frame.program).raw());
                Some((script_id + 1, record, module))
            })
            .take(limit)
            .collect();
        records
            .into_iter()
            .map(|(script_id, record, module)| self.source_stack_frame(script_id, record, module))
            .collect()
    }

    /// The stack frame of a source call site, its file named as the host maps it.
    fn source_stack_frame(
        &mut self,
        script_id: u64,
        mut record: CallSiteRecord,
        module: bool,
    ) -> crate::SourceStackFrame {
        Self::map_call_site_source(&mut *self.host, &mut record, module);
        let name = self
            .call_site_name(&record)
            .map_or_else(Vec::new, |name| name.units().to_vec());
        let unnamed_script = record.eval_origin.is_some();
        let CallSiteLocation::Source {
            file_name,
            line,
            column,
        } = record.location
        else {
            unreachable!("source projection");
        };
        crate::SourceStackFrame {
            function_name: name,
            script_id,
            script_name: if unnamed_script {
                String::new()
            } else {
                file_name
            },
            is_eval: unnamed_script,
            line_number: line,
            column_number: column,
        }
    }

    pub(crate) fn embedding_caller_source_expression(&mut self) -> Option<String> {
        self.materialize_deferred_lane();
        let (program, line, column) = self.frames.iter().rev().find_map(|frame| {
            let (record, _) = self.source_call_site_record(frame, false)?;
            let CallSiteLocation::Source { line, column, .. } = record.location else {
                return None;
            };
            Some((frame.program, line, column))
        })?;
        let program = self.programs.get(program)?;
        super::super::call_printer::source_expression(&program, line, column)
    }

    pub(crate) fn embedding_error_source_position(
        &mut self,
        error: RootId,
    ) -> Result<Option<crate::ErrorSourcePosition>, JsError> {
        let value = self.embedding_value(error)?;
        // Proxy objects deliberately do not expose their target's captured metadata.
        if let Some(position) = self.captured_error_position(value) {
            return Ok(Some(position));
        }
        Ok(self.innermost_source_position())
    }

    /// Source name and 1-based line/column of the call frame at `level` (`1` = immediate caller).
    pub(crate) fn caller_source_position(&self, level: usize) -> Option<(String, u32, u32)> {
        if level == 0 {
            return None;
        }
        let frame = self.frames.iter().rev().nth(level - 1)?;
        let program = self.programs.get(frame.program)?;
        let pc = u32::try_from(frame.source_instruction_pc()).ok()?;
        let pos = program.source_position(frame.function, pc)?;
        Some((program.source_name.clone(), pos.line, pos.column))
    }

    /// The position an error captured at creation records for its first source frame, if any.
    fn captured_error_position(&self, value: Value) -> Option<crate::ErrorSourcePosition> {
        if let Some(crate::heap::StackData::Captured { records, source }) = self
            .object_data(value)
            .and_then(crate::heap::Object::stack_data)
            && let Some(record) = records
                .iter()
                .find(|record| matches!(record.location, CallSiteLocation::Source { .. }))
        {
            let CallSiteLocation::Source {
                file_name,
                line,
                column,
            } = &record.location
            else {
                unreachable!()
            };
            return Some(crate::ErrorSourcePosition {
                source_line: source
                    .as_ref()
                    .and_then(|source| source.source_line(*line))
                    .map(str::to_owned),
                script_name: record.eval_origin.is_none().then(|| file_name.clone()),
                line_number: *line,
                column_number: *column,
            });
        }
        None
    }

    /// The position of the innermost frame with a source location, `None` when no frame has one.
    fn innermost_source_position(&mut self) -> Option<crate::ErrorSourcePosition> {
        let Some((mut record, module, source_line)) = self.frames.iter().rev().find_map(|frame| {
            let (record, module) = self.source_call_site_record(frame, false)?;
            let CallSiteLocation::Source { line, .. } = &record.location else {
                return None;
            };
            let source_line = self
                .programs
                .get(frame.program)?
                .source
                .as_ref()
                .and_then(|source| source.source_line(*line))
                .map(str::to_owned);
            Some((record, module, source_line))
        }) else {
            return None;
        };
        Self::map_call_site_source(&mut *self.host, &mut record, module);
        let CallSiteLocation::Source {
            file_name,
            line,
            column,
        } = record.location
        else {
            unreachable!()
        };
        Some(crate::ErrorSourcePosition {
            source_line,
            script_name: record.eval_origin.is_none().then_some(file_name),
            line_number: line,
            column_number: column,
        })
    }

    pub(crate) fn embedding_call_stack_source_names(&self) -> Vec<String> {
        self.frames
            .iter()
            .rev()
            .filter_map(|frame| self.programs.source_name(frame.program).map(str::to_owned))
            .collect()
    }

    /// The error a `throw` of `value` raises: a primitive's own, else the value with its detail string.
    pub fn thrown_error(&self, value: Value) -> JsError {
        JsError::thrown_primitive(value)
            .unwrap_or_else(|| JsError::thrown(value, self.detail_string(value)))
    }
}
