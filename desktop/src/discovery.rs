//! Finds phones, decides which one is meant, and tells the interface. It is the desktop counterpart of
//! `NearbyDiscovery.kt` on Android, built on the same pairing engine of `flick-proto`.
//!
//! A phone makes the gesture, and its next Bluetooth frame has the gesture flag up. This PC hears it, and the engine
//! pairs this PC with that phone, so both sides start together.
//!
//! Only a gesture pairs. A device that lies next to this PC does nothing, and a device that is already linked is
//! not paired again until it has gone away and come back. The private network is set up only for a device the user
//! just paired with, at most twice, and a failure is shown once instead of being tried again and again.
//!
//! Another PC makes the gesture with its camera: it grabs a file with a closed fist, and its frame has the flag up
//! too. This PC only listens to that flag while it holds an open palm in front of its own camera, so a PC that
//! happens to be near never pairs by itself. A PC is known by its fingerprint, which starts with zeros.

use crate::bluetooth::Heard;
use crate::wifi::Hold;
use flick_core::link::{plan, LinkPlan};
use flick_core::{target_from, Node, Target};
use flick_proto::pairing::{Outcome, Pairing, PeerView};
use crate::log;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

const TICK: Duration = Duration::from_millis(100);
/// How long to wait before asking a phone that did not answer again.
const DESCRIBE_RETRY: Duration = Duration::from_millis(1_500);
const DESCRIBE_TIMEOUT: Duration = Duration::from_secs(4);
/// The effect starts at most this long after the pairing, even when the phone has not answered yet.
const ASSOCIATE_AFTER: Duration = Duration::from_millis(1_200);
/// After this many failed answers the phone is probably on another network.
const UNREACHABLE_AFTER: u32 = 3;
/// A phone that never answers is asked this many times, then left alone until the user pairs with it again.
const MAX_DESCRIBE_FAILURES: u32 = 5;
/// After a pairing, the private network may be set up for this long, and no longer.
const LINK_WINDOW: Duration = Duration::from_secs(20);
/// The private network is set up at most this many times for one pairing.
const MAX_JOIN_ATTEMPTS: u32 = 2;
/// The interface is told about the phones this often.
const PHONES_EVERY_TICKS: u32 = 3;
/// A phone that fails to answer this many times is not on a network this PC is on, so the PC joins the network the phone makes.
const JOIN_AFTER_FAILURES: u32 = 2;
/// Only a phone at least this strong is worth joining.
const JOIN_RSSI_DBM: f32 = -85.0;
/// After a failed join, wait this long before trying again.
const JOIN_RETRY: Duration = Duration::from_secs(3);
/// The PC returns to its own network when no phone has been heard for this long.
const LEAVE_AFTER: Duration = Duration::from_secs(12);

/// A phone as the interface shows it.
#[derive(Clone, Debug)]
pub struct Phone {
    pub id: String,
    pub name: String,
    /// True once the phone answered over the network, so a transfer can start.
    pub ready: bool,
    /// 1 when the phones touch, 0 at two metres or more.
    pub proximity: f32,
    pub target: Target,
    /// True for another PC, which pairs with the hand gesture instead of the phone gesture.
    pub is_pc: bool,
}

pub enum Event {
    Phones(Vec<Phone>),
    /// The user paired with this device by a gesture. `first` is true when the device was not linked yet.
    /// A send starts if files are chosen, and the effect plays for a first link or for a send.
    Paired { phone: Phone, first: bool },
    /// Something the user can fix, or an empty string to clear it.
    Hint(String),
}

#[derive(Default)]
struct Known {
    name: Option<String>,
    describing: bool,
    retry_at: Option<Instant>,
    failures: u32,
    /// Set when the user pairs with this device, until the interface is told.
    intent_at: Option<Instant>,
    /// The private network may be set up for this device until then.
    link_until: Option<Instant>,
    join_attempts: u32,
}

