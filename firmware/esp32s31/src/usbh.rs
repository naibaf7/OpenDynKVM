//! The USB host: the ESP32-S31's High-Speed controller (esp-hal's `embassy_usb_host`, a Synopsys DWC2 with 16
//! channels), as the driver the shared port manager uses (`firmware/common/src/host.rs`, `audio.rs`).
//!
//! - **Hub-0 runs at full speed.** At high speed its full- and low-speed devices need split transactions, which the
//!   driver doesn't have. HCFG.FSLSS keeps the controller from answering the hub's high-speed chirp.
//! - **Two versions of the driver traits:** esp-hal's driver has embassy-usb-driver 0.3's, the host stack 0.2's.
//! - **Channels.** Each pipe of the driver holds one from its creation on, and a KVM full of receivers has more
//!   endpoints than there are channels. So they go to whoever needs one ([`kvm_core::channels`]): a control pipe here
//!   takes one for each transfer only, a sound card its own while it is played to, the interrupt pipes the others.
//! - **Reads that aren't lost.** The port manager drops its reads whenever something else happens on the port. The
//!   driver loses a report that came in at that moment, so an interrupt IN transfer goes on by itself here
//!   ([`Reader`]), and the next read gets it.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::sync::Arc;
use core::cell::{Cell, RefCell};
use core::future::{Future, poll_fn};
use core::marker::PhantomData;
use core::pin::Pin;
use core::sync::atomic::Ordering;
use core::task::{Context, Poll};

use defmt::warn;
use embassy_futures::select::select;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Timer, with_timeout};
use embassy_usb_driver::host::{
    DeviceEvent, HostError, PipeError, SplitInfo, SplitSpeed, TimeoutConfig, UsbHostAllocator, UsbHostController,
    UsbPipe, pipe,
};
use embassy_usb_driver::{EndpointInfo, EndpointType, Speed};
use embassy_usb_driver_03 as new;
use embassy_usb_synopsys_otg::otg_v1::Otg;
use esp_hal::peripherals::USB_HS;
use esp_hal::usb::otg::Usb;
use esp_hal::usb::otg::embassy_usb_host::Driver;
use kvm_core::channels::Channels;
use new::host::{UsbHostAllocator as _, UsbHostController as _, UsbPipe as _};

use crate::kvm;
use crate::uartlog::uart_log;

type DriverAlloc = <Driver<'static> as new::host::UsbHostController<'static>>::Allocator;
type Pipe<T, D> = <DriverAlloc as new::host::UsbHostAllocator<'static>>::Pipe<T, D>;
type ControlPipe = Pipe<new::host::pipe::Control, new::host::pipe::InOut>;
type InPipe = Pipe<new::host::pipe::Interrupt, new::host::pipe::In>;
type OutPipe = Pipe<new::host::pipe::Interrupt, new::host::pipe::Out>;
type IsoIn = Pipe<new::host::pipe::Isochronous, new::host::pipe::In>;
type IsoOut = Pipe<new::host::pipe::Isochronous, new::host::pipe::Out>;

static CHANNELS: Mutex<CriticalSectionRawMutex, Cell<Channels>> = Mutex::new(Cell::new(Channels::new(16)));

fn channels<R>(f: impl FnOnce(&mut Channels) -> R) -> R {
    CHANNELS.lock(|c| {
        let mut now = c.get();
        let r = f(&mut now);
        c.set(now);
        r
    })
}

/// Channels in use by devices and a sound card, and how many there are for them (the diagnostics).
pub fn slots() -> (u8, u8) {
    channels(|c| c.held())
}

/// A sound card's channels, back on drop: after its pipes are closed ([`iso_close`]).
pub struct SoundChannels(u8);

/// Channels for a sound card's `n` streams. With an [`opening`] held.
pub fn sound_channels(n: u8) -> Option<SoundChannels> {
    channels(|c| c.take_sound(n)).then_some(SoundChannels(n))
}

