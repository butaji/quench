use super::*;

impl<'a> Admit<'a, '_> {
    /// A method's metadata: the types its kind's accessor or function declares.
    pub(super) fn method_metadata(
        &mut self,
        method: &MethodDefinition<'a>,
    ) -> Vec<(&'static str, Runtime)> {
        match method.kind {
            MethodDefinitionKind::Get => vec![(
                "design:type",
                self.serialize(
                    method
                        .value
                        .return_type
                        .as_deref()
                        .map(|t| &t.type_annotation),
                    false,
                ),
            )],
            MethodDefinitionKind::Set => {
                let types = self.parameter_types(&method.value.params);
                let first = method
                    .value
                    .params
                    .items
                    .first()
                    .and_then(|item| item.type_annotation.as_deref())
                    .map(|t| &t.type_annotation);
                vec![
                    ("design:type", self.serialize(first, false)),
                    ("design:paramtypes", types),
                ]
            }
            _ => self.function_metadata(method),
        }
    }

    /// A function's or method's default metadata: its type, its parameters' and its return's.
    pub(super) fn function_metadata(
        &mut self,
        method: &MethodDefinition<'a>,
    ) -> Vec<(&'static str, Runtime)> {
        vec![
            ("design:type", Runtime::Global("Function")),
            (
                "design:paramtypes",
                self.parameter_types(&method.value.params),
            ),
            (
                "design:returntype",
                self.serialize(
                    method
                        .value
                        .return_type
                        .as_deref()
                        .map(|t| &t.type_annotation),
                    true,
                ),
            ),
        ]
    }
}