/// Runs until `heard` is closed. `multi` says whether every phone nearby may send here, or only the closest.
/// `palm` is true while the user shows an open palm to this PC, and `grabs` changes each time the user grabs a file here.
pub async fn run(
    node: Arc<Node>,
    mut heard: mpsc::Receiver<Heard>,
    multi: watch::Receiver<bool>,
    palm: watch::Receiver<bool>,
    mut grabs: watch::Receiver<u8>,
    hold: Arc<Hold>,
    events: mpsc::UnboundedSender<Event>,
) {
    let started = Instant::now();
    let mut pairing = Pairing::new();
    pairing.disable_contact();
    // Devices that were linked, and when they were last seen linked. A device that goes quiet for a moment is still linked.
    let mut linked_at: HashMap<String, Instant> = HashMap::new();
    let mut known: HashMap<String, Known> = HashMap::new();
    let (answers_tx, mut answers_rx) = mpsc::unbounded_channel::<(String, Option<String>)>();
    let mut ticker = tokio::time::interval(TICK);
    let mut ticks = 0u32;
    let mut last_hint = String::new();
    let own_prefix = node.identity().prefix().ok();
    let (joins_tx, mut joins_rx) = mpsc::unbounded_channel::<Result<(), String>>();
    let mut joining = false;
    let mut next_join_at = Instant::now();
    let mut join_error = String::new();
    let mut empty_since: Option<Instant> = None;

    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            frame = heard.recv() => {
                let Some(mut h) = frame else { break };
                if crate::identity::is_hosted_by_phones(&h.frame.announcement.fingerprint_prefix)
                    && !*palm.borrow()
                {
                    h.frame.gesture = false;
                }
                pairing.on_frame(&h.frame, h.rssi, now_ms(started));
                continue;
            }
            Ok(()) = grabs.changed() => {
                log::line("this PC grabbed a file");
                pairing.on_own_gesture(now_ms(started));
                continue;
            }
            Some(result) = joins_rx.recv() => {
                joining = false;
                match result {
                    Ok(()) => {
                        log::line("private network ready");
                        join_error.clear();
                        // The phone can be reached now. Ask again at once.
                        for entry in known.values_mut() {
                            entry.failures = 0;
                            entry.retry_at = None;
                        }
                    }
                    Err(message) => {
                        log::line(&format!("private network failed: {message}"));
                        join_error = message;
                        next_join_at = Instant::now() + JOIN_RETRY;
                    }
                }
                continue;
            }
            Some((id, name)) = answers_rx.recv() => {
                if let Some(entry) = known.get_mut(&id) {
                    entry.describing = false;
                    match name {
                        Some(name) => {
                            entry.name = Some(name);
                            entry.failures = 0;
                        }
                        None => {
                            entry.failures += 1;
                            entry.retry_at = Some(Instant::now() + DESCRIBE_RETRY);
                        }
                    }
                }
                continue;
            }
        }

        let now = now_ms(started);
        let views = pairing.peers(now);
        known.retain(|id, _| views.iter().any(|v| &v.id == id));

        for view in &views {
            let entry = known.entry(view.id.clone()).or_default();
            let due = entry.retry_at.is_none_or(|at| Instant::now() >= at);
            if entry.name.is_none()
                && !entry.describing
                && due
                && entry.failures < MAX_DESCRIBE_FAILURES
            {
                entry.describing = true;
                ask(node.clone(), view, answers_tx.clone());
            }
        }

        trust_closest(&node, &views, *multi.borrow(), *palm.borrow());

        // Two devices with no network between them meet in the network the phone makes. That is done only for a
        // device the user just paired with, and only a couple of times.
        if let Some(own) = own_prefix {
            let wanted = views.iter().find(|v| {
                known.get(&v.id).is_some_and(|k| {
                    k.name.is_none()
                        && k.failures >= JOIN_AFTER_FAILURES
                        && k.join_attempts < MAX_JOIN_ATTEMPTS
                        && k.link_until.is_some_and(|until| Instant::now() < until)
                })
            });
            if let Some(target) = wanted {
                empty_since = None;
                if !joining && Instant::now() >= next_join_at && target.rssi_dbm >= JOIN_RSSI_DBM {
                    if let Some(entry) = known.get_mut(&target.id) {
                        entry.join_attempts += 1;
                        log::line(&format!(
                            "private network attempt {} for {}",
                            entry.join_attempts, target.id
                        ));
                    }
                    // A phone always makes the network, because this PC's prefix is the smaller. Another PC may be
                    // the smaller one, and then this PC makes it.
                    match plan(&own, &[], &target.announcement) {
                        LinkPlan::JoinGroup(credentials) => {
                            joining = true;
                            let (hold, done) = (hold.clone(), joins_tx.clone());
                            tokio::spawn(async move {
                                let result =
                                    hold.join(&credentials.ssid, &credentials.passphrase).await;
                                let _ = done.send(result.map_err(|error| format!("{error:#}")));
                            });
                        }
                        LinkPlan::CreateGroup(credentials) => {
                            joining = true;
                            let (hold, done) = (hold.clone(), joins_tx.clone());
                            tokio::spawn(async move {
                                let result =
                                    hold.host(&credentials.ssid, &credentials.passphrase).await;
                                let _ = done.send(result.map_err(|error| format!("{error:#}")));
                            });
                        }
                        LinkPlan::SameNetwork => {}
                    }
                }
            } else if views.is_empty() {
                let since = *empty_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= LEAVE_AFTER && hold.is_joined().await {
                    // No device is near any more: this PC goes back to its own network.
                    log::line("no device near, leaving the private network");
                    hold.release().await;
                }
            } else {
                empty_since = None;
            }
        }

        let outcome = pairing.poll(now);
        let unreachable = views.iter().any(|v| {
            known
                .get(&v.id)
                .is_some_and(|k| k.failures >= UNREACHABLE_AFTER)
        });
        let hint = match &outcome {
            Outcome::Ambiguous => {
                "Two phones are about as close. Hold the phone nearer to this PC.".to_string()
            }
            _ if joining => "Setting up the private network between the two devices.".to_string(),
            _ if !join_error.is_empty() => {
                format!("The private network could not be set up: {join_error}")
            }
            Outcome::Pending if unreachable => {
                "A phone is near but cannot be reached. Hold it closer to this PC.".to_string()
            }
            _ => String::new(),
        };
        set_hint(&events, &mut last_hint, &hint);
        if let Outcome::Paired(view) = outcome {
            if let Some(entry) = known.get_mut(&view.id) {
                // The user paired with this device. A new pairing starts from a clean count.
                log::line(&format!("paired by gesture with {}", view.id));
                entry.intent_at = Some(Instant::now());
                entry.link_until = Some(Instant::now() + LINK_WINDOW);
                entry.join_attempts = 0;
                entry.failures = 0;
                entry.retry_at = None;
            }
        }

        // A device that stays in range stays linked, even if its signal drops out for a moment.
        for view in &views {
            if let Some(at) = linked_at.get_mut(&view.id) {
                *at = Instant::now();
            }
        }
        linked_at.retain(|_, at| at.elapsed() < LEAVE_AFTER);

        for view in &views {
            let Some(entry) = known.get_mut(&view.id) else {
                continue;
            };
            let waited_long_enough = entry
                .intent_at
                .is_some_and(|at| at.elapsed() >= ASSOCIATE_AFTER);
            if entry.intent_at.is_some() && (entry.name.is_some() || waited_long_enough) {
                entry.intent_at = None;
                let first = !linked_at.contains_key(&view.id);
                linked_at.insert(view.id.clone(), Instant::now());
                log::line(&format!(
                    "pairing announced for {} (first link: {first}, reachable: {})",
                    view.id,
                    entry.name.is_some()
                ));
                let _ = events.send(Event::Paired {
                    phone: phone_of(view, entry),
                    first,
                });
            }
        }

        ticks = ticks.wrapping_add(1);
        if ticks.is_multiple_of(PHONES_EVERY_TICKS) {
            let mut phones: Vec<Phone> = views
                .iter()
                .filter_map(|v| known.get(&v.id).map(|k| phone_of(v, k)))
                .collect();
            phones.sort_by(|a, b| b.proximity.total_cmp(&a.proximity));
            let _ = events.send(Event::Phones(phones));
        }
    }
}

