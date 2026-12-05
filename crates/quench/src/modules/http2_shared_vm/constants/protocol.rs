//! The framing, settings, padding and error-code constants of `http2.constants`, read from the
//! layers that own them.

use super::super::DEFAULT_MAX_HEADER_LIST_SIZE;
use super::super::connection::{Settings, StreamPhase};
use super::super::frame::{self, ErrorCode, SettingId, flags};
use super::super::session::SessionType;
use super::Constant;

pub(super) const TABLE: &[(&str, Constant)] = &[
    ("NGHTTP2_ERR_FRAME_SIZE_ERROR", Constant::Number(-522.0)),
    (
        "NGHTTP2_SESSION_SERVER",
        Constant::Number(SessionType::Server as u8 as f64),
    ),
    (
        "NGHTTP2_SESSION_CLIENT",
        Constant::Number(SessionType::Client as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_IDLE",
        Constant::Number(StreamPhase::Idle as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_OPEN",
        Constant::Number(StreamPhase::Open as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_RESERVED_LOCAL",
        Constant::Number(StreamPhase::ReservedLocal as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_RESERVED_REMOTE",
        Constant::Number(StreamPhase::ReservedRemote as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_HALF_CLOSED_LOCAL",
        Constant::Number(StreamPhase::HalfClosedLocal as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_HALF_CLOSED_REMOTE",
        Constant::Number(StreamPhase::HalfClosedRemote as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_CLOSED",
        Constant::Number(StreamPhase::Closed as u8 as f64),
    ),
    ("NGHTTP2_FLAG_NONE", Constant::Number(0.0)),
    (
        "NGHTTP2_FLAG_END_STREAM",
        Constant::Number(flags::END_STREAM as f64),
    ),
    (
        "NGHTTP2_FLAG_END_HEADERS",
        Constant::Number(flags::END_HEADERS as f64),
    ),
    ("NGHTTP2_FLAG_ACK", Constant::Number(flags::ACK as f64)),
    (
        "NGHTTP2_FLAG_PADDED",
        Constant::Number(flags::PADDED as f64),
    ),
    (
        "NGHTTP2_FLAG_PRIORITY",
        Constant::Number(flags::PRIORITY as f64),
    ),
    (
        "DEFAULT_SETTINGS_HEADER_TABLE_SIZE",
        Constant::Number(Settings::INITIAL.header_table_size as f64),
    ),
    (
        "DEFAULT_SETTINGS_ENABLE_PUSH",
        Constant::Number(Settings::INITIAL.enable_push as u8 as f64),
    ),
    (
        "DEFAULT_SETTINGS_MAX_CONCURRENT_STREAMS",
        Constant::Number(Settings::INITIAL.max_concurrent_streams as f64),
    ),
    (
        "DEFAULT_SETTINGS_INITIAL_WINDOW_SIZE",
        Constant::Number(Settings::INITIAL.initial_window_size as f64),
    ),
    (
        "DEFAULT_SETTINGS_MAX_FRAME_SIZE",
        Constant::Number(Settings::INITIAL.max_frame_size as f64),
    ),
    (
        "DEFAULT_SETTINGS_MAX_HEADER_LIST_SIZE",
        Constant::Number(DEFAULT_MAX_HEADER_LIST_SIZE as f64),
    ),
    (
        "DEFAULT_SETTINGS_ENABLE_CONNECT_PROTOCOL",
        Constant::Number(Settings::INITIAL.enable_connect_protocol as u8 as f64),
    ),
    (
        "MAX_MAX_FRAME_SIZE",
        Constant::Number(frame::MAX_MAX_FRAME_SIZE as f64),
    ),
    (
        "MIN_MAX_FRAME_SIZE",
        Constant::Number(frame::MIN_MAX_FRAME_SIZE as f64),
    ),
    (
        "MAX_INITIAL_WINDOW_SIZE",
        Constant::Number(frame::MAX_WINDOW as f64),
    ),
    (
        "NGHTTP2_SETTINGS_HEADER_TABLE_SIZE",
        Constant::Number(SettingId::HeaderTableSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_ENABLE_PUSH",
        Constant::Number(SettingId::EnablePush as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_MAX_CONCURRENT_STREAMS",
        Constant::Number(SettingId::MaxConcurrentStreams as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_INITIAL_WINDOW_SIZE",
        Constant::Number(SettingId::InitialWindowSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_MAX_FRAME_SIZE",
        Constant::Number(SettingId::MaxFrameSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_MAX_HEADER_LIST_SIZE",
        Constant::Number(SettingId::MaxHeaderListSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_ENABLE_CONNECT_PROTOCOL",
        Constant::Number(SettingId::EnableConnectProtocol as u16 as f64),
    ),
    ("PADDING_STRATEGY_NONE", Constant::Number(0.0)),
    ("PADDING_STRATEGY_ALIGNED", Constant::Number(1.0)),
    ("PADDING_STRATEGY_MAX", Constant::Number(2.0)),
    ("PADDING_STRATEGY_CALLBACK", Constant::Number(1.0)),
    (
        "NGHTTP2_NO_ERROR",
        Constant::Number(ErrorCode::NoError as u32 as f64),
    ),
    (
        "NGHTTP2_PROTOCOL_ERROR",
        Constant::Number(ErrorCode::ProtocolError as u32 as f64),
    ),
    (
        "NGHTTP2_INTERNAL_ERROR",
        Constant::Number(ErrorCode::InternalError as u32 as f64),
    ),
    (
        "NGHTTP2_FLOW_CONTROL_ERROR",
        Constant::Number(ErrorCode::FlowControlError as u32 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_TIMEOUT",
        Constant::Number(ErrorCode::SettingsTimeout as u32 as f64),
    ),
    (
        "NGHTTP2_STREAM_CLOSED",
        Constant::Number(ErrorCode::StreamClosed as u32 as f64),
    ),
    (
        "NGHTTP2_FRAME_SIZE_ERROR",
        Constant::Number(ErrorCode::FrameSizeError as u32 as f64),
    ),
    (
        "NGHTTP2_REFUSED_STREAM",
        Constant::Number(ErrorCode::RefusedStream as u32 as f64),
    ),
    (
        "NGHTTP2_CANCEL",
        Constant::Number(ErrorCode::Cancel as u32 as f64),
    ),
    (
        "NGHTTP2_COMPRESSION_ERROR",
        Constant::Number(ErrorCode::CompressionError as u32 as f64),
    ),
    (
        "NGHTTP2_CONNECT_ERROR",
        Constant::Number(ErrorCode::ConnectError as u32 as f64),
    ),
    (
        "NGHTTP2_ENHANCE_YOUR_CALM",
        Constant::Number(ErrorCode::EnhanceYourCalm as u32 as f64),
    ),
    (
        "NGHTTP2_INADEQUATE_SECURITY",
        Constant::Number(ErrorCode::InadequateSecurity as u32 as f64),
    ),
    (
        "NGHTTP2_HTTP_1_1_REQUIRED",
        Constant::Number(ErrorCode::Http11Required as u32 as f64),
    ),
    ("NGHTTP2_DEFAULT_WEIGHT", Constant::Number(16.0)),
];
