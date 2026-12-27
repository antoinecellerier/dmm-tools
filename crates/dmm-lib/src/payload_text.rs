//! Text payloads in recordings: how a family whose replies are text has its
//! samples written, in replay files, capture reports and golden fixtures.
//!
//! A text family (one whose protocol says so through
//! [`Protocol::text_payloads`](crate::protocol::Protocol::text_payloads)) is
//! written as what the meter sent, not as hex bytes, so a file can be read
//! and reviewed without a decoder. A reply goes to text only when it is
//! valid UTF-8 and clean of the characters a file's own shape needs, so
//! what is written always reads back byte for byte:
//!
//! - A replay sample is one line, `<ms> | ` and the reply after it
//!   (`replay_text`). Line breaks, carriage returns and backslashes are
//!   escaped; a reply that begins with a space or a tab, or ends in
//!   whitespace but its own line break, would lose the padding to the
//!   reader's trimming, so it is one sample in hex.
//! - A capture report or golden fixture holds the reply as `raw_text`, a
//!   YAML literal block ([`block_text`], written by [`yaml_block`]). The
//!   block keeps line breaks as they are, but a reply with a carriage
//!   return (or the BOM, NEL, LS or PS, which many tools misread as line
//!   breaks) would need the quoted form the strict reader refuses; one
//!   whose first content, after any empty first lines, begins with a space
//!   or a tab would need an explicit-indent indicator; and one ending in an
//!   empty line would need keep chomping. Those go to hex, as does an
//!   empty reply.
//!
//! So a file of a text family may hold hex lines beside text ones; a reader
//! takes either form for any family, and a file always reads as it was
//! written, whatever later changes.

