//! `JsString`'s standard conversions and formatting.
use super::JsString;

mod case;

impl std::fmt::Debug for JsString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("JsString")
            .field(&self.host_string())
            .finish()
    }
}

impl From<&str> for JsString {
    fn from(value: &str) -> Self {
        Self::from_text(value)
    }
}

impl From<String> for JsString {
    fn from(value: String) -> Self {
        Self::from_text(&value)
    }
}

impl From<JsString> for String {
    fn from(value: JsString) -> Self {
        value.host_string().to_owned()
    }
}

impl FromIterator<char> for JsString {
    fn from_iter<T: IntoIterator<Item = char>>(iter: T) -> Self {
        Self::from(iter.into_iter().collect::<String>())
    }
}

impl std::fmt::Display for JsString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.host_string())
    }
}
