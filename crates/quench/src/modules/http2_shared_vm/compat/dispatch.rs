//! The compatibility members of the current native call, each routed to the group of its domain
//! that answers it.

use super::{Member, listeners, request, response, response_head, response_headers, socket};
use crate::modules::host_members::current;
use crate::modules::js::{Context, Outcome};
use quench_runtime::RootId;

/// Routes the current member to its domain; the socket traps answer what no other domain does.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member = current::<Member>(c)?;
    if let Some(outcome) = request::route(c, this, args, member) {
        return outcome;
    }
    if let Some(outcome) = response::route(c, this, args, member) {
        return outcome;
    }
    if let Some(outcome) = response_headers::route(c, this, args, member) {
        return outcome;
    }
    if let Some(outcome) = response_head::route(c, this, args, member) {
        return outcome;
    }
    if let Some(outcome) = listeners::route(c, this, args, member) {
        return outcome;
    }
    socket::socket_traps(c, args, member)
}
