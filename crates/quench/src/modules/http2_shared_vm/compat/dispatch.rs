//! The compatibility members of the current native call, each sent to the handler of its group.

use super::{
    listeners, request, response, response_head, response_headers, socket, Member, Route,
};
use crate::modules::host_members::current;
use crate::modules::js::{Context, Outcome};
use quench_runtime::RootId;

/// Routes the current member to the handler its group names.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match current::<Member>(c)?.route() {
        Route::RequestSlots(member) => request::request_slots(c, this, member),
        Route::RequestMessage(member) => request::request_message(c, this, args, member),
        Route::RequestLifecycle(member) => request::request_lifecycle(c, this, args, member),
        Route::ResponseState(member) => response::response_state(c, this, args, member),
        Route::HeaderAccess(member) => {
            response_headers::response_header_access(c, this, args, member)
        }
        Route::HeaderChanges(member) => {
            response_headers::response_header_changes(c, this, args, member)
        }
        Route::ResponseWrites(member) => response_head::response_writes(c, this, args, member),
        Route::RequestListeners(member) => listeners::request_listeners(c, this, args, member),
        Route::ResponseListeners(member) => listeners::response_listeners(c, this, args, member),
        Route::Socket(member) => socket::socket_traps(c, args, member),
    }
}
