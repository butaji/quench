//! The ledgers: checked-in files of recorded values that a step holds its measurements to. A
//! ledger is its leading `#` comment lines (its header, kept on a rewrite) and one row per name.
//! A row type says what its fields after the name are; `LedgerMode` says what the step may write.

use std::collections::{BTreeMap, BTreeSet};

/// What a step may write back to its ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedgerMode {
    /// Judge only: a row with no value stays unrecorded, and nothing new is written.
    Hold,
    /// Also record the rows with no value yet, and lower the rows a run beat.
    Record,
    /// Record into a ledger with no rows yet: a row the run finds over its bound is seeded.
    Seed,
}

impl LedgerMode {
    /// The mode a ledger takes on a run: a writing run on a ledger with no rows is `Seed`.
    pub fn for_ledger(self, empty: bool) -> Self {
        match self {
            Self::Hold => Self::Hold,
            Self::Record | Self::Seed if empty => Self::Seed,
            Self::Record | Self::Seed => Self::Record,
        }
    }
}

/// One row's fields after its name, parsed and rendered by the row's type.
pub trait LedgerRow: Sized {
    fn parse_fields(fields: &[&str]) -> Result<Self, String>;
    fn render_fields(&self) -> String;
}

/// A ledger: its header lines, and its rows by name.
#[derive(Debug)]
pub struct Ledger<Row> {
    pub header: String,
    pub rows: BTreeMap<String, Row>,
}

/// The leading `#` comment lines of a ledger's text, kept verbatim on a rewrite.
pub fn header(text: &str) -> String {
    text.lines()
        .take_while(|line| line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect()
}

/// The names of a list's text, one per line: blank and `#` comment lines are skipped.
pub fn names(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

impl<Row: LedgerRow> Ledger<Row> {
    /// The ledger of `text`: its leading comment lines are the header, and every other `#` or blank
    /// line is skipped.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut rows = BTreeMap::new();
        for line in text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let Some((name, values)) = fields.split_first() else {
                continue;
            };
            let row = Row::parse_fields(values).map_err(|error| format!("`{line}`: {error}"))?;
            rows.insert((*name).to_owned(), row);
        }
        Ok(Self {
            header: header(text),
            rows,
        })
    }

    /// The ledger's text: its header, then one `name fields` line per row.
    pub fn render(&self) -> String {
        self.rows
            .iter()
            .map(|(name, row)| format!("{name} {}\n", row.render_fields()))
            .fold(self.header.clone(), |text, line| text + &line)
    }
}
