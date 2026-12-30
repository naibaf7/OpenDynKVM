//! Screen hop (design.md §4 "Screen hop", software.md §4.14): the KVM moves the pointer itself, across an arrangement
//! of its hosts' screens (both PCs', and the Bluetooth hosts'), and switches to another host when the pointer is pushed
//! across an edge onto one of its screens.
//!
//! - **Arrangement:** up to [`MAX_SCREENS`] screens, each a host's, placed freely in one plane of *logical* pixels (a
//!   screen at 150 % scaling takes two thirds of its pixels each way). The pointer lives in that plane. The KVM keeps
//!   several arrangements; the active profile's is the one in use.
//! - **Edges:** an edge onto the same host's next screen in that direction lets the pointer through (across a gap too).
//!   An edge onto another host's screen holds it until it was pushed [`Rules::resistance`] pixels further (a pause
//!   starts the push over), never near the screen's corners ([`Rules::corner`]), never while a button is held, and
//!   only to a host that is ready. Any other edge is a wall.
//! - **Screens off for hop** ([`Screen::off`]): a PC's screen that another PC shows on (a monitor cabled to both). It
//!   stands where that PC's screen does; the pointer never goes onto it, but its PC's desktop still includes it.
//! - **Reports:** what the active host gets is an absolute position, mapped onto its screens as it maps the absolute
//!   pointer ([`Map`]): across all of them, those off for hop included (Linux), or onto its main screen only
//!   (Windows), whose other screens the KVM reaches with relative motion from where it last put the cursor (counts
//!   for the host's own acceleration where it accelerates, [`Raw`]), or onto the display its cursor is on (macOS),
//!   whose cursor the KVM takes onto another display itself: onto the edge of the one it is on, a push of
//!   [`DISPLAY_PUSH`] across, and, once macOS has it there ([`CROSS_MS`]), absolutely again. A host's
//!   desktop counts physical pixels (Windows, X11) or logical ones (Wayland, [`Units`]), which decides how a screen's
//!   arrangement size relates to its place there. A Bluetooth host that takes no absolute pointer ([`Map::relative`])
//!   gets relative motion only: when the pointer comes onto it, its cursor is pushed into the top-left corner of its
//!   desktop first, and wherever the KVM holds the pointer at an edge, the push goes on to the host, whose cursor then
//!   meets that edge too: where its own acceleration differs from the KVM's, it drifts no further than the next edge.
//! - **Placed by the PC** ([`Map::placed`], protocol 10): where a PC's host software asked to place the cursor itself,
//!   the screens it named get the position in the PC's own pixels ([`Report::Place`]) instead of relative motion (or,
//!   with [`Placement::All`], of any pointer report): exactly there, whatever the PC's acceleration. Optional: without
//!   the host software, or once its lease ran out, the PC's mapping alone as above.
//! - **Acceleration:** the PCs don't accelerate an absolute pointer, so the KVM does ([`Accelerator`]): flat, the curve
//!   of Windows' "Enhance pointer precision", or libinput's adaptive profile, with the speed measured over the last
//!   reports as libinput measures it.

use heapless::Vec;
use kvm_proto::ctrl::{Accel, HOSTS, Host, MAX_SCREENS, Mapping, Placement, Screen, Units};

pub use kvm_hid::normalized::ABS_MAX;

/// An arrangement's screen slots.
pub type Layout = [Screen; MAX_SCREENS];

/// The push into a relative host's top-left corner (its pixels, before its own acceleration): further than any desktop.
pub const PARK: i32 = 30_000;

/// The relative push that takes a Mac's cursor from the edge of one display across onto the next
/// ([`Mapping::CursorScreen`]), in counts, before macOS's acceleration: well over the edge however slow its curve is
/// at the start, and still far short of a display's width. On the first Mac (Bluetooth, macOS 27, 2026-12-30) it took
/// the cursor 69 points each way, through a corner too.
pub const DISPLAY_PUSH: i32 = 50;

/// A second, shorter push right after it, for when macOS swallowed the first: one didn't show at all, and the pointer
/// then stayed on the display left until the next crossing (first Mac, 0.1.90, 2026-12-30). From the edge it is enough
/// to get across; where the first one worked, it only goes a little further. DeskHop pushes five times for the same
/// reason. Over Bluetooth it goes once the first has arrived.
pub const DISPLAY_PUSH_AGAIN: i32 = 20;

/// How far from the ends of the edge two displays share the cursor crosses it, in the Mac's points, where the edge is
/// long enough: away from the corners, which macOS may have an action on.
const SEAM_MARGIN: f32 = 8.0;

/// How long after that push the next position waits. macOS puts a position on the display it has the cursor on, and
/// it doesn't know of the push yet when both come together: the position then landed on the display left, at its far
/// side, as if the pointer wrapped around (first Mac, over Bluetooth, 2026-12-30: the crossings where no push showed
/// before the position; those with 9 and 21 ms between them were right). Over Bluetooth the module besides waits until
/// the push has arrived (`link::bt::BtMsg::Settle`): its link may hold both back and send them in one go.
pub const CROSS_MS: u32 = 20;

/// A push against an edge to the other PC that pauses this long starts over.
pub const PUSH_PAUSE_MS: u32 = 400;
/// The PC's own cursor position ([`Pointer::sync`]) counts only once the KVM hasn't moved the pointer for this long.
pub const SYNC_QUIET_MS: u32 = 150;
/// Screens may overlap this much (logical pixels) and still be neighbours.
const OVERLAP: f32 = 8.0;

/// What the active host needs sent for the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Report {
    /// The absolute position, 0–[`ABS_MAX`] each way.
    Abs([u16; 2]),
    /// Relative motion, in the host's pixels: a screen the host maps no absolute position onto, or a host that takes
    /// relative motion only.
    Rel([i32; 2]),
    /// The cursor's place in the host's own pixels, for its host software to put it there ([`Map::placed`]).
    Place([i32; 2]),
    /// No motion now: the cursor is on its way onto another display ([`CROSS_MS`]), and [`Pointer::settle`] places it.
    Hold,
}

pub type Reports = Vec<Report, 3>;

/// How a host takes the pointer: where it spreads 0–[`ABS_MAX`], what its desktop coordinates count, and whether it
/// takes an absolute pointer at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Map {
    pub mapping: Mapping,
    pub units: Units,
    /// Relative motion only (a Bluetooth host set to `BtPointer::Relative`).
    pub relative: bool,
    /// The screens the host's software places the cursor on itself (a PC whose `PlaceCursor` lease holds).
    pub placed: Placement,
}

impl Map {
    pub const DESKTOP: Map =
        Map { mapping: Mapping::Desktop, units: Units::Physical, relative: false, placed: Placement::Off };
    pub const MAIN_SCREEN: Map = Map { mapping: Mapping::MainScreen, ..Map::DESKTOP };
    pub const CURSOR_SCREEN: Map = Map { mapping: Mapping::CursorScreen, units: Units::Logical, ..Map::DESKTOP };
    pub const RELATIVE: Map = Map { relative: true, ..Map::DESKTOP };
}

/// What the edges allow at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub resistance: u16,
    pub corner: u16,
    /// A mouse button is held: the edges to other hosts hold (a drag stays on its host).
    pub buttons: bool,
    /// The hosts the pointer may hop to (by [`Host::index`]): a PC connected, awake and in report protocol, a Bluetooth
    /// host connected and subscribed.
    pub open: [bool; HOSTS],
    pub maps: [Map; HOSTS],
    /// The mouse's own counts for this motion, where the host accelerates relative motion itself (`hop-accel` other
    /// than flat: Windows' "Enhance pointer precision", libinput). None: unaccelerated motion (mouse keys), or a host
    /// that doesn't accelerate (flat).
    pub raw: Option<Raw>,
}

/// A motion's counts as the mouse sent them, and the curve the host accelerates them with (taken to be the KVM's own,
/// `hop-accel` and `hop-speed`). On a screen reached with relative motion the host gets counts that its curve takes as
/// far as the KVM's took the pointer, in that screen's own pixels ([`Accelerator::counts_for`]): at 100 % the counts
/// themselves, at 200 % (two of its pixels per logical one) more, and less than twice as many, as the curve is steeper
/// faster. Until 0.1.24 the KVM's accelerated motion went and was accelerated again: the cursor ran about twice as fast
/// as the pointer on a 2880×1800 screen at 200 %; the counts alone (0.1.25) got it only half way, as Windows' curve
/// counts its physical pixels (first board, 2026-11-16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Raw {
    pub counts: [i32; 2],
    pub accel: Accel,
    pub speed: i8,
}

/// The outcome of a motion.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    /// For the active host, in order (empty: the pointer didn't move).
    pub reports: Reports,
    /// The pointer was pushed across onto this host's screen: switch to it, then send [`Pointer::here`].
    pub hop: Option<Host>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    min: [f32; 2],
    /// Exclusive: the last pixel is `max - 1`.
    max: [f32; 2],
}

fn rect(s: &Screen) -> Rect {
    let [w, h] = s.size();
    let min = [s.at[0] as f32, s.at[1] as f32];
    Rect { min, max: [min[0] + w.max(1) as f32, min[1] + h.max(1) as f32] }
}

/// `f32::round` and `f32::floor` need `std`; the values here are pixels, well within `i32`.
fn round(v: f32) -> f32 {
    if v >= 0.0 { (v + 0.5) as i32 as f32 } else { -((0.5 - v) as i32 as f32) }
}

fn floor(v: f32) -> f32 {
    let t = v as i32 as f32;
    if t > v { t - 1.0 } else { t }
}

fn in_span(v: f32, min: f32, max: f32) -> bool {
    v >= min && v <= max - 1.0
}

fn clamp_in(v: f32, min: f32, max: f32) -> f32 {
    v.clamp(min, (max - 1.0).max(min))
}

/// A screen of `host` the pointer goes onto: not off for hop.
fn usable(s: &Screen, host: Host) -> bool {
    s.host == Some(host) && s.is_valid() && !s.off
}

