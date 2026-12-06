//! Applies command-line and NODE_OPTIONS arguments to parsed CLI options, following Node's option grammar.
use super::*;

type Arguments<'a> = std::iter::Peekable<std::slice::Iter<'a, String>>;

impl CliOptions {
    pub(super) fn set_boolean(&mut self, name: &str, value: bool) -> bool {
        if let Some(index) = boolean_index(name) {
            set_option_bit(&mut self.booleans, index, value);
            return true;
        }
        let Ok(index) = self
            .extra_booleans
            .binary_search_by_key(&name, |&(name, _)| name)
        else {
            return false;
        };
        self.extra_booleans[index].1 = value;
        true
    }

    pub(super) fn apply(&mut self, arguments: &[String]) -> Result<(), String> {
        let mut arguments = arguments.iter().peekable();
        while let Some(argument) = arguments.next() {
            self.apply_argument(argument, &mut arguments)?;
        }
        Ok(())
    }

    fn apply_argument(
        &mut self,
        argument: &str,
        arguments: &mut Arguments<'_>,
    ) -> Result<(), String> {
        let flag = canonical_option(argument.split_once('=').map_or(argument, |(flag, _)| flag));
        if let Some(index) = repeated_index(flag) {
            let value = option_value(argument, flag, arguments)?;
            self.repeated[index].push(value);
        } else if let Some(index) = string_index(flag) {
            self.strings[index] = Some(option_value(argument, flag, arguments)?);
            if flag == "--report-signal" {
                self.set_boolean("--report-on-signal", true);
            }
        } else if let Some(index) = number_index(flag) {
            set_option_bit(&mut self.provided, index, true);
            self.numbers[index] = Some(option_value(argument, flag, arguments)?);
        } else {
            self.apply_flag(argument, flag, arguments)?;
        }
        Ok(())
    }

    fn apply_flag(
        &mut self,
        argument: &str,
        flag: &str,
        arguments: &mut Arguments<'_>,
    ) -> Result<(), String> {
        match flag {
            "--expose-gc" | "--expose_gc" | "--no-expose-gc" | "--no-expose_gc"
            | "--no_expose-gc" | "--no_expose_gc" | "--noexpose-gc" | "--noexpose_gc" => {
                if argument.contains('=') {
                    return Err(format!("illegal value for flag {argument} of type bool"));
                }
                self.expose_gc = matches!(flag, "--expose-gc" | "--expose_gc");
            }
            "--trace-event-categories"
            | "--trace-event-file-pattern"
            | "-r"
            | "--require"
            | "-e"
            | "--eval"
            | "-pe"
            | "-ep"
                if !argument.contains('=') =>
            {
                arguments.next();
            }
            "-p" | "--print"
                if !argument.contains('=')
                    && arguments.peek().is_some_and(|next| !next.starts_with('-')) =>
            {
                arguments.next();
            }
            _ => return self.apply_boolean(flag),
        }
        Ok(())
    }

    fn apply_boolean(&mut self, flag: &str) -> Result<(), String> {
        if self.set_boolean(flag, true) {
            return Ok(());
        }
        match flag.strip_prefix("--no-") {
            Some(positive) => self.apply_negation(flag, &format!("--{positive}")),
            None => Ok(()),
        }
    }

    fn apply_negation(&mut self, flag: &str, positive: &str) -> Result<(), String> {
        if self.set_boolean(positive, false) {
            return Ok(());
        }
        if VALUE_OPTIONS.contains(&positive)
            || string_index(positive).is_some()
            || number_index(positive).is_some()
            || repeated_index(positive).is_some()
        {
            return Err(format!(
                "{flag} is an invalid negation because it is not a boolean option"
            ));
        }
        if let Some(listed) = node_listed_flag(positive) {
            // A Node boolean this host keeps no default for: its negation is
            // what `getOptionValue` reads.
            let index = self
                .extra_booleans
                .binary_search_by_key(&listed, |&(name, _)| name)
                .unwrap_err();
            self.extra_booleans.insert(index, (listed, false));
            Ok(())
        } else if node_listed_flag(flag).is_none() {
            Err(format!("bad option: {flag}"))
        } else {
            Ok(())
        }
    }
}

/// The value of `--flag=value`, or of `--flag value` taking the next argument.
fn option_value(
    argument: &str,
    flag: &str,
    arguments: &mut Arguments<'_>,
) -> Result<String, String> {
    argument
        .split_once('=')
        .map(|(_, value)| value.to_owned())
        .or_else(|| arguments.next().cloned())
        .ok_or_else(|| format!("{flag} requires an argument"))
}

/// `flag`, when it is one of Node's own CLI options (`process.allowedNodeEnvironmentFlags`'s
/// source list), which Node accepts even where this host keeps no value for it.
pub(super) fn node_listed_flag(flag: &str) -> Option<&'static str> {
    crate::modules::process_surface::NODE_FLAGS
        .iter()
        .copied()
        .find(|listed| *listed == flag)
}

/// Node's double-quote tokenizer; only unquoted ASCII spaces separate arguments.
pub(crate) fn parse_node_options(text: &str) -> Result<Vec<String>, &'static str> {
    let mut arguments = Vec::<String>::new();
    let mut quoted = false;
    let mut new_argument = true;
    let mut characters = text.chars();
    while let Some(mut character) = characters.next() {
        if character == '\\' && quoted {
            character = characters
                .next()
                .ok_or("invalid value for NODE_OPTIONS (invalid escape)\n")?;
        } else if character == ' ' && !quoted {
            new_argument = true;
            continue;
        } else if character == '"' {
            quoted = !quoted;
            continue;
        }
        if new_argument {
            arguments.push(String::new());
            new_argument = false;
        }
        arguments
            .last_mut()
            .expect("argument created before character")
            .push(character);
    }
    if quoted {
        return Err("invalid value for NODE_OPTIONS (unterminated string)\n");
    }
    Ok(arguments)
}
