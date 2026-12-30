//! The Hands-Free Profile (1.6) as its audio gateway, the side a phone has: what a headset asks before its microphone
//! can be used, in AT commands over RFCOMM. The ESP32-S31 port only.
//!
//! The KVM is a phone that never rings: no calls, no signal to speak of, only a microphone and speech both ways.
//! Wideband speech (mSBC) only: every headset of the last years has it, and the older narrowband would need a second
//! path at 8 kHz.

use heapless::Vec;

/// What to send back.
pub type Text = Vec<u8, 512>;

/// The gateway's features: codec negotiation.
const FEATURES: &[u8] = b"512";
/// The headset's features: codec negotiation.
const HF_CODECS: u32 = 1 << 7;
/// mSBC's number.
const MSBC: &[u8] = b"2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The headset is through with its questions; whether it has wideband speech.
    Ready(bool),
    /// It is ready for the voice link.
    Voice,
}

#[derive(Debug, Default)]
pub struct Gateway {
    line: Vec<u8, 96>,
    /// The rest of a line that is too long is dropped with it.
    skip: bool,
    negotiates: bool,
    msbc: bool,
    ready: bool,
}

impl Gateway {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the microphone can be used.
    pub fn speaks(&self) -> bool {
        self.ready && self.msbc
    }

    /// Asks the headset for the voice link's codec; [`Event::Voice`] follows.
    pub fn call(&self, out: &mut Text) {
        say(out, &[b"+BCS: ", MSBC]);
    }

    /// Data from the headset.
    pub fn receive(&mut self, data: &[u8], out: &mut Text) -> Option<Event> {
        let mut happened = None;
        for &b in data {
            if b == b'\r' {
                let line = core::mem::take(&mut self.line);
                if !core::mem::take(&mut self.skip) {
                    let e = self.command(&line, out);
                    happened = happened.or(e);
                }
            } else if b >= b' ' && self.line.push(b.to_ascii_uppercase()).is_err() {
                self.skip = true;
            }
        }
        happened
    }

    fn command(&mut self, line: &[u8], out: &mut Text) -> Option<Event> {
        let at = line.strip_prefix(b"AT").unwrap_or(line);
        let (name, value) = match at.iter().position(|&b| b == b'=') {
            Some(i) => (&at[..i], &at[i + 1..]),
            None => (at, &at[at.len()..]),
        };
        let mut event = None;
        let ok = match name {
            b"" if at.is_empty() && line.is_empty() => return None,
            b"+BRSF" => {
                let features = value.iter().fold(0u32, |n, b| n.wrapping_mul(10).wrapping_add((b & 0x0F) as u32));
                self.negotiates = features & HF_CODECS != 0;
                say(out, &[b"+BRSF: ", FEATURES]);
                true
            }
            b"+BAC" => {
                self.msbc = self.negotiates && value.split(|&b| b == b',').any(|c| c.trim_ascii() == MSBC);
                true
            }
            b"+CIND" => {
                say(
                    out,
                    &[
                        b"+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3)),(\"callheld\",(0-2)),",
                        b"(\"signal\",(0-5)),(\"roam\",(0,1)),(\"battchg\",(0-5))",
                    ],
                );
                true
            }
            b"+CIND?" => {
                say(out, &[b"+CIND: 1,0,0,0,5,0,5"]);
                true
            }
            // The last question.
            b"+CMER" => {
                if !core::mem::replace(&mut self.ready, true) {
                    event = Some(Event::Ready(self.msbc));
                }
                true
            }
            b"+BCS" => {
                let fits = value == MSBC && self.speaks();
                event = fits.then_some(Event::Voice);
                fits
            }
            b"+COPS?" => {
                say(out, &[b"+COPS: 0,0,\"OpenDynKVM\""]);
                true
            }
            // Its volumes, its echo cancelling, what it wants to be told, lists (all empty).
            b"+VGS" | b"+VGM" | b"+NREC" | b"+BIA" | b"+CLIP" | b"+CCWA" | b"+CMEE" | b"+COPS" | b"+CLCC"
            | b"+CNUM" | b"+CHUP" => true,
            // No calls to make or take, no voice assistant.
            _ => false,
        };
        say(out, &[if ok { b"OK" } else { b"ERROR" }]);
        event
    }
}

fn say(out: &mut Text, parts: &[&[u8]]) {
    let _ = out.extend_from_slice(b"\r\n");
    for p in parts {
        let _ = out.extend_from_slice(p);
    }
    let _ = out.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(g: &mut Gateway, line: &str) -> (std::string::String, Option<Event>) {
        let mut out = Text::new();
        let e = g.receive(line.as_bytes(), &mut out);
        (std::string::String::from_utf8(out.to_vec()).unwrap(), e)
    }

    #[test]
    fn a_headset_gets_ready_and_talks() {
        let mut g = Gateway::new();
        assert_eq!(ask(&mut g, "AT+BRSF=159\r"), ("\r\n+BRSF: 512\r\n\r\nOK\r\n".into(), None));
        assert_eq!(ask(&mut g, "AT+BAC=1,2\r").0, "\r\nOK\r\n");
        let (layout, _) = ask(&mut g, "AT+CIND=?\r");
        let (values, _) = ask(&mut g, "AT+CIND?\r");
        // One value for every indicator.
        assert_eq!(layout.matches("(\"").count(), values.matches(',').count() + 1);
        assert!(!g.speaks());
        // In pieces, and in small letters.
        assert_eq!(ask(&mut g, "at+cmer=3,0"), ("".into(), None));
        assert_eq!(ask(&mut g, ",0,1\r"), ("\r\nOK\r\n".into(), Some(Event::Ready(true))));
        assert!(g.speaks());
        let mut out = Text::new();
        g.call(&mut out);
        assert_eq!(&out[..], b"\r\n+BCS: 2\r\n");
        assert_eq!(ask(&mut g, "AT+BCS=2\r").1, Some(Event::Voice));
        assert_eq!(ask(&mut g, "AT+BCS=1\r"), ("\r\nERROR\r\n".into(), None));
        // Two at once; a call there is nobody to take; an empty line.
        assert_eq!(ask(&mut g, "AT+VGS=9\rAT+VGM=7\r").0, "\r\nOK\r\n\r\nOK\r\n");
        assert_eq!(ask(&mut g, "ATD123;\r").0, "\r\nERROR\r\n");
        assert_eq!(ask(&mut g, "\r").0, "");
    }

    #[test]
    fn one_without_wideband_speech() {
        let mut g = Gateway::new();
        ask(&mut g, "AT+BRSF=31\r");
        ask(&mut g, "AT+CIND=?\r");
        ask(&mut g, "AT+CIND?\r");
        assert_eq!(ask(&mut g, "AT+CMER=3,0,0,1\r").1, Some(Event::Ready(false)));
        assert!(!g.speaks());
        assert_eq!(ask(&mut g, "AT+BCS=2\r").0, "\r\nERROR\r\n");
    }

    #[test]
    fn a_line_without_end() {
        let mut g = Gateway::new();
        assert_eq!(ask(&mut g, &"X".repeat(500)).0, "");
        assert_eq!(ask(&mut g, "\r").0, "");
        assert_eq!(ask(&mut g, "AT+NREC=0\r").0, "\r\nOK\r\n");
    }
}
