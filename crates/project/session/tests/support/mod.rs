//! Synthetic FLP fixture helpers. The fixture contains only documented events.

pub fn flp_fixture(version: &[u8]) -> Vec<u8> {
    let original = include_bytes!("../fixtures/supported.flp");
    let mut bytes = original[..23].to_vec();
    bytes.push(u8::try_from(version.len()).unwrap());
    bytes.extend_from_slice(version);
    bytes.extend_from_slice(&original[33..]);
    let event_bytes = (bytes.len() - 22) as u32;
    bytes[18..22].copy_from_slice(&event_bytes.to_le_bytes());
    bytes
}