/// The host's screens the pointer goes onto, by slot.
fn screens_of(layout: &Layout, host: Host) -> impl Iterator<Item = (usize, &Screen)> {
    layout.iter().enumerate().filter(move |(_, s)| usable(s, host))
}

/// All the host's screens, those off for hop included: its desktop.
fn desktop_of(layout: &Layout, host: Host) -> impl Iterator<Item = (usize, &Screen)> {
    layout.iter().enumerate().filter(move |(_, s)| s.host == Some(host) && s.is_valid())
}

/// Whether `host`'s own desktop ends at screen `slot`'s edge along `axis` in `dir`: none of its screens (those off for
/// hop included) lies beyond that edge, across from it. A cursor pushed there stops by itself.
fn desktop_ends(layout: &Layout, host: Host, slot: usize, axis: usize, dir: i8, units: Units) -> bool {
    let (min, max) = desk_rect(&layout[slot], units);
    let o = 1 - axis;
    !desktop_of(layout, host).any(|(i, s)| {
        let (a, b) = desk_rect(s, units);
        let beyond = if dir > 0 { a[axis] >= max[axis] - 1.0 } else { b[axis] <= min[axis] + 1.0 };
        i != slot && beyond && a[o] < max[o] && b[o] > min[o]
    })
}

/// Whether `host` has a screen in the arrangement that the pointer goes onto.
pub fn has_screens(layout: &Layout, host: Host) -> bool {
    screens_of(layout, host).next().is_some()
}

/// The host's main screen: the one at 0,0 of its own arrangement (where Windows puts it), else its first; off for hop
/// or not, as it is the host's.
pub fn main_screen(layout: &Layout, host: Host) -> Option<usize> {
    desktop_of(layout, host).find(|(_, s)| s.desk == [0, 0]).or_else(|| desktop_of(layout, host).next()).map(|(i, _)| i)
}

/// Where the pointer goes on `host` when it isn't found where it was left: its main screen, or its first that isn't
/// off for hop.
fn entry_screen(layout: &Layout, host: Host) -> Option<usize> {
    main_screen(layout, host)
        .filter(|&m| usable(&layout[m], host))
        .or_else(|| screens_of(layout, host).next().map(|(i, _)| i))
}

/// Where `p` (arrangement) is on the PC's desktop, on screen `s`, in the desktop's units.
fn desk_of(s: &Screen, p: [f32; 2], units: Units) -> [f32; 2] {
    let k = s.desk_per_logical(units);
    [s.desk[0] as f32 + (p[0] - s.at[0] as f32) * k, s.desk[1] as f32 + (p[1] - s.at[1] as f32) * k]
}

/// What a screen covers on its PC's desktop: (top-left, bottom-right exclusive), in the desktop's units.
fn desk_rect(s: &Screen, units: Units) -> ([f32; 2], [f32; 2]) {
    let min = [s.desk[0] as f32, s.desk[1] as f32];
    let [w, h] = s.desk_size(units);
    (min, [min[0] + w as f32, min[1] + h as f32])
}

/// The host's screen (those off for hop included) that `desk` (its own pixels) is on.
fn display_at(layout: &Layout, host: Host, desk: [f32; 2], units: Units) -> Option<usize> {
    desktop_of(layout, host)
        .find(|(_, s)| {
            let (min, max) = desk_rect(s, units);
            in_span(desk[0], min[0], max[0]) && in_span(desk[1], min[1], max[1])
        })
        .map(|(i, _)| i)
}

/// Where a cursor on screen `on` gets straight across onto screen `to`, where the two touch on their host's desktop:
/// the point of `on`'s edge nearest to `desk` that has `to` beyond it, away from that stretch's ends
/// ([`SEAM_MARGIN`]), and the direction across. None where they don't touch along an edge (at a corner at most).
fn seam(layout: &Layout, on: usize, to: usize, desk: [f32; 2], units: Units) -> Option<([f32; 2], [i32; 2])> {
    let ((a0, a1), (b0, b1)) = (desk_rect(&layout[on], units), desk_rect(&layout[to], units));
    (0..2).find_map(|axis| {
        // Logical sizes at a fractional scaling are rounded by the system: a pixel of slack.
        let dir = if (b0[axis] - a1[axis]).abs() <= 1.0 {
            1
        } else if (b1[axis] - a0[axis]).abs() <= 1.0 {
            -1
        } else {
            return None;
        };
        let o = 1 - axis;
        let (min, max) = (a0[o].max(b0[o]), a1[o].min(b1[o]) - 1.0);
        if max < min {
            return None;
        }
        let margin = SEAM_MARGIN.min((max - min) / 2.0);
        let mut edge = [0.0; 2];
        edge[axis] = if dir > 0 { a1[axis] - 1.0 } else { a0[axis] };
        edge[o] = desk[o].clamp(min + margin, max - margin);
        let mut across = [0; 2];
        across[axis] = dir;
        Some((edge, across))
    })
}

/// What 0–[`ABS_MAX`] spans on `host`, on its desktop: its main screen (Windows), or the bounding box of all its
/// screens, those off for hop included (Linux). On a Mac the display its cursor is on, which [`Pointer::place`] knows;
/// here its main screen, where macOS starts the cursor.
fn abs_area(layout: &Layout, host: Host, map: Map) -> Option<([f32; 2], [f32; 2])> {
    match map.mapping {
        Mapping::MainScreen | Mapping::CursorScreen => {
            main_screen(layout, host).map(|m| desk_rect(&layout[m], map.units))
        }
        Mapping::Desktop => desktop_of(layout, host)
            .map(|(_, s)| desk_rect(s, map.units))
            .reduce(|(a0, a1), (b0, b1)| ([a0[0].min(b0[0]), a0[1].min(b0[1])], [a1[0].max(b1[0]), a1[1].max(b1[1])])),
    }
}

/// The absolute position of `desk` (the PC's own pixels) within `area`.
fn to_abs(desk: [f32; 2], (min, max): ([f32; 2], [f32; 2])) -> [u16; 2] {
    core::array::from_fn(|a| {
        let span = (max[a] - min[a] - 1.0).max(1.0);
        let v = (desk[a] - min[a]) / span * ABS_MAX as f32 + 0.5;
        v.clamp(0.0, ABS_MAX as f32) as u16
    })
}

/// The next screen from `slot` in direction `dir` along `axis`, among those that span `across` on the other axis:
/// the nearest, however far (a gap between screens is jumped).
fn neighbour(layout: &Layout, slot: usize, axis: usize, dir: i8, across: f32) -> Option<usize> {
    let r = rect(&layout[slot]);
    let o = 1 - axis;
    let mut best: Option<(usize, f32)> = None;
    for (i, s) in layout.iter().enumerate() {
        if i == slot || s.host.is_none() || !s.is_valid() || s.off {
            continue;
        }
        let n = rect(s);
        if !in_span(across, n.min[o], n.max[o]) {
            continue;
        }
        let gap = if dir > 0 { n.min[axis] - r.max[axis] } else { r.min[axis] - n.max[axis] };
        if gap >= -OVERLAP && best.is_none_or(|(_, g)| gap < g) {
            best = Some((i, gap));
        }
    }
    best.map(|(i, _)| i)
}

/// The pointer of screen hop.
#[derive(Debug, Clone)]
pub struct Pointer {
    /// In the arrangement, on screen `slot`.
    pos: [f32; 2],
    slot: Option<usize>,
    /// Where the pointer was left on each host.
    left: [Option<[f32; 2]>; HOSTS],
    /// Where each host's own cursor is as far as the KVM knows (its own pixels): after an absolute report exactly there.
    cursor: [Option<[f32; 2]>; HOSTS],
    /// The fraction of a count not yet sent to a host that accelerates ([`Raw`]), each way.
    rest: [f32; 2],
    push: f32,
    /// The edge pushed against: slot, axis, direction.
    push_edge: Option<(usize, usize, i8)>,
    push_at: u32,
    moved_at: Option<u32>,
    /// The time, as the engine last said it.
    clock: u32,
    /// A Mac whose cursor was just pushed onto another display, and until when its next position waits ([`CROSS_MS`]).
    crossing: Option<(Host, u32)>,
    /// Pushes onto a Bluetooth host's display that its module isn't told of yet ([`Pointer::take_pushed`]).
    pushed: u8,
    pub accel: Accelerator,
}

impl Default for Pointer {
    fn default() -> Self {
        Self::NEW
    }
}

impl Pointer {
    pub const NEW: Pointer = Pointer {
        pos: [0.0; 2],
        slot: None,
        left: [None; HOSTS],
        cursor: [None; HOSTS],
        rest: [0.0; 2],
        push: 0.0,
        push_edge: None,
        push_at: 0,
        moved_at: None,
        clock: 0,
        crossing: None,
        pushed: 0,
        accel: Accelerator::NEW,
    };

    /// Where the pointer is in the arrangement (logical pixels).
    pub fn position(&self) -> [i16; 2] {
        self.pos.map(|v| round(v).clamp(i16::MIN as f32, i16::MAX as f32) as i16)
    }

    /// The screen slot the pointer is on.
    pub fn screen(&self) -> Option<usize> {
        self.slot
    }

    /// Where the pointer is on `host` (logical pixels): where it is, or where it goes when it first moves there.
    pub fn position_on(&self, layout: &Layout, host: Host) -> [i16; 2] {
        let mut p = self.clone();
        p.on(layout, host);
        p.position()
    }

    /// Where the host's cursor is is no longer known: the PC was reset or re-enumerated, or the input goes to a host
    /// that takes relative motion only (its cursor is parked in its corner again on the way in).
    pub fn forget_cursor(&mut self, host: Host) {
        self.cursor[host.index()] = None;
        self.crossing = self.crossing.filter(|(h, _)| *h != host);
    }

    /// Whether the relative report just sent was a push onto another display of a Bluetooth host: once for each.
    pub fn take_pushed(&mut self) -> bool {
        let pushed = self.pushed > 0;
        self.pushed = self.pushed.saturating_sub(1);
        pushed
    }

    /// When [`Pointer::settle`] has something to do.
    pub fn settles_at(&self) -> Option<u32> {
        self.crossing.map(|(_, until)| until)
    }

