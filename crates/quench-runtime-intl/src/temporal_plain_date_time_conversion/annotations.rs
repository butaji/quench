use super::*;

pub(super) fn validate_annotations(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
) -> Result<(), JsError> {
    if !iso_annotations_are_valid(text) {
        return Err(vm.range_error(p, "Invalid time annotation".into()));
    }
    Ok(())
}

/// The bracketed annotations of an ISO string, counted as they are read.
#[derive(Default)]
struct AnnotationCounts {
    calendars: usize,
    critical_calendar: bool,
    zones: usize,
}

impl AnnotationCounts {
    /// Records one annotation's body, false when the annotation is malformed.
    fn record(&mut self, annotation: &str) -> bool {
        if annotation.is_empty() {
            return false;
        }
        let (critical, body) = annotation
            .strip_prefix('!')
            .map_or((false, annotation), |body| (true, body));
        if body.is_empty() {
            return false;
        }
        if let Some((key, value)) = body.split_once('=') {
            self.record_key_value(key, value, critical)
        } else if body.starts_with(['+', '-']) {
            self.record_offset(body)
        } else {
            if body.eq_ignore_ascii_case("utc") || body.contains('/') {
                self.zones += 1;
            }
            true
        }
    }

    fn record_key_value(&mut self, key: &str, value: &str, critical: bool) -> bool {
        if key.is_empty() || value.is_empty() || key.bytes().any(|byte| byte.is_ascii_uppercase())
        {
            return false;
        }
        if key == "u-ca" {
            self.calendars += 1;
            self.critical_calendar |= critical;
            true
        } else {
            !critical
        }
    }

    fn record_offset(&mut self, offset: &str) -> bool {
        let compact = offset.replace(':', "");
        if compact.split_once('.').is_some()
            || compact.chars().count() > MAX_ISO_TIME_ZONE_OFFSET_DIGITS
        {
            return false;
        }
        self.zones += 1;
        true
    }
}

fn iso_annotations_are_valid(text: &str) -> bool {
    let Some((_, mut rest)) = text.split_once('[') else {
        return true;
    };
    let mut counts = AnnotationCounts::default();
    while let Some((annotation, tail)) = rest.split_once(']') {
        if !counts.record(annotation) {
            return false;
        }
        if tail.is_empty() {
            return counts.zones <= 1 && (counts.calendars <= 1 || !counts.critical_calendar);
        }
        let Some(next) = tail.strip_prefix('[') else {
            return false;
        };
        rest = next;
    }
    false
}
