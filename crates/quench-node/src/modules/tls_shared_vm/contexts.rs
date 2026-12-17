//! SSL_CTX ownership is weakly tied to its VM object; SSL streams retain OpenSSL refs.
use crate::modules::node_errors_shared_vm::illegal_invocation;
use crate::{
    host::NodeHost,
    modules::js::{node_state, THIRD_ARGUMENT},
    modules::weak_entries,
};
use foreign_types::ForeignTypeRef;
use openssl::error::ErrorStack;
use openssl::ssl::{NameType, Ssl, SslContextBuilder, SslOptions, SslSessionCacheMode};
use quench_runtime::{HostWeakRoot, NativeContext, RootId, RootedError, Runtime};
use quench_stack::lazy::{Block, Fresh, Lazy, SharedLazy};
use std::marker::PhantomData;
#[path = "contexts/alpn.rs"]
mod alpn;
#[path = "contexts/callbacks.rs"]
mod callbacks;
#[path = "contexts/protocol.rs"]
mod protocol;
use alpn::select_alpn_protocol;

type ServerNames = Vec<(String, usize)>;
type AlpnProtocols = Vec<u8>;
/// What OpenSSL's callbacks report about one SSL while it runs, for the event loop to
/// announce on its socket: issued sessions (DER, as `session` events once the client is
/// verified) and, once a `keylog` listener asks, NSS key log lines.
#[derive(Default)]
pub(crate) struct Announcements {
    pub(crate) sessions: Vec<Vec<u8>>,
    pub(crate) keylog: Lazy<Fresh<Vec<Vec<u8>>>>,
}

pub(crate) type SharedAnnouncements = std::sync::Mutex<Announcements>;

/// An OpenSSL type whose ex-data indices the process makes once.
pub(crate) trait ExOwner: Sized {
    fn new_ex_index<T: Send + Sync + 'static>(
    ) -> Result<openssl::ex_data::Index<Self, T>, ErrorStack>;
}

impl ExOwner for Ssl {
    fn new_ex_index<T: Send + Sync + 'static>(
    ) -> Result<openssl::ex_data::Index<Ssl, T>, ErrorStack> {
        Ssl::new_ex_index::<T>()
    }
}

impl ExOwner for openssl::ssl::SslContext {
    fn new_ex_index<T: Send + Sync + 'static>(
    ) -> Result<openssl::ex_data::Index<openssl::ssl::SslContext, T>, ErrorStack> {
        openssl::ssl::SslContext::new_ex_index::<T>()
    }
}

/// The process's OpenSSL ex-data index for `T` on the owner `O`, made on first use.
pub(crate) struct ExIndex<O, T>(PhantomData<fn() -> (O, T)>);

impl<O: ExOwner, T: Send + Sync + 'static> Block for ExIndex<O, T> {
    type Source = ();
    type Ready = openssl::ex_data::Index<O, T>;
    type Ctx<'c>
        = ()
    where
        Self: 'c;
    type Error = ErrorStack;

    fn materialize((): &(), (): ()) -> Result<Self::Ready, ErrorStack> {
        O::new_ex_index::<T>()
    }
}

/// `fn $name()`: the process's one OpenSSL ex-data index for `$ty` on an `Ssl`, made on first use.
macro_rules! ssl_ex_index {
    ($name:ident, $ty:ty) => {
        pub(crate) fn $name(
        ) -> Result<&'static openssl::ex_data::Index<Ssl, $ty>, openssl::error::ErrorStack> {
            static INDEX: SharedLazy<ExIndex<Ssl, $ty>> = SharedLazy::new(());
            INDEX.demand(()).map_err(Clone::clone)
        }
    };
}

ssl_ex_index!(announcements_index, SharedAnnouncements);