    /// The time is `now`. Once a Mac's cursor has had its time to get onto another display ([`CROSS_MS`]): the reports
    /// that put it where the pointer is meanwhile. None while a button is held on a Mac that drags by relative motion,
    /// or once its host software places the cursor: their next motion goes on by itself.
    pub fn settle(&mut self, layout: &Layout, host: Host, map: Map, now: u32) -> Reports {
        self.clock = now;
        match self.crossing {
            Some((h, until)) if now.wrapping_sub(until) as i32 >= 0 => {
                self.crossing = None;
                if h == host && map.mapping == Mapping::CursorScreen && !map.relative && map.placed == Placement::Off {
                    return self.here(layout, host, map);
                }
                Reports::new()
            }
            _ => Reports::new(),
        }
    }

    /// Whether the KVM last heard or put the host's cursor right at `desk` (its own pixels).
    pub fn has_cursor_at(&self, host: Host, desk: [i16; 2]) -> bool {
        self.cursor[host.index()] == Some(desk.map(|v| v as f32))
    }

    /// Whether the KVM hasn't moved the pointer for `ms`.
    pub fn rested(&self, now: u32, ms: u32) -> bool {
        self.moved_at.is_none_or(|t| now.wrapping_sub(t) >= ms)
    }

    /// Whether the KVM knows where the host's cursor is.
    pub fn knows_cursor(&self, host: Host) -> bool {
        self.cursor[host.index()].is_some()
    }

    /// Every host's cursor and place: another arrangement is in use.
    pub fn forget_all(&mut self) {
        let accel = self.accel.clone();
        *self = Pointer { accel, ..Pointer::NEW };
    }

    fn reset_push(&mut self) {
        self.push = 0.0;
        self.push_edge = None;
    }

    /// Leaves `host` (a switch away from it): the pointer is found there again on return.
    pub fn leave(&mut self, layout: &Layout, host: Host) {
        if self.slot.is_some_and(|i| usable(&layout[i], host)) {
            self.left[host.index()] = Some(self.pos);
        }
        self.reset_push();
        self.rest = [0.0; 2];
        self.crossing = None;
    }

    /// Puts the pointer on `host` (a switch to it): where it was left there, or in the middle of its main screen.
    pub fn enter(&mut self, layout: &Layout, host: Host) {
        self.reset_push();
        if let Some(p) = self.left[host.index()]
            && let Some((i, _)) = screens_of(layout, host).find(|(_, s)| {
                let r = rect(s);
                in_span(p[0], r.min[0], r.max[0]) && in_span(p[1], r.min[1], r.max[1])
            })
        {
            self.pos = p;
            self.slot = Some(i);
            return;
        }
        self.slot = entry_screen(layout, host);
        if let Some(i) = self.slot {
            let r = rect(&layout[i]);
            self.pos = [floor((r.min[0] + r.max[0]) / 2.0), floor((r.min[1] + r.max[1]) / 2.0)];
        }
    }

    /// The screen the pointer is on, on `host`: the one it is on, kept inside it, or where [`Pointer::enter`] puts it.
    fn on(&mut self, layout: &Layout, host: Host) -> Option<usize> {
        match self.slot {
            Some(i) if usable(&layout[i], host) => {
                let r = rect(&layout[i]);
                self.pos = [clamp_in(self.pos[0], r.min[0], r.max[0]), clamp_in(self.pos[1], r.min[1], r.max[1])];
                Some(i)
            }
            _ => {
                self.enter(layout, host);
                self.slot
            }
        }
    }

    /// The reports that put `host`'s cursor where the pointer is.
    pub fn here(&mut self, layout: &Layout, host: Host, map: Map) -> Reports {
        self.place(layout, host, map, None)
    }

    /// [`Pointer::here`], after a motion of `raw` counts ([`Rules::raw`]): on a screen reached with relative motion,
    /// where the host's cursor is known, those counts go instead of the difference.
    fn place(&mut self, layout: &Layout, host: Host, map: Map, raw: Option<[i32; 2]>) -> Reports {
        let mut out = Reports::new();
        let Some(slot) = self.on(layout, host) else { return out };
        let s = &layout[slot];
        let desk = desk_of(s, self.pos, map.units);
        let to_px = |d: [f32; 2]| d.map(round);
        let h = host.index();
        let raw = raw.filter(|_| self.cursor[h].is_some());
        if map.relative {
            // Relative motion only: from where its cursor is as far as the KVM knows; where that isn't known, push it
            // into the top-left corner of its desktop first.
            let from = match self.cursor[h] {
                Some(c) => c,
                None => {
                    let Some((min, _)) = abs_area(layout, host, Map { mapping: Mapping::Desktop, ..map }) else {
                        return out;
                    };
                    let _ = out.push(Report::Rel([-PARK, -PARK]));
                    to_px(min)
                }
            };
            let target = to_px(desk);
            let d = raw.unwrap_or([(target[0] - from[0]) as i32, (target[1] - from[1]) as i32]);
            let _ = out.push(Report::Rel(d));
            self.cursor[h] = Some(target);
            return out;
        }
        let absolute = map.mapping != Mapping::MainScreen || main_screen(layout, host) == Some(slot);
        let placed = match map.placed {
            Placement::Off => false,
            Placement::Others => !absolute,
            Placement::All => true,
        };
        if placed {
            // Its software puts the cursor exactly there.
            let target = to_px(desk);
            let _ = out.push(Report::Place([target[0] as i32, target[1] as i32]));
            self.cursor[h] = Some(target);
            self.rest = [0.0; 2];
            return out;
        }
        if map.mapping == Mapping::CursorScreen {
            return self.place_on_display(layout, host, map, slot, desk);
        }
        if absolute {
            if let Some(area) = abs_area(layout, host, map) {
                let _ = out.push(Report::Abs(to_abs(desk, area)));
                self.cursor[h] = Some(to_px(desk));
                self.rest = [0.0; 2];
            }
            return out;
        }
        // A screen the host maps nothing onto: move its cursor there from where it is. Where that isn't known, first
        // put it on the main screen, at the point nearest to where it goes.
        let from = match self.cursor[h] {
            Some(c) => c,
            None => {
                let Some(m) = main_screen(layout, host) else { return out };
                let (min, max) = desk_rect(&layout[m], map.units);
                let edge = to_px([clamp_in(desk[0], min[0], max[0]), clamp_in(desk[1], min[1], max[1])]);
                let _ = out.push(Report::Abs(to_abs(edge, (min, max))));
                edge
            }
        };
        let target = to_px(desk);
        let d = raw.unwrap_or([(target[0] - from[0]) as i32, (target[1] - from[1]) as i32]);
        let _ = out.push(Report::Rel(d));
        self.cursor[h] = Some(target);
        out
    }

    /// [`Pointer::place`] on a host that maps the absolute pointer onto the display its cursor is on (macOS): there
    /// at once where the cursor is on screen `slot` already; otherwise onto the edge of the display it is on, where
    /// `slot` is right beyond it ([`seam`]; at the point nearest to `desk` where they don't touch), and a push of
    /// [`DISPLAY_PUSH`] across that edge, and another ([`DISPLAY_PUSH_AGAIN`]). Then nothing for [`CROSS_MS`], and
    /// [`Pointer::settle`] puts it onto `desk` where the display beyond is `slot`, and on across the next edge
    /// otherwise. Where the cursor is isn't known (after a reset), it is taken to be on the main
    /// screen, where macOS starts it; its host software's `PointerAt` corrects that ([`Pointer::sync`]).
    fn place_on_display(&mut self, layout: &Layout, host: Host, map: Map, slot: usize, desk: [f32; 2]) -> Reports {
        let mut out = Reports::new();
        let h = host.index();
        if self.crossing.is_some_and(|(c, until)| c == host && (self.clock.wrapping_sub(until) as i32) < 0) {
            let _ = out.push(Report::Hold);
            return out;
        }
        self.crossing = None;
        let on =
            self.cursor[h].and_then(|c| display_at(layout, host, c, map.units)).or_else(|| main_screen(layout, host));
        let Some(on) = on else { return out };
        let nearest = |i: usize| {
            let (min, max) = desk_rect(&layout[i], map.units);
            let p = [clamp_in(desk[0], min[0], max[0]), clamp_in(desk[1], min[1], max[1])].map(round);
            (p, (min, max))
        };
        self.rest = [0.0; 2];
        if on != slot {
            let (edge, dir, area) = match seam(layout, on, slot, desk, map.units) {
                Some((edge, dir)) => (edge.map(round), dir, desk_rect(&layout[on], map.units)),
                None => {
                    let (edge, area) = nearest(on);
                    let dir = [0, 1].map(|a| (desk[a] - edge[a]).signum() as i32 * (desk[a] != edge[a]) as i32);
                    (edge, dir, area)
                }
            };
            let _ = out.push(Report::Abs(to_abs(edge, area)));
            let _ = out.push(Report::Rel(dir.map(|d| d * DISPLAY_PUSH)));
            let _ = out.push(Report::Rel(dir.map(|d| d * DISPLAY_PUSH_AGAIN)));
            // The display beyond that edge point: the one the push takes the cursor onto. None beyond it (the
            // arrangement isn't the Mac's own): taken to have gone across all the same.
            let beyond = [edge[0] + dir[0] as f32, edge[1] + dir[1] as f32];
            let to = display_at(layout, host, beyond, map.units).unwrap_or(slot);
            self.cursor[h] = Some(nearest(to).0);
            self.crossing = Some((host, self.clock.wrapping_add(CROSS_MS)));
            self.pushed = if host.as_pc().is_none() { 2 } else { 0 };
            return out;
        }
        let (at, area) = nearest(slot);
        let _ = out.push(Report::Abs(to_abs(at, area)));
        self.cursor[h] = Some(at);
        out
    }

