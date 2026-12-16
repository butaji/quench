//! The WAT edge shared by the text frontend and spec tools.
pub fn encode(source: &str) -> Result<Vec<u8>, wast::Error> {
    let buffer = wast::parser::ParseBuffer::new(source)?;
    let mut wat: wast::Wat<'_> = wast::parser::parse(&buffer)?;
    wat.encode()
}
