//! Flick for Windows and Linux. A phone makes the gesture and this PC hears it over Bluetooth. Another PC makes it
//! with the camera: a closed fist takes the file, an open palm on the other PC receives it. The files travel over
//! Wi-Fi, with the same pairing engine and the same transfer core as the phone.

mod advertise;
mod airdrop;
mod audio;
mod avatar;
mod bluetooth;
mod camera;
mod catalog;
mod discovery;
mod effect;
mod glitch;
mod hand;
mod identity;
mod log;
mod models;
mod software;
mod spotlight;
mod stage;
mod vision;
mod wifi;
mod wifi_text;

slint::include_modules!();

use anyhow::{Context, Result};
use discovery::{Event, Phone};
use flick_core::{announcement_for, Identity, Node, Observer, OutgoingFile};
use flick_proto::ble::BleFrame;
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel, Weak};
use std::cell::RefCell;
use std::collections::{hash_map::DefaultHasher, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

/// How long after an effect ends before another may start.
const EFFECT_COOLDOWN: Duration = Duration::from_millis(1_500);
const MAX_RECENTS: usize = 30;
/// How long this PC stays ready to receive after the last open palm the camera saw.
const PALM_READY_FOR: Duration = Duration::from_secs(8);
/// How long a grabbed file waits for another PC before it comes back on the screen.
const GRAB_GIVES_BACK_AFTER: Duration = Duration::from_secs(9);
/// How long the gesture flag stays up in the Bluetooth frame after a grab.
const GESTURE_FLAG_FOR: Duration = Duration::from_millis(2_500);

#[derive(Clone)]
struct Picked {
    path: PathBuf,
    name: String,
    size: u64,
}

#[derive(Clone)]
struct Recent {
    name: String,
    detail: String,
    path: PathBuf,
}

#[derive(Default)]
struct State {
    files: Vec<Picked>,
    phones: Vec<Phone>,
    recents: Vec<Recent>,
    cancel: Option<CancellationToken>,
    sending: bool,
    effect_free_at: Option<Instant>,
    /// The file grabbed on this PC, waiting to be released on another one.
    holding: Option<stage::Card>,
    /// True while the PC to PC screen is open: the camera runs only then.
    pc_page: bool,
    /// Turns the camera on and off.
    camera_wanted: Option<Arc<watch::Sender<bool>>>,
    /// What the pairing engine says to the user, and what the camera says. The first one that is not empty is shown.
    hint_discovery: String,
    hint_camera: String,
    /// What the camera sees, in words, while it is on.
    camera_seen: String,
    /// The profile photos of the devices nearby, by device, and the devices whose photo was already asked for.
    avatars: HashMap<String, avatar::Photo>,
    avatar_asked: HashSet<String>,
    /// Counts the grabs, so a grab that was answered is not given back by its own timer.
    holding_token: u64,
    /// The software page: every program of this PC, the ones picked, the search, and where the full list is.
    program_ids: Vec<String>,
    program_chosen: HashSet<String>,
    program_filter: String,
    program_source: Option<PathBuf>,
    /// The file browser of the home page: the files found, the tab, the search and the disk.
    catalog: Vec<catalog::Entry>,
    category: i32,
    query: String,
    scanning: bool,
    space: Option<catalog::Space>,
    /// What the browser shows now, so the list is replaced only when it changes and keeps its scroll position.
    browser_key: u64,
}

/// What the hand gesture shares with the rest of the app.
#[derive(Clone)]
struct HandLinks {
    handle: Handle,
    /// True while an open palm was seen lately: this PC is ready to receive.
    palm: Arc<watch::Sender<bool>>,
    palm_generation: Arc<AtomicU64>,
    /// Changes at every grab. The Bluetooth frame and the pairing engine both follow it.
    grabbed: Arc<watch::Sender<u8>>,
}

impl HandLinks {
    fn grab(&self) {
        self.grabbed.send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Marks this PC as ready to receive, and ends that a few seconds after the last open palm.
    fn open_palm(&self) {
        let generation = self.palm_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.palm.send_replace(true);
        let (palm, current) = (self.palm.clone(), self.palm_generation.clone());
        self.handle.spawn(async move {
            tokio::time::sleep(PALM_READY_FOR).await;
            if current.load(Ordering::SeqCst) == generation {
                palm.send_replace(false);
            }
        });
    }
}

type Shared = Arc<Mutex<State>>;

thread_local! {
    /// The timer that drives the effect. Slint timers belong to the interface thread.
    static EFFECT_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn main() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let handle = runtime.handle().clone();

    let config = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("flick");
    let _ = std::fs::create_dir_all(&config);
    log::init(&config);
    let inbox = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Flick");
    std::fs::create_dir_all(&config).context("cannot create the settings folder")?;

    let identity = identity::load_or_create(&config)?;
    let alias = load_name(&config);
    let profile_id = format!("flk#{}", &flick_core_prefix(&identity)[..5]);

    let shared: Shared = Shared::default();
    let (camera_tx, camera_rx) = watch::channel(false);
    let (palm_tx, palm_rx) = watch::channel(false);
    let (grab_tx, grab_rx) = watch::channel(0u8);
    let (hand_tx, hand_rx) = mpsc::unbounded_channel::<camera::Update>();
    shared.lock().unwrap().camera_wanted = Some(Arc::new(camera_tx));
    let links = HandLinks {
        handle: handle.clone(),
        palm: Arc::new(palm_tx),
        palm_generation: Arc::new(AtomicU64::new(0)),
        grabbed: Arc::new(grab_tx),
    };
    camera::spawn(camera_rx, hand_tx);

    let window = MainWindow::new()?;
    let observer = Arc::new(UiObserver {
        weak: window.as_weak(),
        shared: shared.clone(),
        palm: palm_rx.clone(),
    });
    let node =
        Arc::new(runtime.block_on(Node::start(identity, alias.clone(), inbox, 0, observer))?);

    window.set_profile_initial(
        alias
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "F".to_string())
            .into(),
    );
    window.set_profile_name(alias.into());
    window.set_profile_id(profile_id.into());
    // The profile photo of the last run is offered again, and shown.
    if let Ok(jpeg) = std::fs::read(avatar::saved_path(&config)) {
        node.set_avatar(jpeg.clone());
        if let Ok(photo) = avatar::decode(&jpeg) {
            window.set_profile_photo(photo_image(&photo));
            window.set_profile_has_photo(true);
        }
    }

    // Bluetooth: listen for phones, and make this PC visible to them.
    let (heard_tx, heard_rx) = mpsc::channel(256);
    let (events_tx, events_rx) = mpsc::unbounded_channel::<Event>();
    let (multi_tx, multi_rx) = watch::channel(false);
    handle.spawn(listen_forever(heard_tx, events_tx.clone()));
    handle.spawn(advertise_forever(
        node.clone(),
        events_tx.clone(),
        grab_rx.clone(),
    ));
    let hold = Arc::new(wifi::Hold::default());
    handle.spawn(discovery::run(
        node.clone(),
        heard_rx,
        multi_rx,
        palm_rx,
        grab_rx,
        hold.clone(),
        events_tx,
    ));
    handle.spawn(pump_hands(
        hand_rx,
        shared.clone(),
        window.as_weak(),
        links.clone(),
    ));
    handle.spawn(pump_events(
        events_rx,
        handle.clone(),
        node.clone(),
        shared.clone(),
        window.as_weak(),
    ));

    wire(&window, &handle, &node, &shared, multi_tx, &links, &config);
    rescan(&handle, &shared, &window.as_weak());
    window.run()?;
    // Leaving the window returns this PC to its own network, if it had joined the network of a phone.
    runtime.block_on(hold.release());
    Ok(())
}

// ---------------------------------------------------------------- interface callbacks

fn wire(
    window: &MainWindow,
    handle: &Handle,
    node: &Arc<Node>,
    shared: &Shared,
    multi: watch::Sender<bool>,
    links: &HandLinks,
    config: &Path,
) {
    window.on_choose_files({
        let (handle, shared, weak) = (handle.clone(), shared.clone(), window.as_weak());
        move || {
            let (shared, weak) = (shared.clone(), weak.clone());
            handle.spawn(async move {
                let Some(picked) = rfd::AsyncFileDialog::new()
                    .set_title("Choose files to send")
                    .pick_files()
                    .await
                else {
                    return;
                };
                let files: Vec<Picked> = picked
                    .iter()
                    .filter_map(|file| {
                        let path = file.path().to_path_buf();
                        let size = std::fs::metadata(&path).ok()?.len();
                        Some(Picked {
                            name: file.file_name(),
                            path,
                            size,
                        })
                    })
                    .collect();
                let card = card_for(&files);
                shared.lock().unwrap().files = files;
                refresh(&weak, &shared);
                // The chosen file is shown large, with the rest of the window blurred.
                if let Some(card) = card {
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        ui.set_spot_pc(false);
                        stage::show(&ui, &card);
                    });
                }
            });
        }
    });

    window.on_search({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |text| {
            shared.lock().unwrap().query = text.to_string();
            show_browser(&weak, &shared);
        }
    });

    window.on_set_category({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |tab| {
            shared.lock().unwrap().category = tab;
            show_browser(&weak, &shared);
        }
    });

    window.on_toggle_item({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |index| {
            {
                let mut state = shared.lock().unwrap();
                let Some(entry) = visible_entries(&state).get(index as usize).map(|e| (*e).clone()) else {
                    return;
                };
                if let Some(at) = state.files.iter().position(|f| f.path == entry.path) {
                    state.files.remove(at);
                } else {
                    state.files.push(Picked {
                        path: entry.path,
                        name: entry.name,
                        size: entry.size,
                    });
                }
            }
            refresh(&weak, &shared);
        }
    });

    window.on_clear_selection({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move || {
            shared.lock().unwrap().files.clear();
            refresh(&weak, &shared);
        }
    });

    window.on_send_selection({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move || {
            // The chosen files are shown large, with the rest of the window blurred, and the user brings a device close.
            let card = card_for(&shared.lock().unwrap().files);
            if let Some(card) = card {
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_spot_pc(false);
                    stage::show(&ui, &card);
                });
            }
        }
    });

    // The same card for another PC: it is taken with the hand, or with the Grab button.
    window.on_grab_selection({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move || {
            let card = card_for(&shared.lock().unwrap().files);
            if let Some(card) = card {
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_spot_pc(true);
                    stage::show(&ui, &card);
                });
            }
        }
    });

    window.on_page_changed({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |page| {
            shared.lock().unwrap().pc_page = page == 2;
            refresh(&weak, &shared);
        }
    });

    window.on_rescan({
        let (handle, shared, weak) = (handle.clone(), shared.clone(), window.as_weak());
        move || rescan(&handle, &shared, &weak)
    });

    window.on_choose_program({
        let (handle, shared, weak) = (handle.clone(), shared.clone(), window.as_weak());
        move || {
            let (shared, weak) = (shared.clone(), weak.clone());
            handle.spawn(async move {
                let Some(folder) = rfd::AsyncFileDialog::new()
                    .set_title("Choose the folder of the program")
                    .pick_folder()
                    .await
                else {
                    return;
                };
                set_software(&weak, "Packing the folder, this can take a while.", true);
                let folder = folder.path().to_path_buf();
                let packed = tokio::task::spawn_blocking(move || {
                    software::pack_folder(&folder, &software::work_folder()?)
                })
                .await;
                match packed {
                    Ok(Ok(zip)) => {
                        let name = add_prepared(&shared, &weak, &zip);
                        set_software(
                            &weak,
                            &format!("{name} is ready. Pick a PC in Nearby to send it."),
                            false,
                        );
                    }
                    Ok(Err(error)) => set_software(&weak, &format!("Could not pack it: {error:#}"), false),
                    Err(error) => set_software(&weak, &format!("Could not pack it: {error}"), false),
                }
            });
        }
    });

    window.on_list_programs({
        let (handle, shared, weak) = (handle.clone(), shared.clone(), window.as_weak());
        move || {
            let (shared, weak) = (shared.clone(), weak.clone());
            handle.spawn(async move {
                if !software::winget_available().await {
                    set_software(&weak, "Listing programs needs winget, which comes with Windows 10 and 11.", false);
                    return;
                }
                set_software(&weak, "Listing the programs of this PC.", true);
                let result = match software::work_folder() {
                    Ok(folder) => software::export_installed(&folder).await,
                    Err(error) => Err(error),
                };
                match result {
                    Ok((path, _)) => {
                        let text = std::fs::read_to_string(&path).unwrap_or_default();
                        let ids = software::installed_program_names(&text).await;
                        {
                            let mut state = shared.lock().unwrap();
                            state.program_ids = ids;
                            state.program_chosen.clear();
                            state.program_filter.clear();
                            state.program_source = Some(path);
                        }
                        set_software(&weak, "", false);
                        let _ = weak.upgrade_in_event_loop(|ui| ui.set_software_picking(true));
                        show_programs(&weak, &shared);
                    }
                    Err(error) => set_software(&weak, &format!("{error:#}"), false),
                }
            });
        }
    });

    window.on_toggle_program({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |index| {
            {
                let mut state = shared.lock().unwrap();
                if let Some(id) = visible_programs(&state).get(index as usize).cloned() {
                    if !state.program_chosen.remove(&id) {
                        state.program_chosen.insert(id);
                    }
                }
            }
            show_programs(&weak, &shared);
        }
    });

    window.on_filter_programs({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |text| {
            shared.lock().unwrap().program_filter = text.to_string();
            show_programs(&weak, &shared);
        }
    });

    window.on_cancel_programs({
        let weak = window.as_weak();
        move || {
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_software_picking(false));
        }
    });

    window.on_send_programs({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move || {
            let (source, chosen) = {
                let state = shared.lock().unwrap();
                (state.program_source.clone(), state.program_chosen.clone())
            };
            let Some(source) = source else { return };
            let written = software::work_folder()
                .and_then(|folder| software::write_selection(&source, &chosen, &folder));
            match written {
                Ok(path) => {
                    let name = add_prepared(&shared, &weak, &path);
                    let _ = weak.upgrade_in_event_loop(|ui| ui.set_software_picking(false));
                    set_software(
                        &weak,
                        &format!("{} chosen. Send {name} to a PC nearby, which installs them with winget.", chosen.len()),
                        false,
                    );
                }
                Err(error) => set_software(&weak, &format!("{error:#}"), false),
            }
        }
    });

    window.on_choose_photo({
        let (handle, node, weak, config) = (
            handle.clone(),
            node.clone(),
            window.as_weak(),
            config.to_path_buf(),
        );
        move || {
            let (node, weak, config) = (node.clone(), weak.clone(), config.clone());
            handle.spawn(async move {
                let Some(picked) = rfd::AsyncFileDialog::new()
                    .set_title("Choose your photo")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                    .await
                else {
                    return;
                };
                let path = picked.path().to_path_buf();
                let made = tokio::task::spawn_blocking(move || avatar::thumbnail(&path)).await;
                let jpeg = match made {
                    Ok(Ok(jpeg)) => jpeg,
                    Ok(Err(error)) => {
                        let _ = weak.upgrade_in_event_loop(move |ui| {
                            ui.set_hint(format!("This picture cannot be used: {error:#}").into());
                        });
                        return;
                    }
                    Err(_) => return,
                };
                let _ = std::fs::write(avatar::saved_path(&config), &jpeg);
                node.set_avatar(jpeg.clone());
                if let Ok(photo) = avatar::decode(&jpeg) {
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        ui.set_profile_photo(photo_image(&photo));
                        ui.set_profile_has_photo(true);
                    });
                }
            });
        }
    });

    window.on_send_nearby({
        let (handle, node, shared, weak) = (
            handle.clone(),
            node.clone(),
            shared.clone(),
            window.as_weak(),
        );
        move || {
            // The closest phone. A PC is reached with the hand, not with this button.
            let phone = {
                let state = shared.lock().unwrap();
                state
                    .phones
                    .iter()
                    .filter(|p| !p.is_pc)
                    .max_by(|a, b| a.proximity.total_cmp(&b.proximity))
                    .cloned()
            };
            if let Some(phone) = phone {
                if let Some(ui) = weak.upgrade() {
                    stage::close(&ui);
                }
                start_send(&handle, &node, &shared, &weak, phone);
            }
        }
    });

    window.on_install_programs({
        let (handle, weak) = (handle.clone(), window.as_weak());
        move || {
            let weak = weak.clone();
            handle.spawn(async move {
                if !software::winget_available().await {
                    set_software(&weak, "Installing programs needs winget, which comes with Windows 10 and 11.", false);
                    return;
                }
                let Some(list) = rfd::AsyncFileDialog::new()
                    .set_title("Choose the list of programs")
                    .add_filter("Program list", &["json"])
                    .pick_file()
                    .await
                else {
                    return;
                };
                set_software(
                    &weak,
                    "Installing the programs with winget. This can take several minutes.",
                    true,
                );
                match software::install_from_list(list.path()).await {
                    Ok(count) => set_software(&weak, &format!("winget finished the {count} programs of the list."), false),
                    Err(error) => set_software(&weak, &format!("{error:#}"), false),
                }
            });
        }
    });

    window.on_remove_file({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |index| {
            {
                let mut state = shared.lock().unwrap();
                if (index as usize) < state.files.len() {
                    state.files.remove(index as usize);
                }
            }
            refresh(&weak, &shared);
        }
    });

    window.on_send_to({
        let (handle, node, shared, weak) = (
            handle.clone(),
            node.clone(),
            shared.clone(),
            window.as_weak(),
        );
        move |index| {
            let phone = shared.lock().unwrap().phones.get(index as usize).cloned();
            if let Some(phone) = phone {
                start_send(&handle, &node, &shared, &weak, phone);
            }
        }
    });

    window.on_open_recent({
        let shared = shared.clone();
        move |index| {
            let path = shared
                .lock()
                .unwrap()
                .recents
                .get(index as usize)
                .map(|r| r.path.clone());
            if let Some(path) = path {
                let _ = open::that_detached(path);
            }
        }
    });

    window.on_remove_recent({
        let (shared, weak) = (shared.clone(), window.as_weak());
        move |index| {
            {
                let mut state = shared.lock().unwrap();
                if (index as usize) < state.recents.len() {
                    state.recents.remove(index as usize);
                }
            }
            refresh(&weak, &shared);
        }
    });

    window.on_grab({
        let (shared, weak, links) = (shared.clone(), window.as_weak(), links.clone());
        move || grab_now(&shared, &weak, &links)
    });

    window.on_release({
        let (shared, weak, links) = (shared.clone(), window.as_weak(), links.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            // Releasing is the same as showing an open palm: this PC is ready to receive.
            links.open_palm();
            let held = shared.lock().unwrap().holding.take();
            ui.set_holding(false);
            if let Some(card) = held {
                stage::release(&ui, &card);
            }
        }
    });

    window.on_dismiss_spotlight({
        let weak = window.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                stage::close(&ui);
            }
        }
    });

    window.on_multi_changed(move |on| {
        let _ = multi.send(on);
    });

    window.on_cancel_transfer({
        let shared = shared.clone();
        move || {
            if let Some(cancel) = shared.lock().unwrap().cancel.clone() {
                cancel.cancel();
            }
        }
    });

    window.on_dismiss_card({
        let weak = window.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_card_visible(false);
            }
        }
    });

    window.on_save_name({
        let (handle, weak, config) = (handle.clone(), window.as_weak(), config.to_path_buf());
        move |name| {
            let name = name.trim();
            if !name.is_empty() {
                let _ = std::fs::write(config.join("name.txt"), name);
            }
            // The boost effect of Asphalt plays on the button, with its sound.
            play_glitch(&handle, &weak);
        }
    });
}

