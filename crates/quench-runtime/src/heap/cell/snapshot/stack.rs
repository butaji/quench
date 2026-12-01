use super::*;

pub(super) fn write_call_site(writer: &mut Writer, record: &CallSiteRecord) {
    let CallSiteRecord {
        location,
        name,
        this_value,
        hide_identity,
        is_constructor,
        eval_origin,
    } = record;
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
    match name {
        CallSiteName::Callable(value) => {
            writer.u8(0);
            writer.value(*value);
        }
        CallSiteName::Static(text) => {
            writer.u8(1);
            text.write_snapshot(writer);
        }
        CallSiteName::Anonymous => writer.u8(2),
    }
    writer.value(*this_value);
    writer.bool(*hide_identity);
    writer.bool(*is_constructor);
    writer.bool(eval_origin.is_some());
    if let Some(origin) = eval_origin {
        origin.write_snapshot(writer);
    }
}
pub(super) fn write_stack_data(writer: &mut Writer, stack: &StackData) -> SnapshotResult<()> {
    match stack {
        StackData::Captured { records, source } => {
            writer.u8(0);
            writer.len(records.len());
            for record in records {
                write_call_site(writer, record);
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
            writer.u8(2);
            write_call_site(writer, record);
        }
    }
    Ok(())
}