impl Drop for SoundChannels {
    fn drop(&mut self) {
        channels(|c| c.give_sound(self.0));
    }
}

/// While it is held, the channels that count as free are free.
pub struct Opening(());

/// Before a device's endpoints or a sound card's streams take their channels: waits for the second control transfer, if
/// one is running, and keeps another from starting. The caller has no control transfer under way.
pub async fn opening() -> Opening {
    channels(Channels::open);
    let o = Opening(());
    while !channels(|c| c.is_clear()) {
        Timer::after_millis(1).await;
    }
    o
}

impl Drop for Opening {
    fn drop(&mut self) {
        channels(Channels::opened);
    }
}

/// A full-speed interrupt endpoint's largest packet.
const MAX_REPORT: usize = 64;

/// The driver's allocator, for [`iso_out`] and [`iso_in`].
static ALLOC: Mutex<CriticalSectionRawMutex, RefCell<Option<DriverAlloc>>> = Mutex::new(RefCell::new(None));

fn regs() -> Otg {
    // SAFETY: the controller's registers; what is written here, the driver doesn't write.
    unsafe { Otg::from_ptr(USB_HS::PTR.cast_mut().cast()) }
}

/// The frame number, 11 bits as in a SOF.
pub fn frame() -> u16 {
    regs().hfnum().read().frnum() & 0x7FF
}

fn pipe_error(e: new::host::PipeError) -> PipeError {
    use new::host::PipeError as E;
    match e {
        E::BufferOverflow => PipeError::BufferOverflow,
        E::BadResponse => PipeError::BadResponse,
        E::Babble => PipeError::Babble,
        E::DataToggleError => PipeError::DataToggleError,
        E::Canceled => PipeError::Canceled,
        E::Stall => PipeError::Stall,
        E::Timeout => PipeError::Timeout,
        E::Disconnected => PipeError::Disconnected,
        _ => PipeError::Canceled,
    }
}

fn host_error(e: new::host::HostError) -> HostError {
    use new::host::HostError as E;
    match e {
        E::OutOfPipes => HostError::OutOfPipes,
        E::Other(why) => HostError::Other(why),
        E::PipeError(e) => HostError::PipeError(pipe_error(e)),
        _ => HostError::RequestFailed,
    }
}

fn split_info(s: SplitInfo) -> new::host::SplitInfo {
    let speed = match s.device_speed() {
        SplitSpeed::Low => new::host::SplitSpeed::Low,
        SplitSpeed::Full => new::host::SplitSpeed::Full,
    };
    new::host::SplitInfo::new(s.hub_addr(), s.port(), speed)
}

fn endpoint(number: usize, dir_in: bool, ep_type: new::EndpointType, max_packet: u16, ms: u8) -> new::EndpointInfo {
    let dir = if dir_in { new::Direction::In } else { new::Direction::Out };
    let interval = new::EndpointInterval::from_ms(ms);
    new::EndpointInfo::new(new::EndpointAddress::from_parts(number, dir), ep_type, max_packet, interval)
}

