//! Switch boxes on this computer's own USB (direct mode, link-protocol.md §12): this program is the chain's master,
//! with the same code the KVM runs (`kvm_proto::ext::master`, `kvm_core::boxes`). The window's follower thread keeps
//! them on the KVM's active host like the monitors (DDC/CI), and a press on a box's button asks the KVM to switch to the
//! host of the box's next input. A box's settings (which host each input is) are this computer's
//! ([`crate::local::LocalBox`]); a box the KVM masters keeps them in the KVM.
//!
//! A chain is found by its first box's control interface (VID:PID `1209:0002`, usage page 0xFF4B, usage 2), opened
//! with hidapi, and polled without blocking: [`Direct::pump`] every few milliseconds moves the reports both ways.

//!
//! In a browser (the web build) there is no direct mode: only the types are there, for the window's pages.

#[cfg(not(target_arch = "wasm32"))]
pub use usb_side::Direct;

use kvm_proto::ctrl::{BoxVideo, Host};
use kvm_proto::ext::Uid;

/// A box on one of this computer's chains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectBox {
    /// Its chain (an index into [`Direct::list`]'s chains, stable while the chain stays plugged in).
    pub chain: usize,
    pub hop: u8,
    pub uid: Uid,
    pub kind: u32,
    pub fw: u32,
    pub compatible: bool,
    pub video: Option<BoxVideo>,
}

/// What happened on the chains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// A box came, went, was read, or its video state changed: the list changed.
    Changed,
    /// Someone pressed the button of a box: the KVM should switch to this host.
    Switch(Host),
}

/// What the window asks of a box on this computer's USB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Select { chain: usize, hop: u8, input: u8, retrain: bool },
    Identify { chain: usize, hop: u8, seconds: u8 },
}

#[cfg(not(target_arch = "wasm32"))]
mod usb_side {
    use std::ffi::CString;

    use kvm_core::boxes::{box_video, follow_chain, next_host_on};
    use kvm_proto::ctrl::{BoxSetting, Host};
    use kvm_proto::ext::master::{Master, MasterEvent};
    use kvm_proto::ext::msg::EventKind;
    use kvm_proto::ext::usb::{self, REPORT_LEN};

    use super::{Command, DirectBox, News};
    use crate::time::{Duration, Instant};

    /// New chains are looked for this often.
    const SCAN: Duration = Duration::from_secs(2);

    struct Chain {
        path: CString,
        dev: hidapi::HidDevice,
        master: Master,
        /// Its number in the list, kept while it is plugged in.
        id: usize,
    }

    /// Every chain on this computer's USB.
    pub struct Direct {
        api: Option<hidapi::HidApi>,
        chains: Vec<Chain>,
        epoch: Instant,
        scanned: Option<Instant>,
        next_id: usize,
        /// What the boxes show: the host and its colour (from the KVM), once known.
        showing: Option<(Host, [u8; 3])>,
        selectable: Vec<Host>,
    }

    impl Default for Direct {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Direct {
        pub fn new() -> Self {
            Direct {
                api: None,
                chains: Vec::new(),
                epoch: Instant::now(),
                scanned: None,
                next_id: 0,
                showing: None,
                selectable: Vec::new(),
            }
        }

        fn now(&self) -> u32 {
            self.epoch.elapsed().as_millis() as u32
        }

        /// Opens the chains plugged in since the last look and forgets those gone (at most every [`SCAN`]). Returns
        /// whether the list changed.
        fn scan(&mut self) -> bool {
            if self.scanned.is_some_and(|t| t.elapsed() < SCAN) {
                return false;
            }
            self.scanned = Some(Instant::now());
            if self.api.is_none() {
                self.api = crate::transport::hid_api().ok();
            }
            let Some(api) = self.api.as_mut() else { return false };
            if crate::transport::hid_refresh(api).is_err() {
                return false;
            }
            let found: Vec<CString> = api
                .device_list()
                .filter(|d| {
                    d.vendor_id() == usb::VID
                        && d.product_id() == usb::PID
                        && d.usage_page() == usb::USAGE_PAGE
                        && d.usage() == usb::USAGE
                })
                .map(|d| d.path().to_owned())
                .collect();
            let before = self.chains.len();
            self.chains.retain(|c| found.contains(&c.path));
            let mut changed = self.chains.len() != before;
            let now = self.now();
            for path in found {
                if self.chains.iter().any(|c| c.path == path) {
                    continue;
                }
                let Some(api) = self.api.as_ref() else { break };
                // A box another program (or the udev rule's missing permission) keeps closed is tried again next time.
                let Ok(dev) = api.open_path(&path) else { continue };
                if dev.set_blocking_mode(false).is_err() {
                    continue;
                }
                let mut master = Master::new();
                master.attach(now);
                self.chains.push(Chain { path, dev, master, id: self.next_id });
                self.next_id += 1;
                changed = true;
            }
            changed
        }

