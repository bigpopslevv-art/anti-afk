#![windows_subsystem = "windows"]
mod robloxlog;
mod win;

use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque, fs, path::PathBuf, sync::{Mutex, MutexGuard}, thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, TrayIconBuilder, TrayIconEvent}, AppHandle, LogicalSize, Manager, State, WebviewUrl, WebviewWindowBuilder};

const WIDTH: f64 = 420.0;
const RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    minutes: u32,        // time between movements
    action: String,      // jump | camera | zoom | walk
    all_windows: bool,   // every Roblox window instead of only the first
    skip_playing: bool,  // start counting again when you play yourself
    wait_typing: bool,   // wait until you stop typing in another program
    auto_start: bool,    // turn on when Roblox opens
    stop_hours: u32,     // 0 = never
    keep_awake: bool,
    warn_lost: bool,
    hotkey: u8,          // F-key number, 0 = none
    to_tray: bool,
    on_top: bool,
    compact: bool,
    always_night: bool,
    total: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            minutes: 10, action: "jump".into(), all_windows: true, skip_playing: true, wait_typing: true, auto_start: false,
            stop_hours: 0, keep_awake: true, warn_lost: true, hotkey: 8, to_tray: false, on_top: true, compact: false,
            always_night: false, total: 0,
        }
    }
}

impl Settings {
    fn checked(mut self) -> Self {
        self.minutes = self.minutes.clamp(1, 19); // Roblox kicks after 20
        self.stop_hours = self.stop_hours.min(24);
        if self.hotkey > 11 { self.hotkey = 0 } // F12 belongs to Windows
        self
    }
    fn every(&self) -> Duration {
        Duration::from_secs(self.minutes as u64 * 60)
    }
}

#[derive(Clone, Serialize)]
struct Entry { time: u64, text: String }

struct App {
    settings: Settings,
    folder: PathBuf,
    on_since: Option<Instant>,
    next: Instant,
    now: bool, // "do it now" was pressed
    games: usize,
    session: u64,
    joined: Option<u64>,
    status: String,
    log: VecDeque<Entry>,
}

type Shared = Mutex<App>;

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn lock(app: &AppHandle) -> MutexGuard<'_, App> {
    app.state::<Shared>().inner().lock().unwrap_or_else(|e| e.into_inner())
}

impl App {
    fn note(&mut self, text: impl Into<String>) {
        self.status = text.into();
        self.log.push_front(Entry { time: unix_now(), text: self.status.clone() });
        self.log.truncate(100);
    }
    fn save(&self) {
        let path = self.folder.join("settings.json");
        let temp = path.with_extension("tmp");
        if let Ok(text) = serde_json::to_string_pretty(&self.settings) {
            let _ = fs::write(&temp, text).and_then(|_| fs::rename(&temp, &path));
        }
    }
    fn turn(&mut self, on: bool, why: &str) {
        self.on_since = on.then(Instant::now);
        self.now = on && self.now; // off also cancels a movement that was still waiting
        self.next = Instant::now() + self.settings.every();
        self.note(why);
    }
}

#[derive(Serialize)]
struct View {
    settings: Settings, on: bool, on_seconds: u64, remaining_ms: u64, games: usize, session: u64,
    joined: Option<u64>, status: String, log: Vec<Entry>,
}

#[tauri::command]
fn view(state: State<Shared>) -> View {
    let a = state.lock().unwrap_or_else(|e| e.into_inner());
    View {
        settings: a.settings.clone(), on: a.on_since.is_some(), on_seconds: a.on_since.map_or(0, |t| t.elapsed().as_secs()),
        remaining_ms: a.next.saturating_duration_since(Instant::now()).as_millis() as u64,
        games: a.games, session: a.session, joined: a.joined, status: a.status.clone(), log: a.log.iter().cloned().collect(),
    }
}

fn toggle_app(app: &AppHandle) {
    let mut a = lock(app);
    if a.on_since.is_some() {
        a.turn(false, "Turned off");
    } else {
        a.turn(true, "Turned on");
        a.now = true; // Roblox may already have been idle for a while
    }
}

#[tauri::command]
fn toggle(app: AppHandle) { toggle_app(&app) }

#[tauri::command]
fn move_now(app: AppHandle) { lock(&app).now = true }

#[tauri::command(async)]
fn save_settings(app: AppHandle, settings: Settings) {
    let settings = {
        let mut a = lock(&app);
        let total = a.settings.total;
        let shorter = settings.minutes != a.settings.minutes;
        a.settings = Settings { total, ..settings.checked() };
        if shorter {
            a.next = Instant::now() + a.settings.every();
        }
        a.save();
        a.settings.clone()
    };
    apply_window(&app, &settings);
}

fn apply_window(app: &AppHandle, s: &Settings) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_always_on_top(s.on_top);
        let _ = window.set_size(LogicalSize::new(WIDTH, height(s)));
    }
}

fn height(s: &Settings) -> f64 { if s.compact { 262.0 } else { 690.0 } }

#[tauri::command]
fn minimize(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") { let _ = window.minimize(); }
}

