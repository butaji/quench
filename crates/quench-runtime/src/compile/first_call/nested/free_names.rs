use super::*;

/// The names a lazily parsed function's subtree reads from outside it, by the function's
/// start, and where its body ends.
#[derive(Default, Debug)]
pub(in crate::compile) struct FreeNames {
    names: FxHashMap<SourceOffset, Box<[Box<str>]>>,
    /// Each body's end, by its function's start, where it is known.
    ends: std::collections::BTreeMap<SourceOffset, u32>,
}

impl FreeNames {
    /// Notes the free names of the function at `start`, whose body ends at `end`.
    pub(in crate::compile) fn insert(
        &mut self,
        start: SourceOffset,
        names: Box<[Box<str>]>,
        end: Option<u32>,
    ) {
        self.names.insert(start, names);
        match end {
            Some(end) => self.ends.insert(start, end),
            None => self.ends.remove(&start),
        };
    }

    pub(in crate::compile) fn get(&self, start: &SourceOffset) -> Option<&Box<[Box<str>]>> {
        self.names.get(start)
    }

    pub(in crate::compile) fn contains_key(&self, start: &SourceOffset) -> bool {
        self.names.contains_key(start)
    }

    /// Whether some function's subtree reads `name` from outside it.
    pub(in crate::compile) fn reads(&self, name: &str) -> bool {
        self.names
            .values()
            .any(|names| names.iter().any(|free| &**free == name))
    }

    #[cfg(test)]
    pub(in crate::compile) fn iter(&self) -> impl Iterator<Item = (&SourceOffset, &Box<[Box<str>]>)> {
        self.names.iter()
    }

    /// The names with every position `delta` further on: a chunk's, found in its text alone.
    pub(in crate::compile) fn shifted(self, delta: u32) -> Self {
        Self {
            names: self
                .names
                .into_iter()
                .map(|(SourceOffset(start), names)| (SourceOffset(start + delta), names))
                .collect(),
            ends: self
                .ends
                .into_iter()
                .map(|(SourceOffset(start), end)| (SourceOffset(start + delta), end + delta))
                .collect(),
        }
    }

    /// The functions starting in `range` whose free names are known, with their bodies' ends.
    pub(in crate::compile) fn ends_in(
        &self,
        range: std::ops::Range<u32>,
    ) -> impl Iterator<Item = (SourceOffset, u32)> + '_ {
        self.ends
            .range(SourceOffset(range.start)..SourceOffset(range.end))
            .map(|(start, end)| (*start, *end))
    }
}

/// The function `program` holds alone, declared or as its one expression.
pub(in crate::compile) fn alone_function<'p, 'a>(
    program: &'p Program<'a>,
) -> Option<&'p oxc_ast::ast::Function<'a>> {
    match program.body.first()? {
        Statement::FunctionDeclaration(function) => Some(function),
        Statement::ExpressionStatement(statement) => {
            match statement.expression.without_parentheses() {
                Expression::FunctionExpression(function) => Some(function),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Where the body of the function `program` holds alone (`alone_start`) ends.
pub(in crate::compile) fn alone_body_end(program: &Program<'_>) -> Option<u32> {
    alone_function(program)?
        .body
        .as_ref()
        .map(|body| body.span.end)
}
