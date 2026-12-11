use super::*;

/// The names a lazily parsed function's subtree reads from outside it, by the function's
/// start, and where its body ends.
#[derive(Default, Debug)]
pub(in crate::compile) struct FreeNames {
    /// Sorted by function start, one entry per start.
    names: Vec<(u32, Box<[Box<str>]>)>,
    /// Each body's end, by its function's start, where it is known; sorted by start.
    ends: Vec<(u32, u32)>,
}

/// The index of `start` among the entries sorted by start, or where it would go.
fn position<V>(entries: &[(u32, V)], start: u32) -> Result<usize, usize> {
    entries.binary_search_by_key(&start, |(key, _)| *key)
}

impl FreeNames {
    /// Notes the free names of the function at `start`, whose body ends at `end`.
    pub(in crate::compile) fn insert(
        &mut self,
        start: u32,
        names: Box<[Box<str>]>,
        end: Option<u32>,
    ) {
        match position(&self.names, start) {
            Ok(index) => self.names[index].1 = names,
            Err(index) => self.names.insert(index, (start, names)),
        }
        match (position(&self.ends, start), end) {
            (Ok(index), Some(end)) => self.ends[index].1 = end,
            (Err(index), Some(end)) => self.ends.insert(index, (start, end)),
            (Ok(index), None) => {
                self.ends.remove(index);
            }
            (Err(_), None) => {}
        }
    }

    pub(in crate::compile) fn get(&self, start: &u32) -> Option<&[Box<str>]> {
        let index = position(&self.names, *start).ok()?;
        Some(&*self.names[index].1)
    }

    pub(in crate::compile) fn contains_key(&self, start: &u32) -> bool {
        position(&self.names, *start).is_ok()
    }

    /// Whether some function's subtree reads `name` from outside it.
    pub(in crate::compile) fn reads(&self, name: &str) -> bool {
        self.names
            .iter()
            .any(|(_, names)| names.iter().any(|free| &**free == name))
    }

    #[cfg(test)]
    pub(in crate::compile) fn iter(&self) -> impl Iterator<Item = (&u32, &Box<[Box<str>]>)> {
        self.names.iter().map(|(start, names)| (start, names))
    }

    /// The names with every position `delta` further on: a chunk's, found in its text alone.
    pub(in crate::compile) fn shifted(self, delta: u32) -> Self {
        Self {
            names: self
                .names
                .into_iter()
                .map(|(start, names)| (start + delta, names))
                .collect(),
            ends: self
                .ends
                .into_iter()
                .map(|(start, end)| (start + delta, end + delta))
                .collect(),
        }
    }

    /// The functions starting in `range` whose free names are known, with their bodies' ends.
    pub(in crate::compile) fn ends_in(
        &self,
        range: std::ops::Range<u32>,
    ) -> impl Iterator<Item = (u32, u32)> + '_ {
        let from = self.ends.partition_point(|(start, _)| *start < range.start);
        let to = self.ends.partition_point(|(start, _)| *start < range.end);
        self.ends[from..to]
            .iter()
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
