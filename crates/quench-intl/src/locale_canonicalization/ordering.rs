use super::*;

pub(super) fn reorder_extensions(parts: Vec<String>) -> Vec<String> {
    let Some(start) = parts.iter().position(|part| part.len() == SINGLETON_LENGTH) else {
        let mut result = parts;
        reorder_base_variants(&mut result);
        return result;
    };
    let mut result = parts[..start].to_vec();
    reorder_base_variants(&mut result);
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut index = start;
    while index < parts.len() {
        let next = if parts[index] == "x" {
            parts.len()
        } else {
            (index + 1..parts.len())
                .find(|candidate| parts[*candidate].len() == SINGLETON_LENGTH)
                .unwrap_or(parts.len())
        };
        let mut group = parts[index..next].to_vec();
        if group.first().is_some_and(|part| part == "t") {
            reorder_transformed_variants(&mut group);
        }
        groups.push(group);
        index = next;
    }
    groups.sort_by(|left, right| {
        let left_private = left.first().is_some_and(|part| part == "x");
        let right_private = right.first().is_some_and(|part| part == "x");
        left_private
            .cmp(&right_private)
            .then_with(|| left[0].cmp(&right[0]))
    });
    for group in groups {
        result.extend(group);
    }
    result
}

fn reorder_base_variants(parts: &mut [String]) {
    let mut index = 1;
    if parts
        .get(index)
        .is_some_and(|part| part.len() == SCRIPT_LENGTH)
    {
        index += 1;
    }
    if parts.get(index).is_some_and(|part| is_region_shape(part)) {
        index += 1;
    }
    parts[index..].sort();
}

/// Elements of a transformed group before its optional script: the `t` marker and the language.
const TRANSFORMED_LANGUAGE_PREFIX_LEN: usize = 2;

fn reorder_transformed_variants(group: &mut [String]) {
    rename_transformed_names(group);
    alias_transformed_language(group);
    if group.len() <= TRANSFORMED_LANGUAGE_PREFIX_LEN {
        return;
    }
    let index = transformed_prefix_end(group);
    let variant_end = transformed_variant_end(group, index);
    group[index..variant_end].sort();
    sort_transformed_fields(group, variant_end);
}

fn rename_transformed_names(group: &mut [String]) {
    for part in group.iter_mut() {
        if part == "names" {
            *part = "prprname".to_string();
        }
    }
}

fn alias_transformed_language(group: &mut [String]) {
    if let Some(language) = group.get_mut(1) {
        match language.as_str() {
            "iw" => *language = "he".to_string(),
            "in" => *language = "id".to_string(),
            "ji" => *language = "yi".to_string(),
            "mo" => *language = "ro".to_string(),
            "tl" => *language = "fil".to_string(),
            _ => {}
        }
    }
}

/// End of the language, script and region prefix that precedes the variants.
fn transformed_prefix_end(group: &mut [String]) -> usize {
    if !group
        .get(1)
        .is_some_and(|part| is_transformed_language(part))
    {
        return 1;
    }
    let index = script_into_place(group, TRANSFORMED_LANGUAGE_PREFIX_LEN);
    if group.get(index).is_some_and(|part| is_region_shape(part)) {
        index + 1
    } else {
        index
    }
}

/// Moves the first script at or after `start` to `start`; returns the index past it.
fn script_into_place(group: &mut [String], start: usize) -> usize {
    let Some(offset) = group[start..].iter().position(|part| is_script_shape(part)) else {
        return start;
    };
    let script = group[start + offset].clone();
    group[start..=start + offset].rotate_right(1);
    group[start] = script;
    start + 1
}

fn transformed_variant_end(group: &[String], start: usize) -> usize {
    group[start..]
        .iter()
        .position(|part| !is_transformed_variant_length(part))
        .map_or(group.len(), |offset| start + offset)
}

fn is_transformed_variant_length(part: &str) -> bool {
    REGISTERED_LENGTHS.contains(&part.len())
        || (part.len() == DIGIT_VARIANT_LENGTH && part.as_bytes()[0].is_ascii_digit())
}

/// Sorts the `key value…` fields that start at `start` by their key.
fn sort_transformed_fields(group: &mut [String], start: usize) {
    let mut fields = Vec::new();
    let mut cursor = start;
    while cursor < group.len() {
        let end = (cursor + 1..group.len())
            .find(|candidate| group[*candidate].len() == KEY_LENGTH)
            .unwrap_or(group.len());
        fields.push(group[cursor..end].to_vec());
        cursor = end;
    }
    fields.sort_by(|left, right| left[0].cmp(&right[0]));
    let mut cursor = start;
    for field in fields {
        let end = cursor + field.len();
        group[cursor..end].clone_from_slice(&field);
        cursor = end;
    }
}