fn now_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

/// Asks a phone for its name. That is also the proof that it can be reached and that its certificate matches.
fn ask(node: Arc<Node>, view: &PeerView, answers: mpsc::UnboundedSender<(String, Option<String>)>) {
    let target = target_from(&view.announcement);
    let id = view.id.clone();
    tokio::spawn(async move {
        let name = tokio::time::timeout(DESCRIBE_TIMEOUT, node.describe(&target))
            .await
            .ok()
            .and_then(Result::ok);
        let _ = answers.send((id, name));
    });
}

/// Only the closest phone may send here, unless the user chose to share with several. Another PC may send only
/// while the user shows an open palm to this PC: that is how this PC says it is ready to receive.
fn trust_closest(node: &Node, views: &[PeerView], multi: bool, palm: bool) {
    let mut ordered: Vec<&PeerView> = views
        .iter()
        .filter(|v| palm || !crate::identity::is_hosted_by_phones(&v.announcement.fingerprint_prefix))
        .collect();
    ordered.sort_by(|a, b| b.rssi_dbm.total_cmp(&a.rssi_dbm));
    let allowed: Vec<String> = if multi {
        ordered.iter().map(|v| v.id.clone()).collect()
    } else {
        ordered.first().map(|v| v.id.clone()).into_iter().collect()
    };
    node.set_trusted(&allowed);
}

fn phone_of(view: &PeerView, known: &Known) -> Phone {
    Phone {
        id: view.id.clone(),
        name: known.name.clone().unwrap_or_else(|| {
            if crate::identity::is_hosted_by_phones(&view.announcement.fingerprint_prefix) {
                "Nearby PC".to_string()
            } else {
                "Nearby phone".to_string()
            }
        }),
        ready: known.name.is_some(),
        proximity: view.proximity,
        target: target_from(&view.announcement),
        is_pc: crate::identity::is_hosted_by_phones(&view.announcement.fingerprint_prefix),
    }
}

fn set_hint(events: &mpsc::UnboundedSender<Event>, last: &mut String, hint: &str) {
    if last != hint {
        *last = hint.to_string();
        let _ = events.send(Event::Hint(hint.to_string()));
    }
}