/// The controller, with Hub-0 on it.
pub struct Host(Driver<'static>);

impl Host {
    pub fn new(usb: USB_HS<'static>) -> Host {
        let driver = Driver::new(Usb::new_hs(usb));
        ALLOC.lock(|a| *a.borrow_mut() = Some(driver.allocator()));
        Host(driver)
    }
}

/// Keeps the controller at full speed. The driver's first `wait_for_device_event` sets the controller up, and only in
/// host mode does the setting hold; the port's first reset is 100 ms after that at the earliest.
async fn full_speed_only() -> ! {
    loop {
        let r = regs();
        if r.gintsts().read().cmod() && !r.hcfg().read().fslss() {
            r.hcfg().modify(|w| w.set_fslss(true));
        }
        Timer::after_millis(1).await;
    }
}

impl UsbHostController<'static> for Host {
    type Allocator = Alloc;

    fn allocator(&self) -> Alloc {
        Alloc(self.0.allocator())
    }

    async fn wait_for_device_event(&mut self) -> DeviceEvent {
        loop {
            let event = match select(self.0.wait_for_device_event(), full_speed_only()).await {
                embassy_futures::select::Either::First(e) => e,
                embassy_futures::select::Either::Second(never) => never,
            };
            let speed = match event {
                new::host::DeviceEvent::Connected(new::Speed::Low) => Speed::Low,
                new::host::DeviceEvent::Connected(new::Speed::Full) => Speed::Full,
                new::host::DeviceEvent::Connected(_) => {
                    // Before FSLSS held. Hub-0 is reset by its pin, and connects anew.
                    warn!("Hub-0 attached at high speed: restarting it");
                    uart_log!("USB: Hub-0 at high speed, restarting it");
                    kvm::with_board(|b| b.hub0_rst.set_low());
                    Timer::after_millis(10).await;
                    if !crate::power::HUB0_HELD.load(Ordering::Relaxed) {
                        kvm::with_board(|b| b.hub0_rst.set_high());
                    }
                    continue;
                }
                new::host::DeviceEvent::Overcurrent => return DeviceEvent::Overcurrent,
                _ => {
                    crate::diag::ROOT_SPEED.store(0, Ordering::Relaxed);
                    return DeviceEvent::Disconnected;
                }
            };
            crate::diag::ROOT_SPEED.store(if speed == Speed::Low { 1 } else { 2 }, Ordering::Relaxed);
            return DeviceEvent::Connected(speed);
        }
    }

    /// Nothing: the driver resets the port at every connect. The port manager asks for a reset after it restarted Hub-0
    /// by its pin, and one more here would look like a disconnect to the driver, with no connect to follow.
    async fn bus_reset(&mut self) {}
}

#[derive(Clone)]
pub struct Alloc(DriverAlloc);

impl UsbHostAllocator<'static> for Alloc {
    type Pipe<T: pipe::Type, D: pipe::Direction> = HsPipe<T, D>;

    fn alloc_pipe<T: pipe::Type, D: pipe::Direction>(
        &self,
        addr: u8,
        ep: &EndpointInfo,
        split: Option<SplitInfo>,
    ) -> Result<HsPipe<T, D>, HostError> {
        let (number, split) = (ep.addr.index(), split.map(split_info));
        let kind = match (T::ep_type(), D::is_in()) {
            (EndpointType::Control, _) => {
                let ep = endpoint(number, true, new::EndpointType::Control, ep.max_packet_size, 0);
                Kind::Control(Control { alloc: self.0.clone(), addr, ep, split, timeout: TimeoutConfig::default() })
            }
            (EndpointType::Interrupt, dir_in) => {
                let slot = InterruptSlot::take().ok_or(HostError::OutOfPipes)?;
                let ep = endpoint(number, dir_in, new::EndpointType::Interrupt, ep.max_packet_size, ep.interval_ms);
                if dir_in {
                    let pipe: InPipe = self.0.alloc_pipe(addr, &ep, split).map_err(host_error)?;
                    Kind::In(Reader::new(pipe, ep.max_packet_size as usize), slot)
                } else {
                    let pipe: OutPipe = self.0.alloc_pipe(addr, &ep, split).map_err(host_error)?;
                    Kind::Out(pipe, slot)
                }
            }
            // The sound output has its own way in, and nothing here speaks to bulk endpoints.
            _ => return Err(HostError::Other("no such pipes on this chip")),
        };
        Ok(HsPipe { kind, _p: PhantomData })
    }
}

/// An interrupt pipe's share of the channels, back on drop.
struct InterruptSlot;

impl InterruptSlot {
    fn take() -> Option<InterruptSlot> {
        channels(Channels::take_interrupt).then_some(InterruptSlot)
    }
}

