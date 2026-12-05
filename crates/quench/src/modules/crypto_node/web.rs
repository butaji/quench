//! WebCrypto: `Crypto`, `SubtleCrypto` and `CryptoKey`.
//!
//! A CryptoKey's native state is its key material and the algorithm, extractability and
//! usages it was made with; the guest-visible `algorithm` and `usages` objects and the
//! KeyObject `KeyObject.from()` returns are kept in private slots so each read gives the
//! same object.
//!
//! The domain tables are in `web/domain.rs`; each family of operations has a child module,
//! and every child sees the others through the glob imports below.

use super::errors::{self, CryptoError};
use super::keys::{self, Key};
use super::{
    Class, Members, Native, array_buffer, attach, buffer_bytes, call_method, class, define_getters,
    define_methods, dh, hash, is_string, kdf, random, settled, sign, string_array, to_string_tag,
    webcrypto, with_native,
};
use crate::modules::crypto_asymmetric::{Encoding, Format, KeyKind, OwnedKey};
use crate::modules::crypto_asymmetric_generate::Generation;
use crate::modules::crypto_secret_job_shared_vm::BITS_PER_BYTE;
use crate::modules::crypto_secret_material::Material;
use crate::modules::js::{Context, Outcome, arg, get, is_nullish, is_undefined, node_state, put};
use crate::modules::private_slots;
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

#[path = "web/checks.rs"]
mod checks;
#[path = "web/cryptokey.rs"]
mod cryptokey;
#[path = "web/derivation.rs"]
mod derivation;
#[path = "web/dispatch.rs"]
mod dispatch;
#[path = "web/domain.rs"]
mod domain;
#[path = "web/encrypt.rs"]
mod encrypt;
#[path = "web/export.rs"]
mod export;
#[path = "web/generate.rs"]
mod generate;
#[path = "web/import.rs"]
mod import;
#[path = "web/jwk.rs"]
mod jwk;
#[path = "web/normalize_algorithm.rs"]
mod normalize_algorithm;
#[path = "web/objects.rs"]
mod objects;
#[path = "web/sign_verify.rs"]
mod sign_verify;
#[path = "web/webidl.rs"]
mod webidl;
#[path = "web/wrap.rs"]
mod wrap;

use checks::*;
use cryptokey::*;
use derivation::*;
use dispatch::*;
use domain::*;
use encrypt::*;
use export::*;
use generate::*;
use import::*;
use jwk::*;
use normalize_algorithm::*;
use objects::*;
use sign_verify::*;
use webidl::*;
use wrap::*;

pub(crate) use cryptokey::{
    clone_crypto_key, crypto_key_from_record, crypto_key_object, crypto_key_record,
    illegal_constructor, is_crypto_key, key_algorithm, key_extractable, key_inspect, key_type,
    key_usages,
};
pub(crate) use dispatch::{
    subtle_decrypt, subtle_derive_bits, subtle_derive_key, subtle_digest, subtle_encrypt,
    subtle_export_key, subtle_generate_key, subtle_import_key, subtle_sign, subtle_unwrap_key,
    subtle_verify, subtle_wrap_key,
};
pub(crate) use domain::{Algorithm, CryptoKeyState};
pub(crate) use import::key_object_to_crypto_key;
pub(crate) use objects::{build, create_crypto, get_random_values, random_uuid, subtle};
