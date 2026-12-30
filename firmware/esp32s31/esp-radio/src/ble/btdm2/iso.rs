//! OpenDynKVM: LE Audio's isochronous streams (feature `iso`), as ESP-IDF v6.1 sets them up
//! (`porting_btdm/controller/ble/src/ble.c`, `porting_btdm/transport/src/hci_transport.c`).
//!
//! The flow control is ESP-IDF's default, not HCI's: the controller sends no Number of Completed Packets for a stream,
//! and says when asked whether it has room.

use super::c_void;

/// A packet for the host, without its indicator byte; the host frees it.
type IsoRx = unsafe extern "C" fn(data: *const u8, len: u16, arg: *mut c_void) -> i32;

unsafe extern "C" {
    fn r_iso_stack_initEnv() -> i32;
    fn r_iso_stack_deinitEnv();
    fn r_iso_stack_enable() -> i32;
    fn r_iso_stack_disable();
    fn r_gapFinder_stack_enable() -> i32;
    fn r_gapFinder_stack_disable();
    fn r_ble_iso_trans_cfg_hs(callback: Option<IsoRx>, arg: *mut c_void);
    /// Takes the packet, whether or not it can be sent, and frees it.
    fn r_ble_hci_trans_hs_iso_tx(data: *const u8, len: u16, arg: *mut c_void) -> i32;
    fn r_ble_ll_iso_free_buf_num_get(handle: u16) -> u16;
    // The controller frees and allocates these packets with the C library's functions (esp-alloc's).
    fn malloc(size: usize) -> *mut u8;
    fn free(ptr: *mut u8);
}

pub(super) unsafe fn init() -> i32 {
    unsafe { r_iso_stack_initEnv() }
}

pub(super) unsafe fn deinit() {
    unsafe { r_iso_stack_deinitEnv() }
}

pub(super) unsafe fn enable() -> i32 {
    unsafe {
        let res = r_iso_stack_enable();
        if res != 0 {
            return res;
        }
        let res = r_gapFinder_stack_enable();
        if res != 0 {
            r_iso_stack_disable();
        }
        res
    }
}

pub(super) unsafe fn disable() {
    unsafe {
        r_gapFinder_stack_disable();
        r_iso_stack_disable();
    }
}

/// Has the controller hand over what its streams receive.
pub(super) unsafe fn receive() {
    unsafe { r_ble_iso_trans_cfg_hs(Some(received), core::ptr::null_mut()) }
}

unsafe extern "C" fn received(data: *const u8, len: u16, _arg: *mut c_void) -> i32 {
    if data.is_null() {
        return -1;
    }
    let packet = unsafe { core::slice::from_raw_parts(data, len as usize) };
    super::super::queue_rx_packet([&[5][..], packet].into_iter());
    unsafe { free(data.cast_mut()) };
    0
}

/// Sends a packet from the host (indicator byte first). Without room for it in the controller it is lost: it would be
/// late, and the next one is due in a few milliseconds.
pub(super) fn send(packet: &[u8]) {
    let Some((_, data)) = packet.split_first() else { return };
    let &[a, b, ..] = data else { return };
    unsafe {
        if r_ble_ll_iso_free_buf_num_get(u16::from_le_bytes([a, b]) & 0x0fff) == 0 {
            return;
        }
        let copy = malloc(data.len());
        if copy.is_null() {
            return;
        }
        core::ptr::copy_nonoverlapping(data.as_ptr(), copy, data.len());
        let res = r_ble_hci_trans_hs_iso_tx(copy, data.len() as u16, core::ptr::null_mut());
        if res != 0 {
            debug!("r_ble_hci_trans_hs_iso_tx returned {}", res);
        }
    }
}
