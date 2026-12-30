//! The AT32F405's two USB controllers, driven by `embassy-usb-synopsys-otg` (software.md §5.2, scratch/4USB.md §5).
//!
//! - **OTGHS1** (its own D− / D+ pins 26 / 27 and OTGHS1_R pin 25 on the LQFP-48, not GPIOs; the on-chip HS PHY,
//!   which takes its 12 MHz from HEXT): always a device.
//! - **OTGFS1** (PA11 / PA12, its 48 MHz from PLLU): a device, a host or off ([`FsRole`]). Its interrupt goes to the
//!   driver of the role it has at the moment, and a role change resets the whole controller ([`fs_off`]).
//!
//! The drivers are HAL-independent; what Artery needs on top is here: the controllers' clocks and resets, the PHY
//! power-up through `GCCFG` and the UTMI width for `TRDT`. For a device `GCCFG` is written directly, because its bits
//! differ from ST's and the driver's `config_v*` helpers must not be used (ST bit 21 = VBUS detection enable, Artery
//! bit 21 = VBUSIG). The host driver writes `GCCFG` itself, chosen by the core ID: this chip's is `0x1000`, the "v1"
//! layout, whose PWRDWN (bit 16) and NOVBUSSENS (bit 21) are Artery's PWRDOWN and VBUSIG.
//!
//! Shared with the switch boxes' firmware (`firmware/at32-box`): Port A is its OTGHS1 device, Port B its OTGFS1
//! host.

#![allow(dead_code)] // each firmware uses its part

use core::cell::UnsafeCell;
use core::future::poll_fn;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, Ordering};
use core::task::Poll;

use at32f4xx_pac::at32f405::{self as pac, interrupt};
use embassy_futures::select::{Either, select};
use embassy_sync::waitqueue::AtomicWaker;
use embassy_time::{Duration, Timer, with_timeout};
use embassy_usb_driver::host::{UsbHostController, pipe};
use embassy_usb_driver::{Bus as _, Direction, EndpointAddress, EndpointAllocError, EndpointType, Event, Unsupported};
use embassy_usb_synopsys_otg::host::{self as otg_host, HostState, HostStateStorage, OtgHost, OtgHostInstance};
use embassy_usb_synopsys_otg::otg_v1::Otg;
use embassy_usb_synopsys_otg::otg_v1::vals::{Dspd, Eptyp};
use embassy_usb_synopsys_otg::{self as otg, OtgInstance, PhyType, StateStorage};

/// Endpoints per direction, EP0 included: both controllers have EP0 + 7.
pub const ENDPOINTS: usize = 8;
/// OTGFS1's host channels.
const HOST_CHANNELS: usize = 16;
const GCCFG_PWRDOWN: u32 = 1 << 16; // 1 = transceiver on (RM v2.02 §21.6.3.12)
const GCCFG_VBUSIG: u32 = 1 << 21; // VBUS isn't sensed: the KVM measures it with the ADC, the boxes don't need it
/// The receive FIFO beyond what the driver counts. All OUT endpoints share it, and the manual asks for 14 words for SETUP
/// packets, 2 per endpoint, and two of the largest packets with a status word each: 130 with the sound card's 196 bytes
/// (RM v2.02 §21.5.2.1). The driver counts a packet of every endpoint at once, 161 words, and adds this: 191 on OTGHS1.
/// OTGFS1 has no RAM to spare, so there it is as much as fits next to the transmit FIFOs: 182.
const EXTRA_RX_FIFO_WORDS: u16 = 30;
const EXTRA_RX_FIFO_WORDS_FS: u16 = 21;
const IRQ_PRIORITY: u8 = 1 << 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Port {
    /// OTGHS1.
    Hs = 0,
    /// OTGFS1.
    Fs = 1,
}

impl Port {
    const fn base(self) -> usize {
        match self {
            Port::Hs => 0x4004_0000,
            Port::Fs => 0x5000_0000,
        }
    }

    pub fn regs(self) -> Otg {
        // SAFETY: the controller's register block.
        unsafe { Otg::from_ptr(self.base() as *mut ()) }
    }

    fn irq(self) -> pac::Interrupt {
        match self {
            Port::Hs => pac::Interrupt::OTGHS,
            Port::Fs => pac::Interrupt::OTGFS,
        }
    }

