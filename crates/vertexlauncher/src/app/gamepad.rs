use vertex_i18n::tr;
use std::{
    collections::BTreeMap,
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
#[cfg(target_os = "linux")]
use std::{fs, io};

use config::GamepadCalibration;
use vertex_shell::sturdy::gamepad::{self as pads, Axis, Button, GamepadEvent, GamepadInfo};
use launcher_ui::notification;
use launcher_ui::screens::AppScreen;

/// How long to wait after the first press before starting to repeat navigation.
const INITIAL_REPEAT_DELAY: Duration = Duration::from_millis(350);
/// How quickly to repeat while a direction is held.
const REPEAT_INTERVAL: Duration = Duration::from_millis(110);
/// Points scrolled per second at full right-stick deflection.
const RIGHT_STICK_SCROLL_SPEED: f32 = 1100.0;
/// Minimum right-stick deflection before scrolling begins.
const RIGHT_STICK_SCROLL_DEADZONE: f32 = 0.15;

/// Direction to move focus in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDir {
    Up,
    Right,
    Down,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoldSource {
    Dpad,
    Analog,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GamepadDeviceIdentity {
    pub key: String,
    pub name: String,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub uuid: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GamepadStickSample {
    pub x: f32,
    pub y: f32,
}

/// A plain 2D vector, so the poll result carries no UI toolkit type.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Vec2f {
    pub x: f32,
    pub y: f32,
}

impl Vec2f {
    const ZERO: Self = Self { x: 0.0, y: 0.0 };
}

/// What the controllers asked for this frame.
#[derive(Debug, Default, Clone)]
pub struct GamepadPoll {
    /// Focus moves, in order: presses and held-direction repeats.
    pub nav: Vec<NavDir>,
    /// A (South) was pressed.
    pub south: bool,
    /// B (East) was pressed.
    pub back: bool,
    /// X (West) was pressed: open the focused item's context menu.
    pub context_menu: bool,
    /// Left stick click: jump focus to the sidebar.
    pub home_focus: bool,
    /// Net slider steps (left/right while a slider has focus).
    pub slider_step: i32,
    /// Scroll to apply this frame, already scaled by the frame time (x = horizontal, y = vertical).
    pub scroll: Vec2f,
    pub skins_preview_orbit: f32,
    pub screenshot_viewer_pan: Vec2f,
    pub screenshot_viewer_zoom: f32,
    /// Any controller input was seen (so the UI can show focus rings).
    pub input_seen: bool,
    pub calibration_requested: Option<GamepadDeviceIdentity>,
}

#[derive(Debug, Clone)]
struct DeviceState {
    /// The buttons held at the last poll (the engine reports state, not presses, so a press is a bit that just turned on).
    /// `None` until the first poll of the device, so a button already down when the launcher starts is not a press.
    buttons: Option<u32>,
    /// Currently held navigation direction (None = nothing held).
    held_dir: Option<NavDir>,
    /// Which input source owns the current held direction.
    held_source: Option<HoldSource>,
    /// When the held direction first fired.
    held_since: Option<Instant>,
    /// When the last repeat navigation fired.
    last_repeat: Option<Instant>,
    /// Last sampled left-stick X value (for hysteresis).
    stick_x: f32,
    /// Whether we've seen at least one horizontal stick sample.
    stick_x_seen: bool,
    /// Whether horizontal stick navigation is armed after returning to center.
    stick_x_armed: bool,
    /// Last sampled left-stick Y value (for hysteresis).
    stick_y: f32,
    /// Whether we've seen at least one vertical stick sample.
    stick_y_seen: bool,
    /// Whether vertical stick navigation is armed after returning to center.
    stick_y_armed: bool,
    /// Last sampled right-stick Y value (for continuous vertical scrolling).
    right_stick_y: f32,
    /// Last sampled right-stick X value (for continuous horizontal scrolling).
    right_stick_x: f32,
    /// Last sampled analog left-trigger value.
    left_trigger: f32,
    /// Last sampled analog right-trigger value.
    right_trigger: f32,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self {
            buttons: None,
            held_dir: None,
            held_source: None,
            held_since: None,
            last_repeat: None,
            stick_x: 0.0,
            stick_x_seen: false,
            stick_x_armed: false,
            stick_y: 0.0,
            stick_y_seen: false,
            stick_y_armed: false,
            right_stick_y: 0.0,
            right_stick_x: 0.0,
            left_trigger: 0.0,
            right_trigger: 0.0,
        }
    }
}

/// Reads the controllers through the engine's gamepad layer (process-wide, whichever window has focus) and translates their
/// input into what the UI asks for: focus moves, activation, scrolling and the per-screen sticks.
///
/// Call [`GamepadNavigator::poll`] once per frame (before widgets are built).
///
/// The engine reports pad *state*; presses and releases are the bits that changed since the last poll. Only pads with a gamepad
/// mapping (the standard layout) are tracked: flight sticks, wheels and pedals are not controllers for a launcher.
pub struct GamepadNavigator {
    /// The tracked pads that are plugged in, by engine id.
    devices: HashMap<u32, GamepadInfo>,
    device_states: HashMap<u32, DeviceState>,
    last_scroll_update: Instant,
    known_gamepads: HashSet<u32>,
    prompted_uncalibrated: HashSet<String>,
    pending_calibration_request: Option<GamepadDeviceIdentity>,
    startup_scan_complete: bool,
    /// Controller input is off while a game runs (see [`set_suspended`](Self::set_suspended)): the launcher does not read the
    /// pads, so the game has them to itself.
    suspended: bool,
    /// The pad list is read again on the next poll (set when input comes back after a suspension: pads may have come and gone).
    refresh_pending: bool,
    #[cfg(target_os = "linux")]
    linux_access_warning_emitted: bool,
    #[cfg(target_os = "linux")]
    linux_probe_logged: bool,
    /// Why no controller can be opened, worked out when the navigator is made (off the UI thread): finding out opens
    /// every input device, which takes a couple of hundred milliseconds.
    #[cfg(target_os = "linux")]
    linux_access_warning: Option<String>,
}

impl GamepadNavigator {
    /// Try to create a navigator. Returns `None` if no gamepad subsystem is available.
    pub fn new() -> Option<Self> {
        // The diagnostics below open and describe every input device, so they run here, where the navigator is made
        // (a worker), and not on the first frame of the UI.
        #[cfg(target_os = "linux")]
        log_linux_input_probe();
        #[cfg(target_os = "linux")]
        let linux_access_warning = linux_input_access_warning();
        // Listing starts the engine's gamepad subsystem, which takes a few hundred milliseconds (it enumerates every input
        // device): done here so the first frame of the UI does not wait for it. The pads themselves are read by `poll`.
        if let Err(err) = pads::list() {
            tracing::warn!(
                target: "vertexlauncher/gamepad",
                error = %err,
                "Gamepad subsystem unavailable; controller navigation disabled"
            );
            return None;
        }
        Some(Self::empty(
            #[cfg(target_os = "linux")]
            linux_access_warning,
        ))
    }

    /// A navigator that has seen nothing yet.
    fn empty(#[cfg(target_os = "linux")] linux_access_warning: Option<String>) -> Self {
        Self {
            devices: HashMap::new(),
            device_states: HashMap::new(),
            last_scroll_update: Instant::now(),
            known_gamepads: HashSet::new(),
            prompted_uncalibrated: HashSet::new(),
            pending_calibration_request: None,
            startup_scan_complete: false,
            suspended: false,
            refresh_pending: false,
            #[cfg(target_os = "linux")]
            linux_access_warning_emitted: false,
            #[cfg(target_os = "linux")]
            linux_probe_logged: true,
            #[cfg(target_os = "linux")]
            linux_access_warning,
        }
    }

    /// Turns controller input off or on. While it is off (a game is running) [`poll`](Self::poll) reads nothing and asks for
    /// nothing, so the launcher does not compete with the game for the pads: no navigation, no scrolling, no notifications.
    /// Held directions are dropped when it goes off, and when it comes back the pads are looked at afresh and a button that is
    /// still down from before does not count as a press.
    pub fn set_suspended(&mut self, suspended: bool) {
        if suspended == self.suspended {
            return;
        }
        self.suspended = suspended;
        self.device_states.clear();
        if suspended {
            tracing::info!(target: "vertexlauncher/gamepad", "Controller input is off while a game runs.");
        } else {
            self.refresh_pending = true;
            self.last_scroll_update = Instant::now();
            tracing::info!(target: "vertexlauncher/gamepad", "Controller input is back on.");
        }
    }

    /// Whether a pad is one the launcher drives: it has the standard layout (a gamepad mapping), which brings both sticks,
    /// the face buttons and the d-pad. Raw joysticks are left to the programs that want them.
    fn should_track(info: &GamepadInfo) -> bool {
        info.mapped
    }

    fn tracked(list: Vec<GamepadInfo>) -> HashMap<u32, GamepadInfo> {
        list.into_iter()
            .filter(Self::should_track)
            .map(|info| (info.id, info))
            .collect()
    }

    /// Reads the controllers and says what the user asked for this frame. Knows nothing about any UI toolkit:
    /// `slider_focused` says the focused control is a slider, which takes left/right as value steps.
    pub fn poll(
        &mut self,
        calibrations: &BTreeMap<String, GamepadCalibration>,
        active_screen: AppScreen,
        slider_focused: bool,
    ) -> GamepadPoll {
        if self.suspended {
            return GamepadPoll::default();
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_scroll_update)
            .as_secs_f32()
            .clamp(1.0 / 240.0, 0.05);
        self.last_scroll_update = now;
        self.maybe_log_linux_input_probe();
        self.maybe_warn_about_linux_input_access();

        let mut out = GamepadPoll::default();
        let mut scroll_delta: f32 = 0.0;
        let mut h_scroll_delta: f32 = 0.0;
        let mut nav_actions = Vec::new();

        // Pads plugged in or out since the last frame.
        let events = pads::take_events();
        if !events.is_empty() || !self.startup_scan_complete || self.refresh_pending {
            self.refresh_pending = false;
            self.refresh_devices(&events, calibrations);
        }

        // Presses and releases: the bits of each pad's button state that changed.
        let ids: Vec<u32> = self.devices.keys().copied().collect();
        for id in ids {
            let Some(state) = pads::state(id) else {
                continue;
            };
            let device = self.device_states.entry(id).or_default();
            let previous = device.buttons.replace(state.buttons);
            let Some(previous) = previous else {
                continue;
            };
            let pressed = |button: Button| state.down(button) && previous >> button as u32 & 1 == 0;
            let released = |button: Button| !state.down(button) && previous >> button as u32 & 1 != 0;
            if pressed(Button::DpadUp) {
                out.input_seen = true;
                nav_actions.push((id, NavDir::Up, HoldSource::Dpad));
            }
            if pressed(Button::DpadRight) {
                out.input_seen = true;
                if slider_focused {
                    out.slider_step += 1;
                } else {
                    nav_actions.push((id, NavDir::Right, HoldSource::Dpad));
                }
            }
            if pressed(Button::DpadDown) {
                out.input_seen = true;
                nav_actions.push((id, NavDir::Down, HoldSource::Dpad));
            }
            if pressed(Button::DpadLeft) {
                out.input_seen = true;
                if slider_focused {
                    out.slider_step -= 1;
                } else {
                    nav_actions.push((id, NavDir::Left, HoldSource::Dpad));
                }
            }
            if pressed(Button::South) {
                out.input_seen = true;
                out.south = true;
            }
            if pressed(Button::East) {
                out.input_seen = true;
                out.back = true;
            }
            // X opens the focused item's context menu (the keyboard Shift+F10 chord).
            if pressed(Button::West) {
                out.input_seen = true;
                out.context_menu = true;
            }
            if pressed(Button::LeftStick) {
                out.input_seen = true;
                out.home_focus = true;
            }
            // Bumpers: coarse scroll
            if pressed(Button::LeftShoulder) {
                out.input_seen = true;
                scroll_delta += 200.0;
            }
            if pressed(Button::RightShoulder) {
                out.input_seen = true;
                scroll_delta -= 200.0;
            }
            if [Button::DpadUp, Button::DpadDown, Button::DpadLeft, Button::DpadRight]
                .into_iter()
                .any(released)
            {
                Self::clear_hold(device);
            }
        }

        self.poll_current_axes(calibrations, &mut nav_actions);
        if nav_actions
            .iter()
            .any(|(_, _, source)| *source == HoldSource::Analog)
        {
            out.input_seen = true;
        }
        if slider_focused {
            if let Some(dir) = nav_actions
                .iter()
                .rev()
                .find_map(|(_, dir, source)| (*source == HoldSource::Analog).then_some(*dir))
            {
                match dir {
                    NavDir::Left => out.slider_step -= 1,
                    NavDir::Right => out.slider_step += 1,
                    NavDir::Up | NavDir::Down => {}
                }
            }
            nav_actions.retain(|(_, dir, _)| !matches!(dir, NavDir::Left | NavDir::Right));
        }

        // --- Hold-to-navigate ---
        for (id, dir, source) in nav_actions {
            out.nav.push(dir);
            if let Some(state) = self.device_states.get_mut(&id) {
                state.held_dir = Some(dir);
                state.held_source = Some(source);
                state.held_since = Some(now);
                state.last_repeat = None;
            }
        }
        for state in self.device_states.values_mut() {
            if let (Some(dir), Some(held_since)) = (state.held_dir, state.held_since) {
                let elapsed = now.duration_since(held_since);
                if elapsed >= INITIAL_REPEAT_DELAY {
                    let repeat_base = state
                        .last_repeat
                        .unwrap_or(held_since + INITIAL_REPEAT_DELAY);
                    if now.duration_since(repeat_base) >= REPEAT_INTERVAL {
                        out.nav.push(dir);
                        state.last_repeat = Some(now);
                    }
                }
            }
        }

        // --- Right stick continuous scroll ---
        let mut skins_preview_orbit: f32 = 0.0;
        let mut screenshot_viewer_pan = Vec2f::ZERO;
        let mut screenshot_viewer_zoom: f32 = 0.0;
        for state in self.device_states.values() {
            if state.right_stick_y.abs() > RIGHT_STICK_SCROLL_DEADZONE {
                scroll_delta += state.right_stick_y * RIGHT_STICK_SCROLL_SPEED;
                out.input_seen = true;
            }
            if active_screen == AppScreen::Skins {
                if state.right_stick_x.abs() > RIGHT_STICK_SCROLL_DEADZONE {
                    skins_preview_orbit += state.right_stick_x;
                    out.input_seen = true;
                }
            } else if matches!(active_screen, AppScreen::Home | AppScreen::Instance) {
                if state.right_stick_x.abs() > RIGHT_STICK_SCROLL_DEADZONE
                    || state.right_stick_y.abs() > RIGHT_STICK_SCROLL_DEADZONE
                {
                    screenshot_viewer_pan.x += state.right_stick_x;
                    screenshot_viewer_pan.y += -state.right_stick_y;
                    out.input_seen = true;
                }
                let trigger_zoom = state.right_trigger - state.left_trigger;
                if trigger_zoom.abs() > 0.05 {
                    screenshot_viewer_zoom += trigger_zoom;
                    out.input_seen = true;
                }
            } else if state.right_stick_x.abs() > RIGHT_STICK_SCROLL_DEADZONE {
                h_scroll_delta -= state.right_stick_x * RIGHT_STICK_SCROLL_SPEED;
                out.input_seen = true;
            }
        }

        out.scroll = Vec2f {
            x: h_scroll_delta * dt,
            y: scroll_delta * dt,
        };
        let pan_len_sq = screenshot_viewer_pan.x * screenshot_viewer_pan.x
            + screenshot_viewer_pan.y * screenshot_viewer_pan.y;
        out.screenshot_viewer_pan = if pan_len_sq > 1.0 {
            let len = pan_len_sq.sqrt();
            Vec2f {
                x: screenshot_viewer_pan.x / len,
                y: screenshot_viewer_pan.y / len,
            }
        } else {
            screenshot_viewer_pan
        };
        out.skins_preview_orbit = skins_preview_orbit.clamp(-1.0, 1.0);
        out.screenshot_viewer_zoom = screenshot_viewer_zoom.clamp(-1.0, 1.0);
        out.calibration_requested = self.pending_calibration_request.take();
        out
    }

    fn poll_current_axes(
        &mut self,
        calibrations: &BTreeMap<String, GamepadCalibration>,
        nav_actions: &mut Vec<(u32, NavDir, HoldSource)>,
    ) {
        // The engine's sticks run -1 to 1 with +Y down; the calibration (and the scroll and orbit code below) work with +Y up.
        let snapshots = self
            .devices
            .values()
            .filter_map(|info| {
                let state = pads::state(info.id)?;
                let identity = Self::identity_from_info(info);
                Some((
                    info.id,
                    Self::calibration_for(calibrations, &identity.key).cloned(),
                    state.axis(Axis::LeftX),
                    -state.axis(Axis::LeftY),
                    state.axis(Axis::RightX),
                    -state.axis(Axis::RightY),
                    state.axis(Axis::LeftTrigger),
                    state.axis(Axis::RightTrigger),
                ))
            })
            .collect::<Vec<_>>();

        for (
            gamepad_id,
            calibration,
            left_x,
            left_y,
            right_x,
            right_y,
            left_trigger,
            right_trigger,
        ) in snapshots
        {
            let state = self.device_states.entry(gamepad_id).or_default();
            state.right_stick_x = right_x;
            state.right_stick_y = right_y;
            state.left_trigger = left_trigger;
            state.right_trigger = right_trigger;

            let Some(calibration) = calibration else {
                state.stick_x = left_x;
                state.stick_y = left_y;
                state.stick_x_seen = true;
                state.stick_y_seen = true;
                continue;
            };

            Self::update_polled_axis_x(state, gamepad_id, left_x, &calibration, nav_actions);
            Self::update_polled_axis_y(state, gamepad_id, left_y, &calibration, nav_actions);

            let centered_x =
                Self::normalized_x(state.stick_x, &calibration).abs() < calibration.deadzone_x;
            let centered_y =
                Self::normalized_y(state.stick_y, &calibration).abs() < calibration.deadzone_y;
            if centered_x && centered_y && matches!(state.held_source, Some(HoldSource::Analog)) {
                Self::clear_hold(state);
            }
        }
    }

    fn update_polled_axis_x(
        state: &mut DeviceState,
        gamepad_id: u32,
        value: f32,
        calibration: &GamepadCalibration,
        nav_actions: &mut Vec<(u32, NavDir, HoldSource)>,
    ) {
        if !state.stick_x_seen {
            state.stick_x_seen = true;
            state.stick_x = value;
            state.stick_x_armed =
                Self::normalized_x(value, calibration).abs() < calibration.deadzone_x;
            return;
        }

        let previous = Self::normalized_x(state.stick_x, calibration);
        let was_right = previous > calibration.threshold_x;
        let was_left = previous < -calibration.threshold_x;
        state.stick_x = value;
        let current = Self::normalized_x(value, calibration);
        let now_right = current > calibration.threshold_x;
        let now_left = current < -calibration.threshold_x;
        let released = was_right || was_left;
        let center = current.abs() < calibration.deadzone_x;

        if center {
            state.stick_x_armed = true;
        }

        if state.stick_x_armed && !was_right && now_right {
            nav_actions.push((gamepad_id, NavDir::Right, HoldSource::Analog));
            state.stick_x_armed = false;
        } else if state.stick_x_armed && !was_left && now_left {
            nav_actions.push((gamepad_id, NavDir::Left, HoldSource::Analog));
            state.stick_x_armed = false;
        } else if center && released {
            Self::clear_hold(state);
        }
    }

    fn update_polled_axis_y(
        state: &mut DeviceState,
        gamepad_id: u32,
        value: f32,
        calibration: &GamepadCalibration,
        nav_actions: &mut Vec<(u32, NavDir, HoldSource)>,
    ) {
        if !state.stick_y_seen {
            state.stick_y_seen = true;
            state.stick_y = value;
            state.stick_y_armed =
                Self::normalized_y(value, calibration).abs() < calibration.deadzone_y;
            return;
        }

        let previous = Self::normalized_y(state.stick_y, calibration);
        let was_up = previous > calibration.threshold_y;
        let was_down = previous < -calibration.threshold_y;
        state.stick_y = value;
        let current = Self::normalized_y(value, calibration);
        let now_up = current > calibration.threshold_y;
        let now_down = current < -calibration.threshold_y;
        let released = was_up || was_down;
        let center = current.abs() < calibration.deadzone_y;

        if center {
            state.stick_y_armed = true;
        }

        if state.stick_y_armed && !was_up && now_up {
            nav_actions.push((gamepad_id, NavDir::Up, HoldSource::Analog));
            state.stick_y_armed = false;
        } else if state.stick_y_armed && !was_down && now_down {
            nav_actions.push((gamepad_id, NavDir::Down, HoldSource::Analog));
            state.stick_y_armed = false;
        } else if center && released {
            Self::clear_hold(state);
        }
    }

    fn clear_hold(state: &mut DeviceState) {
        state.held_dir = None;
        state.held_source = None;
        state.held_since = None;
        state.last_repeat = None;
    }

    /// Brings the plugged-in list up to date after `events` (or at the first poll) and announces new and removed pads.
    fn refresh_devices(
        &mut self,
        events: &[GamepadEvent],
        calibrations: &BTreeMap<String, GamepadCalibration>,
    ) {
        let list = match pads::list() {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(target: "vertexlauncher/gamepad", error = %err, "Listing the gamepads failed.");
                return;
            }
        };
        let listed = list.len();
        let before = std::mem::replace(&mut self.devices, Self::tracked(list));
        let startup = !self.startup_scan_complete;
        if startup {
            tracing::info!(
                target: "vertexlauncher/gamepad",
                listed,
                tracked = self.devices.len(),
                "The engine's gamepad layer started."
            );
        }
        if startup {
            if self.devices.is_empty() {
                tracing::info!(
                    target: "vertexlauncher/gamepad",
                    "Gamepad subsystem initialized with no controllers connected."
                );
            }
            self.startup_scan_complete = true;
        }
        for event in events {
            if let GamepadEvent::Disconnected(id) = *event {
                self.device_states.remove(&id);
                if self.known_gamepads.remove(&id) {
                    let name = before
                        .get(&id)
                        .map(|info| info.name.trim().to_owned())
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| format!("Controller {id}"));
                    tracing::info!(
                        target: "vertexlauncher/gamepad",
                        gamepad_name = %name,
                        "Gamepad disconnected."
                    );
                    notification::info!("gamepad", "Gamepad disconnected: {name}", name = name);
                }
            }
        }
        let mut arrived: Vec<GamepadInfo> = self
            .devices
            .values()
            .filter(|info| !self.known_gamepads.contains(&info.id))
            .cloned()
            .collect();
        arrived.sort_by_key(|info| info.id);
        for info in arrived {
            self.known_gamepads.insert(info.id);
            let identity = Self::identity_from_info(&info);
            let name = if identity.name.is_empty() {
                vertex_i18n::src!("Controller")
            } else {
                identity.name.as_str()
            };
            if startup {
                tracing::info!(
                    target: "vertexlauncher/gamepad",
                    gamepad_name = %name,
                    "Detected connected controller at startup."
                );
                notification::info!("gamepad", "Detected gamepad: {name}", name = name);
            } else {
                tracing::info!(
                    target: "vertexlauncher/gamepad",
                    gamepad_name = %name,
                    "Gamepad connected."
                );
                notification::info!("gamepad", "Gamepad connected: {name}", name = name);
            }
            self.maybe_queue_calibration_prompt(&identity, calibrations);
        }
    }

    /// The calibration saved for the pad with `key`. Keys saved by the earlier controller layer ended in a device uuid the
    /// engine does not report, so a saved key that starts with this one counts too and the calibration is not lost.
    fn calibration_for<'a>(
        calibrations: &'a BTreeMap<String, GamepadCalibration>,
        key: &str,
    ) -> Option<&'a GamepadCalibration> {
        calibrations.get(key).or_else(|| {
            calibrations
                .range(key.to_owned()..)
                .take_while(|(saved, _)| saved.starts_with(key))
                .map(|(_, calibration)| calibration)
                .next()
        })
    }

    fn maybe_queue_calibration_prompt(
        &mut self,
        identity: &GamepadDeviceIdentity,
        calibrations: &BTreeMap<String, GamepadCalibration>,
    ) {
        // Every tracked pad has the standard layout, so both left-stick axes are there to calibrate.
        if Self::calibration_for(calibrations, identity.key.as_str()).is_some() {
            return;
        }
        if !self.prompted_uncalibrated.insert(identity.key.clone()) {
            return;
        }
        self.pending_calibration_request = Some(identity.clone());
        notification::info!("gamepad", "Calibration needed for {name}. Open the calibration modal to finish setup.", name = identity.name);
    }

    /// How many tracked controllers are connected.
    pub fn connected(&self) -> usize {
        self.known_gamepads.len()
    }

    pub fn current_left_stick(&self, device_key: &str) -> Option<GamepadStickSample> {
        self.devices.values().find_map(|info| {
            (Self::identity_from_info(info).key == device_key).then(|| {
                let state = pads::state(info.id)?;
                Some(GamepadStickSample {
                    x: state.axis(Axis::LeftX),
                    y: -state.axis(Axis::LeftY),
                })
            })?
        })
    }

    pub fn reset_navigation_state(&mut self, device_key: &str) {
        let matching_ids = self
            .devices
            .values()
            .filter(|info| Self::identity_from_info(info).key == device_key)
            .map(|info| info.id)
            .collect::<Vec<_>>();

        for id in matching_ids {
            if let Some(state) = self.device_states.get_mut(&id) {
                *state = DeviceState::default();
            }
        }
    }

    fn identity_from_info(info: &GamepadInfo) -> GamepadDeviceIdentity {
        let name = info.name.trim().to_owned();
        let vendor_id = (info.vendor != 0).then_some(info.vendor);
        let product_id = (info.product != 0).then_some(info.product);
        let key = format!(
            "{}:{}:{}:",
            name.to_ascii_lowercase(),
            vendor_id
                .map(|value| format!("{value:04x}"))
                .unwrap_or_default(),
            product_id
                .map(|value| format!("{value:04x}"))
                .unwrap_or_default(),
        );
        GamepadDeviceIdentity {
            key,
            name,
            vendor_id,
            product_id,
            uuid: None,
        }
    }

    fn maybe_warn_about_linux_input_access(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if self.startup_scan_complete
                && self.known_gamepads.is_empty()
                && !self.linux_access_warning_emitted
                && let Some(message) = self.linux_access_warning.clone()
            {
                self.linux_access_warning_emitted = true;
                tracing::warn!(
                    target: "vertexlauncher/gamepad",
                    warning = %message,
                    "Gamepad access diagnostic."
                );
                notification::warn!("gamepad", "{message}", message = message);
            }
        }
    }

    fn maybe_log_linux_input_probe(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if self.startup_scan_complete && !self.linux_probe_logged {
                self.linux_probe_logged = true;
                log_linux_input_probe();
            }
        }
    }

    fn normalized_x(value: f32, calibration: &GamepadCalibration) -> f32 {
        (value - calibration.center_x) * calibration.x_forward_sign as f32
    }

    fn normalized_y(value: f32, calibration: &GamepadCalibration) -> f32 {
        (value - calibration.center_y) * calibration.y_backward_sign as f32
    }
}

