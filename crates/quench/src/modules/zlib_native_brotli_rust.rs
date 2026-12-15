//! Portable Brotli streaming engine for hosts without the matching C library. The
//! decoder accepts Node's raw dictionaries; this encoder has only the legacy prefix
//! dictionary, whose output Node's compound-dictionary decoder rejects, so encoding with
//! a dictionary reports Node's dictionary load failure instead.
use super::{Failure, FailureCode, Step};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::zlib_constants::Mode;
use brotli::enc::encode::{
    BrotliEncoderOperation, BrotliEncoderParameter, BrotliEncoderStateStruct,
};
use brotli::enc::StandardAlloc;
use brotli::{
    Allocator, BrotliDecompressStream, BrotliResult, BrotliState, HeapAlloc, HuffmanCode,
    SliceWrapperMut,
};

/// Node's `kNoParam` marker for unset entries of the parameter array.
pub(crate) const PARAM_UNSET: u32 = u32::MAX;
/// `BROTLI_OPERATION_FINISH`, the flush Node passes for the final write.
const FINISH: i32 = BrotliEncoderOperation::BROTLI_OPERATION_FINISH as i32;
/// `BROTLI_DECODER_PARAM_LARGE_WINDOW`.
const DECODER_PARAM_LARGE_WINDOW: usize = 1;
/// The Node code for a Brotli decoder error: `ERR_` and the name `BrotliDecoderErrorString`
/// gives, such as `ERR__ERROR_FORMAT_PADDING_2`.
fn decoder_error_code(errno: i32) -> Code {
    use crate::modules::codes;
    match errno {
        -1 => codes::_ERROR_FORMAT_EXUBERANT_NIBBLE,
        -2 => codes::_ERROR_FORMAT_RESERVED,
        -3 => codes::_ERROR_FORMAT_EXUBERANT_META_NIBBLE,
        -4 => codes::_ERROR_FORMAT_SIMPLE_HUFFMAN_ALPHABET,
        -5 => codes::_ERROR_FORMAT_SIMPLE_HUFFMAN_SAME,
        -6 => codes::_ERROR_FORMAT_CL_SPACE,
        -7 => codes::_ERROR_FORMAT_HUFFMAN_SPACE,
        -8 => codes::_ERROR_FORMAT_CONTEXT_MAP_REPEAT,
        -9 => codes::_ERROR_FORMAT_BLOCK_LENGTH_1,
        -10 => codes::_ERROR_FORMAT_BLOCK_LENGTH_2,
        -11 => codes::_ERROR_FORMAT_TRANSFORM,
        -12 => codes::_ERROR_FORMAT_DICTIONARY,
        -13 => codes::_ERROR_FORMAT_WINDOW_BITS,
        -14 => codes::_ERROR_FORMAT_PADDING_1,
        -15 => codes::_ERROR_FORMAT_PADDING_2,
        -16 => codes::_ERROR_FORMAT_DISTANCE,
        -17 => codes::_ERROR_FORMAT_BLOCK_SWITCH,
        -19 => codes::_ERROR_DICTIONARY_NOT_SET,
        -20 => codes::_ERROR_INVALID_ARGUMENTS,
        -21 => codes::_ERROR_ALLOC_CONTEXT_MODES,
        -22 => codes::_ERROR_ALLOC_TREE_GROUPS,
        -25 => codes::_ERROR_ALLOC_CONTEXT_MAP,
        -26 => codes::_ERROR_ALLOC_RING_BUFFER_1,
        -27 => codes::_ERROR_ALLOC_RING_BUFFER_2,
        -30 => codes::_ERROR_ALLOC_BLOCK_TYPE_TREES,
        -31 => codes::_ERROR_UNREACHABLE,
        _ => codes::INVALID,
    }
}
/// Node reports a truncated stream as zlib's `Z_BUF_ERROR`.
const Z_BUF_ERROR: i32 = -5;
/// The encoder parameters, by the index Node's parameter array uses.
const ENCODER_PARAMETERS: [BrotliEncoderParameter; 7] = [
    BrotliEncoderParameter::BROTLI_PARAM_MODE,
    BrotliEncoderParameter::BROTLI_PARAM_QUALITY,
    BrotliEncoderParameter::BROTLI_PARAM_LGWIN,
    BrotliEncoderParameter::BROTLI_PARAM_LGBLOCK,
    BrotliEncoderParameter::BROTLI_PARAM_DISABLE_LITERAL_CONTEXT_MODELING,
    BrotliEncoderParameter::BROTLI_PARAM_SIZE_HINT,
    BrotliEncoderParameter::BROTLI_PARAM_LARGE_WINDOW,
];

type Decoder = BrotliState<HeapAlloc<u8>, HeapAlloc<u32>, HeapAlloc<HuffmanCode>>;

pub(crate) enum Codec {
    Encoder(Box<BrotliEncoderStateStruct<StandardAlloc>>),
    Decoder(Box<Decoder>),
}

fn failure(message: &str, code: Code) -> Failure {
    Failure {
        errno: -1,
        code: FailureCode::Node(code),
        message: message.into(),
    }
}

/// The failure for a parameter the engine rejects.
fn parameter_failed() -> Failure {
    failure(
        "Setting parameter failed",
        crate::modules::codes::BROTLI_PARAM_SET_FAILED,
    )
}

/// The failure a compression call reports when the encoder rejects its input.
fn compression_failed() -> Failure {
    failure(
        "Compression failed",
        crate::modules::codes::BROTLI_COMPRESSION_FAILED,
    )
}

/// The parameters Node set, as (index in Node's array, value); unset entries are skipped.
fn set_parameters(params: &[u32]) -> impl Iterator<Item = (usize, u32)> + '_ {
    params
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, value)| *value != PARAM_UNSET)
}

