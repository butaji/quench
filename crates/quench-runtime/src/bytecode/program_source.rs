//! The source of a program: retained text, snapshots, and positions.

use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;

use super::*;

/// Compiler source snapshot and wrapper origin, retained for diagnostics.
/// The line and UTF-16 layout of a program's kept text, derived by its first use (`ProgramSource::layout`).
pub(crate) struct TextLayout;

impl Block for TextLayout {
    type Source = ();
    type Ready = std::sync::Arc<SourceLayout>;
    type Ctx<'c> = &'c SourceText;
    type Error = Infallible;

    fn materialize((): &(), text: &SourceText) -> Result<Self::Ready, Infallible> {
        Ok(std::sync::Arc::new(SourceLayout::of(text)))
    }
}

#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub struct ProgramSource {
    pub(crate) text: SourceText,
    pub(crate) typescript: bool,
    /// Bytes of compiled source before `text` that the program keeps no copy of: a host
    /// wrapper's prefix. With any, `text` starts at the wrapper origin, compiled line
    /// `line_offset + 1` and UTF-16 column `column_offset`.
    pub(crate) base: u32,
    pub(crate) line_offset: u32,
    pub(crate) column_offset: u32,
    /// The text's line and UTF-16 layout (`SourceLayout`), made on the first position or line
    /// that asks for one and shared by every copy of the source, so a copy (an error's captured
    /// call sites, a first-call chunk's program) copies no index.
    pub(crate) layout: Lazy<TextLayout>,
    /// Complete static call-printing facts for native images. An unset cell
    /// leaves the dynamic error-path renderer in charge; an empty table is final.
    pub call_sites: std::cell::OnceCell<std::sync::Arc<[CallSiteDescription]>>,
}

impl ProgramSource {
    /// Project admitted facts with a retained wrapper body, without reparsing it.
    pub(crate) fn retain_body(&mut self, text: SourceText, base: u32) {
        self.text = text;
        self.base = base;
        self.layout.release(());
        if let Some(sites) = self.call_sites.take() {
            self.call_sites = std::cell::OnceCell::from(std::sync::Arc::from(
                sites
                    .iter()
                    .filter_map(|site| {
                        let offset = site.offset.checked_sub(base)?;
                        if offset as usize >= self.text.len() {
                            return None;
                        }
                        let expression = site
                            .expression
                            .and_then(|span| {
                                Some(SourceSpan {
                                    start: span.start.checked_sub(base)?,
                                    end: span.end.checked_sub(base)?,
                                })
                            })
                            .filter(|span| span.end as usize <= self.text.len());
                        Some(CallSiteDescription {
                            offset,
                            construct: site.construct,
                            callee: site.callee.clone(),
                            expression,
                        })
                    })
                    .collect::<Vec<_>>(),
            ));
        }
    }

    pub(crate) fn write_snapshot(&self, writer: &mut crate::snapshot::Writer) {
        // `layout` is a memo of `text`, made again on the first position read. A binary without
        // the source frontend writes the call sites its source froze, if any (`source_routes`).
        if let Some(routes) = crate::compile::source_routes::routes() {
            (routes.freeze_call_sites)(self);
        }
        let Self {
            text,
            typescript,
            base,
            line_offset,
            column_offset,
            layout: _,
            call_sites,
        } = self;
        text.write_snapshot(writer);
        writer.bool(*typescript);
        writer.u32(*base);
        writer.u32(*line_offset);
        writer.u32(*column_offset);
        writer.bool(call_sites.get().is_some());
        if let Some(sites) = call_sites.get() {
            writer.len(sites.len());
            for site in sites.iter() {
                writer.u32(site.offset);
                writer.bool(site.construct);
                writer.str(&site.callee);
                writer.bool(site.expression.is_some());
                if let Some(span) = site.expression {
                    writer.u32(span.start);
                    writer.u32(span.end);
                }
            }
        }
    }

    pub(crate) fn read_snapshot(
        reader: &mut crate::snapshot::Reader<'_>,
    ) -> crate::snapshot::SnapshotResult<Self> {
        let mut source = Self {
            text: SourceText::read_snapshot(reader)?,
            typescript: reader.bool()?,
            base: reader.u32()?,
            line_offset: reader.u32()?,
            column_offset: reader.u32()?,
            call_sites: Default::default(),
            layout: Default::default(),
        };
        if reader.bool()? {
            let count = reader.len()?;
            let mut sites = Vec::with_capacity(count);
            for _ in 0..count {
                sites.push(CallSiteDescription {
                    offset: reader.u32()?,
                    construct: reader.bool()?,
                    callee: reader.str()?.into(),
                    expression: if reader.bool()? {
                        Some(SourceSpan {
                            start: reader.u32()?,
                            end: reader.u32()?,
                        })
                    } else {
                        None
                    },
                });
            }
            source.call_sites = std::cell::OnceCell::from(std::sync::Arc::from(sites));
            source
                .validate_call_sites()
                .map_err(crate::snapshot::SnapshotError)?;
        }
        Ok(source)
    }

