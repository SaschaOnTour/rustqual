//! The wire format of protobuf, as far as reading an index needs it.

/// One field of a protobuf message: its number and what it holds.
pub(super) struct Field<'a>(u64, Value<'a>);

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl<'a> Field<'a> {
    /// Operation: one match, no own calls.
    pub(super) fn message(&self, number: u64) -> Option<&'a [u8]> {
        match self {
            Field(n, Value::Bytes(bytes)) if *n == number => Some(bytes),
            _ => None,
        }
    }

    /// Trivial: conversion.
    pub(super) fn text(&self, number: u64) -> Option<&'a str> {
        self.message(number)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
    }

    /// Operation: one match, no own calls.
    pub(super) fn number(&self, number: u64) -> Option<u64> {
        match self {
            Field(n, Value::Number(value)) if *n == number => Some(*value),
            _ => None,
        }
    }

    /// `None` also if the last number is cut off.
    /// Operation: repeated read, own call in the closure.
    pub(super) fn numbers(&self, number: u64) -> Option<Vec<usize>> {
        let mut rest = self.message(number)?;
        let next = |rest: &mut &[u8]| usize::try_from(varint(rest)?).ok();
        let mut numbers = Vec::new();
        while !rest.is_empty() {
            numbers.push(next(&mut rest)?);
        }
        Some(numbers)
    }
}

/// The fields of a message, `None` if it is none.
/// Operation: repeated read, own call in the closure.
pub(super) fn fields(mut bytes: &[u8]) -> Option<Vec<Field<'_>>> {
    let mut found = Vec::new();
    let mut next = || (!bytes.is_empty()).then(|| field(&mut bytes));
    while let Some(field) = next() {
        found.push(field?);
    }
    Some(found)
}

/// How a value is written, from the last three bits of its key.
mod wire {
    pub(super) const BITS: u32 = 3;
    pub(super) const VARINT: u64 = 0;
    pub(super) const EIGHT_BYTES: u64 = 1;
    pub(super) const WITH_LENGTH: u64 = 2;
    pub(super) const FOUR_BYTES: u64 = 5;
}

/// Operation: one match, own calls in closures.
fn field<'a>(bytes: &mut &'a [u8]) -> Option<Field<'a>> {
    let number = |bytes: &mut &'a [u8]| varint(bytes);
    let key = number(bytes)?;
    let kind = key & ((1 << wire::BITS) - 1);
    let length = match kind {
        wire::VARINT => return Some(Field(key >> wire::BITS, Value::Number(number(bytes)?))),
        wire::EIGHT_BYTES => size_of::<u64>(),
        wire::FOUR_BYTES => size_of::<u32>(),
        wire::WITH_LENGTH => usize::try_from(number(bytes)?).ok()?,
        _ => return None,
    };
    let (value, rest) = bytes.split_at_checked(length)?;
    *bytes = rest;
    Some(Field(key >> wire::BITS, Value::Bytes(value)))
}

/// A number of variable length: seven bits a byte, the lowest first, and the
/// eighth says whether another one follows.
/// Operation: bit arithmetic, no own calls.
fn varint(bytes: &mut &[u8]) -> Option<u64> {
    const PAYLOAD: u32 = 7;
    const MORE: u8 = 1 << PAYLOAD;
    let mut value = 0;
    for shift in (0..u64::BITS).step_by(PAYLOAD as usize) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & !MORE) << shift;
        if byte & MORE == 0 {
            return Some(value);
        }
    }
    None
}