    /// Moves the pointer by `d` (logical pixels, accelerated) on `host`, the active host.
    pub fn motion(&mut self, layout: &Layout, host: Host, d: [f32; 2], now: u32, rules: &Rules) -> Step {
        let mut step = Step::default();
        self.clock = now;
        let Some(mut slot) = self.on(layout, host) else { return step };
        if d == [0.0, 0.0] {
            return step;
        }
        self.moved_at = Some(now);
        // What the KVM held back at an edge (logical pixels): a host that takes relative motion only gets it too, so its
        // cursor meets the edge where the pointer is.
        let mut held = [0.0f32; 2];
        // Held at an edge where the host's own desktop ends too: its cursor stops there by itself.
        let mut ends = [false; 2];
        let units = rules.maps[host.index()].units;
        for axis in 0..2 {
            let delta = d[axis];
            if delta == 0.0 {
                continue;
            }
            let o = 1 - axis;
            let r = rect(&layout[slot]);
            let dir: i8 = if delta > 0.0 { 1 } else { -1 };
            let target = self.pos[axis] + delta;
            if in_span(target, r.min[axis], r.max[axis]) {
                self.pos[axis] = target;
                if self.push_edge.is_some_and(|(_, a, pd)| a == axis && pd != dir) {
                    self.reset_push();
                }
                continue;
            }
            let edge = if dir > 0 { r.max[axis] - 1.0 } else { r.min[axis] };
            let over = (target - edge).abs();
            let across = self.pos[o];
            self.pos[axis] = edge;
            let Some(n) = neighbour(layout, slot, axis, dir, across) else {
                self.reset_push();
                held[axis] = dir as f32 * over;
                ends[axis] = desktop_ends(layout, host, slot, axis, dir, units);
                continue;
            };
            let nr = rect(&layout[n]);
            let to = layout[n].host.unwrap_or(host);
            if to == host {
                // The host's own next screen: on, by what was left of the motion.
                let entry = if dir > 0 { nr.min[axis] + over - 1.0 } else { nr.max[axis] - over };
                self.pos[axis] = clamp_in(entry, nr.min[axis], nr.max[axis]);
                self.pos[o] = clamp_in(across, nr.min[o], nr.max[o]);
                slot = n;
                self.slot = Some(n);
                self.reset_push();
                continue;
            }
            let corner = rules.corner as f32;
            let near_corner = across - r.min[o] < corner || r.max[o] - 1.0 - across < corner;
            if rules.buttons || !rules.open[to.index()] || near_corner {
                self.reset_push();
                held[axis] = dir as f32 * over;
                ends[axis] = desktop_ends(layout, host, slot, axis, dir, units);
                continue;
            }
            let key = (slot, axis, dir);
            if self.push_edge != Some(key) || now.wrapping_sub(self.push_at) > PUSH_PAUSE_MS {
                self.push = 0.0;
            }
            self.push_edge = Some(key);
            self.push_at = now;
            self.push += over;
            if self.push < rules.resistance as f32 {
                held[axis] = dir as f32 * over;
                ends[axis] = desktop_ends(layout, host, slot, axis, dir, units);
                continue;
            }
            // Over: the host left keeps its cursor at the edge, the other gets the pointer at the same place along it.
            step.reports = self.here(layout, host, rules.maps[host.index()]);
            self.leave(layout, host);
            let mut p = self.pos;
            p[axis] = if dir > 0 { nr.min[axis] } else { nr.max[axis] - 1.0 };
            p[o] = clamp_in(across, nr.min[o], nr.max[o]);
            self.pos = p;
            self.slot = Some(n);
            step.hop = Some(to);
            return step;
        }
        let map = rules.maps[host.index()];
        // The counts for a host that accelerates: a relative host's whole (what the KVM held back at an edge goes on
        // to it, below), a PC's less what the KVM held back, so its cursor stops at the wall the pointer met.
        let k = self.slot.map_or(1.0, |i| layout[i].desk_per_logical(map.units));
        let raw = rules.raw.map(|r| {
            let c = self.accel.counts_for(r.counts, k, r.accel, r.speed);
            let rest = self.rest;
            let out: [i32; 2] = core::array::from_fn(|a| {
                // Held where the host's desktop goes on: less what was held, so its cursor stops at the pointer's wall.
                // Where it ends there too, the whole, so the cursor meets that edge even where the host's curve took it
                // less far than the KVM's (a fast motion): until 0.1.25 it stopped short of it.
                let moved = if map.relative || d[a] == 0.0 || ends[a] { 1.0 } else { (d[a] - held[a]) / d[a] };
                let v = c[a] * moved + rest[a];
                let n = round(v);
                self.rest[a] = v - n;
                n as i32
            });
            out
        });
        let counts_went = raw.is_some() && self.cursor[host.index()].is_some();
        step.reports = self.place(layout, host, map, raw);
        if map.relative
            && held != [0.0, 0.0]
            && !counts_went
            && let Some(i) = self.slot
        {
            let k = layout[i].desk_per_logical(map.units);
            let push = held.map(|v| round(v * k) as i32);
            match step.reports.last_mut() {
                Some(Report::Rel(r)) => *r = [r[0] + push[0], r[1] + push[1]],
                _ => {
                    let _ = step.reports.push(Report::Rel(push));
                }
            }
        }
        step
    }

    /// `host`'s own cursor is at `desk` (its own pixels; `PointerAt`, from a PC's host software): taken over once the
    /// KVM hasn't moved the pointer for [`SYNC_QUIET_MS`] (a touchpad, a program or the PC's acceleration moved it).
    /// Returns whether it was.
    pub fn sync(&mut self, layout: &Layout, host: Host, map: Map, desk: [i16; 2], now: u32, active: bool) -> bool {
        if !self.rested(now, SYNC_QUIET_MS) {
            return false;
        }
        let d = [desk[0] as f32, desk[1] as f32];
        let Some((i, s)) = desktop_of(layout, host).find(|(_, s)| {
            let (min, max) = desk_rect(s, map.units);
            in_span(d[0], min[0], max[0]) && in_span(d[1], min[1], max[1])
        }) else {
            return false;
        };
        self.cursor[host.index()] = Some(d);
        // On a screen off for hop (one another PC shows on): where the cursor is, but no place for the pointer.
        if s.off {
            return false;
        }
        let k = 1.0 / s.desk_per_logical(map.units);
        let p = [s.at[0] as f32 + (d[0] - s.desk[0] as f32) * k, s.at[1] as f32 + (d[1] - s.desk[1] as f32) * k];
        if active {
            if self.slot == Some(i) && (p[0] - self.pos[0]).abs() < 1.5 && (p[1] - self.pos[1]).abs() < 1.5 {
                return false;
            }
            self.pos = p;
            self.slot = Some(i);
            self.reset_push();
        } else {
            self.left[host.index()] = Some(p);
        }
        true
    }
}

// ── acceleration ─────────────────────────────────────────────────────────────

const TRACKERS: usize = 16;
/// Reports older than this, or after a pause this long, don't count for the speed.
const TRACK_MS: u32 = 300;
/// The speed is measured back as far as it stays within this of the latest (counts per ms), as libinput does.
const MAX_VELOCITY_DIFF: f32 = 1.0;

/// Windows' "Enhance pointer precision" (SmoothMouseXCurve / SmoothMouseYCurve): mouse speed to pointer speed, in
/// inches per second, with Windows' assumptions of 400 counts and 96 pixels to the inch.
const CURVE_X: [f32; 5] = [0.0, 0.43, 1.25, 3.86, 40.0];
const CURVE_Y: [f32; 5] = [0.0, 1.07, 4.14, 18.98, 443.75];
const COUNTS_PER_INCH: f32 = 400.0;
const PX_PER_INCH: f32 = 96.0;
/// Windows' pointer speed slider, positions 1–20 (10 is 1:1); speed 0 is position 10.
const SLIDER: [f32; 20] = [
    0.03125, 0.0625, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0,
    3.25, 3.5,
];

#[derive(Debug, Clone, Copy, Default)]
struct Track {
    dx: i32,
    dy: i32,
    dt: u32,
    dir: u8,
}

/// Turns mouse counts into pointer pixels.
#[derive(Debug, Clone)]
pub struct Accelerator {
    tracks: [Track; TRACKERS],
    n: usize,
    next: usize,
    last_at: Option<u32>,
    last_v: f32,
}

impl Default for Accelerator {
    fn default() -> Self {
        Self::NEW
    }
}

/// The eight directions as bits (east, then clockwise with y down), with the two next to the one moved in: the speed
/// is measured back only while the direction stays within these.
fn direction(dx: i32, dy: i32) -> u8 {
    let (ax, ay) = (dx.unsigned_abs() as f32, dy.unsigned_abs() as f32);
    let tan_22_5 = 0.414_213_57;
    let octant = if ay <= ax * tan_22_5 {
        if dx > 0 { 0 } else { 4 }
    } else if ax <= ay * tan_22_5 {
        if dy > 0 { 2 } else { 6 }
    } else {
        match (dx > 0, dy > 0) {
            (true, true) => 1,
            (false, true) => 3,
            (false, false) => 5,
            (true, false) => 7,
        }
    };
    let m = 1u8 << octant;
    m | m.rotate_left(1) | m.rotate_right(1)
}

fn hypot(x: i64, y: i64) -> f32 {
    let sq = (x * x + y * y) as u64;
    (sq << 16).isqrt() as f32 / 256.0
}

fn slider(speed: i8) -> f32 {
    SLIDER[(10 + speed as i32).clamp(1, 20) as usize - 1]
}

/// Pixels per count of Windows' curve at `v` counts per ms.
fn precision(v: f32) -> f32 {
    let x = v * 1000.0 / COUNTS_PER_INCH;
    let ratio = if x <= 1e-4 {
        CURVE_Y[1] / CURVE_X[1]
    } else {
        let i = (1..CURVE_X.len() - 1).find(|i| x < CURVE_X[*i]).unwrap_or(CURVE_X.len() - 1);
        let (x0, x1, y0, y1) = (CURVE_X[i - 1], CURVE_X[i], CURVE_Y[i - 1], CURVE_Y[i]);
        (y0 + (x - x0) * (y1 - y0) / (x1 - x0)) / x
    };
    ratio * PX_PER_INCH / COUNTS_PER_INCH
}

