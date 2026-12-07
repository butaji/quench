use super::*;

/// The snapshot tag of an anonymous call site's name.
const ANONYMOUS_CALL_SITE_TAG: u8 = 2;
/// The snapshot tag of a stack entry that is a call site.
const CALL_SITE_STACK_TAG: u8 = 2;

fn write_call_site_location(writer: &mut Writer, location: &CallSiteLocation) {
    match location {
        CallSiteLocation::Source {
            file_name,
            line,
            column,
        } => {
            writer.u8(0);
            writer.str(file_name);
            writer.u32(*line);
            writer.u32(*column);
        }
        CallSiteLocation::Native => writer.u8(1),
    }
}

fn write_call_site_name(writer: &mut Writer, name: &CallSiteName) {
    match name {
        CallSiteName::Callable(value) => {
            writer.u8(0);
            writer.value(*value);
        }
        CallSiteName::Static(text) => {
            writer.u8(1);
            text.write_snapshot(writer);
        }
        CallSiteName::Anonymous => writer.u8(ANONYMOUS_CALL_SITE_TAG),
    }
}

impl Snap for EvalOrigin {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.bool(matches!(self, Self::SourceUrl(_)));
        self.text().write_snapshot(writer);
        Ok(())
    }

    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let source_url = reader.bool()?;
        let text = JsString::read_snapshot(reader)?;
        Ok(if source_url {
            Self::SourceUrl(text)
        } else {
            Self::Caller(text)
        })
    }
}

pub(super) fn write_call_site(writer: &mut Writer, record: &CallSiteRecord) -> SnapshotResult<()> {
    let CallSiteRecord {
        location,
        name,
        this_value,
        hide_identity,
        is_constructor,
        eval_origin,
    } = record;
    write_call_site_location(writer, location);
    write_call_site_name(writer, name);
    writer.value(*this_value);
    writer.bool(*hide_identity);
    writer.bool(*is_constructor);
    writer.bool(eval_origin.is_some());
    if let Some(origin) = eval_origin {
        origin.snap(writer)?;
    }
    Ok(())
}
pub(super) fn write_stack_data(writer: &mut Writer, stack: &StackData) -> SnapshotResult<()> {
    match stack {
        StackData::Captured { records, source } => {
            writer.u8(0);
            writer.len(records.len());
            for record in records {
                write_call_site(writer, record)?;
            }
            writer.bool(source.is_some());
            if let Some(source) = source {
                source.write_snapshot(writer);
            }
        }
        StackData::Formatted(value) => {
            writer.u8(1);
            writer.value(*value);
        }
        StackData::CallSite(record) => {
            writer.u8(CALL_SITE_STACK_TAG);
            write_call_site(writer, record)?;
        }
    }
    Ok(())
}