#[cfg(target_os = "linux")]
fn linux_input_access_warning() -> Option<String> {
    let input_dir = match fs::read_dir("/dev/input") {
        Ok(dir) => dir,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Some(
                tr!("Linux gamepad input unavailable: /dev/input is missing, so evdev devices cannot be opened.")
                    .into_owned(),
            );
        }
        Err(err) => {
            return Some(tr!("Linux gamepad input unavailable: failed to read /dev/input ({err}).", err = err).into_owned());
        }
    };

    let event_paths = input_dir
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("event"))
        })
        .collect::<Vec<_>>();

    if event_paths.is_empty() {
        return Some(
            tr!("Linux gamepad input unavailable: no /dev/input/event* devices were found.").into_owned(),
        );
    }

    let writable = event_paths.iter().any(|path| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .is_ok()
    });

    if writable {
        None
    } else {
        Some(
            tr!("Linux gamepad input may be blocked: VertexLauncher could not open any /dev/input/event* device with read/write access.")
                .into_owned(),
        )
    }
}

#[cfg(target_os = "linux")]
fn log_linux_input_probe() {
    let input_dir = match fs::read_dir("/dev/input") {
        Ok(dir) => dir,
        Err(err) => {
            tracing::warn!(
                target: "vertexlauncher/gamepad",
                error = %err,
                "Linux input probe could not read /dev/input."
            );
            return;
        }
    };

    let mut event_paths = input_dir
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("event"))
        })
        .collect::<Vec<_>>();
    event_paths.sort();

    tracing::info!(
        target: "vertexlauncher/gamepad",
        event_device_count = event_paths.len(),
        "Linux input probe enumerated event devices."
    );

    for path in event_paths {
        let rw_access = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .is_ok();
        let ro_access = std::fs::OpenOptions::new().read(true).open(&path).is_ok();
        let device_name = linux_event_device_name(&path);
        tracing::info!(
            target: "vertexlauncher/gamepad",
            path = %path.display(),
            device_name = device_name.as_deref().unwrap_or("unknown"),
            read_only = ro_access,
            read_write = rw_access,
            "Linux input probe device access."
        );
    }
}

