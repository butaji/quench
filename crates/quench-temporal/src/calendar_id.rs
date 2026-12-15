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