    pub(crate) fn validate_call_sites(&self) -> Result<(), String> {
        let Some(sites) = self.call_sites.get() else {
            return Ok(());
        };
        let mut previous = None;
        for site in sites.iter() {
            let key = (site.offset, site.construct);
            if previous.is_some_and(|old| old >= key)
                || !self.text.is_char_boundary(site.offset as usize)
                || site.callee.is_empty()
            {
                return Err("invalid frozen call-site descriptions".into());
            }
            if site
                .expression
                .is_some_and(|span| self.misplaced_expression(span, site.offset))
            {
                return Err("invalid frozen call-site expression".into());
            }
            previous = Some(key);
        }
        Ok(())
    }

    /// Whether a call's expression span misses the call at `offset`, is empty, splits a
    /// character, or runs over a line break.
    fn misplaced_expression(&self, span: SourceSpan, offset: u32) -> bool {
        span.start > offset
            || span.end < offset
            || span.start >= span.end
            || !self.text.is_char_boundary(span.start as usize)
            || !self.text.is_char_boundary(span.end as usize)
            || self.text[span.start as usize..span.end as usize]
                .contains(['\r', '\n', '\u{2028}', '\u{2029}'])
    }

    pub(crate) fn byte_offset(&self, position: SourcePosition) -> Option<u32> {
        let line = self.source_line(position.line)?;
        let column = position.column.checked_sub(1)?;
        let line_start = line.as_ptr() as usize - self.text.as_ptr() as usize;
        let mut units = 0;
        for (byte, character) in line.char_indices() {
            if units == column {
                return u32::try_from(line_start + byte).ok();
            }
            units += character.len_utf16() as u32;
        }
        (units == column)
            .then(|| u32::try_from(line_start + line.len()).ok())
            .flatten()
    }
}

/// Starts of JavaScript source lines, including an empty line after a final terminator.
pub(crate) fn source_line_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    const LINE_SEPARATOR: &[u8] = "\u{2028}".as_bytes();
    const PARAGRAPH_SEPARATOR: &[u8] = "\u{2029}".as_bytes();
    // Scanned as bytes: every terminator but LS and PS is ASCII, and those two share their
    // UTF-8 lead byte, so only the three candidate bytes need a closer look.
    let bytes = text.as_bytes();
    std::iter::once(0).chain(
        memchr::memchr3_iter(b'\n', b'\r', LINE_SEPARATOR[0], bytes).filter_map(move |index| {
            let width = match bytes[index] {
                b'\n' => 1,
                // CR LF ends one line, after the LF.
                b'\r' if bytes.get(index + 1) != Some(&b'\n') => 1,
                b'\r' => return None,
                _ if bytes[index..].starts_with(LINE_SEPARATOR)
                    || bytes[index..].starts_with(PARAGRAPH_SEPARATOR) =>
                {
                    LINE_SEPARATOR.len()
                }
                _ => return None,
            };
            Some(index + width)
        }),
    )
}

impl ProgramSource {
    /// The line and UTF-16 layout of the kept text.
    #[inline]
    pub(crate) fn layout(&self) -> &SourceLayout {
        let Ok(layout) = self.layout.demand(&self.text);
        layout
    }

    /// The position of compiled-source byte `offset` (a `SourceOffset`'s), in the coordinates
    /// the program reports: a wrapper's lines and columns are removed, and a kept body that
    /// starts at its wrapper origin already reports them.
    pub(crate) fn position(&self, offset: u32) -> Option<SourcePosition> {
        let index = self.text_offset(offset)? as usize;
        let position = self.layout().line_column(index);
        if self.base != 0 {
            return Some(position);
        }
        let line = position
            .line
            .checked_sub(self.line_offset)
            .filter(|line| *line > 0)?;
        let column = if line == 1 {
            position
                .column
                .checked_sub(self.column_offset)
                .filter(|column| *column > 0)?
        } else {
            position.column
        };
        Some(SourcePosition { line, column })
    }

    /// The byte offset in the kept text of compiled-source byte `offset`, if the text holds it.
    #[inline]
    pub(crate) fn text_offset(&self, offset: u32) -> Option<u32> {
        offset
            .checked_sub(self.base)
            .filter(|offset| *offset as usize <= self.text.len())
    }

    /// The retained text of compiled source bytes `start..end`, if it holds them.
    #[inline]
    pub(crate) fn slice(&self, start: u32, end: u32) -> Option<&str> {
        let start = start.checked_sub(self.base)? as usize;
        let end = end.checked_sub(self.base)? as usize;
        self.text.get(start..end)
    }

    pub(crate) fn source_line(&self, line: u32) -> Option<&str> {
        // Text that starts at the wrapper origin holds no wrapper lines or columns to skip.
        let (line_offset, column_offset) = if self.base == 0 {
            (self.line_offset, self.column_offset)
        } else {
            (0, 0)
        };
        let compiled_line = line.checked_add(line_offset)?.checked_sub(1)? as usize;
        let starts = &self.layout().line_starts;
        let start = *starts.get(compiled_line)? as usize;
        let end = starts
            .get(compiled_line + 1)
            .map_or(self.text.len(), |&end| end as usize);
        let text = self
            .text
            .get(start..end)?
            .trim_end_matches(['\r', '\n', '\u{2028}', '\u{2029}']);
        if line != 1 {
            return Some(text);
        }
        let mut offset = 0;
        for (byte, character) in text.char_indices() {
            if offset == column_offset {
                return Some(&text[byte..]);
            }
            offset += character.len_utf16() as u32;
        }
        (offset == column_offset).then_some("")
    }
}
