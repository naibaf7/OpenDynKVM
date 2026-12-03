//! The master's side of discovery (link-protocol.md §5): which `DISCOVER` prefix to send next, and the address pool.

use heapless::Vec;

use super::{UID_LEN, Uid, addr};

const MAX_DEPTH: usize = UID_LEN * 8 + 1;

/// A depth-first prefix search over the UIDs of the devices without an address.
pub struct Search {
    stack: Vec<(u8, Uid), MAX_DEPTH>,
}

impl Search {
    /// A search from the empty prefix.
    pub fn new() -> Self {
        let mut stack = Vec::new();
        let _ = stack.push((0, [0; UID_LEN]));
        Self { stack }
    }

    pub fn is_done(&self) -> bool {
        self.stack.is_empty()
    }

    /// The next prefix to send `DISCOVER` for.
    pub fn next_prefix(&mut self) -> Option<(u8, Uid)> {
        self.stack.pop()
    }

    /// What came back for `(prefix_len, prefix)`: `collided` when there was line activity without a clean frame. The
    /// clean `HELLO`s are assigned by the caller; a collision searches both halves one bit deeper.
    pub fn result(&mut self, prefix_len: u8, prefix: &Uid, collided: bool) {
        if !collided || prefix_len as usize >= UID_LEN * 8 {
            return;
        }
        let bit = prefix_len as usize;
        let mut one = *prefix;
        one[bit / 8] |= 0x80 >> (bit % 8);
        let mut zero = *prefix;
        zero[bit / 8] &= !(0x80 >> (bit % 8));
        // pushed so that the 0 half comes next
        let _ = self.stack.push((prefix_len + 1, one));
        let _ = self.stack.push((prefix_len + 1, zero));
    }
}

impl Default for Search {
    fn default() -> Self {
        Self::new()
    }
}

/// The device addresses `0x01`-`0x7D`, which are free.
pub struct AddressPool {
    used: u128,
}

impl AddressPool {
    pub const fn new() -> Self {
        Self { used: 0 }
    }

    /// The lowest free address.
    pub fn take(&mut self) -> Option<u8> {
        let a = (addr::FIRST..=addr::LAST).find(|&a| self.used & 1 << a == 0)?;
        self.used |= 1 << a;
        Some(a)
    }

    pub fn free(&mut self, a: u8) {
        if addr::is_device(a) {
            self.used &= !(1 << a);
        }
    }

    pub fn in_use(&self) -> usize {
        self.used.count_ones() as usize
    }
}

impl Default for AddressPool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::super::device::Device;
    use super::super::device::tests::{Box3, id};
    use super::super::frame::{Frame, MAX_WIRE, Receiver, RxEvent, ctl};
    use super::super::msg::{AckStatus, Msg};
    use super::super::{MAX_PAYLOAD, SLOT_US};
    use super::*;

    /// The master's frame for `m`, decoded the way a device's receiver sees it.
    fn deliver(dev: &mut Device<8>, app: &mut Box3, dst: u8, m: &Msg<'_>) -> Option<(u32, std::vec::Vec<u8>)> {
        let mut p = [0u8; MAX_PAYLOAD];
        let n = m.encode(&mut p).unwrap();
        let f = Frame { dst, src: addr::MASTER, ctl: ctl::request(0), ty: m.ty(), payload: &p[..n] };
        let mut wire = [0u8; MAX_WIRE];
        let len = f.encode(&mut wire).unwrap();
        let mut rx = Receiver::new();
        for &b in &wire[..len - 1] {
            rx.push(b);
        }
        assert_eq!(rx.push(0), RxEvent::Frame);
        let (r, _) = dev.handle(&rx.frame().unwrap(), 0, app);
        r.map(|r| (r.delay_us, r.wire.to_vec()))
    }

    /// Runs a whole discovery over `n` devices on a simulated bus where two replies in one slot garble each other.
    fn discover_all(n: u8, seed: u32) -> (usize, std::vec::Vec<Option<u8>>) {
        let mut devs: std::vec::Vec<(Device<8>, Box3)> = (0..n)
            .map(|k| {
                let mut ident = id(0);
                // spread the UIDs over the whole space, some sharing long prefixes
                for (i, b) in ident.uid.iter_mut().enumerate() {
                    *b = (k as u32).wrapping_mul(0x9E37_79B9).rotate_left(i as u32 * 3) as u8 ^ (i as u8 * 17);
                }
                ident.uid[0] = if k % 3 == 0 { 0xAA } else { ident.uid[0] };
                (Device::new(ident, seed.wrapping_add(k as u32 * 7919)), Box3::new())
            })
            .collect();
        let mut search = Search::new();
        let mut pool = AddressPool::new();
        let mut rounds = 0;
        while let Some((len, prefix)) = search.next_prefix() {
            rounds += 1;
            assert!(rounds < 2000, "search does not end");
            let mut slots: std::collections::BTreeMap<u32, std::vec::Vec<std::vec::Vec<u8>>> = Default::default();
            for (dev, app) in devs.iter_mut() {
                if let Some((delay, wire)) = deliver(dev, app, addr::BROADCAST, &Msg::Discover { prefix_len: len, prefix }) {
                    slots.entry(delay / SLOT_US).or_default().push(wire);
                }
            }
            let mut collided = false;
            for replies in slots.values() {
                if replies.len() > 1 {
                    collided = true; // the master sees garbage there
                    continue;
                }
                let mut rx = Receiver::new();
                let mut ev = RxEvent::None;
                for &b in &replies[0] {
                    ev = rx.push(b);
                }
                assert_eq!(ev, RxEvent::Frame);
                let f = rx.frame().unwrap();
                let Msg::Hello { uid, .. } = Msg::decode(f.ty, f.payload).unwrap() else { panic!() };
                let a = pool.take().unwrap();
                let assign = Msg::Assign { uid, addr: a };
                let acks: std::vec::Vec<_> =
                    devs.iter_mut().filter_map(|(d, app)| deliver(d, app, addr::UNASSIGNED, &assign)).collect();
                assert_eq!(acks.len(), 1, "exactly one device takes the address");
                let mut rx = Receiver::new();
                for &b in &acks[0].1 {
                    rx.push(b);
                }
                let f = rx.frame().unwrap();
                assert_eq!((f.src, Msg::decode(f.ty, f.payload).unwrap()), (a, Msg::Ack(AckStatus::Ok)));
            }
            search.result(len, &prefix, collided);
        }
        (rounds, devs.iter().map(|(d, _)| d.address()).collect())
    }

    #[test]
    fn every_device_gets_its_own_address() {
        for n in 0..=24u8 {
            for seed in [1u32, 77, 0xDEAD_BEEF, 12345] {
                let (rounds, addrs) = discover_all(n, seed);
                assert!(addrs.iter().all(|a| a.is_some()), "n {n} seed {seed}: {addrs:?}");
                let mut sorted: std::vec::Vec<u8> = addrs.iter().map(|a| a.unwrap()).collect();
                sorted.sort();
                sorted.dedup();
                assert_eq!(sorted.len(), n as usize, "addresses unique");
                if n <= 3 {
                    assert!(rounds <= 9, "n {n} seed {seed}: {rounds} rounds");
                }
            }
        }
    }

    #[test]
    fn pool() {
        let mut p = AddressPool::new();
        assert_eq!(p.take(), Some(addr::FIRST));
        assert_eq!(p.take(), Some(2));
        p.free(1);
        assert_eq!(p.take(), Some(1));
        while p.take().is_some() {}
        assert_eq!(p.in_use(), (addr::LAST - addr::FIRST + 1) as usize);
    }
}