// ---------------------------------------------------------------- the glitch

/// True while the effect plays, so a second press does not start it again on top of itself.
static GLITCHING: AtomicBool = AtomicBool::new(false);

fn slint_move(m: glitch::DrawnMove) -> GlitchMove {
    GlitchMove {
        scale: m.scale,
        dx: m.dx,
        dy: m.dy,
        alpha: m.alpha,
    }
}

fn slint_bars(bars: &[glitch::DrawnBar]) -> ModelRc<GlitchBar> {
    let items: Vec<GlitchBar> = bars
        .iter()
        .map(|b| GlitchBar {
            kind: b.kind,
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
            alpha: b.alpha,
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

/// Turns what the effect draws into the structure of the interface. It runs on the interface thread.
fn slint_fx(fx: &glitch::Fx) -> GlitchFx {
    GlitchFx {
        active: fx.active,
        split: fx.split,
        split_at: fx.split_at,
        whole: slint_move(fx.whole),
        left: slint_move(fx.left),
        right: slint_move(fx.right),
        ghost: fx.ghost,
        halo: fx.halo,
        halo_size: fx.halo_size,
        neon: fx.neon,
        tint: fx.tint,
        back: slint_bars(&fx.back),
        front: slint_bars(&fx.front),
    }
}

/// Plays the effect on the Save name button, image after image, and the sound with it.
fn play_glitch(handle: &Handle, weak: &Weak<MainWindow>) {
    if GLITCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    audio::play_glitch();
    let weak = weak.clone();
    handle.spawn(async move {
        for step in glitch::steps() {
            let fx = glitch::fx_of(&step);
            let _ = weak.upgrade_in_event_loop(move |ui| ui.set_glitch(slint_fx(&fx)));
            let pause = Duration::from_secs_f32(step.ticks as f32 * glitch::TICK_SECONDS);
            tokio::time::sleep(pause).await;
        }
        let _ = weak.upgrade_in_event_loop(|ui| ui.set_glitch(slint_fx(&glitch::Fx::default())));
        GLITCHING.store(false, Ordering::SeqCst);
    });
}

// ---------------------------------------------------------------- software

/// The programs that match the search, in the order of the list.
fn visible_programs(state: &State) -> Vec<String> {
    let search = state.program_filter.to_lowercase();
    state
        .program_ids
        .iter()
        .filter(|id| search.is_empty() || id.to_lowercase().contains(&search))
        .cloned()
        .collect()
}

/// Puts the programs that match the search on the screen, with the ones that are ticked.
fn show_programs(weak: &Weak<MainWindow>, shared: &Shared) {
    let (items, chosen): (Vec<(String, bool)>, usize) = {
        let state = shared.lock().unwrap();
        let items = visible_programs(&state)
            .into_iter()
            .map(|id| {
                let ticked = state.program_chosen.contains(&id);
                (id, ticked)
            })
            .collect();
        (items, state.program_chosen.len())
    };
    let _ = weak.upgrade_in_event_loop(move |ui| {
        let rows: Vec<ProgramItem> = items
            .into_iter()
            .map(|(id, checked)| ProgramItem {
                id: id.into(),
                checked,
            })
            .collect();
        ui.set_software_programs(ModelRc::new(VecModel::from(rows)));
        ui.set_software_chosen(chosen as i32);
    });
}

fn set_software(weak: &Weak<MainWindow>, status: &str, busy: bool) {
    let status = status.to_string();
    let _ = weak.upgrade_in_event_loop(move |ui| {
        ui.set_software_status(status.into());
        ui.set_software_busy(busy);
    });
}

/// Puts a file made by the software page among the files to send, and shows it in the spotlight.
/// Returns its name.
fn add_prepared(shared: &Shared, weak: &Weak<MainWindow>, path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let card = {
        let mut state = shared.lock().unwrap();
        state.files.push(Picked {
            path: path.to_path_buf(),
            name: name.clone(),
            size,
        });
        card_for(&state.files)
    };
    refresh(weak, shared);
    if let Some(card) = card {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_spot_pc(false);
            stage::show(&ui, &card);
        });
    }
    name
}

// ---------------------------------------------------------------- showing state

/// Puts the chosen files, the phones and the recent files on the screen.
fn refresh(weak: &Weak<MainWindow>, shared: &Shared) {
    let (files, phones, recents, hint, pc_hint, avatars, camera_on) = {
        let mut state = shared.lock().unwrap();
        // The camera is on only on the PC to PC screen, the one place where a hand is used, to grab a file for
        // another PC or to receive one from it. Between a phone and a PC there is no camera.
        let wanted = state.pc_page;
        if let Some(camera) = &state.camera_wanted {
            camera.send_if_modified(|current| {
                let changed = *current != wanted;
                *current = wanted;
                changed
            });
        }
        if !wanted {
            state.hint_camera.clear();
            state.camera_seen.clear();
        }
        (
            state.files.clone(),
            state.phones.clone(),
            state.recents.clone(),
            state.hint_discovery.clone(),
            state.hint_camera.clone(),
            state.avatars.clone(),
            wanted,
        )
    };
    let _ = weak.upgrade_in_event_loop(move |ui| {
        let file_items: Vec<FileItem> = files
            .iter()
            .map(|f| FileItem {
                name: f.name.clone().into(),
                size: format_bytes(f.size).into(),
            })
            .collect();
        let phone_items: Vec<PhoneItem> = phones.iter().map(|p| phone_item(p, &avatars)).collect();
        let recent_items: Vec<RecentItem> = recents
            .iter()
            .map(|r| RecentItem {
                name: r.name.clone().into(),
                detail: r.detail.clone().into(),
            })
            .collect();
        ui.set_files(ModelRc::new(VecModel::from(file_items)));
        ui.set_phones(ModelRc::new(VecModel::from(phone_items)));
        ui.set_recents(ModelRc::new(VecModel::from(recent_items)));
        ui.set_hint(hint.into());
        ui.set_pc_hint(pc_hint.into());
        ui.set_nearby_phone(phones.iter().any(|p| !p.is_pc));
        ui.set_nearby_pc(phones.iter().any(|p| p.is_pc));
        ui.set_camera_live(camera_on);
    });
    show_browser(weak, shared);
}

// ---------------------------------------------------------------- the file browser

/// The most rows the list shows at once. The list scrolls, and a search narrows it.
const MAX_ROWS: usize = 3_000;

/// The files of the current tab that match the search.
fn visible_entries(state: &State) -> Vec<&catalog::Entry> {
    let mask = catalog::tab_mask(state.category);
    let search = state.query.trim().to_lowercase();
    state
        .catalog
        .iter()
        // All lists the files that belong to a tab. A library or a build file that sits in a folder is not one of them.
        .filter(|e| match mask {
            Some(m) => e.kinds & m != 0,
            None => e.kinds != 0,
        })
        .filter(|e| search.is_empty() || e.name.to_lowercase().contains(&search))
        .take(MAX_ROWS)
        .collect()
}

/// A row before it becomes an interface item, so it can cross to the interface thread.
struct Row {
    name: String,
    detail: String,
    badge: String,
    family: u8,
    selected: bool,
}

/// The colour of a family of files, and its soft background.
fn family_colors(family: u8) -> (slint::Color, slint::Color) {
    let (tint, soft) = match family {
        catalog::DOCUMENTS => ((0x5B, 0x6E, 0xE1), (0xE7, 0xEA, 0xFB)),
        catalog::VIDEOS => ((0xE5, 0x64, 0x5F), (0xFB, 0xE4, 0xE2)),
        catalog::AUDIO => ((0x8A, 0x63, 0xD2), (0xEE, 0xE6, 0xF8)),
        catalog::APPS => ((0x1F, 0xAE, 0x9F), (0xDD, 0xF3, 0xF0)),
        catalog::IMAGES => ((0x4F, 0xA3, 0x6B), (0xE2, 0xF1, 0xE8)),
        catalog::DOWNLOADS => ((0xF2, 0x7B, 0x35), (0xFD, 0xEB, 0xDD)),
        _ => ((0x73, 0x79, 0x89), (0xEE, 0xEE, 0xEA)),
    };
    (
        slint::Color::from_rgb_u8(tint.0, tint.1, tint.2),
        slint::Color::from_rgb_u8(soft.0, soft.1, soft.2),
    )
}

/// Puts the list of the home page on the screen, with the selection and the disk. The list is replaced only when
/// something it shows changed.
fn show_browser(weak: &Weak<MainWindow>, shared: &Shared) {
    let now = catalog::now_secs();
    let (rows, count, total, space, scanning, counts) = {
        let mut state = shared.lock().unwrap();
        let rows: Vec<Row> = visible_entries(&state)
            .into_iter()
            .map(|e| Row {
                name: e.name.clone(),
                detail: format!("{}, {}", format_bytes(e.size), catalog::age_text(e.modified, now)),
                badge: catalog::badge(&e.path),
                family: catalog::family(e.kinds),
                selected: state.files.iter().any(|f| f.path == e.path),
            })
            .collect();
        let mut hasher = DefaultHasher::new();
        state.category.hash(&mut hasher);
        state.query.hash(&mut hasher);
        state.catalog.len().hash(&mut hasher);
        state.scanning.hash(&mut hasher);
        for row in &rows {
            row.name.hash(&mut hasher);
            row.selected.hash(&mut hasher);
        }
        let key = hasher.finish();
        let changed = key != state.browser_key;
        state.browser_key = key;
        let total: u64 = state.files.iter().map(|f| f.size).sum();
        let rows = changed.then_some(rows);
        // How many files each tab holds, in the order of the tiles: All, then the six categories.
        let counts: Vec<i32> = (0..=6)
            .map(|tab| {
                state
                    .catalog
                    .iter()
                    .filter(|e| match catalog::tab_mask(tab) {
                        Some(mask) => e.kinds & mask != 0,
                        None => e.kinds != 0,
                    })
                    .count() as i32
            })
            .collect();
        (rows, state.files.len(), total, state.space, state.scanning, counts)
    };
    let _ = weak.upgrade_in_event_loop(move |ui| {
        if let Some(rows) = rows {
            let items: Vec<BrowseItem> = rows
                .into_iter()
                .map(|row| {
                    let (tint, soft) = family_colors(row.family);
                    BrowseItem {
                        name: row.name.into(),
                        detail: row.detail.into(),
                        badge: row.badge.into(),
                        tint,
                        soft,
                        selected: row.selected,
                    }
                })
                .collect();
            ui.set_browser(ModelRc::new(VecModel::from(items)));
        }
        ui.set_category_counts(ModelRc::new(VecModel::from(counts)));
        ui.set_scanning(scanning);
        ui.set_selected_count(count as i32);
        ui.set_selected_text(format_bytes(total).into());
        if let Some(space) = space {
            ui.set_storage_percent(space.used());
            ui.set_storage_title(format!("{}% used", (space.used() * 100.0).round() as u32).into());
            ui.set_storage_text(
                format!("{} free of {}", format_bytes(space.free), format_bytes(space.total)).into(),
            );
        }
    });
}

/// Walks the folders of the user again, away from the interface, and shows the result.
fn rescan(handle: &Handle, shared: &Shared, weak: &Weak<MainWindow>) {
    {
        let mut state = shared.lock().unwrap();
        if state.scanning {
            return;
        }
        state.scanning = true;
    }
    show_browser(weak, shared);
    let (shared, weak) = (shared.clone(), weak.clone());
    handle.spawn(async move {
        let found = tokio::task::spawn_blocking(|| (catalog::scan(), catalog::space())).await;
        {
            let mut state = shared.lock().unwrap();
            if let Ok((entries, space)) = found {
                state.catalog = entries;
                state.space = space;
            }
            state.scanning = false;
        }
        show_browser(&weak, &shared);
    });
}


fn photo_image(photo: &avatar::Photo) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &photo.rgba,
        photo.width,
        photo.height,
    ))
}