    /// Dedicated FIFO RAM: 4 KB on OTGHS1, 1280 bytes on OTGFS1 (RM v2.02 §21.1).
    const fn fifo_words(self) -> u16 {
        match self {
            Port::Hs => 1024,
            Port::Fs => 320,
        }
    }

    const fn phy(self) -> PhyType {
        match self {
            Port::Hs => PhyType::InternalHighSpeed,
            Port::Fs => PhyType::InternalFullSpeed,
        }
    }

    fn state(self) -> otg::State<'static> {
        match self {
            Port::Hs => HS_STATE.as_state(),
            Port::Fs => FS_STATE.as_state(),
        }
    }

    fn clock_on(self) {
        let crm = unsafe { &*pac::CRM::ptr() };
        match self {
            Port::Hs => {
                crm.ahben1().modify(|_, w| w.otghs().set_bit());
            }
            Port::Fs => {
                crm.ahben2().modify(|_, w| w.otgfs1().set_bit());
            }
        }
    }

    /// The transceiver on, VBUS ignored; it needs 1 ms before the core is used (RM v2.02 §21.3.2).
    fn phy_on(self) {
        // SAFETY: the controller's GCCFG.
        unsafe { core::ptr::write_volatile((self.base() + 0x38) as *mut u32, GCCFG_PWRDOWN | GCCFG_VBUSIG) };
    }

    fn unmask(self) {
        unsafe {
            let mut nvic = cortex_m::Peripherals::steal().NVIC;
            nvic.set_priority(self.irq(), IRQ_PRIORITY);
            cortex_m::peripheral::NVIC::unmask(self.irq());
        }
    }

    pub fn is_high_speed(self) -> bool {
        self.regs().dsts().read().enumspd() == Dspd::HIGH_SPEED
    }

    /// The (micro)frames, odd or even, in which isochronous OUT endpoint `ep` takes a packet.
    pub fn iso_out_odd(self, ep: usize) -> bool {
        self.regs().doepctl(ep).read().eonum_dpid()
    }

    pub fn set_iso_out_odd(self, ep: usize, odd: bool) {
        // The interrupt handler and the driver write the same register.
        critical_section::with(|_| {
            self.regs().doepctl(ep).modify(|w| if odd { w.set_soddfrm(true) } else { w.set_sd0pid_sevnfrm(true) });
        });
    }

    /// Makes `ep` isochronous or an interrupt endpoint, before it is switched on. The driver knows only the latter (it
    /// would set the kind of frame itself, and wrongly at high speed; see `sound` in main.rs).
    pub fn set_isochronous(self, ep: EndpointAddress, on: bool) {
        let ty = if on { Eptyp::ISOCHRONOUS } else { Eptyp::INTERRUPT };
        critical_section::with(|_| match ep.direction() {
            Direction::In => self.regs().diepctl(ep.index()).modify(|w| w.set_eptyp(ty)),
            Direction::Out => self.regs().doepctl(ep.index()).modify(|w| w.set_eptyp(ty)),
        });
    }

    pub fn is_isochronous(self, ep: EndpointAddress) -> bool {
        let ty = match ep.direction() {
            Direction::In => self.regs().diepctl(ep.index()).read().eptyp(),
            Direction::Out => self.regs().doepctl(ep.index()).read().eptyp(),
        };
        ty == Eptyp::ISOCHRONOUS
    }

    /// The packet just written to isochronous IN endpoint `ep` goes out in the next (micro)frame; if the PC doesn't ask
    /// in that one, [`Port::iso_in_incomplete`] moves it on to the one after, until it does.
    pub fn iso_in_next(self, ep: usize) {
        critical_section::with(|_| {
            self.iso_in_move_on(ep);
            // Set again for each packet: the driver writes the whole mask when the bus is reset, suspended or resumed.
            self.regs().gintmsk().modify(|w| w.set_iisoixfrm(true));
        });
    }

    fn iso_in_move_on(self, ep: usize) {
        let odd = self.regs().dsts().read().fnsof() & 1 != 0;
        self.regs().diepctl(ep).modify(|w| {
            // Only ever set by writing 1: a packet that has gone meanwhile must not be started once more.
            w.set_epena(false);
            w.set_epdis(false);
            if odd { w.set_sd0pid_sevnfrm(true) } else { w.set_soddfrm_sd1pid(true) }
        });
    }

    /// The end of a (micro)frame in which an isochronous packet was due and the PC didn't ask for it (RM v2.02
    /// §21.5.4.17). At high speed it asks in one microframe of eight.
    fn iso_in_incomplete(self) {
        let regs = self.regs();
        if !regs.gintsts().read().iisoixfr() {
            return;
        }
        regs.gintsts().write(|w| w.set_iisoixfr(true));
        let odd = regs.dsts().read().fnsof() & 1 != 0;
        for ep in 1..ENDPOINTS {
            let ctl = regs.diepctl(ep).read();
            if ctl.eptyp() == Eptyp::ISOCHRONOUS && ctl.epena() && ctl.eonum_dpid() == odd {
                self.iso_in_move_on(ep);
            }
        }
    }

    /// Takes back what isochronous IN endpoint `ep` still has to send, as the manual wants it (RM v2.02 §21.5.4.19):
    /// NAK, wait, off, wait, and the FIFO emptied. The driver waits for neither, which is enough for an endpoint with
    /// nothing to send; this one always has a packet waiting when the PC stops recording.
    pub fn iso_in_abort(self, ep: usize) {
        // A few cycles of the controller's; without the PC's clock (suspended) it may not answer. No longer than this: the
        // link's interrupt waits meanwhile.
        const SPINS: usize = 200;
        let regs = self.regs();
        critical_section::with(|_| {
            let int = regs.diepint(ep);
            if regs.diepctl(ep).read().epena() {
                int.write(|w| {
                    w.set_inepne(true);
                    w.set_epdisd(true);
                });
                regs.diepctl(ep).modify(|w| {
                    w.set_epena(false);
                    w.set_snak(true);
                });
                let _ = (0..SPINS).any(|_| int.read().inepne());
                regs.diepctl(ep).modify(|w| {
                    w.set_epena(false);
                    w.set_snak(true);
                    w.set_epdis(true);
                });
                let _ = (0..SPINS).any(|_| int.read().epdisd());
                int.write(|w| {
                    w.set_inepne(true);
                    w.set_epdisd(true);
                });
            }
            regs.grstctl().write(|w| {
                w.set_txfflsh(true);
                w.set_txfnum(ep as _);
            });
            let _ = (0..SPINS).any(|_| !regs.grstctl().read().txfflsh());
        });
    }

    /// The driver's handler would do the work of [`Port::iso_in_incomplete`] too, whenever it finds the flag "end of
    /// periodic frame" up. It never clears it, so every interrupt for anything else would move the packet out of the
    /// microframe the PC asks in.
    fn no_end_of_frame(self) {
        self.regs().gintsts().write(|w| w.set_eopf(true));
    }

    pub fn frame_number(self) -> u16 {
        self.regs().dsts().read().fnsof()
    }
}

