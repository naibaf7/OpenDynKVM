//! Consistent Overhead Byte Stuffing: the encoded form has no zero byte, so `0x00` can end every frame.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum CobsError {
    /// The output buffer is too small.
    Overflow,
    /// A zero byte, or a code that runs past the end.
    Malformed,
}

/// The largest encoding of `n` bytes (without the delimiter).
pub const fn max_encoded_len(n: usize) -> usize {
    n + n / 254 + 1
}

/// Encodes `src` into `dst` (no delimiter); returns the encoded length.
pub fn encode(src: &[u8], dst: &mut [u8]) -> Result<usize, CobsError> {
    let mut code_at = 0;
    let mut out = 1;
    let mut code: u8 = 1;
    for &b in src {
        if b == 0 {
            *dst.get_mut(code_at).ok_or(CobsError::Overflow)? = code;
            code_at = out;
            out += 1;
            code = 1;
        } else {
            *dst.get_mut(out).ok_or(CobsError::Overflow)? = b;
            out += 1;
            code += 1;
            if code == 0xFF {
                *dst.get_mut(code_at).ok_or(CobsError::Overflow)? = code;
                code_at = out;
                out += 1;
                code = 1;
            }
        }
    }
    *dst.get_mut(code_at).ok_or(CobsError::Overflow)? = code;
    Ok(out)
}

/// Decodes `src` (no delimiter) into `dst`; returns the decoded length.
pub fn decode(src: &[u8], dst: &mut [u8]) -> Result<usize, CobsError> {
    let mut i = 0;
    let mut out = 0;
    while i < src.len() {
        let code = src[i];
        if code == 0 {
            return Err(CobsError::Malformed);
        }
        let end = i + code as usize;
        if end > src.len() {
            return Err(CobsError::Malformed);
        }
        for &b in &src[i + 1..end] {
            if b == 0 {
                return Err(CobsError::Malformed);
            }
            *dst.get_mut(out).ok_or(CobsError::Overflow)? = b;
            out += 1;
        }
        i = end;
        if code != 0xFF && i < src.len() {
            *dst.get_mut(out).ok_or(CobsError::Overflow)? = 0;
            out += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8]) {
        let mut enc = [0u8; 600];
        let n = encode(data, &mut enc).unwrap();
        assert!(n <= max_encoded_len(data.len()));
        assert!(!enc[..n].contains(&0), "zero in {:?}", &enc[..n]);
        let mut dec = [0u8; 600];
        let m = decode(&enc[..n], &mut dec).unwrap();
        assert_eq!(&dec[..m], data);
    }

    #[test]
    fn known_vectors() {
        // From the COBS paper / Wikipedia examples.
        let mut enc = [0u8; 16];
        let n = encode(&[0x00], &mut enc).unwrap();
        assert_eq!(&enc[..n], &[0x01, 0x01]);
        let n = encode(&[0x11, 0x22, 0x00, 0x33], &mut enc).unwrap();
        assert_eq!(&enc[..n], &[0x03, 0x11, 0x22, 0x02, 0x33]);
        let n = encode(&[0x11, 0x00, 0x00, 0x00], &mut enc).unwrap();
        assert_eq!(&enc[..n], &[0x02, 0x11, 0x01, 0x01, 0x01]);
    }

    #[test]
    fn roundtrips() {
        roundtrip(&[]);
        roundtrip(&[0]);
        roundtrip(&[0, 0, 0]);
        roundtrip(&[1, 2, 3]);
        let long: std::vec::Vec<u8> = (0..300u32).map(|i| (i % 255 + 1) as u8).collect();
        roundtrip(&long);
        let mixed: std::vec::Vec<u8> = (0..300u32).map(|i| (i * 7 % 13) as u8).collect();
        roundtrip(&mixed);
    }

    #[test]
    fn rejects_garbage() {
        let mut dec = [0u8; 16];
        assert_eq!(decode(&[0x05, 1, 2], &mut dec), Err(CobsError::Malformed));
        assert_eq!(decode(&[0x02, 0x00], &mut dec), Err(CobsError::Malformed));
    }
}
