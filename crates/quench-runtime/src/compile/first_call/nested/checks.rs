use super::*;

/// The free names of the bodies a parse of one function's text releases, added to `found` at
/// their places in the program's text, `delta` past their places in the parsed text.
pub(in crate::compile) struct FreeNameCheck<'f> {
    found: &'f mut FreeNames,
    delta: u32,
    /// The functions may compile on first call, arrow functions too, and the parser leaves the
    /// bodies it does not skim whole, with no check of its own (`Stubs::direct`).
    direct: bool,
}

impl<'f> FreeNameCheck<'f> {
    pub(in crate::compile) fn new(found: &'f mut FreeNames, delta: u32, direct: bool) -> Self {
        Self {
            found,
            delta,
            direct,
        }
    }

    /// Whether the parser checks the bodies it does not skim alone, releasing them: unless the
    /// functions may compile on first call, which leaves them whole.
    pub(in crate::compile) fn checks(&self) -> bool {
        !self.direct
    }

    /// Adds the free names of `body`, a function the parser skimmed in `text` (only where the
    /// functions compile on first call, `checks` false), if it takes it: every one it can name
    /// the captures of, in a place that is not about to call it.
    pub(in crate::compile) fn skim(
        &mut self,
        body: oxc_parser::SkimmedBody<'_>,
        text: &str,
    ) -> bool {
        let names = skimmed_free_names(&body);
        if body.in_function && names.is_none()
            || crate::compile::call_only::invoked_where_made(text, body.end)
        {
            return false;
        }
        if let Some(names) = names {
            self.found.insert(
                body.start.wrapping_add(self.delta),
                names,
                Some(body.end.wrapping_add(self.delta)),
            );
        }
        true
    }

    /// Adds the free names of `body`, as the parser releases it.
    pub(in crate::compile) fn check(&mut self, body: oxc_parser::LazyBody<'_, '_>) {
        // The parse's free names where it found them (`LazyBody::early`), else the analysis'.
        let found = match body.early {
            Some(early) => {
                crate::compile::lazy_bodies::parse_free_names(body.program, early, &|start| {
                    self.found.contains_key(&start.wrapping_add(self.delta))
                })
            }
            None => {
                let built =
                    crate::compile::semantic_stats::builder(body.program).build(body.program);
                free_names(body.program, built.semantic.scoping(), &[], &|start| {
                    self.found.contains_key(&start.wrapping_add(self.delta))
                })
            }
        };
        if let Some((start, names)) = found {
            let end = alone_body_end(body.program).map(|end| end.wrapping_add(self.delta));
            self.found
                .insert(start.wrapping_add(self.delta), names, end);
        }
    }
}