fn phone_item(phone: &Phone, avatars: &HashMap<String, avatar::Photo>) -> PhoneItem {
    const COLORS: [(u8, u8, u8); 6] = [
        (0xFF, 0x8A, 0x3D),
        (0x22, 0xC7, 0xB8),
        (0xF2, 0x65, 0x5A),
        (0xE5, 0x48, 0x6F),
        (0x3B, 0x82, 0xF6),
        (0x8B, 0x5C, 0xF6),
    ];
    let hash = phone.name.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(b as usize)
    });
    let (r, g, b) = COLORS[hash % COLORS.len()];
    PhoneItem {
        id: phone.id.clone().into(),
        name: phone.name.clone().into(),
        initials: phone
            .name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default()
            .into(),
        status: (if phone.ready { "Ready" } else { "Connecting" }).into(),
        ready: phone.ready,
        proximity: phone.proximity,
        color: slint::Color::from_rgb_u8(r, g, b),
        photo: avatars
            .get(&phone.id)
            .map(photo_image)
            .unwrap_or_default(),
        has_photo: avatars.contains_key(&phone.id),
        is_pc: phone.is_pc,
    }
}

#[allow(clippy::too_many_arguments)]
fn show_card(
    weak: &Weak<MainWindow>,
    title: String,
    detail: String,
    progress: f32,
    finished: bool,
    ok: bool,
    can_cancel: bool,
) {
    let _ = weak.upgrade_in_event_loop(move |ui| {
        ui.set_card_title(title.into());
        ui.set_card_detail(detail.into());
        ui.set_card_progress(progress);
        ui.set_card_finished(finished);
        ui.set_card_ok(ok);
        ui.set_card_can_cancel(can_cancel);
        ui.set_card_visible(true);
    });
}