/// `ssl`'s announcements, for a callback to record into or the event loop to drain.
pub(crate) fn with_announcements<T>(
    ssl: &openssl::ssl::SslRef,
    use_them: impl FnOnce(&mut Announcements) -> T,
) -> Option<T> {
    let index = announcements_index().ok()?;
    let shared = ssl.ex_data(*index)?;
    Some(use_them(
        &mut shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    ))
}

ssl_ex_index!(alpn_protocols_index, AlpnProtocols);

ssl_ex_index!(server_names_index, ServerNames);

ssl_ex_index!(peer_servername_index, String);

fn hostname_matches(pattern: &str, hostname: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix("*.") {
        hostname
            .to_ascii_lowercase()
            .strip_suffix(suffix)
            .and_then(|prefix| prefix.strip_suffix('.'))
            .is_some_and(|label| !label.is_empty() && !label.contains('.'))
    } else {
        pattern.eq_ignore_ascii_case(hostname)
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) api: Option<RootId>,
    pub(crate) ciphers: Option<Vec<String>>,
    pub(crate) default_ca_certificates: Option<Vec<String>>,
    pub(crate) transport_errors: std::collections::VecDeque<(u64, openssl::error::ErrorStack)>,
    pub(crate) sessions: super::sessions::State,
    entries: Vec<Entry>,
}
struct Entry {
    identity: HostWeakRoot,
    phase: Phase,
}
weak_entries::identified_by_field!(Entry);
enum Phase {
    Allocated,
    Initialized(SslContextBuilder),
}
impl State {
    pub(crate) fn register(&mut self, identity: HostWeakRoot) {
        self.entries.push(Entry {
            identity,
            phase: Phase::Allocated,
        });
    }
    pub(crate) fn initialize(&mut self, index: usize, configuration: SslContextBuilder) {
        self.entries[index].phase = Phase::Initialized(configuration);
    }
    pub(crate) fn configuration(
        &mut self,
        index: usize,
    ) -> Result<&mut SslContextBuilder, RootedError> {
        match &mut self.entries[index].phase {
            Phase::Initialized(configuration) => Ok(configuration),
            Phase::Allocated => Err(RootedError::host("TLS context is not initialized")),
        }
    }
}
pub(crate) fn owner(
    context: &mut NativeContext<'_>,
    receiver: RootId,
) -> Result<usize, RootedError> {
    let shared = node_state(context);
    let identities = shared
        .borrow()
        .modules
        .tls_contexts
        .entries
        .iter()
        .map(|entry| entry.identity)
        .collect::<Vec<_>>();
    if let Some(index) = crate::modules::js::weak_position(context, identities, receiver)? {
        return Ok(index);
    }
    Err(illegal_invocation(context))
}

pub(crate) fn register(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let object = args.first().copied().unwrap_or_else(|| context.undefined());
    let identity = context.host_weak_root(object)?;
    node_state(context)
        .borrow_mut()
        .modules
        .tls_contexts
        .register(identity);
    Ok(context.undefined())
}
fn raw_version(context: &NativeContext<'_>, value: RootId) -> Result<i32, RootedError> {
    context
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|value| value.is_finite() && value.fract() == 0.0)
        .map(|value| value as i32)
        .ok_or_else(|| RootedError::host("TLS protocol binding requires an integer"))
}
pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = owner(context, receiver)?;
    let protocol = args.first().copied().unwrap_or_else(|| context.undefined());
    let min = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let max = args
        .get(THIRD_ARGUMENT)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let min = raw_version(context, min)?;
    let max = raw_version(context, max)?;
    let max = if max == 0 {
        openssl_sys::TLS1_3_VERSION
    } else {
        max
    };
    let name = context.string_text(protocol)?;
    let (method, min, max) = protocol::protocol_method(context, name, min, max)?;
    let mut configuration =
        SslContextBuilder::new(method).map_err(|error| super::parser_error(context, error))?;
    let indices = callbacks::indices(context)?;
    callbacks::install_callbacks(&mut configuration, indices);
    configuration.set_options(SslOptions::NO_SSLV2 | SslOptions::NO_SSLV3);
    configuration.set_session_cache_mode(
        SslSessionCacheMode::CLIENT
            | SslSessionCacheMode::SERVER
            | SslSessionCacheMode::NO_INTERNAL
            | SslSessionCacheMode::NO_AUTO_CLEAR,
    );
    protocol::apply_protocol_bounds(context, &configuration, min, max)?;
    node_state(context)
        .borrow_mut()
        .modules
        .tls_contexts
        .initialize(index, configuration);
    Ok(context.undefined())
}

