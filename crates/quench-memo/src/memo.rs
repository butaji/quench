//! `Memo<B>`: a persisted block. It is a `Block` whose materialization is `B`'s, with the store in
//! front: a hit decodes the stored value, a miss runs `B::materialize` and records what it built.
//! Callers write `Lazy<Memo<B>>` where they wrote `Lazy<B>`; nothing else changes.
//!
//! ```text
//! type Tokens = Lazy<Memo<Parse>>;                  // was: Lazy<Parse>
//! let ready = tokens.demand((&store, parse_ctx))?;  // store: &RefCell<Store>
//! ```

use std::cell::RefCell;
use std::marker::PhantomData;

use quench_stack::lazy::{Block, Snapshot};

use crate::key::MemoKey;
use crate::persist::{Decoder, Encoder, Persist};
use crate::store::Store;

/// A block `B` kept in the cross-run store. Zero-sized: the memo adds no field to the block.
pub struct Memo<B>(PhantomData<B>);

impl<B: Persist> Block for Memo<B>
where
    B::Source: Snapshot,
{
    type Source = B::Source;
    type Ready = B::Ready;
    type Error = B::Error;
    type Ctx<'c>
        = (&'c RefCell<Store>, B::Ctx<'c>)
    where
        Self: 'c;

    fn materialize(
        source: &Self::Source,
        (store, mut ctx): Self::Ctx<'_>,
    ) -> Result<B::Ready, B::Error> {
        let key = B::key(source, &ctx);
        if let Some(ready) = hit::<B>(store, key, &mut ctx) {
            return Ok(ready);
        }
        let ready = B::materialize(source, ctx)?;
        let (bytes, children) = encode::<B>(&ready);
        let assumptions = B::assumptions(&ready);
        store
            .borrow_mut()
            .record(key, B::KIND, &bytes, &children, &assumptions);
        Ok(ready)
    }
}

/// The stored value for `key`, decoded; `None` on a miss, or when the entry does not decode to
/// exactly its payload (then the block is built as on a miss).
fn hit<B: Persist>(store: &RefCell<Store>, key: MemoKey, ctx: &mut B::Ctx<'_>) -> Option<B::Ready> {
    let store = store.borrow();
    let id = store.get(&key, B::KIND)?;
    let (bytes, children) = store.entry(id);
    let mut input = Decoder { bytes, children };
    let ready = B::decode(&mut input, ctx).ok()?;
    input.bytes.is_empty().then_some(ready)
}

fn encode<B: Persist>(ready: &B::Ready) -> (Vec<u8>, Vec<MemoKey>) {
    let (mut bytes, mut children) = (Vec::new(), Vec::new());
    B::encode(
        ready,
        &mut Encoder {
            bytes: &mut bytes,
            children: &mut children,
        },
    );
    (bytes, children)
}