/// The reply as the text after `| ` on a replay line, `None` when it is not
/// replay text (see the module notes) and belongs in hex.
pub(crate) fn replay_text(payload: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(payload).ok()?;
    // A reply the reader's line trim would shorten goes to hex: one that
    // ends in whitespace but its own line break. One that begins with a
    // space or a tab goes too, for one padding rule on both sides.
    if payload.is_empty()
        || matches!(text.chars().next(), Some(' ' | '\t'))
        || text
            .chars()
            .next_back()
            .is_some_and(|c| c.is_whitespace() && !matches!(c, '\n' | '\r'))
    {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            c if is_control(c) => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

/// The reply from the text after `| ` on a replay line, `None` for an
/// escape that is not one of the three, a lone `\` at the end, or a control
/// character a writer would have escaped or sent to hex.
pub(crate) fn replay_bytes(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push(b'\n'),
                'r' => out.push(b'\r'),
                '\\' => out.push(b'\\'),
                _ => return None,
            },
            // A line break or carriage return the writer escaped, not one
            // written raw across the line.
            '\n' | '\r' => return None,
            c if is_control(c) => return None,
            c => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    Some(out)
}

/// The reply as the text a `raw_text` YAML literal block holds, `None` when
/// it is not block text (see the module notes) and belongs in hex.
pub fn block_text(payload: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(payload).ok()?;
    // One trailing line break is the block's own; the rest is content, so a
    // reply ending in an empty line would need keep chomping (`|+`).
    let body = text.strip_suffix('\n').unwrap_or(text);
    // A reply whose first content, after any empty first lines, begins with
    // a space or a tab would need an explicit-indent indicator (`|2`): the
    // block's own indentation is read from the first content line, and the
    // padding in front of it would be taken for part of it.
    if body.is_empty()
        || body.ends_with('\n')
        || matches!(
            text.trim_start_matches('\n').chars().next(),
            Some(' ' | '\t')
        )
        || !text.chars().all(|c| match c {
            '\n' | '\t' => true,
            // What the report writer quotes rather than hold in a block
            // goes to hex, since the reader refuses a quoted raw_text: the
            // controls, a carriage return (YAML folds it into a line
            // break), the BOM, NEL and the LS/PS separators many tools
            // misread as line breaks, and the non-characters.
            c => {
                !matches!(c, '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{FEFF}')
                    && matches!(
                        c as u32,
                        0x20..=0x7E | 0xA0..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
                    )
            }
        })
    {
        return None;
    }
    Some(text)
}

/// The literal block a report or fixture holds `text` (already
/// [`block_text`]) in, as a `raw_text: ` value expects it: the indicator —
/// `|` with the reply's own last line break, `|-` without one — then the
/// reply's lines indented two spaces, an empty line for an empty one. Ends
/// with a line break; nothing follows it.
pub fn yaml_block(text: &str) -> String {
    let mut out = String::from(if text.ends_with('\n') { "|\n" } else { "|-\n" });
    let body = text.strip_suffix('\n').unwrap_or(text);
    for line in body.split('\n') {
        if line.is_empty() {
            out.push('\n');
        } else {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// A character that has no business in a text sample: a control character
/// other than line break, carriage return and tab.
fn is_control(c: char) -> bool {
    matches!(c, '\0'..='\x1F' | '\u{7F}' | '\u{80}'..='\u{9F}') && !matches!(c, '\n' | '\r' | '\t')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The replay form round-trips every escape, keeps inner quotes and tabs
    /// raw, and sends what its line could not hold to hex.
    #[test]
    fn the_replay_form_round_trips_and_falls_back_to_hex() {
        let payload = b"\"POW AUTO,AUTO\" line\r\nnext\\ end\n";
        let text = replay_text(payload).unwrap();
        assert_eq!(text, "\"POW AUTO,AUTO\" line\\r\\nnext\\\\ end\\n");
        assert_eq!(replay_bytes(&text).unwrap(), payload);
        // Inner quotes and tabs stay as they are.
        assert_eq!(
            replay_text(b"a\t\"b\"\n").unwrap().as_bytes(),
            b"a\t\"b\"\\n"
        );
        assert_eq!(replay_bytes("a\t\"b\"\\n").unwrap(), b"a\t\"b\"\n");
        // Not UTF-8, another control byte, empty, or padding the line loses:
        assert!(replay_text(&[0xFF]).is_none());
        assert!(replay_text(b"ok\x00\n").is_none());
        assert!(replay_text(b"").is_none());
        assert!(replay_text(b" leading\n").is_none());
        assert!(
            replay_text(b"trailing\t\n").is_some(),
            "padding before the escaped break stays"
        );
        assert!(replay_text(b"trailing \n").is_some());
        // The reader's trim takes every whitespace, not only space and tab:
        assert!(replay_text("a\u{a0}".as_bytes()).is_none());
        assert!(
            replay_text("a\u{a0}\n".as_bytes()).is_some(),
            "the break is escaped"
        );
    }

    /// Only the three escapes are read; a raw control character or line
    /// break is refused.
    #[test]
    fn the_replay_form_refuses_what_it_never_wrote() {
        for bad in ["\\x41", "\\t", "\\0", "a\\", "a\nb", "a\rb"] {
            assert!(replay_bytes(bad).is_none(), "{bad:?}");
        }
        assert_eq!(replay_bytes("plain").unwrap(), b"plain");
    }

    /// The block form takes what the block holds as written: line breaks,
    /// tabs, empty lines, spaces before the last one. A carriage return, a
    /// control character, padding the form would need an indicator for, a
    /// reply ending in an empty line, and emptiness go to hex.
    #[test]
    fn the_block_form_takes_the_reply_as_the_meter_sent_it() {
        assert_eq!(block_text(b"\"VOLT\";F;1\n"), Some("\"VOLT\";F;1\n"));
        assert_eq!(block_text("Ω 1.5\n".as_bytes()), Some("Ω 1.5\n"));
        assert_eq!(block_text(b"a\n\nb\n"), Some("a\n\nb\n"));
        assert_eq!(block_text(b"a\n \tb \n"), Some("a\n \tb \n"));
        assert_eq!(
            block_text(b"\nfirst line empty\n"),
            Some("\nfirst line empty\n")
        );
        assert!(
            block_text(b"abc\r\ndef\n".as_slice()).is_none(),
            "carriage return"
        );
        assert!(block_text(b"ok\x00\n").is_none());
        assert!(block_text(b" leading\n").is_none(), "explicit indent");
        assert!(block_text(b"\tleading\n").is_none());
        // Empty first lines in front change nothing: the padding still
        // needs an indicator.
        assert!(block_text(b"\n leading\n").is_none());
        assert!(block_text(b"\n\tleading\n").is_none());
        // What the report writer quotes rather than hold in a block: NEL,
        // the line and paragraph separators, the BOM, the non-characters.
        for ch in [
            "\u{85}", "\u{2028}", "\u{2029}", "\u{FEFF}", "\u{FFFE}", "\u{FFFF}",
        ] {
            assert!(
                block_text(format!("a{ch}b\n").as_bytes()).is_none(),
                "U+{:04X}",
                ch.chars().next().unwrap() as u32
            );
        }
        assert!(block_text(b"a\n\n").is_none(), "keep chomping");
        assert!(block_text(b"\n").is_none());
        assert!(block_text(b"").is_none());
        assert!(block_text(&[0xFF]).is_none(), "not UTF-8");
    }

    /// The block a fixture holds `raw_text` in is the one the report writer
    /// (serde-saphyr's literal blocks) writes for the same reply.
    #[test]
    fn yaml_block_matches_what_the_report_writer_writes() {
        #[derive(serde::Serialize)]
        struct Out<'a> {
            mode: &'a str,
            #[serde(serialize_with = "ser")]
            raw_text: &'a str,
        }
        fn ser<S: serde::Serializer>(t: &str, s: S) -> Result<S::Ok, S::Error> {
            s.serialize_some(&serde_saphyr::LitStr(t))
        }
        #[derive(serde::Deserialize)]
        struct In {
            raw_text: String,
        }
        for payload in [
            &b"\"VOLT:AC +6.000000E+00\";F;1\n"[..],
            b"no trailing line break",
            b"a\n\nb\n",
            b"\nempty first line\n",
            b"trailing spaces \n",
            b"a\n interior line padded\n",
            b"\n\nempty first lines\n",
        ] {
            let text = block_text(payload).unwrap();
            let written = serde_saphyr::to_string(&Out {
                mode: "AC V",
                raw_text: text,
            })
            .unwrap();
            assert!(
                written.ends_with(&format!("raw_text: {}", yaml_block(text))),
                "{payload:?}: {written}"
            );
            let back: In = serde_saphyr::from_str(&written).unwrap();
            assert_eq!(back.raw_text, text);
        }
    }
}