/// libinput's adaptive profile at `v` counts per ms (counted as 1000 per inch, libinput's default) and speed setting
/// `s` (−1–1): slower below 0.07, 1:1 up to the threshold, then a straight rise to the cap.
fn adaptive(v: f32, s: f32) -> f32 {
    let threshold = (0.4 - 0.25 * s).max(0.2);
    let max = 2.0 + 1.5 * s;
    let incline = 1.1 + 0.75 * s;
    let f = if v < 0.07 {
        10.0 * v + 0.3
    } else if v < threshold {
        1.0
    } else {
        incline * (v - threshold) + 1.0
    };
    f.min(max)
}

impl Accelerator {
    pub const NEW: Accelerator = Accelerator {
        tracks: [Track { dx: 0, dy: 0, dt: 0, dir: 0 }; TRACKERS],
        n: 0,
        next: 0,
        last_at: None,
        last_v: 0.0,
    };

    /// The speed now, in counts per ms: back over the latest reports while the direction holds, within
    /// [`TRACK_MS`], and while it stays close to the latest's.
    fn velocity(&self) -> f32 {
        let (mut sx, mut sy, mut st) = (0i64, 0i64, 0u32);
        let mut dir = 0xFF;
        let (mut v, mut first) = (0.0, None);
        for k in 0..self.n {
            let t = self.tracks[(self.next + TRACKERS - 1 - k) % TRACKERS];
            if k > 0 && st + t.dt > TRACK_MS {
                break;
            }
            dir &= t.dir;
            if dir == 0 {
                break;
            }
            sx += t.dx as i64;
            sy += t.dy as i64;
            st += t.dt;
            let vt = hypot(sx, sy) / st.max(1) as f32;
            match first {
                None => first = Some(vt),
                Some(f) if (vt - f).abs() > MAX_VELOCITY_DIFF => break,
                _ => {}
            }
            v = vt;
        }
        v
    }

    /// The pixels `dx`, `dy` counts at `now` (ms) move the pointer.
    pub fn apply(&mut self, dx: i32, dy: i32, now: u32, accel: Accel, speed: i8) -> [f32; 2] {
        if dx == 0 && dy == 0 {
            return [0.0; 2];
        }
        let dt = self.last_at.map_or(TRACK_MS, |t| now.wrapping_sub(t).clamp(1, TRACK_MS));
        if dt >= TRACK_MS {
            // After a pause the speed starts over (the first report counts as slow, as in libinput).
            self.n = 0;
            self.last_v = 0.0;
        }
        self.last_at = Some(now);
        self.tracks[self.next] = Track { dx, dy, dt, dir: direction(dx, dy) };
        self.next = (self.next + 1) % TRACKERS;
        self.n = (self.n + 1).min(TRACKERS);
        let v = self.velocity();
        let gain = match accel {
            Accel::Adaptive => {
                // libinput averages the factor between the last speed and this one (Simpson's rule).
                let s = speed as f32 / 10.0;
                let last = self.last_v;
                (adaptive(v, s) + adaptive(last, s) + 4.0 * adaptive((v + last) / 2.0, s)) / 6.0
            }
            _ => gain(v, accel, speed),
        };
        self.last_v = v;
        [dx as f32 * gain, dy as f32 * gain]
    }

    /// The counts that the curve, at the speed of the last report, takes `k` times as far as `counts` (`k` its pixels
    /// per logical one): `r` times them, with r · gain(r · v) = k · gain(v). The gain never falls as the speed rises,
    /// so `r` lies between 1 and `k`; a bisection finds it.
    pub fn counts_for(&self, counts: [i32; 2], k: f32, accel: Accel, speed: i8) -> [f32; 2] {
        let v = self.last_v;
        let want = k * gain(v, accel, speed);
        let (mut lo, mut hi) = (k.min(1.0), k.max(1.0));
        for _ in 0..24 {
            let r = (lo + hi) / 2.0;
            if r * gain(r * v, accel, speed) < want {
                lo = r;
            } else {
                hi = r;
            }
        }
        let r = (lo + hi) / 2.0;
        counts.map(|c| c as f32 * r)
    }
}