impl Drop for InterruptSlot {
    fn drop(&mut self) {
        channels(Channels::give_interrupt);
    }
}

struct Control {
    alloc: DriverAlloc,
    addr: u8,
    ep: new::EndpointInfo,
    split: Option<new::host::SplitInfo>,
    timeout: TimeoutConfig,
}

/// One transfer's pipe, then its channel: dropped in this order.
struct Transfer {
    pipe: ControlPipe,
    _slot: ControlSlot,
}

/// A control transfer's channel, back on drop.
struct ControlSlot;

impl Drop for ControlSlot {
    fn drop(&mut self) {
        channels(Channels::give_control);
    }
}

impl Control {
    /// A channel for one transfer, once there is one: the others with one end by their own timeouts.
    async fn pipe(&self) -> Result<Transfer, PipeError> {
        while !channels(Channels::take_control) {
            Timer::after_millis(1).await;
        }
        let _slot = ControlSlot;
        loop {
            match self.alloc.alloc_pipe(self.addr, &self.ep, self.split) {
                Ok(p) => {
                    let mut p: ControlPipe = p;
                    let mut t = new::host::TimeoutConfig::default();
                    (t.data_timeout, t.no_data_timeout) = (self.timeout.data_timeout, self.timeout.no_data_timeout);
                    p.set_timeout(t);
                    return Ok(Transfer { pipe: p, _slot });
                }
                Err(new::host::HostError::OutOfPipes) => Timer::after_millis(1).await,
                Err(_) => return Err(PipeError::Canceled),
            }
        }
    }
}

type Packet = (Result<usize, PipeError>, [u8; MAX_REPORT]);
type Pump = Pin<Box<dyn Future<Output = ()>>>;

/// Reads one packet after the other from an interrupt endpoint. The read that is going on belongs to the reader, not to
/// the caller of [`Reader::read`], who may drop its future at any time.
struct Reader {
    pump: Pump,
    ready: Rc<Cell<Option<Packet>>>,
}

impl Reader {
    fn new(mut pipe: InPipe, max_packet: usize) -> Reader {
        let ready = Rc::new(Cell::new(None));
        let put = ready.clone();
        let pump = Box::pin(async move {
            let mut buf = [0u8; MAX_REPORT];
            loop {
                let n = pipe.request_in(&mut buf[..max_packet.min(MAX_REPORT)]).await;
                let failed = n.is_err();
                // Two packets within one poll: the first one is `read`'s before the second takes its place.
                while let Some(first) = put.take() {
                    put.set(Some(first));
                    embassy_futures::yield_now().await;
                }
                put.set(Some((n.map_err(pipe_error), buf)));
                // `read` takes it at the end of this poll, and the next transfer is under way by then. One that failed
                // may fail again at once.
                if failed {
                    embassy_futures::yield_now().await;
                }
            }
        });
        Reader { pump, ready }
    }

    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, PipeError> {
        let (n, data) = poll_fn(|cx: &mut Context| {
            if let Some(p) = self.ready.take() {
                return Poll::Ready(p);
            }
            let _ = self.pump.as_mut().poll(cx);
            self.ready.take().map_or(Poll::Pending, Poll::Ready)
        })
        .await;
        let n = n?;
        let out = buf.get_mut(..n).ok_or(PipeError::BufferOverflow)?;
        out.copy_from_slice(&data[..n]);
        Ok(n)
    }
}