        /// Moves the reports both ways, looks for new chains now and then, and says what happened. `settings`: the boxes'
        /// own ([`crate::local::Local::box_settings`]).
        pub fn pump(&mut self, settings: &[BoxSetting]) -> Vec<News> {
            let mut news = Vec::new();
            if self.scan() {
                news.push(News::Changed);
            }
            let now = self.now();
            let mut gone = Vec::new();
            for (k, c) in self.chains.iter_mut().enumerate() {
                let mut buf = [0u8; REPORT_LEN];
                let ok = loop {
                    match c.dev.read(&mut buf) {
                        Ok(0) => break true,
                        Ok(n) => c.master.report_in(now, &buf[..n]),
                        Err(_) => break false,
                    }
                };
                let ok = ok && {
                    let mut sent = true;
                    while let Some(r) = c.master.report_out(now) {
                        // hidapi wants the report ID first; the interface uses none.
                        let mut out = [0u8; REPORT_LEN + 1];
                        out[1..].copy_from_slice(&r);
                        if c.dev.write(&out).is_err() {
                            sent = false;
                            break;
                        }
                    }
                    sent
                };
                if !ok {
                    gone.push(k);
                }
            }
            for k in gone.into_iter().rev() {
                self.chains.remove(k);
                news.push(News::Changed);
            }
            let mut follow = false;
            for k in 0..self.chains.len() {
                while let Some(e) = self.chains[k].master.event() {
                    match e {
                        MasterEvent::Changed => {
                            follow = true;
                            news.push(News::Changed);
                        }
                        MasterEvent::Video { .. } => news.push(News::Changed),
                        MasterEvent::Input { hop, event, .. } if event.kind == EventKind::ButtonDown => {
                            let selectable = &self.selectable;
                            if let Some(h) =
                                next_host_on(&self.chains[k].master, hop, settings, |h| selectable.contains(&h))
                            {
                                news.push(News::Switch(h));
                            }
                        }
                        MasterEvent::Input { .. } => {}
                    }
                }
            }
            // A box that came (or was read) shows what the others do.
            if follow && let Some((host, led)) = self.showing {
                for c in &mut self.chains {
                    follow_chain(&mut c.master, host, led, settings);
                }
            }
            news.dedup();
            news
        }

        /// Every box shows `host` (as its settings give it an input) with `led` on its LED; `selectable`: the hosts the
        /// KVM can select now, for the boxes' buttons.
        pub fn follow(&mut self, host: Host, led: [u8; 3], selectable: &[Host], settings: &[BoxSetting]) {
            self.showing = Some((host, led));
            self.selectable = selectable.to_vec();
            for c in &mut self.chains {
                follow_chain(&mut c.master, host, led, settings);
            }
        }

        /// The boxes on every chain, chain by chain, by hop.
        pub fn list(&self) -> Vec<DirectBox> {
            self.chains
                .iter()
                .flat_map(|c| {
                    c.master.devices().iter().map(|d| DirectBox {
                        chain: c.id,
                        hop: d.hop,
                        uid: d.uid,
                        kind: d.kind,
                        fw: d.fw_version,
                        compatible: d.compatible(),
                        video: box_video(d),
                    })
                })
                .collect()
        }

        fn master(&mut self, chain: usize) -> Option<&mut Master> {
            self.chains.iter_mut().find(|c| c.id == chain).map(|c| &mut c.master)
        }

        /// The box at `chain`, `hop` selects `input` (`ext::msg::NO_INPUT`: none).
        pub fn select(&mut self, chain: usize, hop: u8, input: u8, retrain: bool) -> bool {
            self.master(chain).is_some_and(|m| m.select(hop, input, retrain))
        }

        /// The box at `chain`, `hop` blinks its LED for `seconds` (0: stops).
        pub fn identify(&mut self, chain: usize, hop: u8, seconds: u8) -> bool {
            self.master(chain).is_some_and(|m| m.identify(hop, seconds))
        }

        /// Pumps for up to `wait`, until every box found is read (the command line's one-off use).
        pub fn settle(&mut self, wait: Duration, settings: &[BoxSetting]) {
            let until = Instant::now() + wait;
            self.scanned = None;
            while Instant::now() < until {
                self.pump(settings);
                let ready = self.chains.iter().all(|c| c.master.devices().iter().all(|d| d.ready()));
                if !self.chains.is_empty() && ready && self.chains.iter().all(|c| !c.master.devices().is_empty()) {
                    break;
                }
                crate::time::sleep(Duration::from_millis(5));
            }
        }

        /// Carries out the window's command.
        pub fn command(&mut self, c: Command) -> bool {
            match c {
                Command::Select { chain, hop, input, retrain } => self.select(chain, hop, input, retrain),
                Command::Identify { chain, hop, seconds } => self.identify(chain, hop, seconds),
            }
        }

        /// Pumps for `d` (a command sent, its answer taken).
        pub fn run_for(&mut self, d: Duration, settings: &[BoxSetting]) {
            let until = Instant::now() + d;
            while Instant::now() < until {
                self.pump(settings);
                crate::time::sleep(Duration::from_millis(5));
            }
        }
    }
}
