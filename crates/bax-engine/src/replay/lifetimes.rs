use super::Details;
use quick_protobuf::{BytesReader, Error, Result};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub(crate) struct UnitLifetimes(HashMap<i64, Lifetime>);

#[derive(Debug)]
enum Lifetime {
    Spawned { unit_id: i64, ms: u32 },
    Removed { unit_id: i64, seconds: i64 },
    Ambiguous,
}

impl UnitLifetimes {
    pub(crate) fn duration(&self, key: &str, expected_type: i64) -> Option<i64> {
        match self.0.get(&key.parse().ok()?)? {
            Lifetime::Removed { unit_id, seconds } if *unit_id == expected_type => Some(*seconds),
            _ => None,
        }
    }
}

// session.bin 为重复的 protobuf 信封，其他消息（包括位置帧）可以直接跳过。
pub(super) fn decode(bytes: &[u8], details: &Details) -> Result<UnitLifetimes> {
    let mut reader = BytesReader::from_bytes(bytes);
    let mut units = UnitLifetimes::default();
    while !reader.is_eof() {
        match reader.next_tag(bytes)? {
            10 => {
                let (ms, packet) = envelope(reader.read_bytes(bytes)?)?;
                match packet.get(..2) {
                    Some([0xd2, 0]) => {
                        if let Some((id, unit_id)) = created(body(packet)?)?
                            && details.units.contains_key(&id)
                        {
                            units
                                .0
                                .entry(id)
                                .and_modify(|u| *u = Lifetime::Ambiguous)
                                .or_insert(Lifetime::Spawned { unit_id, ms });
                        }
                    }
                    Some([0xd4, 0]) => {
                        let id = field_one(body(packet)?)?;
                        if details.units.contains_key(&id) {
                            let unit = units.0.entry(id).or_insert(Lifetime::Ambiguous);
                            *unit = match *unit {
                                Lifetime::Spawned { unit_id, ms: spawn } if ms >= spawn => {
                                    Lifetime::Removed {
                                        unit_id,
                                        seconds: (i64::from(ms - spawn) + 500) / 1000,
                                    }
                                }
                                _ => Lifetime::Ambiguous,
                            };
                        }
                    }
                    _ => {}
                }
            }
            tag => reader.read_unknown(bytes, tag)?,
        }
    }
    Ok(units)
}

fn envelope(bytes: &[u8]) -> Result<(u32, &[u8])> {
    let mut reader = BytesReader::from_bytes(bytes);
    let mut ms = 0;
    let mut packet = None;
    while !reader.is_eof() {
        match reader.next_tag(bytes)? {
            16 => ms = reader.read_uint32(bytes)?,
            26 => packet = Some(reader.read_bytes(bytes)?),
            tag => reader.read_unknown(bytes, tag)?,
        }
    }
    Ok((ms, packet.ok_or(Error::UnexpectedEndOfBuffer)?))
}

fn body(packet: &[u8]) -> Result<&[u8]> {
    match packet {
        [_, _, lo, hi, rest @ ..] if usize::from(u16::from_le_bytes([*lo, *hi])) == rest.len() => {
            Ok(rest)
        }
        _ => Err(Error::UnexpectedEndOfBuffer),
    }
}

fn created(bytes: &[u8]) -> Result<Option<(i64, i64)>> {
    let mut reader = BytesReader::from_bytes(bytes);
    reader.read_varint64(bytes)?;
    if reader.read_bytes(bytes)? != b"Unit" {
        return Ok(None);
    }
    let id = reader.read_sint64(bytes)?;
    reader.read_sint64(bytes)?; // 初始持有人，转交后可能与结算名单不同。
    Ok(Some((id, field_one(reader.read_bytes(bytes)?)?)))
}

fn field_one(bytes: &[u8]) -> Result<i64> {
    let mut reader = BytesReader::from_bytes(bytes);
    while !reader.is_eof() {
        match reader.next_tag(bytes)? {
            8 => return reader.read_int64(bytes),
            tag => reader.read_unknown(bytes, tag)?,
        }
    }
    Err(Error::UnexpectedEndOfBuffer)
}