enum Kind {
    Control(Control),
    In(Reader, #[allow(dead_code, reason = "held")] InterruptSlot),
    Out(OutPipe, #[allow(dead_code, reason = "held")] InterruptSlot),
}

pub struct HsPipe<T: pipe::Type, D: pipe::Direction> {
    kind: Kind,
    _p: PhantomData<(T, D)>,
}

impl<T: pipe::Type, D: pipe::Direction> UsbPipe<T, D> for HsPipe<T, D> {
    async fn control_in(&mut self, setup: &[u8; 8], buf: &mut [u8]) -> Result<usize, PipeError>
    where
        T: pipe::IsControl,
        D: pipe::IsIn,
    {
        let Kind::Control(c) = &self.kind else { return Err(PipeError::Canceled) };
        c.pipe().await?.pipe.control_in(setup, buf).await.map_err(pipe_error)
    }

    async fn control_out(&mut self, setup: &[u8; 8], buf: &[u8]) -> Result<(), PipeError>
    where
        T: pipe::IsControl,
        D: pipe::IsOut,
    {
        let Kind::Control(c) = &self.kind else { return Err(PipeError::Canceled) };
        c.pipe().await?.pipe.control_out(setup, buf).await.map_err(pipe_error)
    }

    async fn request_in(&mut self, buf: &mut [u8]) -> Result<usize, PipeError>
    where
        D: pipe::IsIn,
    {
        let Kind::In(r, _) = &mut self.kind else { return Err(PipeError::Canceled) };
        r.read(buf).await
    }

    async fn request_out(&mut self, buf: &[u8], ensure_transaction_end: bool) -> Result<(), PipeError>
    where
        D: pipe::IsOut,
    {
        let Kind::Out(p, _) = &mut self.kind else { return Err(PipeError::Canceled) };
        p.request_out(buf, ensure_transaction_end).await.map_err(pipe_error)
    }

    fn set_timeout(&mut self, timeout: TimeoutConfig)
    where
        T: pipe::IsControl,
    {
        if let Kind::Control(c) = &mut self.kind {
            c.timeout = timeout;
        }
    }

    /// Only for an endpoint nothing was read from or written to yet, or one the device just reset with it.
    fn reset_data_toggle(&mut self)
    where
        T: pipe::IsBulkOrInterrupt,
    {
        if let Kind::Out(p, _) = &mut self.kind {
            p.reset_data_toggle();
        }
    }
}

/// How long a sound packet may take: the driver waits for its frame, and without Hub-0 there are none.
const ISO_TIMEOUT: Duration = Duration::from_millis(5);
/// A packet asked for a frame ago comes within this much of the present one, if at all.
const ISO_IN_WAIT: Duration = Duration::from_micros(500);

struct IsoSender {
    addr: u8,
    ep: u8,
    pipe: IsoOut,
}

static ISO_OUT: Mutex<CriticalSectionRawMutex, Cell<Option<IsoSender>>> = Mutex::new(Cell::new(None));

fn iso_alloc() -> Result<DriverAlloc, PipeError> {
    ALLOC.lock(|a| a.borrow().clone()).ok_or(PipeError::Disconnected)
}

/// Sends an isochronous packet in the next frame. One caller at a time ([`crate::audio`]).
pub async fn iso_out(addr: u8, ep: u8, data: &[u8]) -> Result<(), PipeError> {
    let mut s = match ISO_OUT.lock(Cell::take).filter(|s| (s.addr, s.ep) == (addr, ep)) {
        Some(s) => s,
        None => {
            let max = kvm_audio::MAX_PACKET as u16;
            let e = endpoint((ep & 0x0F) as usize, false, new::EndpointType::Isochronous, max, 1);
            let pipe = iso_alloc()?.alloc_pipe(addr, &e, None).map_err(|_| PipeError::Canceled)?;
            IsoSender { addr, ep, pipe }
        }
    };
    let r = with_timeout(ISO_TIMEOUT, s.pipe.request_out(data, false)).await;
    ISO_OUT.lock(|c| c.set(Some(s)));
    r.map_or(Err(PipeError::Timeout), |r| r.map_err(pipe_error))
}

type IsoPacket = (Result<usize, PipeError>, [u8; kvm_audio::MAX_PACKET]);

/// An isochronous IN endpoint: a transfer set up in one frame takes place in the next, so each call takes the packet the
/// last call asked for and asks for another.
struct IsoReader {
    addr: u8,
    ep: u8,
    max: usize,
    pump: Pin<Box<dyn Future<Output = ()> + Send>>,
    ready: Arc<Mutex<CriticalSectionRawMutex, Cell<Option<IsoPacket>>>>,
    asked: bool,
}

/// The card's clock and its microphone.
static ISO_IN: Mutex<CriticalSectionRawMutex, RefCell<[Option<IsoReader>; 2]>> = Mutex::new(RefCell::new([None, None]));

impl IsoReader {
    fn new(addr: u8, ep: u8, max: usize) -> Result<IsoReader, PipeError> {
        let e = endpoint((ep & 0x0F) as usize, true, new::EndpointType::Isochronous, max as u16, 1);
        let mut pipe: IsoIn = iso_alloc()?.alloc_pipe(addr, &e, None).map_err(|_| PipeError::Canceled)?;
        let ready = Arc::new(Mutex::new(Cell::new(None)));
        let put = ready.clone();
        let pump = Box::pin(async move {
            let mut buf = [0u8; kvm_audio::MAX_PACKET];
            loop {
                let n = pipe.request_in(&mut buf[..max]).await.map_err(pipe_error);
                put.lock(|c: &Cell<Option<IsoPacket>>| c.set(Some((n, buf))));
                embassy_futures::yield_now().await;
            }
        });
        Ok(IsoReader { addr, ep, max, pump, ready, asked: false })
    }

    /// Lets the pump run until it has a packet; the one after it is asked for by the poll after that.
    async fn packet(&mut self) -> IsoPacket {
        poll_fn(|cx| {
            let _ = self.pump.as_mut().poll(cx);
            self.ready.lock(Cell::take).map_or(Poll::Pending, Poll::Ready)
        })
        .await
    }

    /// Asks for the next packet, unless that is done.
    async fn ask(&mut self) {
        poll_fn(|cx| {
            let _ = self.pump.as_mut().poll(cx);
            Poll::Ready(())
        })
        .await;
        self.asked = true;
    }
}

/// Closes the sound card's pipes, before its [`SoundChannels`] go. Only for the audio task, between packets.
pub fn iso_close() {
    let out = ISO_OUT.lock(Cell::take);
    let ins = ISO_IN.lock(|all| all.replace([None, None]));
    drop((out, ins));
}

/// The isochronous packet asked for by the last call (0 bytes at the first, or if none came). One caller at a time.
pub async fn iso_in(addr: u8, ep: u8, buf: &mut [u8]) -> Result<usize, PipeError> {
    let max = buf.len().min(kvm_audio::MAX_PACKET);
    let key = |r: &IsoReader| (r.addr, r.ep, r.max) == (addr, ep, max);
    // A card of its own address: the last card's endpoints are done with.
    let found = ISO_IN.lock(|all| {
        let mut all = all.borrow_mut();
        for r in all.iter_mut() {
            if r.as_ref().is_some_and(|r| r.addr != addr) {
                *r = None;
            }
        }
        all.iter_mut().find(|r| r.as_ref().is_some_and(key)).and_then(Option::take)
    });
    let mut r = match found {
        Some(r) => r,
        None => IsoReader::new(addr, ep, max)?,
    };
    let mut got = Ok(0);
    if r.asked {
        match with_timeout(ISO_IN_WAIT, r.packet()).await {
            Ok((Ok(n), data)) => {
                buf[..n].copy_from_slice(&data[..n]);
                got = Ok(n);
            }
            Ok((Err(e), _)) => got = Err(e),
            Err(_) => {}
        }
    }
    r.ask().await;
    ISO_IN.lock(|all| {
        let mut all = all.borrow_mut();
        if let Some(free) = all.iter_mut().find(|r| r.is_none()) {
            *free = Some(r);
        }
    });
    got
}
