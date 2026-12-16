//! A program's residual: its decoded form, or a restored snapshot's encoding.
use crate::bytecode::ResidualProgram;
use quench_stack::lazy::{Block, Lazy, Owned};
use std::convert::Infallible;
use std::rc::Rc;

/// A program's residual: decoded, or a restored snapshot's encoding that its first use
/// decodes. A snapshot holds every builtin a preload loaded, and a process runs few of
/// them, so a restore decodes none: their checksums held when the snapshot was read.
pub(super) struct Residual {
    /// The program's cache site counts, known before it is decoded.
    pub(super) sites: crate::bytecode::CacheSiteCounts,
    decoded: Lazy<DecodedResidual>,
}

/// What decoding a restored program needs (`ResidualProgram::decode_snapshot`).
pub(super) struct EncodedResidual {
    pub(super) bytes: crate::KeptBytes,
    pub(super) text: Option<crate::bytecode::SourceText>,
    pub(super) atoms: Rc<crate::bytecode::AtomSequence>,
}

/// A restored snapshot's program, decoded by its first use.
struct DecodedResidual;

impl Block for DecodedResidual {
    type Source = Owned<EncodedResidual>;
    type Ready = Rc<ResidualProgram>;
    type Ctx<'c> = crate::bytecode::CacheSiteCounts;
    type Error = Infallible;

    fn materialize(
        encoded: &Owned<EncodedResidual>,
        sites: crate::bytecode::CacheSiteCounts,
    ) -> Result<Rc<ResidualProgram>, Infallible> {
        let program = ResidualProgram::decode_snapshot(
            encoded.bytes.clone(),
            encoded.text.clone(),
            &encoded.atoms,
        )
        .expect("a snapshot program whose checksum held decodes");
        // The caches were laid out for the counts the snapshot recorded, which include the
        // room its program kept for chunks; an encoding keeps the sites alone, so the decoded
        // program fits within them (`ChunkAppend::has_room_for` declines chunks past it).
        debug_assert!(
            program.cache_site_counts().fits_within(sites),
            "{:?} within {:?}",
            program.cache_site_counts(),
            sites
        );
        program.prime_loop_decoding();
        Ok(Rc::new(program))
    }
}

impl Residual {
    pub(super) fn decoded(program: Rc<ResidualProgram>) -> Self {
        Self {
            sites: program.cache_site_counts(),
            decoded: Lazy::ready(program),
        }
    }

    pub(super) fn encoded(
        sites: crate::bytecode::CacheSiteCounts,
        encoded: EncodedResidual,
    ) -> Self {
        Self {
            sites,
            decoded: Lazy::new(Owned::new(encoded)),
        }
    }

    /// The decoded program, without decoding a restored one.
    pub(super) fn if_decoded(&self) -> Option<&Rc<ResidualProgram>> {
        self.decoded.peek()
    }
}

impl std::ops::Deref for Residual {
    type Target = Rc<ResidualProgram>;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref(&self) -> &Rc<ResidualProgram> {
        let program = self.decoded.get(self.sites);
        program
    }
}
