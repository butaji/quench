//! `Url.prototype.format` over the `Legacy` fields: the serialization of a URL object.
use super::scan::is_ipv6;
use super::*;

/// `noEscapeAuth`: what `format` keeps unescaped in the auth part.
fn auth_unreserved(unit: u16) -> bool {
    u8::try_from(unit)
        .is_ok_and(|byte| byte.is_ascii_alphanumeric() || b"!'()*-._~:".contains(&byte))
}

impl Legacy {
    /// `Url.prototype.format`.
    pub(super) fn format(&self, c: &mut Context<'_>) -> Result<String, RootedError> {
        let mut protocol = self.protocol.clone().unwrap_or_default();
        let mut pathname = self.pathname.clone().unwrap_or_default();
        let mut hash = self.hash.clone().unwrap_or_default();
        let mut host = self.host_text(self.auth_text());
        let query = self.query_text(c)?;
        let search = self.search_text(&query);
        if !protocol.is_empty() && !protocol.ends_with(':') {
            protocol.push(':');
        }
        pathname = pathname.replace('#', "%23").replace('?', "%3F");
        self.prefix_slashes(&protocol, &mut pathname, &mut host);
        if !hash.is_empty() && !hash.starts_with('#') {
            hash.insert(0, '#');
        }
        Ok(format!("{protocol}{host}{pathname}{search}{hash}"))
    }

    /// Stores the serialization of this object as `href`.
    pub(super) fn set_href(&mut self, c: &mut Context<'_>) -> Result<(), RootedError> {
        self.href = Some(self.format(c)?);
        Ok(())
    }

    /// The `auth` part as `format` writes it: escaped, then the `@`.
    fn auth_text(&self) -> String {
        let mut auth = self.auth.clone().unwrap_or_default();
        if !auth.is_empty() {
            let units: Vec<u16> = auth.encode_utf16().collect();
            let encoded =
                crate::modules::querystring_shared_vm::encode_units(&units, auth_unreserved)
                    .unwrap_or(units);
            auth = String::from_utf16_lossy(&encoded) + "@";
        }
        auth
    }

    /// The host part `format` writes: the host, or the hostname with its port.
    fn host_text(&self, auth: String) -> String {
        if has_text(&self.host) {
            return auth + self.host.as_deref().unwrap_or_default();
        }
        if !has_text(&self.hostname) {
            return String::new();
        }
        let hostname = self.hostname.as_deref().unwrap_or_default();
        let mut host = if hostname.contains(':') && !is_ipv6(hostname) {
            format!("{auth}[{hostname}]")
        } else {
            auth + hostname
        };
        if has_text(&self.port) {
            host.push(':');
            host.push_str(self.port.as_deref().unwrap_or_default());
        }
        host
    }

    /// The query text `format` writes: `querystring.stringify` of a parsed object.
    fn query_text(&self, c: &mut Context<'_>) -> Result<String, RootedError> {
        match &self.query {
            Some((Query::Object(object), _)) => {
                let querystring = crate::host::shared_vm::commonjs::builtin!(c, "querystring")?;
                let stringify = get(c, querystring, "stringify")?;
                let text = c.call_rooted(stringify, querystring, &[*object])?;
                c.to_string(text)
            }
            _ => Ok(String::new()),
        }
    }

    /// The `search` part `format` writes, from the stored search or the query text.
    fn search_text(&self, query: &str) -> String {
        let mut search = match &self.search {
            Some(search) if !search.is_empty() => search.clone(),
            _ if !query.is_empty() => format!("?{query}"),
            _ => String::new(),
        };
        search = search.replace('#', "%23");
        if !search.is_empty() && !search.starts_with('?') {
            search.insert(0, '?');
        }
        search
    }

    /// The `//` that a slashed protocol or a `slashes` object writes before the host.
    fn prefix_slashes(&self, protocol: &str, pathname: &mut String, host: &mut String) {
        if self.slashes == Some(true) || slashed(Some(protocol)) {
            if self.slashes == Some(true) || !host.is_empty() {
                if !pathname.is_empty() && !pathname.starts_with('/') {
                    pathname.insert(0, '/');
                }
                *host = format!("//{host}");
            } else if protocol.starts_with("file") {
                "//".clone_into(host);
            }
        }
    }
}
