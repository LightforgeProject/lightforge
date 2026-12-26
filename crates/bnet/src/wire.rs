//! The few pieces of protocol buffers the login server's messages need.

/// A message being written.
#[derive(Default)]
pub(crate) struct Message(Vec<u8>);

impl Message {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn number(mut self, field: u32, value: u64) -> Self {
        self.tag(field, 0);
        self.varint(value);
        self
    }

    pub fn bytes(mut self, field: u32, value: &[u8]) -> Self {
        self.tag(field, 2);
        self.varint(value.len() as u64);
        self.0.extend_from_slice(value);
        self
    }

    pub fn fixed32(mut self, field: u32, value: u32) -> Self {
        self.tag(field, 5);
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn fixed64(mut self, field: u32, value: u64) -> Self {
        self.tag(field, 1);
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }

    fn tag(&mut self, field: u32, kind: u64) {
        self.varint(u64::from(field) << 3 | kind);
    }

    #[allow(clippy::cast_possible_truncation, reason = "seven bits at a time")]
    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.0.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.0.push(value as u8);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// A received message. Missing and mistyped fields both read as `None`.
pub(crate) struct Fields<'a>(Vec<(u64, Value<'a>)>);

impl<'a> Fields<'a> {
    /// `None` if `data` is not a whole message.
    pub fn parse(mut data: &'a [u8]) -> Option<Self> {
        let mut fields = Vec::new();
        while !data.is_empty() {
            let tag = varint(&mut data)?;
            let value = match tag & 7 {
                0 => Value::Number(varint(&mut data)?),
                1 => Value::Number(u64::from_le_bytes(*data.split_off(..8)?.first_chunk()?)),
                2 => {
                    let length = usize::try_from(varint(&mut data)?).ok()?;
                    Value::Bytes(data.split_off(..length)?)
                }
                5 => Value::Number(u32::from_le_bytes(*data.split_off(..4)?.first_chunk()?).into()),
                _ => return None,
            };
            fields.push((tag >> 3, value));
        }
        Some(Self(fields))
    }

    pub fn number(&self, field: u64) -> Option<u64> {
        self.0.iter().find_map(|&(id, value)| match value {
            Value::Number(number) if id == field => Some(number),
            _ => None,
        })
    }

    pub fn bytes(&self, field: u64) -> Option<&'a [u8]> {
        self.0.iter().find_map(|&(id, value)| match value {
            Value::Bytes(bytes) if id == field => Some(bytes),
            _ => None,
        })
    }

    pub fn text(&self, field: u64) -> Option<&'a str> {
        std::str::from_utf8(self.bytes(field)?).ok()
    }
}

fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = *data.split_off_first()?;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn numbers_and_bytes_read_back(number: u64, small: u32, bytes: Vec<u8>) {
            let message =
                Message::new().number(1, number).bytes(2, &bytes).fixed32(3, small).fixed64(300, number).finish();
            let fields = Fields::parse(&message).unwrap();
            prop_assert_eq!(fields.number(1), Some(number));
            prop_assert_eq!(fields.bytes(2), Some(bytes.as_slice()));
            prop_assert_eq!(fields.number(3), Some(small.into()));
            prop_assert_eq!(fields.number(300), Some(number));
            prop_assert_eq!(fields.number(2), None);
        }

        #[test]
        fn anything_the_server_sends_is_read_without_a_panic(data: Vec<u8>) {
            let _ = Fields::parse(&data);
        }
    }
}
