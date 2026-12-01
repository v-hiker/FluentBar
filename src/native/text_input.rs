use std::cell::Cell;

/// WM_CHAR delivers one UTF-16 code unit at a time to a Unicode window.
#[derive(Default)]
pub(crate) struct Utf16Input {
    high_surrogate: Cell<Option<u16>>,
}

impl Utf16Input {
    pub(crate) fn push(&self, unit: u16) -> Option<char> {
        let high = self.high_surrogate.take();
        match unit {
            0xD800..=0xDBFF => {
                self.high_surrogate.set(Some(unit));
                None
            }
            0xDC00..=0xDFFF => char::decode_utf16([high?, unit]).next()?.ok(),
            _ => char::from_u32(u32::from(unit)),
        }
    }

    pub(crate) fn reset(&self) {
        self.high_surrogate.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_char_messages_and_discards_incomplete_pairs() {
        let input = Utf16Input::default();
        let text = "文件𠮷📁";
        let decoded: String = text.encode_utf16().filter_map(|unit| input.push(unit)).collect();
        assert_eq!(decoded, text);
        assert_eq!(input.push(0xD800), None);
        assert_eq!(input.push(u16::from(b'a')), Some('a'));
        assert_eq!(input.push(0xD801), None);
        input.reset();
        assert_eq!(input.push(0xDC00), None);
    }
}