/// Bus resets seen per port since boot (a device's).
pub static RESETS: [AtomicU16; 2] = [AtomicU16::new(0), AtomicU16::new(0)];
/// The D+ pull-up as the device core last asked for it ([`soft_connect`]); the controller connects whenever it
/// (re)starts, so this is applied again after each start.
static CONNECTED: [AtomicBool; 2] = [AtomicBool::new(true), AtomicBool::new(true)];
static TRDT_HS: AtomicU8 = AtomicU8::new(9);
static HS_STATE: StateStorage<ENDPOINTS> = StateStorage::new();
static FS_STATE: StateStorage<ENDPOINTS> = StateStorage::new();

/// What OTGFS1 is at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
#[repr(u8)]
pub enum FsRole {
    Off = 0,
    Device = 1,
    Host = 2,
}

static FS_ROLE: AtomicU8 = AtomicU8::new(FsRole::Off as u8);
static FS_ROLE_WAKER: AtomicWaker = AtomicWaker::new();
/// The device driver has OTGFS1 set up (from its first poll as a device until it parks).
static FS_DEVICE_LIVE: AtomicBool = AtomicBool::new(false);

pub fn fs_role() -> FsRole {
    match FS_ROLE.load(Ordering::Acquire) {
        1 => FsRole::Device,
        2 => FsRole::Host,
        _ => FsRole::Off,
    }
}

fn set_fs_role(role: FsRole) {
    FS_ROLE.store(role as u8, Ordering::Release);
    FS_ROLE_WAKER.wake();
}

