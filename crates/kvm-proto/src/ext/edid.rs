//! EDID blocks as a Type A box serves them to the PCs that don't have the monitor (link-protocol.md §9), without I/O:
//! how many blocks an EDID has, and how one that is longer than the box serves is cut so that it stays consistent.
//!
//! An EDID is a base block and extension blocks of 128 bytes. The first two are at DDC address 0x50; blocks 2 and 3
//! need the E-DDC segment pointer (0x30, VESA E-DDC 1.3), which the box answers. The base block's byte 126 counts the
//! extensions, unless block 1 is a CTA-861 block whose first data block is the HDMI Forum's EDID Extension Override
//! Data Block (HF-EEODB, HDMI 2.1 §10.3.6): then byte 126 says 1 and the EEODB holds the real count, so that sources
//! that only know byte 126 never read past block 1.
//!
//! A source that is told about blocks it can't read gets NACKs or garbage there and may reject the whole EDID. So an
//! EDID longer than [`MAX_BLOCKS`] (or one whose later block didn't read back right) is served cut: its counts lowered
//! to what is served, and the checksums of the blocks that changed fixed ([`fit`]).

/// One EDID block.
pub const BLOCK: usize = 128;
/// The most blocks a box serves: two segments.
pub const MAX_BLOCKS: usize = 4;
/// The most bytes a box serves.
pub const MAX_LEN: usize = BLOCK * MAX_BLOCKS;

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
/// Block 1's tag for a CTA-861 extension.
const CTA_TAG: u8 = 0x02;
/// A CTA data block's tag code for "extended tag", and the HF-EEODB's extended tag.
const EXTENDED: u8 = 7;
const EEODB: u8 = 0x78;

/// A 128-byte block is an EDID block: its bytes sum to 0, and the base block starts with the header, an extension with
/// its tag (never 0: an all-zero block, one that was never read, sums to 0 too).
pub fn block_ok(block: &[u8], base: bool) -> bool {
    block.len() == BLOCK && sum(block) == 0 && if base { block[..8] == HEADER } else { block[0] != 0 }
}

fn sum(block: &[u8]) -> u8 {
    block.iter().fold(0u8, |a, &b| a.wrapping_add(b))
}

/// Sets a block's checksum (its last byte).
fn fix_checksum(block: &mut [u8]) {
    block[BLOCK - 1] = 0;
    block[BLOCK - 1] = 0u8.wrapping_sub(sum(block));
}

/// Where block 1's HF-EEODB count is, if block 1 is a CTA-861 block whose first data block is an HF-EEODB.
fn eeodb_at(block1: &[u8]) -> Option<usize> {
    if block1.len() < BLOCK || block1[0] != CTA_TAG || block1[1] < 3 {
        return None;
    }
    // byte 2: where the detailed timings start, so the data block collection is bytes 4 .. d
    let d = block1[2] as usize;
    if !(4..BLOCK).contains(&d) || d <= 4 {
        return None;
    }
    let header = block1[4];
    let (tag, len) = (header >> 5, (header & 0x1F) as usize);
    (tag == EXTENDED && len >= 2 && 4 + len < d && block1[5] == EEODB).then_some(6)
}

/// The blocks an EDID says it has, base block included, from its base block and (when it has one) block 1: byte 126,
/// or the HF-EEODB's count.
pub fn declared_blocks(base: &[u8], block1: Option<&[u8]>) -> usize {
    let byte126 = base[126] as usize;
    let eeodb = block1.filter(|_| byte126 >= 1).and_then(|b| eeodb_at(b).map(|at| b[at] as usize));
    1 + eeodb.unwrap_or(byte126)
}

