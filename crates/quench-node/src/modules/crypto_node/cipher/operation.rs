//! One cipher or decipher operation: its lifecycle, AEAD tag state and the output it streams.
use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::string_decoder_codec::{DecoderState, Layout};
use openssl::cipher_ctx::CipherCtx;
use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;

/// Where an AEAD decipher's expected tag is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TagState {
    Unknown,
    Known,
    PassedToOpenSsl,
}

pub(super) enum Lifecycle {
    Active(CipherCtx),
    Finalized,
}

/// The output decoder `update`/`final` share, made by the first call's encoding.
pub(super) struct OutputDecoder;

impl Block for OutputDecoder {
    type Source = ();
    type Ready = DecoderState;
    type Ctx<'c> = usize;
    type Error = Infallible;

    fn materialize((): &(), index: usize) -> Result<DecoderState, Infallible> {
        let mut layout = [0u8; Layout::SIZE];
        layout[Layout::ENCODING] = index as u8;
        Ok(DecoderState(layout))
    }
}

/// One cipher or decipher operation.
pub(crate) struct CipherState {
    pub(super) lifecycle: Lifecycle,
    pub(super) decrypt: bool,
    pub(super) mode: u64,
    pub(super) aead: bool,
    pub(super) tag_length: Option<usize>,
    pub(super) tag: [u8; MAX_TAG_LENGTH],
    pub(super) tag_state: TagState,
    pub(super) max_message_size: usize,
    pending_auth_failed: bool,
    /// The output decoder `update`/`final` share once given an encoding.
    pub(super) decoder: Lazy<OutputDecoder>,
}

/// What failed in `update` (Node's `kErrorState`/`kErrorMessageSize`).
pub(super) enum UpdateError {
    State,
    MessageSize,
    OpenSsl(openssl::error::ErrorStack),
}

impl CipherState {
    /// An operation whose context is not yet keyed.
    pub(super) fn new(decrypt: bool, mode: u64, aead: bool) -> Self {
        Self {
            lifecycle: Lifecycle::Finalized,
            decrypt,
            mode,
            aead,
            tag_length: None,
            tag: [0; MAX_TAG_LENGTH],
            tag_state: TagState::Unknown,
            max_message_size: i32::MAX as usize,
            pending_auth_failed: false,
            decoder: Lazy::new(()),
        }
    }

    pub(super) fn is_active(&self) -> bool {
        matches!(self.lifecycle, Lifecycle::Active(_))
    }

    pub(super) fn active_mut(&mut self) -> Option<&mut CipherCtx> {
        match &mut self.lifecycle {
            Lifecycle::Active(context) => Some(context),
            Lifecycle::Finalized => None,
        }
    }

    fn take_active(&mut self) -> Option<CipherCtx> {
        match std::mem::replace(&mut self.lifecycle, Lifecycle::Finalized) {
            Lifecycle::Active(context) => Some(context),
            Lifecycle::Finalized => None,
        }
    }

    pub(super) fn pass_tag(&mut self) -> bool {
        if self.tag_state != TagState::Known {
            return true;
        }
        let length = self.tag_length.unwrap_or(MAX_TAG_LENGTH);
        let Lifecycle::Active(context) = &mut self.lifecycle else {
            return false;
        };
        let passed = context.set_tag(&self.tag[..length]).is_ok();
        self.tag_state = TagState::PassedToOpenSsl;
        passed
    }

    pub(super) fn update(&mut self, input: &[u8]) -> Result<Vec<u8>, UpdateError> {
        ensure(self.is_active(), || UpdateError::State)?;
        if self.mode == mode::CCM && input.len() > self.max_message_size {
            return Err(UpdateError::MessageSize);
        }
        if self.decrypt && self.aead {
            self.pass_tag();
        }
        let context = self.active_mut().ok_or(UpdateError::State)?;
        let mut output = Vec::new();
        match context.cipher_update_vec(input, &mut output) {
            Ok(_) => Ok(output),
            Err(_) if self.decrypt && self.mode == mode::CCM => {
                self.pending_auth_failed = true;
                Ok(output)
            }
            Err(stack) => Err(UpdateError::OpenSsl(stack)),
        }
    }

    /// `final()`: the remaining output, or the OpenSSL errors of the failure (possibly none).
    pub(super) fn finish(&mut self) -> Result<Vec<u8>, openssl::error::ErrorStack> {
        if self.decrypt && self.aead {
            self.pass_tag();
        }
        let mut context = self
            .take_active()
            .ok_or_else(openssl::error::ErrorStack::get)?;
        let mut output = Vec::new();
        if self.decrypt && self.mode == mode::CCM {
            return if self.pending_auth_failed {
                Err(openssl::error::ErrorStack::get())
            } else {
                Ok(output)
            };
        }
        context.cipher_final_vec(&mut output)?;
        if !self.decrypt && self.aead {
            let length = *self.tag_length.get_or_insert(MAX_TAG_LENGTH);
            context.tag(&mut self.tag[..length])?;
        }
        Ok(output)
    }
}