/// Resolves once OTGFS1's role is (`want`) or isn't (`!want`) a device.
async fn fs_device_role(want: bool) {
    poll_fn(|cx| {
        FS_ROLE_WAKER.register(cx.waker());
        if (fs_role() == FsRole::Device) == want { Poll::Ready(()) } else { Poll::Pending }
    })
    .await
}

/// OTGFS1 off: the device driver parks (it reports `PowerRemoved` to its core), then the controller goes through its
/// peripheral reset, which releases D+ / D− (no pull-up, no host pull-downs) and clears every register. The caller
/// must have dropped every host pipe and [`OtgHost`] of a host session before.
pub async fn fs_off() {
    let was_device = fs_role() == FsRole::Device;
    set_fs_role(FsRole::Off);
    if was_device {
        // the core's next poll parks it. A core busy elsewhere (a forwarded control request) parks later: the
        // registers are no longer its own then, so it leaves them alone (`Bus::park`)
        let parked = with_timeout(Duration::from_millis(50), async {
            while FS_DEVICE_LIVE.load(Ordering::Acquire) {
                Timer::after_millis(1).await;
            }
        })
        .await;
        if parked.is_err() {
            FS_DEVICE_LIVE.store(false, Ordering::Release);
        }
    }
    cortex_m::peripheral::NVIC::mask(pac::Interrupt::OTGFS);
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.ahbrst2().modify(|_, w| w.otgfs1().set_bit());
    crm.ahbrst2().modify(|_, w| w.otgfs1().clear_bit());
    cortex_m::peripheral::NVIC::unpend(pac::Interrupt::OTGFS);
}

/// OTGFS1 a device: from [`fs_off`], the device core's bus starts it on its next poll.
pub async fn fs_device() {
    fs_off().await;
    Port::Fs.clock_on();
    set_fs_role(FsRole::Device);
}

/// OTGFS1 a host, from [`fs_off`] with fresh driver state (a session that ended with a transfer in flight leaves
/// port events and channel results behind).
pub async fn fs_host() -> OtgHost<'static> {
    fs_off().await;
    Port::Fs.clock_on();
    // SAFETY: nothing holds the old state: the caller dropped the last session's host and pipes, and the interrupt
    // that reads it is masked until the role says host.
    unsafe { FS_HOST.0.get().write(HostStateStorage::new()) };
    set_fs_role(FsRole::Host);
    Port::Fs.unmask();
    OtgHost::new(OtgHostInstance {
        regs: Port::Fs.regs(),
        state: host_state(),
        fifo_depth_words: Port::Fs.fifo_words(),
        phy_type: PhyType::InternalFullSpeed,
    })
}

/// OTGFS1's host driver state, recreated for each host session ([`fs_host`]).
struct HostCell(UnsafeCell<HostStateStorage<HOST_CHANNELS>>);

// SAFETY: written only by `fs_host` while nothing else uses it.
unsafe impl Sync for HostCell {}

static FS_HOST: HostCell = HostCell(UnsafeCell::new(HostStateStorage::new()));

fn host_state() -> HostState<'static> {
    // SAFETY: see `HostCell`.
    unsafe { (*FS_HOST.0.get()).as_host_state() }
}

#[interrupt]
fn OTGHS() {
    Port::Hs.iso_in_incomplete();
    Port::Hs.no_end_of_frame();
    // SAFETY: the driver's own interrupt handler, with its state.
    unsafe { otg::on_interrupt(Port::Hs.regs(), &HS_STATE.as_state()) }
}

#[interrupt]
fn OTGFS() {
    match fs_role() {
        // SAFETY: the drivers' own interrupt handlers, with their state.
        FsRole::Device => unsafe {
            Port::Fs.iso_in_incomplete();
            Port::Fs.no_end_of_frame();
            otg::on_interrupt(Port::Fs.regs(), &FS_STATE.as_state())
        },
        FsRole::Host => unsafe { otg_host::on_host_interrupt(Port::Fs.regs(), &host_state()) },
        FsRole::Off => cortex_m::peripheral::NVIC::mask(pac::Interrupt::OTGFS),
    }
}

fn trdt_hs(speed: Dspd) -> u8 {
    match speed {
        Dspd::HIGH_SPEED => TRDT_HS.load(Ordering::Relaxed),
        _ => 6, // full speed with AHB ≥ 32 MHz
    }
}

fn trdt_fs(_speed: Dspd) -> u8 {
    6
}