// ---------------------------------------------------------------- events from the phones

/// Asks a device nearby for its profile photo, once, and keeps it. A device that has none, or does not answer, is
/// asked again after a while.
fn fetch_photo(
    handle: &Handle,
    node: &Arc<Node>,
    shared: &Shared,
    weak: &Weak<MainWindow>,
    phone: Phone,
) {
    let (node, shared, weak) = (node.clone(), shared.clone(), weak.clone());
    handle.spawn(async move {
        let photo = match node.fetch_avatar(&phone.target).await {
            Ok(Some(jpeg)) => avatar::decode(&jpeg).ok(),
            _ => None,
        };
        match photo {
            Some(photo) => {
                shared.lock().unwrap().avatars.insert(phone.id.clone(), photo);
                refresh(&weak, &shared);
            }
            None => {
                tokio::time::sleep(Duration::from_secs(15)).await;
                shared.lock().unwrap().avatar_asked.remove(&phone.id);
            }
        }
    });
}

async fn pump_events(
    mut events: mpsc::UnboundedReceiver<Event>,
    handle: Handle,
    node: Arc<Node>,
    shared: Shared,
    weak: Weak<MainWindow>,
) {
    while let Some(event) = events.recv().await {
        match event {
            Event::Phones(phones) => {
                let to_ask: Vec<Phone> = {
                    let mut state = shared.lock().unwrap();
                    state.phones = phones;
                    let wanted: Vec<Phone> = state
                        .phones
                        .iter()
                        .filter(|p| p.ready && !state.avatar_asked.contains(&p.id))
                        .cloned()
                        .collect();
                    for phone in &wanted {
                        state.avatar_asked.insert(phone.id.clone());
                    }
                    wanted
                };
                for phone in to_ask {
                    fetch_photo(&handle, &node, &shared, &weak, phone);
                }
                refresh(&weak, &shared);
            }
            Event::Hint(hint) => {
                shared.lock().unwrap().hint_discovery = hint;
                refresh(&weak, &shared);
            }
            Event::Paired { phone, first } => {
                // A pairing never interrupts a send, and a send starts only from a pairing or from the Send button.
                let files = {
                    let state = shared.lock().unwrap();
                    if state.sending {
                        log::line("pairing ignored: a transfer is running");
                        continue;
                    }
                    state.files.clone()
                };
                if phone.is_pc {
                    // The spotlight already played the grab, so no wave: the file just goes.
                    if !files.is_empty() {
                        start_send(&handle, &node, &shared, &weak, phone);
                    }
                } else if files.is_empty() {
                    // Nothing to send. The effect plays only the first time two devices link.
                    if first {
                        play_effect(
                            &shared,
                            &weak,
                            format!("Connected to {}", phone.name),
                            "Ready to receive".to_string(),
                        );
                    }
                } else {
                    let title = match files.len() {
                        1 => files[0].name.clone(),
                        n => format!("{} and {} more", files[0].name, n - 1),
                    };
                    play_effect(&shared, &weak, title, format!("Sending to {}", phone.name));
                    // The files were chosen before the devices met: meeting is the whole gesture.
                    start_send(&handle, &node, &shared, &weak, phone);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the hand gesture

/// The user grabbed the chosen files: the card leaves the screen, and the gesture flag goes up, so the PC with an
/// open palm nearby pairs with this one.
fn grab_now(shared: &Shared, weak: &Weak<MainWindow>, links: &HandLinks) {
    let token = {
        let mut state = shared.lock().unwrap();
        if state.holding.is_some() || state.sending {
            return;
        }
        let Some(card) = card_for(&state.files) else {
            return;
        };
        state.holding = Some(card);
        state.holding_token += 1;
        state.holding_token
    };
    links.grab();
    let _ = weak.upgrade_in_event_loop(|ui| {
        ui.set_holding(true);
        if ui.get_spot_active() {
            stage::grab(&ui);
        }
    });
    // Nobody took the file: it comes back on the screen, and the next grab works.
    let (shared, weak) = (shared.clone(), weak.clone());
    links.handle.spawn(async move {
        tokio::time::sleep(GRAB_GIVES_BACK_AFTER).await;
        give_back(&shared, &weak, token);
    });
}

/// Puts a grabbed file back on the screen when no PC took it.
fn give_back(shared: &Shared, weak: &Weak<MainWindow>, token: u64) {
    let card = {
        let mut state = shared.lock().unwrap();
        if state.holding_token != token || state.sending {
            return;
        }
        state.holding.take()
    };
    let Some(card) = card else { return };
    let _ = weak.upgrade_in_event_loop(move |ui| {
        ui.set_holding(false);
        stage::release(&ui, &card);
    });
}

/// Follows what the camera sees: a closed fist grabs, an open palm makes this PC ready to receive.
async fn pump_hands(
    mut updates: mpsc::UnboundedReceiver<camera::Update>,
    shared: Shared,
    weak: Weak<MainWindow>,
    links: HandLinks,
) {
    while let Some(update) = updates.recv().await {
        match update {
            camera::Update::Status(message) => {
                {
                    let mut state = shared.lock().unwrap();
                    state.hint_camera = if message.is_empty() {
                        if state.files.is_empty() {
                            "Show an open palm to receive from the other PC.".to_string()
                        } else {
                            "Show an open palm, then close your fist to grab the file.".to_string()
                        }
                    } else {
                        message
                    };
                }
                refresh(&weak, &shared);
            }
            camera::Update::Seen(label) => {
                shared.lock().unwrap().camera_seen = label.to_string();
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_camera_seen(label.into()));
            }
            camera::Update::Hand(hand::HandEvent::FistClosed) => grab_now(&shared, &weak, &links),
            camera::Update::Hand(hand::HandEvent::PalmOpen) => links.open_palm(),
        }
    }
}

/// What the spotlight shows for a file that arrives.
fn incoming_card(names: &[String], total_bytes: u64) -> stage::Card {
    let extension = names
        .first()
        .and_then(|name| Path::new(name).extension())
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_else(|| "FILE".to_string());
    match names {
        [only] => stage::Card {
            title: only.clone(),
            detail: format_bytes(total_bytes),
            extension,
            preview: None,
        },
        many => stage::Card {
            title: format!("{} files", many.len()),
            detail: format_bytes(total_bytes),
            extension: many.len().to_string(),
            preview: None,
        },
    }
}

// ---------------------------------------------------------------- the effect

fn play_effect(shared: &Shared, weak: &Weak<MainWindow>, title: String, subtitle: String) {
    {
        let mut state = shared.lock().unwrap();
        // A run in progress, or one that just ended, is not started again.
        if state
            .effect_free_at
            .is_some_and(|free_at| Instant::now() < free_at)
        {
            return;
        }
        state.effect_free_at = Some(
            Instant::now() + Duration::from_millis(airdrop::TOTAL_MS as u64) + EFFECT_COOLDOWN,
        );
    }
    let weak = weak.clone();
    let shared = shared.clone();
    let _ = weak.clone().upgrade_in_event_loop(move |ui| {
        ui.set_fx_title(title.into());
        ui.set_fx_subtitle(subtitle.into());
        // The file card is in the picture for the instant of the snapshot, so the wave crosses it too.
        ui.set_fx_card(true);
        let snapshot = ui.window().take_snapshot();
        ui.set_fx_card(false);
        let Ok(snapshot) = snapshot else {
            shared.lock().unwrap().effect_free_at = None;
            return;
        };
        let effect = Rc::new(effect::Effect::new(
            snapshot.as_bytes(),
            snapshot.width() as usize,
            snapshot.height() as usize,
        ));
        let (width, height) = effect.size();
        let draw = move |ui: &MainWindow, elapsed_ms: f32| {
            let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width as u32, height as u32);
            effect.render(&airdrop::frame(elapsed_ms), buffer.make_mut_bytes());
            ui.set_fx_image(Image::from_rgba8(buffer));
        };
        draw(&ui, 0.0);
        ui.set_fx_active(true);

        let started = Instant::now();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                let elapsed = started.elapsed().as_secs_f32() * 1000.0;
                if elapsed >= airdrop::TOTAL_MS {
                    ui.set_fx_active(false);
                    EFFECT_TIMER.with(|slot| {
                        if let Some(timer) = slot.borrow().as_ref() {
                            timer.stop();
                        }
                    });
                } else {
                    draw(&ui, elapsed);
                }
            },
        );
        EFFECT_TIMER.with(|slot| *slot.borrow_mut() = Some(timer));
    });
}

// ---------------------------------------------------------------- sending

fn start_send(
    handle: &Handle,
    node: &Arc<Node>,
    shared: &Shared,
    weak: &Weak<MainWindow>,
    phone: Phone,
) {
    let cancel = CancellationToken::new();
    let files = {
        let mut state = shared.lock().unwrap();
        if state.sending || state.files.is_empty() {
            return;
        }
        state.sending = true;
        state.cancel = Some(cancel.clone());
        state.files.clone()
    };
    let total: u64 = files.iter().map(|f| f.size).sum();
    log::line(&format!(
        "send starts to {} ({} files, {} bytes)",
        phone.id,
        files.len(),
        total
    ));
    show_card(
        weak,
        format!("Sending to {}", phone.name),
        format!("{} files, {}", files.len(), format_bytes(total)),
        0.0,
        false,
        false,
        true,
    );

    let (node, shared, weak) = (node.clone(), shared.clone(), weak.clone());
    handle.spawn(async move {
        let outgoing: Vec<OutgoingFile> = files
            .iter()
            .map(|f| OutgoingFile::from_path(&f.path, f.name.clone(), f.size))
            .collect();
        let last_percent = Arc::new(AtomicU32::new(u32::MAX));
        let progress_weak = weak.clone();
        let result = node
            .send(
                &phone.target,
                &outgoing,
                move |done, all| {
                    let progress = if all == 0 {
                        0.0
                    } else {
                        done as f32 / all as f32
                    };
                    // A transfer reports often. The screen needs a change of one percent to move.
                    let percent = (progress * 100.0) as u32;
                    if last_percent.swap(percent, Ordering::Relaxed) != percent {
                        let _ = progress_weak
                            .upgrade_in_event_loop(move |ui| ui.set_card_progress(progress));
                    }
                },
                cancel,
            )
            .await;

        {
            let mut state = shared.lock().unwrap();
            state.sending = false;
            state.cancel = None;
            state.holding = None;
            if result.is_ok() {
                for file in &files {
                    state.recents.insert(
                        0,
                        Recent {
                            name: file.name.clone(),
                            detail: format!("To {} · {}", phone.name, format_bytes(file.size)),
                            path: file.path.clone(),
                        },
                    );
                }
                state.recents.truncate(MAX_RECENTS);
                state.files.clear();
            }
        }
        match &result {
            Ok(()) => log::line("send finished"),
            Err(error) => log::line(&format!("send failed: {error:#}")),
        }
        match result {
            Ok(()) => show_card(
                &weak,
                format!("Sent to {}", phone.name),
                format!("{} files", files.len()),
                1.0,
                true,
                true,
                false,
            ),
            Err(error) => show_card(
                &weak,
                "The transfer stopped".to_string(),
                error.to_string(),
                0.0,
                true,
                false,
                false,
            ),
        }
        let _ = weak.upgrade_in_event_loop(|ui| ui.set_holding(false));
        refresh(&weak, &shared);
    });
}

// ---------------------------------------------------------------- receiving

/// Shows what the node receives. Files land in the Downloads folder, inside `Flick`.
struct UiObserver {
    weak: Weak<MainWindow>,
    shared: Shared,
    /// True while this PC shows it is ready to receive with an open palm.
    palm: watch::Receiver<bool>,
}

impl Observer for UiObserver {
    fn on_event(&self, event: flick_core::Event) {
        use flick_core::Event as Node;
        match event {
            Node::IncomingStarted {
                sender,
                file_names,
                total_bytes,
                ..
            } => {
                let detail = match file_names.len() {
                    1 => format!("{}, {}", file_names[0], format_bytes(total_bytes)),
                    n => format!("{n} files, {}", format_bytes(total_bytes)),
                };
                // A hand opened for it: the file comes back on the screen, large, as it left the other PC.
                if *self.palm.borrow() {
                    let card = incoming_card(&file_names, total_bytes);
                    let _ = self
                        .weak
                        .upgrade_in_event_loop(move |ui| stage::release(&ui, &card));
                }
                show_card(
                    &self.weak,
                    format!("Receiving from {sender}"),
                    detail,
                    0.0,
                    false,
                    false,
                    false,
                );
            }
            Node::Progress {
                done_bytes,
                total_bytes,
                ..
            } => {
                let progress = if total_bytes == 0 {
                    0.0
                } else {
                    done_bytes as f32 / total_bytes as f32
                };
                let _ = self
                    .weak
                    .upgrade_in_event_loop(move |ui| ui.set_card_progress(progress));
            }
            Node::FileReceived { path, .. } => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                {
                    let mut state = self.shared.lock().unwrap();
                    state.recents.insert(
                        0,
                        Recent {
                            name,
                            detail: format!("Received · {}", format_bytes(size)),
                            path,
                        },
                    );
                    state.recents.truncate(MAX_RECENTS);
                }
                refresh(&self.weak, &self.shared);
            }
            Node::Finished { ok, .. } => {
                let (title, detail) = if ok {
                    (
                        "Received".to_string(),
                        "Saved in Downloads/Flick".to_string(),
                    )
                } else {
                    (
                        "The transfer stopped".to_string(),
                        "Nothing was lost on this PC, try again.".to_string(),
                    )
                };
                show_card(
                    &self.weak,
                    title,
                    detail,
                    if ok { 1.0 } else { 0.0 },
                    true,
                    ok,
                    false,
                );
            }
            Node::Declined { .. } => {}
        }
    }
}

