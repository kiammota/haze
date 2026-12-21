//! Parameter messages between the isolated CLAP helper and its host.
//!
//! The UI never waits for the helper to process a parameter change. Request
//! numbers prevent a late reply from replacing a more recent edit.

use std::collections::{BTreeMap, VecDeque};

use host::ParamEvent;

const MAX_EVENTS: usize = 4096;
const REQUEST_BYTES: usize = 20;
const RESULT_BYTES: usize = 22;
const EVENT_BYTES: usize = 13;

#[derive(Default)]
pub(super) struct ParamBridge {
    next_request: u64,
    pending: BTreeMap<u32, u64>,
    events: VecDeque<ParamEvent>,
}

impl ParamBridge {
    pub(super) fn next_request(&mut self) -> u64 {
        self.next_request = self.next_request.wrapping_add(1).max(1);
        self.next_request
    }

    pub(super) fn submitted(&mut self, id: u32, request: u64) {
        self.pending.insert(id, request);
    }

    pub(super) fn complete(&mut self, result: &ParamResult) -> bool {
        if self.pending.get(&result.id) != Some(&result.request) {
            return false;
        }
        self.pending.remove(&result.id);
        true
    }

    pub(super) fn receive(&mut self, event: ParamEvent) -> bool {
        if let ParamEvent::Value(id, _) = event
            && self.pending.contains_key(&id)
        {
            return false;
        }
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
        true
    }

    pub(super) fn take_events(&mut self) -> Vec<ParamEvent> {
        self.events.drain(..).collect()
    }
}

pub(super) struct ParamResult {
    pub(super) request: u64,
    pub(super) id: u32,
    pub(super) accepted: bool,
    pub(super) value: Option<f64>,
}

pub(super) fn encode_request(request: u64, id: u32, value: f64, pending: &[(u32, f64)]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(REQUEST_BYTES + pending.len() * 12);
    bytes.extend_from_slice(&request.to_le_bytes());
    bytes.extend_from_slice(&id.to_le_bytes());
    bytes.extend_from_slice(&value.to_le_bytes());
    for &(id, value) in pending {
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

pub(super) fn decode_request(bytes: &[u8]) -> Result<(u64, u32, f64, &[u8]), String> {
    if bytes.len() < REQUEST_BYTES || !(bytes.len() - REQUEST_BYTES).is_multiple_of(12) {
        return Err("invalid CLAP parameter request".into());
    }
    let request = u64::from_le_bytes(bytes[0..8].try_into().map_err(|_| "invalid request number")?);
    let id = u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| "invalid parameter id")?);
    let value = f64::from_le_bytes(bytes[12..20].try_into().map_err(|_| "invalid parameter value")?);
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err("invalid normalized CLAP parameter".into());
    }
    Ok((request, id, value, &bytes[REQUEST_BYTES..]))
}

pub(super) fn encode_result(result: &ParamResult) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(RESULT_BYTES);
    bytes.extend_from_slice(&result.request.to_le_bytes());
    bytes.extend_from_slice(&result.id.to_le_bytes());
    bytes.push(u8::from(result.accepted));
    bytes.push(u8::from(result.value.is_some()));
    bytes.extend_from_slice(&result.value.unwrap_or_default().to_le_bytes());
    bytes
}

pub(super) fn decode_result(bytes: &[u8]) -> Result<ParamResult, String> {
    if bytes.len() != RESULT_BYTES || bytes[12] > 1 || bytes[13] > 1 {
        return Err("invalid CLAP parameter result".into());
    }
    let request = u64::from_le_bytes(bytes[0..8].try_into().map_err(|_| "invalid request number")?);
    let id = u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| "invalid parameter id")?);
    let value = f64::from_le_bytes(bytes[14..22].try_into().map_err(|_| "invalid parameter value")?);
    if bytes[13] != 0 && (!value.is_finite() || !(0.0..=1.0).contains(&value)) {
        return Err("invalid normalized CLAP parameter".into());
    }
    Ok(ParamResult { request, id, accepted: bytes[12] != 0, value: (bytes[13] != 0).then_some(value) })
}

pub(super) fn encode_events(events: &[ParamEvent]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(events.len() * EVENT_BYTES);
    for &event in events {
        let (kind, id, value) = match event {
            ParamEvent::Begin(id) => (0, id, 0.0),
            ParamEvent::Value(id, value) => (1, id, value),
            ParamEvent::End(id) => (2, id, 0.0),
        };
        bytes.push(kind);
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

pub(super) fn decode_events(bytes: &[u8]) -> Result<Vec<ParamEvent>, String> {
    let (events, remainder) = bytes.as_chunks::<EVENT_BYTES>();
    if !remainder.is_empty() || events.len() > MAX_EVENTS {
        return Err("invalid CLAP parameter events".into());
    }
    events
        .iter()
        .map(|event| {
            let id = u32::from_le_bytes(event[1..5].try_into().map_err(|_| "invalid parameter id")?);
            let value = f64::from_le_bytes(event[5..13].try_into().map_err(|_| "invalid parameter value")?);
            match event[0] {
                0 => Ok(ParamEvent::Begin(id)),
                1 if value.is_finite() && (0.0..=1.0).contains(&value) => Ok(ParamEvent::Value(id, value)),
                2 => Ok(ParamEvent::End(id)),
                _ => Err("invalid CLAP parameter event".into()),
            }
        })
        .collect()
}

pub(super) const EVENT_BATCH_SIZE: usize = MAX_EVENTS;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_gestures_and_rejects_malformed_events() {
        let events = [ParamEvent::Begin(7), ParamEvent::Value(7, 0.25), ParamEvent::End(7)];
        let bytes = encode_events(&events);
        assert_eq!(decode_events(&bytes).unwrap(), events);
        assert!(decode_events(&bytes[..bytes.len() - 1]).is_err());
        assert!(decode_events(&encode_events(&[ParamEvent::Value(7, f64::NAN)])).is_err());
    }

    #[test]
    fn late_reply_cannot_replace_a_newer_edit() {
        let mut bridge = ParamBridge::default();
        let first = bridge.next_request();
        bridge.submitted(9, first);
        let second = bridge.next_request();
        bridge.submitted(9, second);
        let result = ParamResult { request: first, id: 9, accepted: true, value: Some(0.1) };
        assert!(!bridge.complete(&result));
        assert!(!bridge.receive(ParamEvent::Value(9, 0.1)));
        let result = ParamResult { request: second, ..result };
        assert!(bridge.complete(&result));
        assert!(bridge.receive(ParamEvent::Value(9, 0.8)));
        assert_eq!(bridge.take_events(), vec![ParamEvent::Value(9, 0.8)]);
    }

    #[test]
    fn requests_and_results_preserve_values_and_reject_invalid_data() {
        let request = encode_request(42, 3, 0.7, &[(2, 0.3)]);
        let (number, id, value, pending) = decode_request(&request).unwrap();
        assert_eq!((number, id, value, pending.len()), (42, 3, 0.7, 12));
        assert!(decode_request(&encode_request(42, 3, f64::NAN, &[])).is_err());
        let result = ParamResult { request: 42, id: 3, accepted: false, value: Some(0.5) };
        let decoded = decode_result(&encode_result(&result)).unwrap();
        assert_eq!((decoded.request, decoded.id, decoded.accepted, decoded.value), (42, 3, false, Some(0.5)));
    }
}