/// Pixels per count at `v` counts per ms (libinput's adaptive profile without its averaging).
fn gain(v: f32, accel: Accel, speed: i8) -> f32 {
    match accel {
        Accel::Flat => slider(speed),
        Accel::Precision => precision(v) * slider(speed),
        Accel::Adaptive => adaptive(v, speed as f32 / 10.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(screens: &[Screen]) -> Layout {
        let mut l = [Screen::NONE; MAX_SCREENS];
        l[..screens.len()].copy_from_slice(screens);
        l
    }

    /// PC1: one 1920×1080 screen; PC2 to its right: 2560×1440 at 125 % (2048×1152 logical), its top 36 higher.
    fn two_pcs() -> Layout {
        layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [0, 0]),
            Screen { scale: 125, ..Screen::new(Host::Pc2, 2560, 1440, [1920, -36]) },
        ])
    }

    fn rules(resistance: u16) -> Rules {
        Rules { resistance, corner: 20, buttons: false, open: [true; HOSTS], maps: [Map::DESKTOP; HOSTS], raw: None }
    }

    #[test]
    fn the_pointer_starts_in_the_middle_of_the_main_screen_and_maps_onto_the_desktop() {
        let l = two_pcs();
        let mut p = Pointer::NEW;
        assert_eq!(p.here(&l, Host::Pc1, Map::DESKTOP).as_slice(), &[Report::Abs([16392, 16399])]);
        assert_eq!(p.position(), [960, 540]);
        let s = p.motion(&l, Host::Pc1, [-2000.0, -2000.0], 0, &rules(100));
        assert_eq!(s.reports.as_slice(), &[Report::Abs([0, 0])]);
        let s = p.motion(&l, Host::Pc1, [0.0, 5000.0], 0, &rules(100));
        assert_eq!(s.reports.as_slice(), &[Report::Abs([0, ABS_MAX])]);
        // Nothing to the left or below: walls.
        assert_eq!(p.position(), [0, 1079]);
    }

    #[test]
    fn an_edge_to_the_other_pc_holds_until_pushed_through() {
        let l = two_pcs();
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        let r = rules(100);
        let s = p.motion(&l, Host::Pc1, [1000.0, 0.0], 0, &r);
        assert_eq!((s.hop, p.position()), (None, [1919, 540]));
        // 59 + 40 = 99 of 100: still on PC1.
        assert_eq!(p.motion(&l, Host::Pc1, [40.0, 0.0], 10, &r).hop, None);
        // A pause starts the push over.
        assert_eq!(p.motion(&l, Host::Pc1, [60.0, 0.0], 10 + PUSH_PAUSE_MS + 1, &r).hop, None);
        assert_eq!(p.motion(&l, Host::Pc1, [39.0, 0.0], 500, &r).hop, None);
        let s = p.motion(&l, Host::Pc1, [1.0, 0.0], 510, &r);
        assert_eq!(s.hop, Some(Host::Pc2));
        // PC1 keeps its cursor at the edge; PC2 gets the pointer at its left edge, at the same height.
        assert_eq!(s.reports.as_slice(), &[Report::Abs([ABS_MAX, 16399])]);
        assert_eq!(p.position(), [1920, 540]);
        // 540 + 36 = 576 of PC2's 1152 logical lines: its 720th of 1440 pixels.
        assert_eq!(p.here(&l, Host::Pc2, Map::DESKTOP).as_slice(), &[Report::Abs([0, 16395])]);
        // And back: the push starts from nothing on the new PC.
        let s = p.motion(&l, Host::Pc2, [-1.0, 0.0], 520, &r);
        assert_eq!(s.hop, None);
        let s = p.motion(&l, Host::Pc2, [-100.0, 0.0], 530, &r);
        assert_eq!(s.hop, Some(Host::Pc1));
    }

    #[test]
    fn no_hop_near_corners_with_a_button_held_or_to_a_pc_that_is_off() {
        let l = two_pcs();
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        let mut r = rules(0);
        r.buttons = true;
        assert_eq!(p.motion(&l, Host::Pc1, [5000.0, 0.0], 0, &r).hop, None);
        r.buttons = false;
        r.open[Host::Pc2.index()] = false;
        assert_eq!(p.motion(&l, Host::Pc1, [10.0, 0.0], 1, &r).hop, None);
        r.open[Host::Pc2.index()] = true;
        // 10 pixels from the top corner: within the 20 of the corner.
        p.motion(&l, Host::Pc1, [0.0, -530.0], 2, &r);
        assert_eq!(p.position(), [1919, 10]);
        assert_eq!(p.motion(&l, Host::Pc1, [10.0, 0.0], 3, &r).hop, None);
        p.motion(&l, Host::Pc1, [0.0, 10.0], 4, &r);
        assert_eq!(p.motion(&l, Host::Pc1, [1.0, 0.0], 5, &r).hop, Some(Host::Pc2));
    }

    #[test]
    fn the_same_pcs_screens_pass_the_pointer_on_across_a_gap_and_map_as_one_desktop() {
        // PC1: two screens side by side in its own arrangement, placed with a 100-pixel gap here; PC2 below the second.
        let l = layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [0, 0]),
            Screen { desk: [1920, 0], ..Screen::new(Host::Pc1, 1920, 1080, [2020, 0]) },
            Screen::new(Host::Pc2, 1920, 1080, [2020, 1080]),
        ]);
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        let s = p.motion(&l, Host::Pc1, [1000.0, 0.0], 0, &rules(0));
        // 41 past the first screen's last pixel: the second's 41st, the gap jumped.
        assert_eq!((s.hop, p.screen(), p.position()), (None, Some(1), [2060, 540]));
        // In PC1's own pixels that is 1920 + 40 of 3840.
        assert_eq!(s.reports.as_slice(), &[Report::Abs([16729, 16399])]);
        // Down from the first screen: a wall (PC2 is below the second only).
        let mut q = Pointer::NEW;
        q.enter(&l, Host::Pc1);
        assert_eq!(q.motion(&l, Host::Pc1, [0.0, 1000.0], 0, &rules(0)).hop, None);
        assert_eq!(p.motion(&l, Host::Pc1, [0.0, 1000.0], 0, &rules(0)).hop, Some(Host::Pc2));
    }

    #[test]
    fn a_pc_that_maps_only_its_main_screen_gets_relative_motion_on_the_others() {
        // PC1's main screen (0,0) on the right, its second one at -1920 of its own arrangement on the left.
        let l = layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [1920, 0]),
            Screen { desk: [-1920, 0], ..Screen::new(Host::Pc1, 1920, 1080, [0, 0]) },
        ]);
        let mut r = rules(0);
        r.maps = [Map::MAIN_SCREEN; HOSTS];
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        assert_eq!(p.screen(), Some(0));
        assert_eq!(p.here(&l, Host::Pc1, Map::MAIN_SCREEN).as_slice(), &[Report::Abs([16392, 16399])]);
        // 1000 left: 40 pixels into the second screen; the cursor goes there from the middle of the main one.
        let s = p.motion(&l, Host::Pc1, [-1000.0, 0.0], 0, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-1000, 0])]);
        assert_eq!(p.screen(), Some(1));
        let s = p.motion(&l, Host::Pc1, [-10.5, 3.0], 1, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-11, 3])]);
        // Back onto the main screen: absolute again, exactly where the pointer is (949.5 of its 1920 pixels).
        let s = p.motion(&l, Host::Pc1, [1000.0, 0.0], 2, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Abs([16213, 16490])]);
        // A cursor position not known (after a reset): first onto the main screen's nearest point, then across.
        p.motion(&l, Host::Pc1, [-1500.0, 0.0], 3, &r);
        p.forget_cursor(Host::Pc1);
        assert_eq!(
            p.here(&l, Host::Pc1, Map::MAIN_SCREEN).as_slice(),
            &[Report::Abs([0, 16490]), Report::Rel([-551, 0])]
        );
    }

    /// A Mac's two displays side by side (its own arrangement as the KVM's): the main one at 0,0, the other to its
    /// right.
    fn mac() -> Layout {
        layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [0, 0]),
            Screen { desk: [1920, 0], ..Screen::new(Host::Pc1, 1920, 1080, [1920, 0]) },
        ])
    }

    fn abs_on(l: &Layout, slot: usize, desk: [f32; 2]) -> Report {
        Report::Abs(to_abs(desk, desk_rect(&l[slot], Units::Logical)))
    }

    #[test]
    fn a_mac_gets_the_absolute_pointer_on_the_display_its_cursor_is_on_and_a_push_across_to_the_next() {
        let l = mac();
        let mut r = rules(0);
        r.maps = [Map::CURSOR_SCREEN; HOSTS];
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        // Where its cursor is isn't known: on the main display, where macOS starts it.
        assert_eq!(p.here(&l, Host::Pc1, Map::CURSOR_SCREEN).as_slice(), &[abs_on(&l, 0, [960.0, 540.0])]);
        // 1000 right: 40 pixels onto the second display. Onto the main one's right edge at the same height, and a push
        // across.
        let s = p.motion(&l, Host::Pc1, [1000.0, 0.0], 0, &r);
        assert_eq!(p.screen(), Some(1));
        assert_eq!(
            s.reports.as_slice(),
            &[
                Report::Abs([ABS_MAX, to_abs([0.0, 540.0], desk_rect(&l[0], Units::Logical))[1]]),
                Report::Rel([DISPLAY_PUSH, 0]),
                Report::Rel([DISPLAY_PUSH_AGAIN, 0]),
            ]
        );
        // Until the Mac has its cursor there, no motion; then there on the second one, the motion meanwhile included.
        assert_eq!(p.motion(&l, Host::Pc1, [5.0, 10.0], 1, &r).reports.as_slice(), &[Report::Hold]);
        assert_eq!(p.settles_at(), Some(CROSS_MS));
        assert!(p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, CROSS_MS - 1).is_empty());
        let s = p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, CROSS_MS);
        assert_eq!(s.as_slice(), &[abs_on(&l, 1, [1965.0, 550.0])]);
        assert_eq!(p.settles_at(), None);
        // On that display: absolute alone, onto it.
        let s = p.motion(&l, Host::Pc1, [5.0, 10.0], 100, &r);
        assert_eq!(s.reports.as_slice(), &[abs_on(&l, 1, [1970.0, 560.0])]);
        // And back: onto its left edge and a push to the left. Turned around before the Mac has its cursor there: from
        // the main display across again, and only then on.
        let s = p.motion(&l, Host::Pc1, [-100.0, 0.0], 200, &r);
        assert_eq!(
            s.reports.as_slice(),
            &[abs_on(&l, 1, [1920.0, 560.0]), Report::Rel([-DISPLAY_PUSH, 0]), Report::Rel([-DISPLAY_PUSH_AGAIN, 0])]
        );
        assert_eq!(p.motion(&l, Host::Pc1, [100.0, 0.0], 205, &r).reports.as_slice(), &[Report::Hold]);
        let s = p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, 200 + CROSS_MS);
        assert_eq!(
            s.as_slice(),
            &[abs_on(&l, 0, [1919.0, 560.0]), Report::Rel([DISPLAY_PUSH, 0]), Report::Rel([DISPLAY_PUSH_AGAIN, 0])]
        );
        // Back once more, the engine's timer late: the motion after the wait places it itself.
        let s = p.motion(&l, Host::Pc1, [-100.0, 0.0], 300, &r);
        assert_eq!(
            s.reports.as_slice(),
            &[abs_on(&l, 1, [1920.0, 560.0]), Report::Rel([-DISPLAY_PUSH, 0]), Report::Rel([-DISPLAY_PUSH_AGAIN, 0])]
        );
        let s = p.motion(&l, Host::Pc1, [0.0, 1.0], 300 + CROSS_MS, &r);
        assert_eq!(s.reports.as_slice(), &[abs_on(&l, 0, [1870.0, 561.0])]);
        p.motion(&l, Host::Pc1, [0.0, -1.0], 400, &r);
        // Its host software says the cursor is on the second display (a trackpad moved it): from there.
        assert!(p.sync(&l, Host::Pc1, Map::CURSOR_SCREEN, [2500, 100], 1000, false));
        let s = p.motion(&l, Host::Pc1, [-10.0, 0.0], 1001, &r);
        assert_eq!(s.reports.as_slice()[1], Report::Rel([-DISPLAY_PUSH, 0]));
        let s = p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, 1001 + CROSS_MS);
        assert_eq!(s.as_slice(), &[abs_on(&l, 0, [1860.0, 560.0])]);
    }

    /// The first Mac's own arrangement: its second display up and to the left, 184 points of its right edge along the
    /// main one's left edge, and much lower in the KVM's arrangement. Every crossing goes straight over the edge they
    /// share, not through its corner.
    #[test]
    fn a_mac_cursor_crosses_where_its_displays_touch() {
        let l = layout(&[
            Screen { scale: 200, desk: [0, 0], ..Screen::new(Host::Pc1, 2816, 1762, [2560, 1350]) },
            Screen { scale: 200, desk: [-1920, -896], ..Screen::new(Host::Pc1, 3840, 2160, [640, 1151]) },
        ]);
        let mut r = rules(0);
        r.maps = [Map::CURSOR_SCREEN; HOSTS];
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        p.here(&l, Host::Pc1, Map::CURSOR_SCREEN);
        // From the middle of the main display (440 down) to the left: over its left edge near the lower end of the
        // stretch they share, or where the pointer goes if that is within it.
        let s = p.motion(&l, Host::Pc1, [-1000.0, 0.0], 0, &r);
        assert_eq!(p.screen(), Some(1));
        let left = [Report::Rel([-DISPLAY_PUSH, 0]), Report::Rel([-DISPLAY_PUSH_AGAIN, 0])];
        assert_eq!(s.reports[0], abs_on(&l, 0, [0.0, 8.0]), "{:?}", s.reports);
        assert_eq!(s.reports[1..], left);
        let t = p.settles_at().unwrap();
        let there = desk_of(&l[1], p.pos, Units::Logical);
        assert_eq!(p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, t).as_slice(), &[abs_on(&l, 1, there.map(round))]);
        // And back, straight to the right.
        let s = p.motion(&l, Host::Pc1, [1000.0, 0.0], t + 100, &r);
        assert_eq!(p.screen(), Some(0));
        assert_eq!(s.reports[0], abs_on(&l, 1, [-1.0, 175.0]), "{:?}", s.reports);
        assert_eq!(s.reports[1..], [Report::Rel([DISPLAY_PUSH, 0]), Report::Rel([DISPLAY_PUSH_AGAIN, 0])]);
    }

    #[test]
    fn a_mac_cursor_goes_display_by_display_across_a_row_of_three() {
        let l = layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [0, 0]),
            Screen { desk: [1920, 0], ..Screen::new(Host::Pc1, 1920, 1080, [1920, 0]) },
            Screen { desk: [3840, 0], ..Screen::new(Host::Pc1, 1920, 1080, [3840, 0]) },
        ]);
        let mut r = rules(0);
        r.maps = [Map::CURSOR_SCREEN; HOSTS];
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        p.here(&l, Host::Pc1, Map::CURSOR_SCREEN);
        p.motion(&l, Host::Pc1, [1500.0, 0.0], 0, &r);
        p.motion(&l, Host::Pc1, [2000.0, 0.0], 1, &r);
        assert_eq!(p.screen(), Some(2));
        let at = p.position().map(|v| v as f32);
        // The Mac was reset: its cursor is taken to be on the main display, two away. One push takes it onto the
        // middle display...
        p.forget_cursor(Host::Pc1);
        assert_eq!(
            p.here(&l, Host::Pc1, Map::CURSOR_SCREEN).as_slice(),
            &[abs_on(&l, 0, [1919.0, 540.0]), Report::Rel([DISPLAY_PUSH, 0]), Report::Rel([DISPLAY_PUSH_AGAIN, 0])]
        );
        // ...once it is there, another on across, and then it is placed.
        let t = p.settles_at().unwrap();
        assert_eq!(
            p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, t).as_slice(),
            &[abs_on(&l, 1, [3839.0, 540.0]), Report::Rel([DISPLAY_PUSH, 0]), Report::Rel([DISPLAY_PUSH_AGAIN, 0])]
        );
        let t = p.settles_at().unwrap();
        assert_eq!(p.settle(&l, Host::Pc1, Map::CURSOR_SCREEN, t).as_slice(), &[abs_on(&l, 2, at)]);
        assert_eq!(p.here(&l, Host::Pc1, Map::CURSOR_SCREEN).as_slice(), &[abs_on(&l, 2, at)]);
    }

    #[test]
    fn a_mac_and_a_windows_pc_each_get_their_own_mapping() {
        // PC1 a Mac with two displays, PC2 a Windows PC with one screen to the right of them.
        let mut l = mac();
        l[2] = Screen::new(Host::Pc2, 1920, 1080, [3840, 0]);
        let mut r = rules(0);
        r.maps[Host::Pc1.index()] = Map::CURSOR_SCREEN;
        r.maps[Host::Pc2.index()] = Map::MAIN_SCREEN;
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        p.here(&l, Host::Pc1, Map::CURSOR_SCREEN);
        p.motion(&l, Host::Pc1, [1000.0, 0.0], 0, &r);
        // Off the Mac's second display onto the PC: the Mac's cursor stays at that edge, the PC gets its main screen.
        let s = p.motion(&l, Host::Pc1, [2000.0, 0.0], CROSS_MS, &r);
        assert_eq!(s.hop, Some(Host::Pc2));
        assert_eq!(s.reports.as_slice(), &[abs_on(&l, 1, [3839.0, 540.0])]);
        assert_eq!(p.here(&l, Host::Pc2, Map::MAIN_SCREEN).as_slice(), &[Report::Abs([0, 16399])]);
        // Back onto the Mac: its cursor is still on its second display, so no push.
        let s = p.motion(&l, Host::Pc2, [-10.0, 0.0], 2, &r);
        assert_eq!(s.hop, Some(Host::Pc1));
        assert_eq!(p.here(&l, Host::Pc1, Map::CURSOR_SCREEN).as_slice(), &[abs_on(&l, 1, [3839.0, 540.0])]);
        // A reset of the Mac: its cursor is taken to be on its main display again, and pushed across from there.
        p.forget_cursor(Host::Pc1);
        let s = p.here(&l, Host::Pc1, Map::CURSOR_SCREEN);
        assert_eq!(s.as_slice()[0], abs_on(&l, 0, [1919.0, 540.0]));
        assert_eq!(s.as_slice()[1], Report::Rel([DISPLAY_PUSH, 0]));
    }

    #[test]
    fn a_host_that_accelerates_gets_counts_for_its_own_curve_on_a_screen_reached_relatively() {
        // Windows (first board, 2026-11-16): the main screen (1920×1080, its 0,0) on the right, a laptop's 2880×1800 at
        // 200 % (1440×900 logical) left of it.
        let l = layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [1440, 0]),
            Screen { scale: 200, desk: [-2880, 0], ..Screen::new(Host::Pc1, 2880, 1800, [0, 0]) },
        ]);
        let mut r = rules(0);
        r.maps = [Map::MAIN_SCREEN; HOSTS];
        let raw = |x, y| Some(Raw { counts: [x, y], accel: Accel::Precision, speed: 0 });
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        p.here(&l, Host::Pc1, Map::MAIN_SCREEN);
        // Onto the laptop's screen, 40 logical pixels in. The last absolute report put the cursor, so counts go: twice
        // the mouse's (no speed measured yet, so the curve is straight), as Windows' curve counts its pixels.
        r.raw = raw(-400, 0);
        let s = p.motion(&l, Host::Pc1, [-1000.0, 0.0], 0, &r);
        assert_eq!((p.screen(), p.position()), (Some(1), [1400, 540]));
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-800, 0])]);
        r.raw = raw(-4, 1);
        let s = p.motion(&l, Host::Pc1, [-10.0, 2.0], 1, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-8, 2])]);
        // Into its left edge, a wall where Windows' desktop ends too: all of it, so the cursor gets there even where
        // Windows' curve took it less far.
        r.raw = raw(-1000, 0);
        let s = p.motion(&l, Host::Pc1, [-2000.0, 0.0], 2, &r);
        assert_eq!(p.position(), [0, 542]);
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-2000, 0])]);
        // With a screen of Windows' beyond it (off for hop: shown by the other PC), only what the pointer moved, 1400
        // of 2000, so the cursor doesn't go on onto it.
        let mut off = l;
        off[2] = Screen { off: true, desk: [-4800, 0], ..Screen::new(Host::Pc1, 1920, 1080, [-1920, 0]) };
        let mut o = Pointer::NEW;
        o.enter(&off, Host::Pc1);
        o.here(&off, Host::Pc1, Map::MAIN_SCREEN);
        o.motion(&off, Host::Pc1, [-1000.0, 0.0], 0, &Rules { raw: None, ..r });
        let s = o.motion(&off, Host::Pc1, [-2000.0, 0.0], 1, &r);
        assert_eq!((o.position(), s.reports.as_slice()), ([0, 540], &[Report::Rel([-1400, 0])][..]));
        // Back onto the main screen: absolute, exactly where the pointer is.
        r.raw = raw(800, 0);
        let s = p.motion(&l, Host::Pc1, [2000.0, 0.0], 3, &r);
        assert_eq!(p.screen(), Some(0));
        assert!(matches!(s.reports.as_slice(), [Report::Abs(_)]));
        // A host that doesn't accelerate (flat): the difference, in its pixels.
        r.raw = None;
        p.motion(&l, Host::Pc1, [-1000.0, 0.0], 4, &r);
        let s = p.motion(&l, Host::Pc1, [-10.0, 0.0], 5, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-20, 0])]);
        // A fraction of a count is kept for the next report: 3 counts at ×1.5 (150 %) go as 4 and 5.
        let l15 = layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [1280, 0]),
            Screen { scale: 150, desk: [-1920, 0], ..Screen::new(Host::Pc1, 1920, 1080, [0, 0]) },
        ]);
        let mut q = Pointer::NEW;
        q.enter(&l15, Host::Pc1);
        q.here(&l15, Host::Pc1, Map::MAIN_SCREEN);
        q.motion(&l15, Host::Pc1, [-1000.0, 0.0], 10, &Rules { raw: None, ..r });
        r.raw = raw(-3, 0);
        let a = q.motion(&l15, Host::Pc1, [-3.0, 0.0], 11, &r);
        let b = q.motion(&l15, Host::Pc1, [-3.0, 0.0], 12, &r);
        assert_eq!(
            (a.reports.as_slice(), b.reports.as_slice()),
            (&[Report::Rel([-5, 0])][..], &[Report::Rel([-4, 0])][..])
        );
        // A relative-only host gets them whole, what the KVM held at an edge included.
        let mut q = Pointer::NEW;
        let rel = Map { relative: true, ..Map::DESKTOP };
        let mut r = rules(0);
        r.maps = [rel; HOSTS];
        let one = layout(&[Screen { scale: 200, ..Screen::new(Host::Pc1, 2880, 1800, [0, 0]) }]);
        q.enter(&one, Host::Pc1);
        q.here(&one, Host::Pc1, rel);
        r.raw = raw(-900, 0);
        let s = q.motion(&one, Host::Pc1, [-2000.0, 0.0], 0, &r);
        assert_eq!((q.position(), s.reports.as_slice()), ([0, 450], &[Report::Rel([-1800, 0])][..]));
    }

    #[test]
    fn a_pc_whose_software_places_the_cursor_gets_its_place_instead_of_relative_motion() {
        // As above: the main screen right, the laptop's 2880×1800 at 200 % left of it.
        let l = layout(&[
            Screen::new(Host::Pc1, 1920, 1080, [1440, 0]),
            Screen { scale: 200, desk: [-2880, 0], ..Screen::new(Host::Pc1, 2880, 1800, [0, 0]) },
        ]);
        let others = Map { placed: Placement::Others, ..Map::MAIN_SCREEN };
        let mut r = rules(0);
        r.maps = [others; HOSTS];
        r.raw = Some(Raw { counts: [-400, 0], accel: Accel::Precision, speed: 0 });
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        // The main screen stays absolute.
        assert_eq!(p.here(&l, Host::Pc1, others).as_slice(), &[Report::Abs([16392, 16399])]);
        // Onto the laptop's screen, 40 logical pixels in: its place there in Windows' pixels, whatever the counts.
        let s = p.motion(&l, Host::Pc1, [-1000.0, 0.0], 0, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Place([-80, 1080])]);
        // Back onto the main screen: absolute again.
        let s = p.motion(&l, Host::Pc1, [1000.0, 0.0], 1, &r);
        assert!(matches!(s.reports.as_slice(), [Report::Abs(_)]));
        // The lease ran out on the laptop's screen: relative motion from where the cursor was put.
        p.motion(&l, Host::Pc1, [-1000.0, 0.0], 2, &r);
        r.maps = [Map::MAIN_SCREEN; HOSTS];
        r.raw = None;
        let s = p.motion(&l, Host::Pc1, [-10.0, 0.0], 3, &r);
        assert_eq!(s.reports.as_slice(), &[Report::Rel([-20, 0])]);
        // All of them (macOS): the main screen is placed too, in its logical pixels (the units here).
        let all = Map { placed: Placement::All, units: Units::Logical, ..Map::DESKTOP };
        let mut q = Pointer::NEW;
        q.enter(&l, Host::Pc1);
        assert_eq!(q.here(&l, Host::Pc1, all).as_slice(), &[Report::Place([960, 540])]);
    }

    #[test]
    fn counts_for_a_steeper_part_of_the_curve_take_it_as_far() {
        // Fast enough that twice the speed is further up Windows' curve: fewer than twice the counts do it.
        let mut a = Accelerator::NEW;
        for t in 0..10 {
            a.apply(8, 0, t * 4, Accel::Precision, 0);
        }
        let v = a.last_v;
        let c = a.counts_for([8, 0], 2.0, Accel::Precision, 0);
        let r = c[0] / 8.0;
        assert!(r > 1.0 && r < 1.99, "{r}");
        let far = r * gain(r * v, Accel::Precision, 0);
        assert!((far - 2.0 * gain(v, Accel::Precision, 0)).abs() < 1e-3);
        // Flat: exactly k times.
        assert_eq!(a.counts_for([8, -3], 1.5, Accel::Flat, 0), [12.0, -4.5]);
        // At 100 %: the counts themselves.
        assert_eq!(a.counts_for([8, 0], 1.0, Accel::Precision, 0)[0].round(), 8.0);
    }

    #[test]
    fn the_pcs_own_cursor_is_taken_over_once_the_pointer_rests() {
        let l = two_pcs();
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        p.motion(&l, Host::Pc1, [10.0, 0.0], 1000, &rules(100));
        assert!(!p.sync(&l, Host::Pc1, Map::MAIN_SCREEN, [100, 100], 1000 + SYNC_QUIET_MS - 1, true));
        assert!(p.sync(&l, Host::Pc1, Map::MAIN_SCREEN, [100, 100], 1000 + SYNC_QUIET_MS, true));
        assert_eq!(p.position(), [100, 100]);
        // The inactive PC: where the pointer is found on return. Its pixels at 125 % are 0.8 logical ones.
        assert!(p.sync(&l, Host::Pc2, Map::MAIN_SCREEN, [1000, 500], 5000, false));
        p.leave(&l, Host::Pc1);
        p.enter(&l, Host::Pc2);
        assert_eq!(p.position(), [2720, 364]);
        assert!(!p.sync(&l, Host::Pc2, Map::MAIN_SCREEN, [9000, 9000], 6000, true), "not on any of its screens");
    }

    /// Where a Wayland compositor puts an absolute position across a desktop `w` × `h` logical pixels wide (libinput's
    /// `get_absolute_x_transformed`, as KWin and Mutter use it): the range 0–32767 spread over the whole desktop.
    fn compositor(abs: [u16; 2], w: f32, h: f32) -> [f32; 2] {
        [abs[0] as f32 * w / 32768.0, abs[1] as f32 * h / 32768.0]
    }

    /// The first board's desk (2026-11-12): PC1 runs KDE Plasma on Wayland with the 4K monitor (3840×2160 at 150 %,
    /// 2560×1440 logical) at 0,0 and the HD monitor (1920×1080) right of it at 2560,270. The 4K monitor shows PC2, so
    /// PC1's is off for hop and lies where PC2's is; PC1 has the HD monitor.
    fn monitor_on_both(with_shared: bool) -> Layout {
        let hd = Screen { desk: [2560, 270], fixed: true, ..Screen::new(Host::Pc1, 1920, 1080, [0, 720]) };
        let pc2 = Screen { scale: 150, ..Screen::new(Host::Pc2, 3840, 2160, [-2560, 360]) };
        let pc1_shared =
            Screen { off: true, fixed: true, scale: 150, ..Screen::new(Host::Pc1, 3840, 2160, [-2560, 360]) };
        if with_shared { layout(&[hd, pc2, pc1_shared]) } else { layout(&[hd, pc2]) }
    }

    const KDE: Map = Map { units: Units::Logical, ..Map::DESKTOP };

    #[test]
    fn a_screen_off_for_hop_still_counts_for_its_pcs_desktop() {
        let mut p = Pointer::NEW;
        // The KVM's pointer 1041 into the HD monitor and 662 down, where it was measured.
        p.enter(&monitor_on_both(true), Host::Pc1);
        p.pos = [1041.0, 1382.0];
        // Without PC1's 4K monitor, the KVM spread 0–32767 over the HD monitor alone; KWin over its whole desktop put
        // the cursor at 2431,884 - on the 4K monitor, which shows PC2: an invisible stretch on PC1 before every hop.
        let [Report::Abs(abs)] = p.here(&monitor_on_both(false), Host::Pc1, KDE)[..] else { panic!() };
        let c = compositor(abs, 4480.0, 1440.0);
        assert!((c[0] - 2430.0).abs() < 1.5 && (c[1] - 883.5).abs() < 1.5, "{c:?}");
        // With it, the cursor is on the HD monitor's pixel 1041,662, and so are the HD monitor's edges.
        let l = monitor_on_both(true);
        for (pos, want) in
            [([1041.0, 1382.0], [3601.0, 932.0]), ([0.0, 720.0], [2560.0, 270.0]), ([1919.0, 1799.0], [4479.0, 1349.0])]
        {
            p.pos = pos;
            let [Report::Abs(abs)] = p.here(&l, Host::Pc1, KDE)[..] else { panic!() };
            let c = compositor(abs, 4480.0, 1440.0);
            assert!((c[0] - want[0]).abs() < 1.0 && (c[1] - want[1]).abs() < 1.0, "{pos:?}: {c:?}");
        }
    }

    #[test]
    fn the_pointer_never_goes_onto_a_screen_off_for_hop() {
        let l = monitor_on_both(true);
        let mut r = rules(0);
        r.corner = 0;
        r.maps[Host::Pc1.index()] = KDE;
        r.maps[Host::Pc2.index()] = Map::MAIN_SCREEN;
        // PC1's main screen (at 0,0 on PC1) is the 4K monitor, off for hop: the pointer starts on the HD monitor
        // instead.
        assert_eq!(main_screen(&l, Host::Pc1), Some(2));
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        assert_eq!(p.screen(), Some(0));
        // Left out of the HD monitor: over to PC2's screen at once, not onto PC1's 4K monitor lying there.
        p.pos = [3.0, 1000.0];
        let s = p.motion(&l, Host::Pc1, [-10.0, 0.0], 0, &r);
        assert_eq!((s.hop, p.screen()), (Some(Host::Pc2), Some(1)));
        // And back right: onto the HD monitor.
        let s = p.motion(&l, Host::Pc2, [2600.0, 0.0], 10, &r);
        assert_eq!((s.hop, p.screen()), (Some(Host::Pc1), Some(0)));
        // PC1's cursor reported on its 4K monitor (by its host software) moves no pointer there.
        assert!(!p.sync(&l, Host::Pc1, KDE, [100, 100], 100_000, true));
        assert_eq!(p.screen(), Some(0));
        // A PC with only screens off for hop has none for the pointer.
        let mut only_off = l;
        only_off[0].off = true;
        assert!(!has_screens(&only_off, Host::Pc1));
    }

    #[test]
    fn a_logical_desktop_places_a_scaled_screen_by_its_logical_size() {
        // Both of PC1's screens used by hop this time: on Wayland the 4K monitor covers 2560×1440 of the desktop, not
        // its 3840×2160 pixels, and the HD monitor starts right after it.
        let l = layout(&[
            Screen { desk: [2560, 270], ..Screen::new(Host::Pc1, 1920, 1080, [2560, 270]) },
            Screen { scale: 150, ..Screen::new(Host::Pc1, 3840, 2160, [0, 0]) },
        ]);
        let mut p = Pointer::NEW;
        p.enter(&l, Host::Pc1);
        p.pos = [2559.0, 1439.0];
        p.slot = Some(1);
        let [Report::Abs(abs)] = p.here(&l, Host::Pc1, KDE)[..] else { panic!() };
        let c = compositor(abs, 4480.0, 1440.0);
        assert!((c[0] - 2559.0).abs() < 1.0 && (c[1] - 1439.0).abs() < 1.0, "{c:?}");
        // The PC's own cursor at the HD monitor's 100,100 (desktop 2660,370) is the arrangement's 2660,370.
        assert!(p.sync(&l, Host::Pc1, KDE, [2660, 370], 10_000, true));
        assert_eq!(p.position(), [2660, 370]);
        assert_eq!(p.screen(), Some(0));
    }

    #[test]
    fn acceleration_profiles() {
        // Flat: the slider alone.
        let mut a = Accelerator::NEW;
        assert_eq!(a.apply(10, -4, 0, Accel::Flat, 0), [10.0, -4.0]);
        assert_eq!(a.apply(10, 0, 1, Accel::Flat, 4), [20.0, 0.0]);
        assert_eq!(slider(-10), 0.03125);
        // Precision: slow movement slower than 1:1, fast movement faster, and rising in between.
        assert!((precision(0.0) - 0.597).abs() < 0.001);
        let gains: std::vec::Vec<f32> = [0.1, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 40.0].map(precision).to_vec();
        assert!(gains.windows(2).all(|w| w[1] > w[0]), "{gains:?}");
        assert!(gains[0] < 0.7 && gains[7] > 2.5, "{gains:?}");
        // Adaptive: libinput's shape at speed 0.
        assert!((adaptive(0.0, 0.0) - 0.3).abs() < 1e-6);
        assert_eq!(adaptive(0.2, 0.0), 1.0);
        assert!((adaptive(1.0, 0.0) - 1.66).abs() < 1e-4);
        assert_eq!(adaptive(10.0, 0.0), 2.0);
        assert_eq!(adaptive(10.0, -1.0), 0.5);
    }

    #[test]
    fn the_speed_is_measured_over_the_recent_reports() {
        let mut a = Accelerator::NEW;
        // The first report after a pause counts as slow: decelerated.
        let first = a.apply(4, 0, 1000, Accel::Adaptive, 0);
        assert!(first[0] < 4.0, "{first:?}");
        // 4 counts every millisecond for a while: 4 counts/ms, factor near the cap of 2.
        let mut last = [0.0; 2];
        for t in 1001..1020 {
            last = a.apply(4, 0, t, Accel::Adaptive, 0);
        }
        assert!(last[0] > 7.5, "{last:?}");
        // Reversing direction starts the measurement over at this report alone (1 count in 1 ms); the factor still
        // averages with the speed before, as libinput's does: (f(1) + f(4) + 4 f(2.5)) / 6.
        let back = a.apply(-1, 0, 1020, Accel::Adaptive, 0);
        assert_eq!(a.velocity(), 1.0);
        assert!((back[0] + 1.9433).abs() < 1e-3, "{back:?}");
        assert_eq!(direction(5, 0), 0b1000_0011);
        assert_eq!(direction(0, -5), 0b1110_0000);
        assert_eq!(hypot(3, 4), 5.0);
    }
}