/// The compressed-stream operation Node asked for, if the flush names one.
fn operation(flush: i32) -> Option<BrotliEncoderOperation> {
    [
        BrotliEncoderOperation::BROTLI_OPERATION_PROCESS,
        BrotliEncoderOperation::BROTLI_OPERATION_FLUSH,
        BrotliEncoderOperation::BROTLI_OPERATION_FINISH,
        BrotliEncoderOperation::BROTLI_OPERATION_EMIT_METADATA,
    ]
    .into_iter()
    .find(|operation| *operation as i32 == flush)
}

/// One compression call over `input` into `output`: the bytes it consumed and produced.
fn compress_step(
    encoder: &mut BrotliEncoderStateStruct<StandardAlloc>,
    flush: i32,
    input: &[u8],
    output: &mut [u8],
) -> Result<Step, Failure> {
    let (mut available_in, mut input_offset) = (input.len(), 0);
    let (mut available_out, mut output_offset) = (output.len(), 0);
    let operation = operation(flush).ok_or_else(compression_failed)?;
    let compressed = encoder.compress_stream(
        operation,
        &mut available_in,
        input,
        &mut input_offset,
        &mut available_out,
        output,
        &mut output_offset,
        &mut None,
        &mut |_, _, _, _| (),
    );
    if !compressed {
        return Err(compression_failed());
    }
    Ok(Step {
        consumed: input_offset,
        produced: output_offset,
    })
}

/// The failure a decompression result reports, if any: a corrupt stream, or input that ends
/// before a finishing flush.
fn decoder_status(result: BrotliResult, decoder: &Decoder, flush: i32) -> Result<(), Failure> {
    match result {
        BrotliResult::ResultFailure => {
            let error = decoder.error_code;
            Err(Failure {
                errno: error as i32,
                code: FailureCode::Node(decoder_error_code(error as i32)),
                message: "Decompression failed".into(),
            })
        }
        BrotliResult::NeedsMoreInput if flush == FINISH => Err(Failure {
            errno: Z_BUF_ERROR,
            code: FailureCode::Library("Z_BUF_ERROR".into()),
            message: "unexpected end of file".into(),
        }),
        _ => Ok(()),
    }
}

/// One decompression call over `input` into `output`: the bytes it consumed and produced.
fn decompress_step(
    decoder: &mut Decoder,
    flush: i32,
    input: &[u8],
    output: &mut [u8],
) -> Result<Step, Failure> {
    let (mut available_in, mut input_offset) = (input.len(), 0);
    let (mut available_out, mut output_offset) = (output.len(), 0);
    let mut total_out = 0;
    let result = BrotliDecompressStream(
        &mut available_in,
        &mut input_offset,
        input,
        &mut available_out,
        &mut output_offset,
        output,
        &mut total_out,
        decoder,
    );
    decoder_status(result, decoder, flush)?;
    Ok(Step {
        consumed: input_offset,
        produced: output_offset,
    })
}

impl Codec {
    pub(in crate::modules) fn new(
        mode: Mode,
        params: &[u32],
        dictionary: Option<Vec<u8>>,
    ) -> Result<Self, Failure> {
        let dictionary = dictionary.filter(|dictionary| !dictionary.is_empty());
        if matches!(mode, Mode::BrotliCompress) {
            Self::new_encoder(params, dictionary)
        } else {
            Self::new_decoder(params, dictionary)
        }
    }

    fn new_encoder(params: &[u32], dictionary: Option<Vec<u8>>) -> Result<Self, Failure> {
        let mut encoder = Box::new(BrotliEncoderStateStruct::new(StandardAlloc::default()));
        for (index, value) in set_parameters(params) {
            let accepted = ENCODER_PARAMETERS
                .get(index)
                .is_some_and(|parameter| encoder.set_parameter(*parameter, value));
            if !accepted {
                return Err(parameter_failed());
            }
        }
        if dictionary.is_some() {
            return Err(failure(
                "Failed to attach brotli dictionary",
                crate::modules::codes::ZLIB_DICTIONARY_LOAD_FAILED,
            ));
        }
        Ok(Self::Encoder(encoder))
    }

    fn new_decoder(params: &[u32], dictionary: Option<Vec<u8>>) -> Result<Self, Failure> {
        let mut decoder = Box::new(match dictionary {
            Some(dictionary) => {
                let mut prefix = HeapAlloc::<u8>::default().alloc_cell(dictionary.len());
                prefix.slice_mut().copy_from_slice(&dictionary);
                Decoder::new_with_custom_dictionary(
                    HeapAlloc::default(),
                    HeapAlloc::default(),
                    HeapAlloc::default(),
                    prefix,
                )
            }
            None => Decoder::new(
                HeapAlloc::default(),
                HeapAlloc::default(),
                HeapAlloc::default(),
            ),
        });
        for (index, value) in set_parameters(params) {
            // Ring-buffer reallocation is a memory policy with no observable output.
            if index == DECODER_PARAM_LARGE_WINDOW {
                decoder.large_window = value != 0;
            } else if index > DECODER_PARAM_LARGE_WINDOW {
                return Err(parameter_failed());
            }
        }
        Ok(Self::Decoder(decoder))
    }

    pub(crate) fn write(
        &mut self,
        flush: i32,
        input: &[u8],
        output: &mut [u8],
    ) -> Result<Step, Failure> {
        match self {
            Self::Encoder(encoder) => compress_step(encoder, flush, input, output),
            Self::Decoder(decoder) => decompress_step(decoder, flush, input, output),
        }
    }
}
