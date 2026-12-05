//! `dns` and `dns/promises` (lib/dns.js, lib/internal/dns/*) over `cares_wrap`: address
//! lookups through `getaddrinfo`/`getnameinfo` request wraps, record queries through a
//! Resolver's `ChannelWrap`. The callback and promise surfaces share one Resolver base and
//! one default channel; only how a completion is delivered differs.

#[path = "dns_module_shared_vm/delivery.rs"]
mod delivery;
#[path = "dns_module_shared_vm/errors.rs"]
mod errors;
#[path = "dns_module_shared_vm/intrinsics.rs"]
mod intrinsics;
#[path = "dns_module_shared_vm/lookup.rs"]
mod lookup;
#[path = "dns_module_shared_vm/lookup_service.rs"]
mod lookup_service;
#[path = "dns_module_shared_vm/request.rs"]
mod request;
#[path = "dns_module_shared_vm/resolver.rs"]
mod resolver;
#[path = "dns_module_shared_vm/surface.rs"]
mod surface;
#[path = "dns_module_shared_vm/tables.rs"]
mod tables;

pub(crate) use lookup::{lookup_callback, lookup_promise, on_lookup};
pub(crate) use lookup_service::{
    lookup_service_callback, lookup_service_promise, on_lookup_service,
};
pub(crate) use request::{on_resolve, resolver_query, resolver_resolve};
pub(crate) use resolver::{
    resolver_base, resolver_cancel, resolver_construct, resolver_get_servers,
    resolver_set_local_address, resolver_set_servers,
};
pub(crate) use surface::{
    get_default_result_order, module, set_default_result_order, set_default_servers,
};