/// The D+ pull-up of `port`'s device (DCTL.SDIS), remembered across restarts.
pub fn soft_connect(port: Port, connected: bool) {
    CONNECTED[port as usize].store(connected, Ordering::Relaxed);
    if port == Port::Hs || FS_DEVICE_LIVE.load(Ordering::Acquire) {
        port.regs().dctl().modify(|w| w.set_sdis(!connected));
    }
}

/// The Synopsys device driver plus Artery's bring-up on the first poll.
pub struct Driver {
    inner: otg::Driver<'static>,
    port: Port,
}

pub struct Bus {
    inner: otg::Bus<'static>,
    port: Port,
    inited: bool,
}

impl Driver {
    pub fn new(port: Port, ep_out_buffer: &'static mut [u8]) -> Self {
        port.clock_on();
        let instance = OtgInstance {
            regs: port.regs(),
            state: port.state(),
            fifo_depth_words: port.fifo_words(),
            phy_type: port.phy(),
            extra_rx_fifo_words: if port == Port::Hs { EXTRA_RX_FIFO_WORDS } else { EXTRA_RX_FIFO_WORDS_FS },
            calculate_trdt_fn: if port == Port::Hs { trdt_hs } else { trdt_fs },
        };
        Self { inner: otg::Driver::new(ep_out_buffer, instance, otg::Config::default()), port }
    }
}

impl embassy_usb_driver::Driver<'static> for Driver {
    type EndpointOut = otg::Endpoint<'static, otg::Out>;
    type EndpointIn = otg::Endpoint<'static, otg::In>;
    type ControlPipe = otg::ControlPipe<'static>;
    type Bus = Bus;

    fn alloc_endpoint_out(
        &mut self,
        ep_type: EndpointType,
        ep_addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Self::EndpointOut, EndpointAllocError> {
        self.inner.alloc_endpoint_out(ep_type, ep_addr, max_packet_size, interval_ms)
    }

    fn alloc_endpoint_in(
        &mut self,
        ep_type: EndpointType,
        ep_addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Self::EndpointIn, EndpointAllocError> {
        self.inner.alloc_endpoint_in(ep_type, ep_addr, max_packet_size, interval_ms)
    }

    fn start(self, control_max_packet_size: u16) -> (Self::Bus, Self::ControlPipe) {
        let (inner, cp) = self.inner.start(control_max_packet_size);
        (Bus { inner, port: self.port, inited: false }, cp)
    }
}

impl Bus {
    /// PHY on, core reset, device mode, UTMI width.
    fn init(&mut self) {
        self.port.phy_on();
        cortex_m::asm::delay(crate::clocks::SYSCLK_HZ / 1000);
        self.inner.core_soft_reset();
        self.inner.configure_as_device();
        if self.port == Port::Hs {
            // 16-bit UTMI at 30 MHz needs TRDT 5, 8-bit at 60 MHz needs 9.
            let wide = self.port.regs().hwcfg4().read().utmi_phy_data_width() == 1;
            TRDT_HS.store(if wide { 5 } else { 9 }, Ordering::Relaxed);
        } else {
            FS_DEVICE_LIVE.store(true, Ordering::Release);
        }
        self.port.unmask();
    }

    /// OTGFS1 is about to become something else: endpoints off, pull-up off, and a full start on the next poll as a
    /// device. When [`fs_off`] has given up waiting and taken the controller, its registers are left alone (the endpoint
    /// states are put right by the next bus reset as a device).
    fn park(&mut self) {
        if FS_DEVICE_LIVE.swap(false, Ordering::AcqRel) {
            for n in 1..ENDPOINTS {
                self.inner.endpoint_set_enabled(EndpointAddress::from_parts(n, Direction::In), false);
                self.inner.endpoint_set_enabled(EndpointAddress::from_parts(n, Direction::Out), false);
            }
            self.port.regs().dctl().modify(|w| w.set_sdis(true));
        }
        self.inner.deinit_device();
        self.inited = false;
    }
}

impl embassy_usb_driver::Bus for Bus {
    async fn enable(&mut self) {
        self.inner.enable().await
    }

    async fn disable(&mut self) {
        self.inner.disable().await
    }

    async fn poll(&mut self) -> Event {
        loop {
            if self.port == Port::Fs && fs_role() != FsRole::Device {
                if self.inited {
                    self.park();
                    return Event::PowerRemoved;
                }
                fs_device_role(true).await;
                continue;
            }
            if !self.inited {
                self.init();
                self.inited = true;
            }
            let ev = if self.port == Port::Fs {
                match select(self.inner.poll(), fs_device_role(false)).await {
                    Either::First(ev) => ev,
                    Either::Second(()) => continue,
                }
            } else {
                self.inner.poll().await
            };
            match ev {
                Event::Reset => {
                    RESETS[self.port as usize].fetch_add(1, Ordering::Relaxed);
                }
                // the driver's start connects; the core may have asked for the pull-up off before
                Event::PowerDetected if !CONNECTED[self.port as usize].load(Ordering::Relaxed) => {
                    self.port.regs().dctl().modify(|w| w.set_sdis(true));
                }
                _ => {}
            }
            return ev;
        }
    }

    fn endpoint_set_enabled(&mut self, ep_addr: EndpointAddress, enabled: bool) {
        if !enabled && ep_addr.direction() == Direction::In && self.port.is_isochronous(ep_addr) {
            self.port.iso_in_abort(ep_addr.index());
        }
        self.inner.endpoint_set_enabled(ep_addr, enabled)
    }

    fn endpoint_set_stalled(&mut self, ep_addr: EndpointAddress, stalled: bool) {
        self.inner.endpoint_set_stalled(ep_addr, stalled)
    }

    fn endpoint_is_stalled(&mut self, ep_addr: EndpointAddress) -> bool {
        self.inner.endpoint_is_stalled(ep_addr)
    }

    async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
        self.inner.remote_wakeup().await
    }
}

