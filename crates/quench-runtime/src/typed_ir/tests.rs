use super::*;
mod int_range;
mod integer_ranges_and_checks;
mod shape_and_object_joins;

fn integer_types() -> Vec<Type> {
    let ranges = [
        (0, 0),
        (0, 255),
        (-128, 127),
        (-1, 1),
        (5, 9),
        (0, i64::from(u32::MAX)),
        (i64::from(i32::MIN), i64::from(i32::MAX)),
    ];
    ranges
        .into_iter()
        .map(|(min, max)| Type::int(IntRange { min, max }))
        .collect()
}
