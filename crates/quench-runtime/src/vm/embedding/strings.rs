//! embedding API: strings.

use super::*;

impl Vm {
    pub(crate) fn embedding_string_units(&self, root: RootId) -> Result<Option<Vec<u16>>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self
            .core
            .heap
            .string(value)
            .map(|text| text.units().to_vec()))
    }

    pub(crate) fn embedding_string_utf8(&self, root: RootId) -> Result<Option<Vec<u8>>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self
            .core
            .heap
            .string(value)
            .map(|text| text.units().to_utf8()))
    }

    pub(crate) fn embedding_string_utf8_length(
        &self,
        root: RootId,
    ) -> Result<Option<usize>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self
            .core
            .heap
            .string(value)
            .map(|text| text.units().utf8_len()))
    }

    /// Whether `accept(index, unit, length)` holds for every code unit of the string at `root`;
    /// `None` denotes a non-string.
    pub(crate) fn embedding_string_units_all(
        &self,
        root: RootId,
        mut accept: impl FnMut(usize, u16, usize) -> bool,
    ) -> Result<Option<bool>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self.core.heap.string(value).map(|text| {
            let units = text.units();
            let length = units.len();
            units
                .iter()
                .enumerate()
                .all(|(index, unit)| accept(index, unit, length))
        }))
    }

    /// The index of the first code unit of the string at `root` above `limit`, or its length
    /// when none is; `None` denotes a non-string.
    pub(crate) fn embedding_string_units_within(
        &self,
        root: RootId,
        limit: u16,
    ) -> Result<Option<usize>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self.core.heap.string(value).map(|text| {
            let units = text.units();
            units
                .iter()
                .position(|unit| unit > limit)
                .unwrap_or(units.len())
        }))
    }

    pub(crate) fn embedding_string_text(&self, root: RootId) -> Result<Option<String>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self
            .heap
            .string(value)
            .map(|text| text.host_string().to_owned()))
    }

    pub(crate) fn embedding_detail_string(&self, root: RootId) -> Result<String, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self.detail_string(value))
    }

    pub fn detail_string(&self, value: Value) -> String {
        if let Some(detail) = super::super::error::primitive_detail(value) {
            return detail;
        }

        let Some(value) = self.detail_proxy_target(value) else {
            return "[object Proxy]".into();
        };

        if self
            .heap
            .object_record(value)
            .is_some_and(Object::has_error_data)
        {
            return self.error_detail(value);
        }
        if self.core.heap.object_record(value).is_some() {
            return "#<Object>".into();
        }
        if self.core.heap.array(value).is_some() {
            return "[object Array]".into();
        }

        if let Some(text) = self.core.heap.string(value) {
            return text.host_string().to_owned();
        }
        if let Some(description) = self.core.heap.symbol_data(value) {
            return Self::detail_symbol(description.as_deref());
        }
        self.cell_detail(value)
    }

    /// The value a chain of Proxies reaches, or `None` where it reaches a revoked Proxy.
    fn detail_proxy_target(&self, value: Value) -> Option<Value> {
        let mut value = value;
        while let Some(Cell::Proxy { target, .. }) = self.core.heap.get(value) {
            if target.is_null() || target.is_undefined() {
                return None;
            }
            value = *target;
        }
        Some(value)
    }

    /// The detail of an object with error data: its name, then its message after a colon.
    fn error_detail(&self, value: Value) -> String {
        let name = self
            .own_data_string(value, "name")
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Error".into());
        let message = self.own_data_string(value, "message").unwrap_or_default();
        if message.is_empty() {
            name
        } else {
            format!("{name}: {message}")
        }
    }

    /// The detail of a heap cell that is not an object with error data, a string or a symbol.
    fn cell_detail(&self, value: Value) -> String {
        match self.core.heap.get(value) {
            Some(Cell::BigInt(integer)) => {
                if Self::detail_bigint_is_too_large(&integer.to_num()) {
                    "<a very large BigInt>".into()
                } else {
                    integer.to_string()
                }
            }
            Some(Cell::Error(message)) => format!("Error: {message}"),
            _ if self.core.heap.is_map(value) => "#<Map>".into(),
            _ if self.core.heap.is_set(value) => "#<Set>".into(),
            _ if self.core.heap.array(value).is_some() => "[object Array]".into(),
            Some(cell) => format!("[object {}]", cell.class_name().unwrap_or("Object")),
            None if self.core.heap.is_function_value(value) => "[object Function]".into(),
            None => "[object Unknown]".into(),
        }
    }

    pub(super) fn detail_bigint_is_too_large(integer: &num_bigint::BigInt) -> bool {
        const MAX_V8_DETAIL_BIGINT_LIMBS: u64 = 100;
        integer.bits() > MAX_V8_DETAIL_BIGINT_LIMBS * u64::from(usize::BITS)
    }

    pub(super) fn detail_symbol(description: Option<&str>) -> String {
        const MAX_V8_DETAIL_SYMBOL_UNITS: usize = 128;
        const V8_DETAIL_SYMBOL_EDGE_UNITS: usize = 56;

        let Some(description) = description else {
            return "Symbol()".into();
        };
        if description.encode_utf16().count() <= MAX_V8_DETAIL_SYMBOL_UNITS {
            return format!("Symbol({description})");
        }
        let units: Vec<_> = description.encode_utf16().collect();
        let prefix = String::from_utf16_lossy(&units[..V8_DETAIL_SYMBOL_EDGE_UNITS]);
        let suffix = String::from_utf16_lossy(&units[units.len() - V8_DETAIL_SYMBOL_EDGE_UNITS..]);
        format!("Symbol({prefix}...<omitted>...{suffix})")
    }

    pub(super) fn own_data_string(&self, object: Value, name: &str) -> Option<String> {
        let atom = self.lookup_atom(name)?;
        let data = self.object_data(object)?;
        let index = self.shape_slot(data.shape(), atom)?;
        if self
            .property_attributes(
                object,
                super::super::property_key::PropertyKey::string(atom),
            )
            .is_some_and(|attributes| attributes.accessor)
        {
            return None;
        }
        let value = self.core.heap.property_get(data, index)?;
        self.core
            .heap
            .string(value)
            .map(|text| text.host_string().to_owned())
    }

    pub(crate) fn string_rooted(&mut self, text: &str) -> RootId {
        // Host strings mostly spell property keys already interned; such a string is the
        // atom's shared string value (strings have no identity), else a fresh copy.
        let value = match self.lookup_atom(text) {
            Some(atom) => self.atom_string(atom),
            None => self.core.heap.alloc_string(JsString::from_str(text)),
        };
        self.root(value)
    }

    pub(crate) fn decoded_string_rooted(&mut self, text: &str) -> RootId {
        let value = self.core.heap.alloc_string(JsString::decoded(text));
        self.root(value)
    }

    pub(crate) fn string_units_rooted(&mut self, units: &[u16]) -> RootId {
        let value = self.core.heap.alloc_string(JsString::from_units(units));
        self.root(value)
    }
}