#[cfg(test)]
mod tests {
    use super::select_alpn_protocol;
    use openssl::ssl::AlpnError;

    #[test]
    fn empty_server_alpn_list_does_not_acknowledge_alpn() {
        assert_eq!(select_alpn_protocol(&[], b"\x01a"), Err(AlpnError::NOACK));
    }

    #[test]
    fn static_server_alpn_prefers_its_first_supported_protocol() {
        assert_eq!(
            select_alpn_protocol(b"\x01a\x01b", b"\x01b\x01a"),
            Ok(&b"a"[..])
        );
    }

    #[test]
    fn configured_server_alpn_rejects_when_protocols_do_not_overlap() {
        assert_eq!(
            select_alpn_protocol(b"\x01a", b"\x01b"),
            Err(AlpnError::ALERT_FATAL)
        );
    }
}

unsafe extern "C" {
    fn X509_STORE_up_ref(store: *mut openssl_sys::X509_STORE) -> std::ffi::c_int;
}
pub(crate) fn set_options(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = owner(context, receiver)?;
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let Some(value) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    else {
        return Err(RootedError::host("TLS option binding requires a number"));
    };
    let shared = node_state(context);
    let mut state = shared.borrow_mut();
    let configuration = state.modules.tls_contexts.configuration(index)?;
    unsafe {
        openssl_sys::SSL_CTX_set_options(configuration.as_ptr(), (value as i64) as _);
    }
    Ok(context.undefined())
}
pub(crate) fn minimum(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    protocol_version(context, receiver, true)
}
pub(crate) fn maximum(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    protocol_version(context, receiver, false)
}
fn protocol_version(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    minimum: bool,
) -> Result<RootId, RootedError> {
    let index = owner(context, receiver)?;
    let shared = node_state(context);
    let mut state = shared.borrow_mut();
    let configuration = state.modules.tls_contexts.configuration(index)?;
    let version = unsafe {
        if minimum {
            openssl_sys::SSL_CTX_get_min_proto_version(configuration.as_ptr())
        } else {
            openssl_sys::SSL_CTX_get_max_proto_version(configuration.as_ptr())
        }
    };
    Ok(context.number(f64::from(version)))
}

crate::host::startup_snapshot::snap_fields!(State {
    api,
    ciphers,
    transport_errors,
    sessions,
    entries,
    default_ca_certificates,
} quiescent(transport_errors.is_empty() && sessions.entries.is_empty() && entries.is_empty(), "a TLS context") quiescent(default_ca_certificates.is_none(), "replaced default CA certificates") snapped(api, ciphers));

impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        super::sessions::cleanup(runtime);
        let shared = runtime.host_mut().shared_state();
        weak_entries::drain(
            &mut shared.borrow_mut().modules.tls_contexts.entries,
            runtime,
        );
        shared
            .borrow_mut()
            .modules
            .tls_contexts
            .transport_errors
            .clear();
        let api = shared.borrow_mut().modules.tls_contexts.api.take();
        if let Some(api) = api {
            runtime.release_root(api);
        }
    }

    fn prune(runtime: &mut Runtime<NodeHost>) {
        super::sessions::prune(runtime);
        let shared = runtime.host_mut().shared_state();
        weak_entries::prune(
            &mut shared.borrow_mut().modules.tls_contexts.entries,
            runtime,
        );
    }
}
