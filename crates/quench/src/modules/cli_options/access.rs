//! Read-only views of parsed CLI options: booleans, strings, numbers and repeated values.
use super::*;

impl CliOptions {
    pub(crate) fn enabled(&self, name: &str) -> bool {
        match boolean_index(name) {
            Some(index) => option_bit(&self.booleans, index),
            None => self
                .extra_booleans
                .binary_search_by_key(&name, |&(name, _)| name)
                .ok()
                .is_some_and(|index| self.extra_booleans[index].1),
        }
    }
    pub(crate) fn values(&self) -> impl Iterator<Item = (&'static str, bool)> + '_ {
        let mut declared = BOOLEAN_ORDER
            .iter()
            .map(|&index| {
                let index = usize::from(index);
                (BOOLEAN_OPTIONS[index].0, option_bit(&self.booleans, index))
            })
            .peekable();
        let mut extra = self.extra_booleans.iter().copied().peekable();
        std::iter::from_fn(move || match (declared.peek(), extra.peek()) {
            (Some((left, _)), Some((right, _))) if right < left => extra.next(),
            (Some(_), _) => declared.next(),
            _ => extra.next(),
        })
    }
    pub(crate) fn string_value(&self, name: &str) -> Option<&str> {
        let index = string_index(canonical_option(name))?;
        Some(
            self.strings[index]
                .as_deref()
                .unwrap_or(STRING_OPTIONS[index].1),
        )
    }
    pub(crate) fn strings(&self) -> impl Iterator<Item = (&'static str, &str)> + '_ {
        STRING_ORDER.iter().map(|&index| {
            let index = usize::from(index);
            (
                STRING_OPTIONS[index].0,
                self.strings[index]
                    .as_deref()
                    .unwrap_or(STRING_OPTIONS[index].1),
            )
        })
    }
    pub(crate) fn numbers(&self) -> impl Iterator<Item = (&'static str, &str)> + '_ {
        NUMBER_ORDER.iter().map(|&index| {
            let index = usize::from(index);
            (
                NUMBER_OPTIONS[index].0,
                self.numbers[index]
                    .as_deref()
                    .unwrap_or(NUMBER_OPTIONS[index].1),
            )
        })
    }
    pub(crate) fn was_provided(&self, name: &str) -> bool {
        number_index(name).is_some_and(|index| option_bit(&self.provided, index))
    }
    pub(crate) fn repeated_values(&self) -> impl Iterator<Item = (&'static str, &[String])> + '_ {
        REPEATED_ORDER.iter().map(|&index| {
            let index = usize::from(index);
            (
                EMPTY_STRING_LIST_OPTIONS[index].0,
                self.repeated[index].as_slice(),
            )
        })
    }

    /// Serialize effective values; string-list declarations own repeated values.
    pub(crate) fn flags(&self) -> impl Iterator<Item = String> + '_ {
        let booleans =
            BOOLEAN_OPTIONS
                .iter()
                .enumerate()
                .filter_map(|(index, &(name, default))| {
                    let enabled = option_bit(&self.booleans, index);
                    (enabled != default).then(|| {
                        if enabled {
                            name.to_owned()
                        } else {
                            format!("--no-{}", name.strip_prefix("--").expect("long option"))
                        }
                    })
                });
        let strings = self
            .strings()
            .filter(|(name, value)| repeated_index(name).is_none() && !value.is_empty())
            .map(|(name, value)| format!("{name}={value}"));
        let numbers = self
            .numbers()
            .map(|(name, value)| format!("{name}={value}"));
        let lists = self
            .repeated_values()
            .flat_map(|(name, values)| values.iter().map(move |value| format!("{name}={value}")));
        let benches = self.enabled("--experimental-bench");
        booleans
            .chain(strings)
            .chain(numbers)
            .chain(lists)
            .filter(move |flag| benches || !flag.starts_with("--bench-"))
    }
}