#[tauri::command]
fn close(app: AppHandle) {
    let hide = lock(&app).settings.to_tray;
    match app.get_webview_window("main") {
        Some(window) if hide => { let _ = window.hide(); }
        _ => app.exit(0),
    }
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn worker(app: AppHandle, exe: String) {
    let mut roblox = robloxlog::RobloxLog::default();
    let (mut hotkey, mut awake, mut had_game, mut ticks) = (0u8, false, None, 0u32);
    let started = unix_now();
    let mut warned = 0;
    let mut waiting_since: Option<Instant> = None;
    loop {
        if ticks % 8 == 0 {
            roblox.update();
        }
        ticks = ticks.wrapping_add(1);
        if win::hotkey_pressed() {
            toggle_app(&app);
        }
        let games = win::game_windows(&exe);
        let playing = win::playing(); // always ask, so old presses do not pile up
        let in_game = games.contains(&win::foreground());

        let job = {
            let mut a = lock(&app);
            a.games = games.len();
            a.joined = roblox.joined.filter(|_| !games.is_empty());
            if a.settings.hotkey != hotkey {
                hotkey = a.settings.hotkey;
                if !win::set_hotkey(hotkey) {
                    a.note(format!("F{hotkey} is already used by another program"));
                }
            }
            let opened = had_game == Some(false) && !games.is_empty();
            had_game = Some(!games.is_empty());
            if opened && a.settings.auto_start && a.on_since.is_none() {
                a.turn(true, "Roblox opened, turned on automatically");
            }
            if let Some(lost) = roblox.lost.filter(|&t| t > started && t != warned && unix_now() >= t + 30) {
                warned = lost;
                a.note("Lost connection to the server");
                if a.settings.warn_lost { win::beep() }
            }
            let limit = a.settings.stop_hours as u64 * 3600;
            if limit > 0 && a.on_since.is_some_and(|t| t.elapsed().as_secs() >= limit) {
                let hours = a.settings.stop_hours;
                a.turn(false, &format!("Turned off after {hours} h"));
            }
            let on = a.on_since.is_some();
            if awake != (on && a.settings.keep_awake) {
                awake = !awake;
                win::keep_awake(awake);
            }
            if on && a.settings.skip_playing && in_game && playing {
                a.next = Instant::now() + a.settings.every();
            }
            let due = on && Instant::now() >= a.next;
            let typing = a.settings.wait_typing && !in_game && win::idle_ms() < 3000;
            if a.now {
                a.now = false;
                Some(a.settings.clone())
            } else if !due {
                waiting_since = None;
                None
            } else if typing && waiting_since.get_or_insert_with(Instant::now).elapsed() < RETRY {
                if a.status != "Waiting until you stop typing" { a.status = "Waiting until you stop typing".into() }
                None
            } else {
                waiting_since = None;
                Some(a.settings.clone())
            }
        };

        if let Some(s) = job {
            let targets = if s.all_windows { &games[..] } else { &games[..games.len().min(1)] };
            let done = targets.iter().filter(|&&hwnd| win::move_in(hwnd, &s.action)).count(); // takes a moment: not while locked
            let mut a = lock(&app);
            let wait = if done > 0 {
                a.session += 1;
                a.settings.total += 1;
                a.save();
                let what = match s.action.as_str() { "camera" => "Turned the camera", "zoom" => "Zoomed out and in", "walk" => "Took a step", _ => "Jumped" };
                a.note(if done > 1 { format!("{what} in {done} windows") } else { what.into() });
                s.every()
            } else {
                let text = if games.is_empty() { "Roblox is not open" } else { "Could not switch to Roblox" };
                if a.status != text { a.note(text) } // once, not every minute
                RETRY
            };
            a.next = Instant::now() + wait;
        }
        sleep(Duration::from_millis(250));
    }
}

fn main() {
    // Both variables are only for testing without touching the real game or settings.
    let exe = std::env::var("ANTI_AFK_EXE").unwrap_or("robloxplayerbeta.exe".into()).to_lowercase();
    if !win::first_instance(&format!("Anti-AFK {exe}")) {
        return;
    }
    let folder = std::env::var_os("ANTI_AFK_DATA").map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.join("data"))).unwrap_or("data".into())
    });
    let _ = fs::create_dir_all(&folder);
    let settings: Settings = fs::read_to_string(folder.join("settings.json")).ok()
        .and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let settings = settings.checked();
    let start = settings.clone();
    let state = App {
        next: Instant::now() + settings.every(), settings, folder: folder.clone(), on_since: None, now: false, games: 0, session: 0,
        joined: None, status: "Switched off".into(), log: VecDeque::new(),
    };
    tauri::Builder::default()
        .manage(Mutex::new(state))
        .invoke_handler(tauri::generate_handler![view, toggle, move_now, save_settings, minimize, close])
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Anti-AFK").inner_size(WIDTH, height(&start)).resizable(false).maximizable(false)
                .decorations(false).shadow(true).always_on_top(start.on_top).data_directory(folder.join("webview")).build()?;
            let menu = Menu::with_items(app, &[
                &MenuItem::with_id(app, "show", "Open", true, None::<&str>)?,
                &MenuItem::with_id(app, "toggle", "Turn on or off", true, None::<&str>)?,
                &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
            ])?;
            let mut tray = TrayIconBuilder::new().tooltip("Anti-AFK").menu(&menu).show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show(app),
                    "toggle" => toggle_app(app),
                    _ => app.exit(0),
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, .. } = event { show(tray.app_handle()) }
                });
            if let Some(icon) = app.default_window_icon() { tray = tray.icon(icon.clone()) }
            tray.build(app)?;
            let handle = app.handle().clone();
            std::thread::spawn(move || worker(handle, exe));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Anti-AFK could not start");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_stay_safe() {
        let s: Settings = serde_json::from_str(r#"{"minutes": 90, "hotkey": 12}"#).unwrap();
        let s = s.checked();
        assert_eq!((s.minutes, s.hotkey, s.keep_awake), (19, 0, true));
    }
}
