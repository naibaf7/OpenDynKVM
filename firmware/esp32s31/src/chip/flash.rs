//! The 16 MB flash, for the data store and the update writer (`crate::flash`), through the handle the Bluetooth side
//! writes its bonds with ([`kvm_s31_bt::flash`]: a write stops both cores). Where things are:
//! [`kvm_proto::s31image::layout`], the same as `partitions.csv`.

pub use kvm_proto::s31image::layout::DATA;
pub use kvm_s31_bt::flash::{erase, program};

/// Zeros if the flash doesn't answer, which nothing takes for its data.
pub fn read(offset: u32, out: &mut [u8]) {
    if !kvm_s31_bt::flash::read(offset, out) {
        out.fill(0);
    }
}
