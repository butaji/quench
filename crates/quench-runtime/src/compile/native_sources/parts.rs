use super::*;

impl NativeJsCompiler {
    /// The compile of a captured source key's parts, by its goal.
    pub(super) fn compile_parts(
        &mut self,
        key: &NativeSourceKey,
        parts: &[&str],
    ) -> Result<ResidualProgram, String> {
        match parts {
            [_, super::super::GLOBAL_SCRIPT_GOAL, source] => self
                .compile_script(
                    source,
                    key.name(),
                    HostScriptOptions {
                        keep_records: true,
                        ..Default::default()
                    },
                )
                .map_err(|errors| format!("{errors:?}")),
            [
                _,
                goal @ (STATIC_MODULE_GOAL | STATIC_TYPESCRIPT_MODULE_GOAL),
                source,
            ] => self
                .compile_module_with_syntax(
                    source,
                    key.name(),
                    *goal == STATIC_TYPESCRIPT_MODULE_GOAL,
                )
                .map_err(|errors| format!("{errors:?}")),
            [_, goal, source] => {
                // A captured unit is serialized into an image, which carries no compiler: keep
                // its records and compile every body now (`KeptRecords`), never on first call.
                let mut options = script_options(goal)?;
                options.keep_records = true;
                self.compile_script(source, key.name(), options)
                    .map_err(|errors| format!("{errors:?}"))
            }
            _ => self.compile_other_parts(key, parts),
        }
    }

    /// The compile of a source key whose goal is a dynamic `Function` or a library body.
    fn compile_other_parts(
        &mut self,
        key: &NativeSourceKey,
        parts: &[&str],
    ) -> Result<ResidualProgram, String> {
        match parts {
            [_, DYNAMIC_FUNCTION_GOAL, kind, parameters, body] => {
                let kind = DynamicFunctionKind::from_source_prefix(kind)
                    .ok_or("invalid native Function kind")?;
                self.compile_function_constructor(kind, parameters, body)
                    .map_err(|errors| format!("{errors:?}"))
            }
            [_, prefix, body, suffix] => {
                self.compile_library_body(prefix, std::sync::Arc::from(*body), suffix, key.name())
            }
            _ => Err("unknown native host source key".into()),
        }
    }
}
