//! Coordinated sets (CSIS 1.0): the two earbuds of a pair are two devices with the same set key, and each advertises an
//! identifier made from it.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit};
use cmac::{Cmac, Mac};

/// A set's key (SIRK), least significant byte first.
pub type SetKey = [u8; 16];

fn reversed(mut b: [u8; 16]) -> [u8; 16] {
    b.reverse();
    b
}

fn aes_cmac(key: &[u8; 16], m: &[u8]) -> [u8; 16] {
    let mut mac = <Cmac<Aes128> as Mac>::new(key.into());
    mac.update(m);
    mac.finalize().into_bytes().into()
}

/// `sef(K, SIRK)`, which is its own inverse.
fn crypt(key: &[u8; 16], sirk: &SetKey) -> SetKey {
    let salt = aes_cmac(&[0; 16], b"SIRKenc");
    let t = aes_cmac(&salt, &reversed(*key));
    let k = reversed(aes_cmac(&t, b"csis"));
    core::array::from_fn(|i| k[i] ^ sirk[i])
}

/// The key in the characteristic's `value`, which may be encrypted with the bond's long-term key `ltk` (least
/// significant byte first).
pub fn set_key(value: &[u8], ltk: &[u8; 16]) -> Option<SetKey> {
    let (&kind, key) = value.split_first()?;
    let key: SetKey = key.try_into().ok()?;
    match kind {
        0 => Some(crypt(ltk, &key)),
        1 => Some(key),
        _ => None,
    }
}

/// `sih(k, r)`.
fn hash(key: &SetKey, r: [u8; 3]) -> [u8; 3] {
    // AES takes the most significant byte first.
    let mut block = [0u8; 16];
    block[13..].copy_from_slice(&[r[2], r[1], r[0]]);
    let mut block = block.into();
    Aes128::new(&reversed(*key).into()).encrypt_block(&mut block);
    [block[15], block[14], block[13]]
}

/// An advertised identifier belongs to the set with this key.
pub fn resolves(key: &SetKey, id: &[u8; 6]) -> bool {
    let [h0, h1, h2, r0, r1, r2] = *id;
    r2 >> 6 == 1 && hash(key, [r0, r1, r2]) == [h0, h1, h2]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the specification writes them: most significant byte first.
    fn le(s: &str) -> [u8; 16] {
        reversed(core::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()))
    }

    const SIRK: &str = "457d7d0921a1fd22cecd8c86dd72cccd";

    /// CSIS 1.0, appendix A.1.
    #[test]
    fn identifier() {
        assert_eq!(hash(&le(SIRK), [0x63, 0xf5, 0x69]), [0xda, 0x48, 0x19]);
        let id = [0xda, 0x48, 0x19, 0x63, 0xf5, 0x69];
        assert!(resolves(&le(SIRK), &id));
        assert!(!resolves(&[7; 16], &id));
        assert!(!resolves(&le(SIRK), &[0xda, 0x48, 0x18, 0x63, 0xf5, 0x69]));
    }

    /// CSIS 1.0, appendix A.2.
    #[test]
    fn encrypted_key() {
        let ltk = le("676e1b9bd448696f061ec6223ce5ced9");
        let mut value = [0u8; 17];
        value[1..].copy_from_slice(&le("170a3835e13524a07e2562d5f25fd346"));
        assert_eq!(set_key(&value, &ltk), Some(le(SIRK)));
        value[0] = 1;
        assert_eq!(set_key(&value, &ltk), Some(le("170a3835e13524a07e2562d5f25fd346")));
        value[0] = 2;
        assert_eq!(set_key(&value, &ltk), None);
        assert_eq!(set_key(&value[..16], &ltk), None);
    }
}
