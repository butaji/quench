//! Protocol misses of native, applied, spread and array calls (`protocol_family::NATIVE_CALL`).

use super::super::*;

miss_table! { fn native_call_miss_of {
    /// `native_call_miss`: a `Call` record whose callee is a native.
    NATIVE = 0 => lane_row!(native_call_miss),
    /// `call_array_miss`: a `CallArray` record.
    CALL_ARRAY = 1 => lane_row!(call_array_miss),
    /// `call_spread_miss`: a `CallSpread` record.
    CALL_SPREAD = 2 => lane_row!(call_spread_miss),
    /// `host_leaf_call_miss`: a `Call` record linked to a leaf host function (`link_leaf_host_call`).
    HOST_LEAF = 3 => lane_row!(host_leaf_call_miss),
} }
