//! Snapshot codec of the RegExp intrinsics: constructor, prototype, legacy statics and result layout.

use super::*;

impl crate::snapshot::Snap for RegExpIntrinsics {
    fn snap(&self, writer: &mut crate::snapshot::Writer) -> crate::snapshot::SnapshotResult<()> {
        let Self {
            constructor,
            prototype,
            legacy,
            result_template,
            exec_proof: _,
            builtin_exec: _,
        } = self;
        writer.value(*constructor);
        writer.value(*prototype);
        let invalid = legacy_last_invalid(legacy)?;
        let input = legacy.input();
        writer.bool(input.is_some());
        if let Some(input) = input {
            input.write_snapshot(writer);
        }
        writer.bool(invalid);
        writer.bool(result_template.is_some());
        if let Some(RegExpResultTemplate {
            anchor,
            index_slot,
            input_slot,
            groups_slot,
        }) = result_template
        {
            writer.value(*anchor);
            writer.len(index_slot.index());
            writer.len(input_slot.index());
            writer.len(groups_slot.index());
        }
        Ok(())
    }

    fn unsnap(reader: &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<Self> {
        let constructor = reader.value()?;
        let prototype = reader.value()?;
        let input_override = if reader.bool()? {
            Some(JsString::read_snapshot(reader)?)
        } else {
            None
        };
        let last = if reader.bool()? {
            LegacyRegExpMatch::Invalid
        } else {
            LegacyRegExpMatch::Empty
        };
        let legacy = LegacyStatics {
            last,
            input_override,
        };
        let result_template = if reader.bool()? {
            Some(RegExpResultTemplate {
                anchor: reader.value()?,
                index_slot: SlotIndex::from_usize(reader.len()?),
                input_slot: SlotIndex::from_usize(reader.len()?),
                groups_slot: SlotIndex::from_usize(reader.len()?),
            })
        } else {
            None
        };
        Ok(Self {
            constructor,
            prototype,
            legacy,
            result_template,
            exec_proof: ExecProofs::empty(),
            builtin_exec: std::cell::Cell::new(None),
        })
    }
}

/// Whether the legacy statics snapshot as invalid. A match that carries data cannot snapshot.
fn legacy_last_invalid(legacy: &LegacyStatics) -> crate::snapshot::SnapshotResult<bool> {
    match legacy.last {
        LegacyRegExpMatch::Empty => Ok(false),
        LegacyRegExpMatch::Invalid => Ok(true),
        LegacyRegExpMatch::Matched { .. } | LegacyRegExpMatch::Pending { .. } => Err(
            crate::snapshot::SnapshotError::unsupported("legacy RegExp match data"),
        ),
    }
}