/// A LINK device's interrupt IN pipe on OTGFS1 (its reports to us).
pub type InPipe = otg_host::Channel<'static, pipe::Interrupt, pipe::In>;
/// Its interrupt OUT pipe.
pub type OutPipe = otg_host::Channel<'static, pipe::Interrupt, pipe::Out>;

/// What enumeration found on OTGFS1.
pub enum Attach {
    Link(InPipe, OutPipe),
    /// Some other device: left unconfigured.
    Foreign,
    /// It didn't enumerate.
    Failed,
}

struct TimerDelay;

impl kvm_usbhost::Delay for TimerDelay {
    async fn delay_ms(&mut self, ms: u32) {
        Timer::after_millis(ms as u64).await
    }
}

/// How long enumeration may take before it counts as failed; a device NAKs for ever otherwise.
const ENUMERATE_TIMEOUT: Duration = Duration::from_millis(500);
const ENUMERATE_TRIES: usize = 3;

/// After `DeviceEvent::Connected`: enumerates the device and opens a LINK device's report pipes (link-protocol.md
/// §3). `buf` must be static memory (a task's `StaticCell`): a transfer cut short by the timeout may still be
/// written to it until the controller's next reset.
pub async fn open_link(host: &mut OtgHost<'static>, buf: &mut [u8; kvm_usbhost::CONFIG_MAX]) -> Attach {
    let alloc = host.allocator();
    for attempt in 0..ENUMERATE_TRIES {
        if attempt > 0 {
            host.bus_reset().await;
        }
        let found = match with_timeout(ENUMERATE_TIMEOUT, kvm_usbhost::enumerate(&alloc, &mut TimerDelay, buf)).await {
            Ok(Ok(found)) => found,
            Ok(Err(e)) => {
                defmt::warn!("USB host: enumeration failed: {}", e);
                continue;
            }
            Err(_) => {
                defmt::warn!("USB host: enumeration timed out");
                continue;
            }
        };
        let Some(link) = found.link_device() else {
            defmt::info!("USB host: {=u16:04x}:{=u16:04x} is no LINK device", found.vid, found.pid);
            return Attach::Foreign;
        };
        use embassy_usb_driver::host::UsbHostAllocator;
        let (Ok(ep_in), Ok(ep_out)) = (
            alloc.alloc_pipe::<pipe::Interrupt, pipe::In>(kvm_usbhost::ADDRESS, &link.ep_in, None),
            alloc.alloc_pipe::<pipe::Interrupt, pipe::Out>(kvm_usbhost::ADDRESS, &link.ep_out, None),
        ) else {
            return Attach::Failed;
        };
        return Attach::Link(ep_in, ep_out);
    }
    Attach::Failed
}