#[cfg(target_os = "linux")]
fn linux_event_device_name(event_path: &std::path::Path) -> Option<String> {
    let event_name = event_path.file_name()?.to_str()?;
    let sysfs_name_path = std::path::Path::new("/sys/class/input")
        .join(event_name)
        .join("device/name");
    fs::read_to_string(sysfs_name_path)
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::GamepadNavigator;
    use config::GamepadCalibration;
    use std::collections::BTreeMap;
    use vertex_shell::sturdy::gamepad::{Connection, DeviceKind, GamepadInfo};

    fn info(mapped: bool) -> GamepadInfo {
        GamepadInfo {
            id: 3,
            name: " Pad ".to_owned(),
            kind: DeviceKind::Standard,
            vendor: 0x045e,
            product: 0x028e,
            connection: Connection::Wired,
            player_index: None,
            mapped,
            has_rumble: false,
            has_trigger_rumble: false,
            has_led: false,
            has_accelerometer: false,
            has_gyroscope: false,
            has_touchpad: false,
            battery_percent: None,
            charging: false,
        }
    }

    #[test]
    fn only_pads_with_the_standard_layout_are_tracked() {
        assert!(GamepadNavigator::should_track(&info(true)));
        assert!(!GamepadNavigator::should_track(&info(false)));
    }

    #[test]
    fn a_pads_key_names_it_by_name_vendor_and_product() {
        let identity = GamepadNavigator::identity_from_info(&info(true));
        assert_eq!(identity.key, "pad:045e:028e:");
        assert_eq!(identity.name, "Pad");
        assert_eq!(identity.vendor_id, Some(0x045e));
    }

    #[test]
    fn a_calibration_saved_under_a_key_with_a_device_uuid_is_still_found() {
        let mut saved = BTreeMap::new();
        saved.insert("pad:045e:028e:0300abcd".to_owned(), GamepadCalibration::default());
        saved.insert("other:0001:0002:".to_owned(), GamepadCalibration::default());
        assert!(GamepadNavigator::calibration_for(&saved, "pad:045e:028e:").is_some());
        assert!(GamepadNavigator::calibration_for(&saved, "pad:045e:0001:").is_none());
    }

    #[test]
    fn a_suspended_navigator_reads_nothing_and_asks_for_nothing() {
        let mut navigator = GamepadNavigator::empty(#[cfg(target_os = "linux")] None);
        navigator.set_suspended(true);
        let poll = navigator.poll(&BTreeMap::new(), launcher_ui::screens::AppScreen::Skins, false);
        assert!(poll.nav.is_empty() && !poll.south && !poll.back && !poll.input_seen);
        assert!(!navigator.startup_scan_complete, "the engine must not have been asked while suspended");
        navigator.set_suspended(false);
        assert!(navigator.refresh_pending);
    }
}
