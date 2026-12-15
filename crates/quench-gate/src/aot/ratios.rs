//! The AOT ratio ratchet (`crates/quench-tier-corpus/aot-ratios.txt`): per row, the ceiling of
//! the AOT binary's wall-clock time over its C analogue's. Growth past the ceiling (beyond host
//! noise) fails; an improvement lowers the ceiling. A row with no value is written only by
//! `--record`.

use crate::ledger::{Ledger, LedgerMode, LedgerRow};

/// The growth a ceiling tolerates as host noise (the harness measures 5-15% noise).
const GROWTH_TOLERANCE: f64 = 0.10;
/// Decimal places a ratio is written with.
pub const PRECISION: usize = 2;

/// What settling one ratio against its ceiling did.
pub enum Settled {
    Held,
    Grew { limit: f64 },
    Lowered,
    Recorded,
    Unrecorded,
}

/// One row's ceiling: the AOT ratio the row may not grow past.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ratio(pub f64);

impl LedgerRow for Ratio {
    fn parse_fields(fields: &[&str]) -> Result<Self, String> {
        let [ratio] = fields else {
            return Err("expected one ratio".to_owned());
        };
        ratio
            .parse()
            .map(Self)
            .map_err(|_| format!("`{ratio}` is not a number"))
    }

    fn render_fields(&self) -> String {
        format!("{:.PRECISION$}", self.0)
    }
}

impl Ledger<Ratio> {
    /// Settles `ratio` for `row`: held, lowered to it, recorded when `mode` asks, or grown past.
    pub fn settle(&mut self, row: &str, ratio: f64, mode: LedgerMode) -> Settled {
        match self.rows.get(row).map(|limit| limit.0) {
            Some(limit) if ratio > limit * (1.0 + GROWTH_TOLERANCE) => Settled::Grew { limit },
            Some(limit) if ratio < limit => {
                self.rows.insert(row.to_owned(), Ratio(ratio));
                Settled::Lowered
            }
            Some(_) => Settled::Held,
            None => match mode {
                LedgerMode::Hold => Settled::Unrecorded,
                LedgerMode::Record | LedgerMode::Seed => {
                    self.rows.insert(row.to_owned(), Ratio(ratio));
                    Settled::Recorded
                }
            },
        }
    }
}
