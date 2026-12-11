//! Environment teardown of UDP wrappers, endpoints and in-flight requests.

use super::*;

/// Native handle constructors retain their wrapper until native close, matching
/// HandleWrap's persistent handle. Teardown abandons work without guest calls.
pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let state = std::mem::take(&mut shared.borrow_mut().modules.udp);
    let contexts = release_weak_roots(runtime, state.identities, state.send_brands);
    let roots = socket_roots(state.endpoints.into_values(), state.closed.into_values());
    for root in roots {
        runtime.release_root(root);
    }
    for id in contexts {
        crate::modules::async_hooks_shared_vm::clear_context(runtime, &shared, id);
    }
}

/// Releases identity and send-brand weak roots; returns the async contexts they carried.
fn release_weak_roots(
    runtime: &mut Runtime<NodeHost>,
    identities: Vec<(HostWeakRoot, u64)>,
    send_brands: Vec<SendBrand>,
) -> Vec<u64> {
    let mut contexts = Vec::new();
    for (weak, id) in identities {
        runtime.release_host_weak_root(weak);
        contexts.push(id);
    }
    for brand in send_brands {
        runtime.release_host_weak_root(brand.weak);
        if let Some(id) = brand.resource.take() {
            contexts.push(id);
        }
    }
    contexts
}

fn push_pending_roots(roots: &mut Vec<RootId>, pending: Pending<SendToken>) {
    roots.extend([pending.token.request, pending.token.handle]);
}

fn socket_roots(
    endpoints: impl IntoIterator<Item = Socket>,
    closed: impl IntoIterator<Item = Closed>,
) -> Vec<RootId> {
    let mut roots = Vec::new();
    for mut socket in endpoints {
        roots.push(socket.owner);
        roots.extend(socket.reader);
        for pending in socket.io.pending.drain(..) {
            push_pending_roots(&mut roots, pending);
        }
    }
    for closed in closed {
        if let Closed::WaitingNativeClose { handle, pending } = closed {
            roots.extend(handle);
            for pending in pending {
                push_pending_roots(&mut roots, pending);
            }
        }
    }
    roots
}