/// Makes the first `blocks` blocks of `edid` a consistent EDID on their own: byte 126 and the HF-EEODB count (when
/// block 1 is served and has one) lowered to the extensions that are served, and the checksums of the changed blocks
/// fixed. Returns whether a count was lowered (the EDID is served cut).
pub fn fit(edid: &mut [u8], blocks: usize) -> bool {
    let ext = blocks.saturating_sub(1) as u8;
    let mut cut = false;
    if blocks >= 2
        && let Some(at) = eeodb_at(&edid[BLOCK..2 * BLOCK])
        && edid[BLOCK + at] > ext
    {
        edid[BLOCK + at] = ext;
        fix_checksum(&mut edid[BLOCK..2 * BLOCK]);
        cut = true;
    }
    if edid[126] > ext {
        edid[126] = ext;
        fix_checksum(&mut edid[..BLOCK]);
        cut = true;
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(extensions: u8) -> [u8; BLOCK] {
        let mut b = [0u8; BLOCK];
        b[..8].copy_from_slice(&HEADER);
        b[8] = 0x10;
        b[126] = extensions;
        fix_checksum(&mut b);
        b
    }

    /// A CTA-861 block whose data block collection starts with an HF-EEODB of `count` (or a video block without).
    fn cta(eeodb: Option<u8>) -> [u8; BLOCK] {
        let mut b = [0u8; BLOCK];
        b[0] = CTA_TAG;
        b[1] = 3;
        match eeodb {
            Some(count) => b[4..7].copy_from_slice(&[EXTENDED << 5 | 2, EEODB, count]),
            None => b[4..6].copy_from_slice(&[2 << 5 | 1, 16]),
        }
        b[7..9].copy_from_slice(&[2 << 5 | 1, 97]); // one more data block after it
        b[2] = 9;
        fix_checksum(&mut b);
        b
    }

    fn edid(blocks: &[[u8; BLOCK]]) -> [u8; MAX_LEN] {
        let mut e = [0u8; MAX_LEN];
        for (k, b) in blocks.iter().enumerate() {
            e[k * BLOCK..(k + 1) * BLOCK].copy_from_slice(b);
        }
        e
    }

    #[test]
    fn an_empty_block_is_no_extension() {
        assert!(block_ok(&cta(None), false));
        assert!(!block_ok(&[0u8; BLOCK], false));
        assert!(!block_ok(&cta(None), true), "no header");
    }

    #[test]
    fn byte_126_counts_the_extensions_without_an_eeodb() {
        assert_eq!(declared_blocks(&base(0), None), 1);
        assert_eq!(declared_blocks(&base(1), Some(&cta(None))), 2);
        assert_eq!(declared_blocks(&base(3), Some(&cta(None))), 4);
    }

    #[test]
    fn an_hdmi_2_1_eeodb_overrides_byte_126() {
        assert_eq!(declared_blocks(&base(1), Some(&cta(Some(3)))), 4);
        assert_eq!(declared_blocks(&base(1), Some(&cta(Some(6)))), 7);
        // no extension promised in byte 126: block 1 isn't read, whatever it holds
        assert_eq!(declared_blocks(&base(0), Some(&cta(Some(3)))), 1);
    }

    #[test]
    fn an_edid_that_fits_is_served_as_it_is() {
        let mut e = edid(&[base(1), cta(Some(3)), cta(None), cta(None)]);
        let before = e;
        assert!(!fit(&mut e, 4));
        assert_eq!(e, before);
    }

    #[test]
    fn a_longer_edid_is_cut_with_its_counts_and_checksums_fixed() {
        // seven blocks by its EEODB, four served
        let mut e = edid(&[base(1), cta(Some(6)), cta(None), cta(None)]);
        assert!(fit(&mut e, 4));
        assert_eq!((e[126], e[BLOCK + 6]), (1, 3));
        assert!(block_ok(&e[..BLOCK], true) && block_ok(&e[BLOCK..2 * BLOCK], false));
        assert_eq!(declared_blocks(&e[..BLOCK], Some(&e[BLOCK..2 * BLOCK])), 4);
        // byte 126 alone, a bad block 2: two served
        let mut e = edid(&[base(3), cta(None)]);
        assert!(fit(&mut e, 2));
        assert_eq!(e[126], 1);
        assert!(block_ok(&e[..BLOCK], true));
        // only the base block
        let mut e = edid(&[base(1), cta(Some(3))]);
        assert!(fit(&mut e, 1));
        assert_eq!(e[126], 0);
        assert!(block_ok(&e[..BLOCK], true));
    }
}
