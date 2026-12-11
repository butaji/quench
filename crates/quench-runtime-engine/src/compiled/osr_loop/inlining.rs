//! The phases of `inline_region` after it has chosen its calls: the callee's admission, the
//! region PCs every kept instruction takes, the instructions each takes there, and the
//! guards the frames end with.

#[allow(unused_imports)]
use crate::ext_traits::*;
pub(crate) mod pc_map;
