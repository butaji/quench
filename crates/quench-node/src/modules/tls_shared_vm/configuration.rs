//! Configuration values are read once; public native-method hooks retain their effects.

use quench_runtime::{NativeContext, RootId, RootedError};
use quench_stack::lazy::{Block, SharedLazy};
use std::cell::RefCell;
use std::convert::Infallible;
#[path = "configuration/material.rs"]
mod material;
#[path = "configuration/protocol.rs"]
mod protocol;
#[path = "configuration/secure_context.rs"]
mod secure_context;
#[path = "configuration/trust.rs"]
mod trust;

pub(crate) const METHODS: &[&str] = &[
    "setCiphers",
    "setCipherSuites",
    "setCert",
    "setKey",
    "addCACert",
    "addRootCerts",
    "setAllowPartialTrustChain",
    "addCRL",
    "loadPKCS12",
    "setSigalgs",
    "setECDHCurve",
    "setDHParam",
    "setSessionIdContext",
    "setSessionTimeout",
    "setTicketKeys",
    "getTicketKeys",
    "setClientCertEngine",
    "setEngineKey",
    "setCertificateCompression",
    "setMinProto",
    "setMaxProto",
    "getCertificate",
];
use crate::modules::js::call_method;

/// Immutable trust material is Node product data, not test or host path policy. Parsed on
/// first use; a failed parse is kept, as the first result is.
struct BundledRoots;

impl Block for BundledRoots {
    type Source = &'static [u8];
    type Ready = Vec<openssl::x509::X509>;
    type Ctx<'c> = ();
    type Error = openssl::error::ErrorStack;

    fn materialize(pem: &&'static [u8], (): ()) -> Result<Self::Ready, Self::Error> {
        openssl::x509::X509::stack_from_pem(pem)
    }
}

static BUNDLED_ROOTS: SharedLazy<BundledRoots> =
    SharedLazy::new(include_bytes!("bundled-roots.pem"));

fn bundled_roots() -> Result<&'static [openssl::x509::X509], openssl::error::ErrorStack> {
    BUNDLED_ROOTS
        .demand(())
        .map(Vec::as_slice)
        .map_err(Clone::clone)
}

/// The `NODE_EXTRA_CA_CERTS` certificates, read once as Node reads them at startup; an
/// unreadable file adds none.
struct ExtraRoots;

impl Block for ExtraRoots {
    type Source = ();
    type Ready = Vec<openssl::x509::X509>;
    type Ctx<'c> = ();
    type Error = Infallible;

    fn materialize((): &(), (): ()) -> Result<Self::Ready, Infallible> {
        Ok(super::discovery::extra_certificates_pem()
            .and_then(|pem| super::trusted_certificates_from_pem(pem.as_bytes()).ok())
            .unwrap_or_default())
    }
}

static EXTRA_ROOTS: SharedLazy<ExtraRoots> = SharedLazy::new(());

use crate::modules::js::{get, node_state};
fn absent(context: &NativeContext<'_>, value: RootId) -> bool {
    context
        .rooted_value(value)
        .is_some_and(|value| value.is_null() || value.is_undefined())
}
pub(crate) fn configure(
    context: &mut NativeContext<'_>,
    outer: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let inner = get(context, outer, "context")?;
    secure_context::configure_secure_context(context, inner, options)
}

/// The length of a session ticket key set (`ticketKeys`).
const TICKET_KEYS_LENGTH: usize = 48;
/// The TLS 1.3 cipher suites' common name prefix (`processCiphers`).
const TLS13_SUITE_PREFIX: &str = "TLS_";

/// `validateKeyOrCertOption(name, value)`.
fn validate_material(
    context: &mut NativeContext<'_>,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    if context.string_text(value)?.is_some()
        || context.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::ArrayBufferView)?
    {
        return Ok(());
    }
    Err(
        super::super::util_shared_vm::argument_type_error_with_expected(
            context,
            value,
            name,
            "of type string or an instance of Buffer, TypedArray, or DataView",
        )?,
    )
}

use crate::modules::util_shared_vm::require_string as validate_string;

fn list(context: &mut NativeContext<'_>, value: RootId) -> Result<Vec<RootId>, RootedError> {
    if context.is_array_rooted(value)? {
        context.array_like_values_rooted(value)
    } else {
        Ok(vec![value])
    }
}

/// One native call on a `SecureContext` method: its action name, the context slot it configures and its arguments.
struct Operation<'a> {
    action: &'a str,
    shared: &'a RefCell<crate::host::SharedNodeState>,
    index: usize,
    value: RootId,
    args: &'a [RootId],
}

pub(crate) fn method(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let action = context.host_function_data()?;
    let action = context.to_string(action)?;
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let index = super::contexts::owner(context, receiver)?;
    let shared = node_state(context);
    let operation = Operation {
        action: action.as_str(),
        shared: &shared,
        index,
        value,
        args,
    };
    method_operation(context, &operation)
}

fn method_operation(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    match op.action {
        "setClientCertEngine" | "setEngineKey" => material::set_client_cert_engine(context, op),
        "setCert" => material::set_certificate_chain(context, op),
        "setKey" => material::set_private_key(context, op),
        "loadPKCS12" => material::load_pkcs12(context, op),
        "getCertificate" => material::get_certificate(context, op),
        _ => protocol_operation(context, op),
    }
}

fn protocol_operation(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    match op.action {
        "setCiphers" | "setCipherSuites" | "setSigalgs" | "setECDHCurve" => {
            protocol::set_cipher_policy(context, op)
        }
        "setMinProto" | "setMaxProto" => protocol::set_protocol_version(context, op),
        "setDHParam" => protocol::set_dh_param(context, op),
        "setSessionIdContext" => protocol::set_session_id_context(context, op),
        "setSessionTimeout" => protocol::set_session_timeout(context, op),
        "setTicketKeys" => protocol::set_ticket_keys(context, op),
        "getTicketKeys" => protocol::get_ticket_keys(context, op),
        _ => trust_operation(context, op),
    }
}

fn trust_operation(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    match op.action {
        "addCACert" => trust::add_ca_certs(context, op),
        "addRootCerts" => trust::add_root_certs(context, op),
        "setAllowPartialTrustChain" => trust::allow_partial_trust_chain(context, op),
        "addCRL" => trust::add_crl(context, op),
        _ => Err(RootedError::host(format!(
            "TLS configuration operation {} is not implemented",
            op.action
        ))),
    }
}

unsafe extern "C" {
    fn X509_STORE_add_crl(
        store: *mut openssl_sys::X509_STORE,
        crl: *mut openssl_sys::X509_CRL,
    ) -> std::ffi::c_int;
    fn SSL_CTX_set_timeout(
        context: *mut openssl_sys::SSL_CTX,
        timeout: std::ffi::c_long,
    ) -> std::ffi::c_long;
}