// ---------------------------------------------------------------- Bluetooth tasks

/// Listens for phones, and tries again later when Bluetooth is off or comes back.
async fn listen_forever(out: mpsc::Sender<bluetooth::Heard>, events: mpsc::UnboundedSender<Event>) {
    loop {
        if let Err(error) = bluetooth::listen(out.clone()).await {
            let _ = events.send(Event::Hint(error.to_string()));
        }
        if out.is_closed() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Keeps this PC advertised with its current address, and again when the network changes. After a grab, the
/// frame carries the gesture flag for a moment, so a PC with an open palm nearby answers it.
async fn advertise_forever(
    node: Arc<Node>,
    events: mpsc::UnboundedSender<Event>,
    mut grabs: watch::Receiver<u8>,
) {
    // With no address yet the frame carries zeros. The phone still sees this PC, and creates the network it will join.
    let mut current: Option<(([u8; 4], bool, u8), advertise::Advertiser)> = None;
    let mut gesture_until: Option<Instant> = None;
    let mut sequence = 0u8;
    loop {
        let address = local_ipv4().unwrap_or([0; 4]);
        let gesture = gesture_until.is_some_and(|until| Instant::now() < until);
        let key = (address, gesture, sequence);
        if current.as_ref().map(|(known, _)| *known) != Some(key) {
            current = None;
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
                .to_le_bytes();
            if let Some(announcement) =
                announcement_for(node.identity(), address, node.port(), nonce)
            {
                let frame = BleFrame {
                    announcement,
                    gesture,
                    gesture_seq: sequence,
                };
                match advertise::Advertiser::start(frame).await {
                    Ok(advertiser) => current = Some((key, advertiser)),
                    Err(error) => {
                        let _ = events.send(Event::Hint(format!(
                            "This PC cannot be seen by phones: {error}"
                        )));
                    }
                }
            }
        }
        // The address changes the moment this PC joins the network of a phone, so it is checked often.
        // While the gesture flag is up it is checked faster, to take the flag down on time.
        let wait = if gesture {
            Duration::from_millis(250)
        } else {
            Duration::from_secs(1)
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            Ok(()) = grabs.changed() => {
                sequence = *grabs.borrow_and_update();
                gesture_until = Some(Instant::now() + GESTURE_FLAG_FOR);
            }
        }
    }
}

/// The address of this PC on the local network.
fn local_ipv4() -> Option<[u8; 4]> {
    let targets = ["8.8.8.8:80", "1.1.1.1:80", "192.168.1.1:80", "192.168.0.1:80"];
    for target in targets {
        if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if socket.connect(target).is_ok() {
                if let Ok(addr) = socket.local_addr() {
                    if let IpAddr::V4(ip) = addr.ip() {
                        if !ip.is_loopback() && !ip.is_unspecified() {
                            return Some(ip.octets());
                        }
                    }
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------- identity and name

fn load_name(dir: &Path) -> String {
    if let Ok(name) = std::fs::read_to_string(dir.join("name.txt")) {
        if !name.trim().is_empty() {
            return name.trim().to_string();
        }
    }
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_string()))
        .unwrap_or_else(|_| "Flick PC".to_string())
}

fn flick_core_prefix(identity: &Identity) -> String {
    identity
        .prefix()
        .map(|p| p.iter().map(|b| format!("{b:02X}")).collect())
        .unwrap_or_else(|_| "00000000".to_string())
}

/// What the spotlight shows for the chosen files.
fn card_for(files: &[Picked]) -> Option<stage::Card> {
    let first = files.first()?;
    if files.len() > 1 {
        let total: u64 = files.iter().map(|f| f.size).sum();
        return Some(stage::Card {
            title: format!("{} files", files.len()),
            detail: format_bytes(total),
            extension: files.len().to_string(),
            preview: None,
        });
    }
    let extension = first
        .path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase());
    let is_image = matches!(extension.as_deref(), Some("png" | "jpg" | "jpeg"));
    Some(stage::Card {
        title: first.name.clone(),
        detail: format_bytes(first.size),
        extension: extension
            .map(|e| e.to_uppercase())
            .unwrap_or_else(|| "FILE".to_string()),
        preview: is_image.then(|| first.path.clone()),
    })
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
