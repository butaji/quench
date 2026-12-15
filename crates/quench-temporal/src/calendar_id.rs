//! The calendar identifiers Temporal and Intl accept.

crate::option_enum! {
    /// A calendar identifier. Its canonical spelling is the name Temporal and Intl use.
    pub enum CalendarId {
        Buddhist = ["buddhist"],
        Chinese = ["chinese"],
        Coptic = ["coptic"],
        Dangi = ["dangi"],
        EthiopicAmeteAlem = ["ethioaa"],
        Ethiopic = ["ethiopic"],
        Gregory = ["gregory"],
        Hebrew = ["hebrew"],
        Indian = ["indian"],
        IslamicCivil = ["islamic-civil"],
        IslamicTabular = ["islamic-tbla"],
        IslamicUmmAlQura = ["islamic-umalqura"],
        Iso8601 = ["iso8601"],
        Japanese = ["japanese"],
        Persian = ["persian"],
        Roc = ["roc"],
    }
}

impl CalendarId {
    /// Whether this calendar uses ISO/proleptic-Gregorian calendar arithmetic (`iso8601` or `gregory`).
    pub const fn is_gregorian(self) -> bool {
        matches!(self, Self::Iso8601 | Self::Gregory)
    }

    /// Whether this calendar is a Chinese-derived East Asian lunisolar calendar (`chinese` or `dangi`).
    pub const fn is_chinese_lunisolar(self) -> bool {
        matches!(self, Self::Chinese | Self::Dangi)
    }

    /// Whether this calendar has twelve 30-day months followed by an epagomenal 13th month.
    pub const fn has_epagomenal_month(self) -> bool {
        matches!(
            self,
            Self::Coptic | Self::Ethiopic | Self::EthiopicAmeteAlem
        )
    }
}

