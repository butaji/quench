//! Early errors of a pattern's named groups: their names, duplicates and references.
use super::*;

#[derive(Clone)]
pub(super) struct GroupAlternative {
    pub(super) id: usize,
    pub(super) branch: usize,
}

pub(super) type GroupPath = Vec<(usize, usize)>;

pub(super) type GroupOccurrence = (String, GroupPath);

pub(super) fn validate_named_groups(pattern: &str, unicode: bool) -> Result<(), String> {
    let occurrences = named_group_occurrences(pattern)?;
    for (index, (name, path)) in occurrences.iter().enumerate() {
        if occurrences[index + 1..]
            .iter()
            .any(|(other, other_path)| name == other && paths_can_coexist(path, other_path))
        {
            return Err(invalid_pattern());
        }
    }
    let Some(names) = collect_group_names(pattern)? else {
        return Ok(());
    };
    if unicode && names.is_empty() && has_named_backreference_escape(pattern) {
        return Err(invalid_pattern());
    }
    validate_group_references(pattern, &names)
}

fn paths_can_coexist(left: &[(usize, usize)], right: &[(usize, usize)]) -> bool {
    left.iter().all(|(id, branch)| {
        right
            .iter()
            .find(|(other_id, _)| other_id == id)
            .is_none_or(|(_, other_branch)| other_branch == branch)
    })
}

#[inline]
pub(super) fn group_name_at(pattern: &str, start: usize) -> Result<&str, String> {
    let close = find_close_bracket(pattern, start).ok_or_else(invalid_pattern)?;
    let name = &pattern[start..close];
    if name.is_empty() || !is_valid_group_name(name) {
        return Err(invalid_pattern());
    }
    Ok(name)
}

#[inline]
pub(super) fn find_close_bracket(pattern: &str, start: usize) -> Option<usize> {
    pattern.as_bytes()[start..]
        .iter()
        .position(|byte| *byte == b'>')
        .map(|offset| start + offset)
}

fn is_valid_group_name(name: &str) -> bool {
    let Some(decoded) = quench_regexp::decode_identifier_escapes(name) else {
        return false;
    };
    let mut chars = decoded.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_id_start(first) && chars.all(is_id_continue)
}

fn is_id_start(character: char) -> bool {
    character.is_alphabetic() || matches!(character, '_' | '$')
}

fn is_id_continue(character: char) -> bool {
    is_id_start(character) || character.is_numeric() || matches!(character, '\u{200C}' | '\u{200D}')
}
