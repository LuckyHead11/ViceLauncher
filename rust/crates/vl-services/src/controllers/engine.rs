//! Controller polling engine: physical pads → profile → virtual pad + keyboard.

use super::joycons::{self, halves};
use crate::controllers::demo;
use crate::controllers::tilt::{Levels, Motion};
use vl_core::controller::{
    ControllerKind, ControllerProfile, InputId, Key, MouseMotion, OutputState, PadState, Tilt,
    apply_profile, mouse_motion,
};

#[derive(Debug, Clone, PartialEq)]
pub struct PolledPad {
    pub id: String,
    pub kind: ControllerKind,
    /// What the user sees as the device name (e.g. "DualSense (PS5)").
    pub name: String,
    /// Short transport label: "USB", "Bluetooth LE", "XInput", "Demo controller".
    pub connection: String,
    pub state: PadState,
    /// True when games cannot see this pad natively and it must go through the virtual pad.
    pub requires_virtual: bool,
}

/// Where pairing a new controller stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PairState {
    #[default]
    Idle,
    /// A controller nearby is in pairing mode, and nobody has asked for it yet.
    Ready,
    /// The next controller in pairing mode is paired.
    Searching,
    Pairing(String),
    /// Shown for a moment after it worked.
    Paired(String),
}

pub trait PadSource: Send {
    fn poll(&mut self) -> Vec<PolledPad>;
    /// Leaves the controllers Steam Input can handle to Steam, whose own pads are read instead.
    fn set_steam_input(&mut self, _on: bool) {}
    /// Linux grabs the physical pad exclusively while a virtual pad replaces it.
    fn set_capture(&mut self, _capture: bool) {}
    /// Stops polling a controller until `reconnect` (Bluetooth links are dropped too).
    fn disconnect(&mut self, _id: &str) {}
    /// Shows a player number, counted from 0, on a controller whose lights are up to us.
    fn light(&mut self, _id: &str, _player: usize) {}
    /// Starts or stops the short vibration of a controller that just connected. Switch 2
    /// controllers stop by themselves.
    fn buzz(&mut self, _id: &str, _on: bool) {}
    /// Clears controller ignores so connected pads are picked up again.
    fn reconnect(&mut self) {}
    /// Claims the next Switch 2 controller in pairing mode for this PC.
    fn pair(&mut self) {}
    /// Pairs any controller in pairing mode without being asked.
    fn set_auto_pair(&mut self, _on: bool) {}
    /// Leaves the Bluetooth radio to the controller a game is being played with.
    fn pause_pairing(&mut self, _on: bool) {}
    fn pairing(&self) -> PairState {
        PairState::Idle
    }
    fn note(&self) -> String {
        String::new()
    }
}

pub trait VirtualSink: Send {
    /// Receives what the virtual pad shows, or nothing to take it away, and the keys held.
    fn apply(&mut self, outputs: &[OutputState], keys: &[Key]);
    /// Receives pointer motion/clicks while a profile's mouse control is held (default idle).
    fn apply_mouse(&mut self, _motion: &MouseMotion) {}
    /// Tells the sink how many controllers that games can see by themselves are connected.
    fn expect_physical(&mut self, _count: usize) {}
    /// Tells the sink that mouse control is set up, so the mouse is there before it is needed.
    fn expect_mouse(&mut self) {}
    fn active(&self) -> bool {
        false
    }
    fn note(&self) -> String {
        String::new()
    }
}

fn log(text: &str) {
    crate::debug_log::write("controllers", text);
}

/// What a game gets to see of a controller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GameSight {
    /// The controller itself, as the system knows it.
    #[default]
    Itself,
    /// The launcher's virtual Xbox 360 controller, which passes it on.
    Virtual,
    /// Nothing: it needs the virtual controller, and that could not be made.
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceSnapshot {
    pub id: String,
    pub kind: ControllerKind,
    pub name: String,
    pub connection: String,
    pub state: PadState,
    /// None for a controller without motion sensors.
    pub tilt: Option<Tilt>,
    /// How the left half of a Joy-Con pair is held. `tilt` is that of the right one.
    pub left_tilt: Option<Tilt>,
    /// Leaning it counts now, from this many degrees right and forward.
    pub tilt_from: Option<(f32, f32)>,
    /// It moves the mouse now.
    pub mouse_on: bool,
    pub sight: GameSight,
}

impl Default for DeviceSnapshot {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: ControllerKind::Generic,
            name: String::new(),
            connection: String::new(),
            state: PadState::default(),
            tilt: None,
            left_tilt: None,
            tilt_from: None,
            mouse_on: false,
            sight: GameSight::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControllersSnapshot {
    pub devices: Vec<DeviceSnapshot>,
    /// Controllers the user disconnected from the launcher until reconnect or restart.
    pub disconnected: Vec<String>,
    pub keys: Vec<Key>,
    pub active_profile: String,
    pub active_mappings: usize,
    pub applying: bool,
    pub note: String,
    pub pairing: PairState,
    /// Steam handles the controllers, and what is listed are the ones it stands in for.
    pub steam_input: bool,
}

impl Default for ControllersSnapshot {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            disconnected: Vec::new(),
            keys: Vec::new(),
            active_profile: "Default".to_owned(),
            active_mappings: 0,
            applying: false,
            note: String::new(),
            pairing: PairState::Idle,
            steam_input: false,
        }
    }
}

/// Between the launch ending and the game showing up no port seems to run.
const GAME_GAP_SECS: f32 = 10.0;

/// How long a controller vibrates when it connects.
const BUZZ_SECS: f32 = 0.2;

/// Every controller plays as player 1, the only one a story game listens to: buttons add up, and
/// the stick or trigger pushed furthest counts.
fn as_one(outputs: impl IntoIterator<Item = OutputState>) -> OutputState {
    let further = |one: (f32, f32), other: (f32, f32)| {
        if other.0.hypot(other.1) > one.0.hypot(one.1) {
            other
        } else {
            one
        }
    };
    outputs
        .into_iter()
        .reduce(|mut all, next| {
            all.buttons |= next.buttons;
            (all.left_x, all.left_y) =
                further((all.left_x, all.left_y), (next.left_x, next.left_y));
            (all.right_x, all.right_y) =
                further((all.right_x, all.right_y), (next.right_x, next.right_y));
            all.l2 = all.l2.max(next.l2);
            all.r2 = all.r2.max(next.r2);
            all
        })
        .unwrap_or_default()
}

fn combine_notes(first: String, second: String) -> String {
    match (first.trim(), second.trim()) {
        ("", "") => String::new(),
        (text, "") | ("", text) => text.to_owned(),
        (a, b) => format!("{a} · {b}"),
    }
}

/// The buttons that let one controller aim by leaning and move the mouse.
#[derive(Default)]
struct Aim {
    tilt: Switch,
    tilt_from: Option<(f32, f32)>,
    mouse: Switch,
}

#[derive(Default)]
struct Switch {
    down: bool,
    on: bool,
}

impl Switch {
    /// Whether it is on, now that its button is `down` or not. `asleep` keeps a press from counting.
    fn follow(&mut self, down: bool, toggle: bool, asleep: bool) -> bool {
        if !toggle {
            self.on = down;
        } else if down && !self.down && !asleep {
            self.on = !self.on;
        }
        self.down = down;
        self.on
    }
}

pub struct Engine {
    source: Box<dyn PadSource>,
    sink: Box<dyn VirtualSink>,
    profile: ControllerProfile,
    demo: bool,
    /// Keys and pointer moves go to the focused window, so they are only sent to a game.
    game_active: bool,
    /// Until when a port counts as running for the virtual pad.
    game_until: f32,
    /// Button presses passed on since the port started, for the log.
    presses: u32,
    pressed: bool,
    launcher_front: bool,
    /// The player is in the launcher while the port waits: it gets no input.
    paused: bool,
    steam_input: bool,
    /// Ports get the controllers as they are, without a virtual one in between.
    direct: bool,
    /// Kinds the running port reads natively (recipe `nativeControllers`).
    native_controllers: Vec<ControllerKind>,
    motion: std::collections::HashMap<String, Motion>,
    aims: std::collections::HashMap<String, Aim>,
    /// The player number of every connected controller. Both Joy-Cons of a pair share one.
    players: std::collections::HashMap<String, usize>,
    /// Controllers that vibrate now, and until when.
    buzzing: Vec<(String, f32)>,
    /// By kind of controller: how it lies on a table depends on its shape.
    levels: Levels,
    levels_changed: bool,
    ignored: Vec<String>,
    last: Option<ControllersSnapshot>,
    last_tick: Option<f32>,
}

impl Engine {
    pub fn new(
        source: Box<dyn PadSource>,
        sink: Box<dyn VirtualSink>,
        profile: ControllerProfile,
        demo: bool,
    ) -> Self {
        Self {
            source,
            sink,
            profile,
            demo,
            game_active: true,
            game_until: 0.0,
            presses: 0,
            pressed: false,
            launcher_front: false,
            paused: false,
            steam_input: false,
            direct: false,
            native_controllers: Vec::new(),
            motion: std::collections::HashMap::new(),
            aims: std::collections::HashMap::new(),
            players: std::collections::HashMap::new(),
            buzzing: Vec::new(),
            levels: Levels::new(),
            levels_changed: false,
            ignored: Vec::new(),
            last: None,
            last_tick: None,
        }
    }

    /// Turns off what a press turned on, so every port starts without it.
    fn aim_off(&mut self) {
        for aim in self.aims.values_mut() {
            aim.tilt.on = false;
            aim.mouse.on = false;
        }
    }

    pub fn set_profile(&mut self, profile: ControllerProfile) {
        if self.profile != profile {
            self.aim_off();
        }
        self.profile = profile;
    }

    pub fn set_game_active(&mut self, active: bool) {
        if active != self.game_active {
            self.aim_off();
        }
        if active && !self.game_active {
            self.presses = 0;
        } else if self.game_active && !active && self.presses > 0 {
            log(&format!(
                "The port closed. Button presses passed on: {}",
                self.presses
            ));
        }
        self.game_active = active;
    }

    /// Mouse control also works in the launcher itself, where it can be tried out.
    pub fn set_launcher_front(&mut self, front: bool) {
        self.launcher_front = front;
    }

    /// Keeps the input from the port, whose virtual controller stays.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn set_steam_input(&mut self, on: bool) {
        if on != self.steam_input {
            log(if on {
                "Steam Input handles the controllers"
            } else {
                "The launcher reads the controllers itself"
            });
            self.steam_input = on;
            self.source.set_steam_input(on);
        }
    }

    pub fn set_direct(&mut self, on: bool) {
        self.direct = on;
    }

    /// Controllers the running port understands without the virtual Xbox pad.
    pub fn set_native_controllers(&mut self, kinds: Vec<ControllerKind>) {
        self.native_controllers = kinds;
    }

    /// Stops every vibration that has run out by `now`.
    pub fn hush(&mut self, now: f32) {
        let source = &mut self.source;
        self.buzzing.retain(|(id, until)| {
            let on = now < *until;
            if !on {
                source.buzz(id, false);
            }
            on
        });
    }

    pub fn set_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }

    /// What to remember, once after a controller has been set level.
    pub fn new_levels(&mut self) -> Option<&Levels> {
        std::mem::take(&mut self.levels_changed).then_some(&self.levels)
    }

    /// Takes how this controller lies as level, as soon as it lies still.
    pub fn set_level(&mut self, id: &str) {
        // A pair is followed under its own id, its left half under that of the left one.
        for id in std::iter::once(id).chain(halves(id)) {
            if let Some(motion) = self.motion.get_mut(id) {
                motion.start_leveling();
            }
        }
    }

    /// The reading without drift, and how the controller is held.
    fn follow(&mut self, pad: &PolledPad, dt: f32) -> (PadState, Option<Tilt>) {
        let shape = format!("{:?}", pad.kind);
        let motion = self
            .motion
            .entry(pad.id.clone())
            .or_insert_with(|| Motion::new(self.levels.get(&shape).copied().unwrap_or_default()));
        let (calm, tilt, leveled) = motion.update(pad.kind, &pad.state, dt);
        if leveled && pad.id != demo::DEMO_ID {
            self.levels.insert(shape, motion.level);
            self.levels_changed = true;
        }
        (calm, tilt)
    }

    pub fn set_demo(&mut self, on: bool) {
        self.demo = on;
    }

    /// Drops one controller from the engine and the hardware source until reconnect.
    pub fn disconnect(&mut self, id: &str) {
        let id = id.trim();
        if id.is_empty() {
            return;
        }
        if !self.ignored.iter().any(|existing| existing == id) {
            self.ignored.push(id.to_owned());
        }
        for id in halves(id) {
            self.source.disconnect(id);
        }
    }

    /// Gives controllers that just came in a player number, and lets them vibrate. A Joy-Con that
    /// completes a pair takes the number of the other one, and both answer as one.
    fn welcome(&mut self, pads: &[PolledPad], now: f32) {
        let here: Vec<Vec<&str>> = pads
            .iter()
            .filter(|pad| pad.id != demo::DEMO_ID)
            .map(|pad| halves(&pad.id))
            .collect();
        self.players
            .retain(|id, _| here.iter().flatten().any(|there| there == id));
        for ids in here {
            let known: Vec<usize> = ids
                .iter()
                .filter_map(|id| self.players.get(*id).copied())
                .collect();
            if known.len() == ids.len() && known.iter().all(|player| *player == known[0]) {
                continue;
            }
            let player = known.into_iter().min().unwrap_or_else(|| {
                (0..)
                    .find(|free| self.players.values().all(|taken| taken != free))
                    .unwrap_or_default()
            });
            for id in ids {
                self.players.insert(id.to_owned(), player);
                self.source.light(id, player);
                self.source.buzz(id, true);
                self.buzzing.push((id.to_owned(), now + BUZZ_SECS));
            }
        }
    }

    /// Clears disconnects so present controllers are picked up again.
    pub fn reconnect(&mut self) {
        self.ignored.clear();
        self.source.reconnect();
    }

    pub fn pair(&mut self) {
        self.reconnect();
        self.source.pair();
    }

    pub fn set_auto_pair(&mut self, on: bool) {
        self.source.set_auto_pair(on);
    }

    pub fn profile(&self) -> &ControllerProfile {
        &self.profile
    }

    /// Runs one tick; returns the snapshot only when something changed.
    pub fn tick(&mut self, now: f32) -> Option<ControllersSnapshot> {
        let dt = self
            .last_tick
            .map(|previous| (now - previous).clamp(0.001, 0.05))
            .unwrap_or(0.008);
        self.last_tick = Some(now);
        let mut pads = self.source.poll();
        for pad in pads.iter_mut().filter(|pad| pad.kind.is_switch()) {
            pad.state.by_nintendo_names();
        }
        if self.demo {
            pads.push(PolledPad {
                id: demo::DEMO_ID.to_owned(),
                kind: demo::demo_kind(),
                name: "DualSense (PS5)".to_owned(),
                connection: "Demo controller".to_owned(),
                state: demo::demo_state(now),
                requires_virtual: false,
            });
        }
        pads.retain(|pad| {
            let gone = |id: &String| halves(id).contains(&pad.id.as_str());
            !self.ignored.iter().any(gone)
        });
        let lefts = joycons::join(&mut pads);
        self.source
            .pause_pairing(self.game_active && !pads.is_empty());
        self.motion
            .retain(|id, _| pads.iter().chain(&lefts).any(|pad| pad.id == *id));
        self.aims
            .retain(|id, _| pads.iter().any(|pad| pad.id == *id));
        self.hush(now);
        self.welcome(&pads, now);
        let mut held: Vec<_> = pads.iter().map(|pad| self.follow(pad, dt)).collect();
        for (pad, (state, tilt)) in pads.iter_mut().zip(&mut held) {
            let aim = self.aims.entry(pad.id.clone()).or_default();
            aim.tilt_from = match (&self.profile.tilt, tilt) {
                (Some(control), Some(tilt)) => {
                    let on = control.button.is_none_or(|button| {
                        let down = pad.state.is_down(button);
                        aim.tilt.follow(down, control.toggle, self.paused)
                    });
                    on.then(|| aim.tilt_from.unwrap_or_else(|| control.start(tilt)))
                }
                _ => None,
            };
            if let Some((button, toggle)) = self
                .profile
                .mouse
                .and_then(|mouse| Some((mouse.button?, mouse.toggle)))
            {
                let down = pad.state.is_down(button);
                let on = aim.mouse.follow(down, toggle, self.paused);
                // From here on the button counts as held for as long as it is on.
                state.set_down(button, on);
            }
        }
        let left_tilts: Vec<_> = lefts
            .iter()
            .map(|left| (left.id.as_str(), self.follow(left, dt).1))
            .collect();
        let outputs: Vec<OutputState> = pads
            .iter()
            .zip(&held)
            .map(|(pad, (_, tilt))| {
                let mut state = pad.state.clone();
                let aim = &self.aims[&pad.id];
                if let (Some(control), Some(tilt), Some(from)) =
                    (&self.profile.tilt, tilt, aim.tilt_from)
                {
                    control.apply(&mut state, tilt, from);
                }
                if let Some(button) = self.profile.mouse.and_then(|mouse| mouse.button) {
                    state.set_down(button, aim.mouse.on);
                }
                apply_profile(&state, &self.profile)
            })
            .collect();
        // Many games only look for a controller once, so a virtual one stays until the port closes,
        // also while the real one is away.
        if self.game_active {
            self.game_until = now + GAME_GAP_SECS;
        }
        let playing = now < self.game_until;
        let keep = playing && self.sink.active();
        // Plenty of games only understand Xbox controllers, so any other kind goes through the
        // virtual one while a port runs. A port that names a kind in `nativeControllers` reads
        // it directly and keeps its own features, such as DualSense haptics and icons.
        let foreign = |pad: &PolledPad| {
            pad.requires_virtual
                || playing
                    && !self.direct
                    && pad.kind != ControllerKind::Xbox
                    && !self.native_controllers.contains(&pad.kind)
                    && pad.id != demo::DEMO_ID
        };
        let virtualize =
            keep || !self.direct && !self.profile.is_identity() || pads.iter().any(foreign);
        let keys: Vec<Key> = if virtualize {
            Key::ALL
                .iter()
                .copied()
                .filter(|key| outputs.iter().any(|output| output.keys.contains(key)))
                .collect()
        } else {
            Vec::new()
        };
        // The pretend controller only moves on screen. Sent on, its Guide button opens Game Bar.
        let real: Vec<OutputState> = pads
            .iter()
            .zip(&outputs)
            .filter(|(pad, _)| pad.id != demo::DEMO_ID)
            .map(|(_, output)| output.clone())
            .collect();
        let active_virtual = virtualize && (keep || !real.is_empty());
        if active_virtual {
            let sent: Vec<Key> = keys
                .iter()
                .copied()
                .filter(|key| {
                    self.game_active
                        && !self.paused
                        && pads.iter().zip(&outputs).any(|(pad, output)| {
                            pad.id != demo::DEMO_ID && output.keys.contains(key)
                        })
                })
                .collect();
            self.sink.expect_physical(
                pads.iter()
                    .filter(|pad| !pad.requires_virtual && pad.id != demo::DEMO_ID)
                    .count(),
            );
            let one = if self.paused {
                OutputState::default()
            } else {
                as_one(real)
            };
            let held = one.buttons != 0;
            self.sink.apply(&[one], &sent);
            let pressed = self.game_active && self.sink.active() && held;
            if pressed && !self.pressed {
                self.presses += 1;
                if self.presses == 1 {
                    log("First button press passed on to the port");
                }
            }
            self.pressed = pressed;
        } else {
            self.sink.apply(&[], &[]);
        }
        // Only take the real controller away from games once the virtual one stands in for it.
        self.source
            .set_capture(active_virtual && self.sink.active());
        let mut mouse = MouseMotion::default();
        let steering = self
            .profile
            .mouse
            .is_some_and(|mouse| mouse.button.is_some());
        if steering && pads.iter().any(|pad| pad.id != demo::DEMO_ID) {
            self.sink.expect_mouse();
        }
        for (pad, (state, _)) in pads
            .iter()
            .zip(&held)
            .filter(|(pad, _)| steering && pad.id != demo::DEMO_ID)
        {
            if !self.game_active && !self.launcher_front {
                continue;
            }
            if let Some(motion) = mouse_motion(state, pad.kind, &self.profile, dt) {
                mouse.dx += motion.dx;
                mouse.dy += motion.dy;
                mouse.left |= motion.left;
                mouse.right |= motion.right;
            }
        }
        self.sink.apply_mouse(&mouse);
        let sight = |needs_virtual: bool| match (active_virtual, self.sink.active()) {
            (false, _) => GameSight::Itself,
            (true, true) => GameSight::Virtual,
            (true, false) if needs_virtual => GameSight::Nothing,
            (true, false) => GameSight::Itself,
        };
        let devices: Vec<DeviceSnapshot> = pads
            .iter()
            .zip(&held)
            .map(|(pad, (_, tilt))| DeviceSnapshot {
                id: pad.id.clone(),
                kind: pad.kind,
                name: pad.name.clone(),
                connection: pad.connection.clone(),
                state: pad.state.clone(),
                tilt: *tilt,
                left_tilt: left_tilts
                    .iter()
                    .find(|(left, _)| pad.id != *left && halves(&pad.id).contains(left))
                    .and_then(|(_, tilt)| *tilt),
                tilt_from: self.aims[&pad.id].tilt_from,
                mouse_on: steering && self.aims[&pad.id].mouse.on,
                sight: sight(pad.requires_virtual),
            })
            .collect();
        let snapshot = ControllersSnapshot {
            devices,
            disconnected: self.ignored.clone(),
            keys,
            active_profile: self.profile.name.clone(),
            active_mappings: self.profile.remap_count(),
            applying: active_virtual && self.sink.active(),
            note: combine_notes(self.source.note(), self.sink.note()),
            pairing: self.source.pairing(),
            steam_input: self.steam_input,
        };
        if self.last.as_ref() == Some(&snapshot) {
            None
        } else {
            self.last = Some(snapshot.clone());
            Some(snapshot)
        }
    }
}

/// A pad mapped through a profile; used by self-tests and UI checks.
pub fn mapped_state(state: &PadState, profile: &ControllerProfile) -> OutputState {
    apply_profile(state, profile)
}

/// True when pressing `input` alone lights any output button.
pub fn maps_to_button(profile: &ControllerProfile, input: InputId, button: InputId) -> bool {
    apply_profile(&PadState::default().press(input), profile).is_down(button)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paddles press what was chosen for them, and turning the controller moves the mouse.
    #[test]
    fn a_steam_controller_maps_paddles_and_gyro() {
        use vl_core::controller::{MouseControl, MouseSource};
        let mut profile = ControllerProfile::new("Paddles");
        profile.set_target(InputId::GL, Target::Key { key: Key::R });
        profile.set_target(
            InputId::R5,
            Target::Pad {
                button: InputId::South,
            },
        );
        profile.mouse = Some(MouseControl {
            button: Some(InputId::L2),
            ..MouseControl::new(MouseSource::Gyro)
        });
        let mut state = PadState::default().press(InputId::GL).press(InputId::R5);
        let output = apply_profile(&state, &profile);
        assert!(output.keys.contains(&Key::R) && output.is_down(InputId::South));
        state.gyro_z = 2000.0;
        assert!(mouse_motion(&state, ControllerKind::Steam, &profile, 0.01).is_none());
        state.set_trigger(InputId::L2, 1.0);
        let moved = mouse_motion(&state, ControllerKind::Steam, &profile, 0.01).unwrap();
        assert!(moved.dx < 0.0 && moved.dy == 0.0);
    }
    use std::sync::{Arc, Mutex};
    use vl_core::controller::Target;

    #[derive(Default)]
    struct FakeSource {
        buzzes: Arc<Mutex<Vec<bool>>>,
        pads: Arc<Mutex<Vec<PolledPad>>>,
        lights: Arc<Mutex<Vec<(String, usize)>>>,
        note: String,
    }

    impl PadSource for FakeSource {
        fn poll(&mut self) -> Vec<PolledPad> {
            self.pads.lock().unwrap().clone()
        }
        fn note(&self) -> String {
            self.note.clone()
        }
        fn light(&mut self, id: &str, player: usize) {
            self.lights.lock().unwrap().push((id.to_owned(), player));
        }
        fn buzz(&mut self, _id: &str, on: bool) {
            self.buzzes.lock().unwrap().push(on);
        }
    }

    type Recorded = Vec<(Vec<OutputState>, Vec<Key>)>;

    #[derive(Clone, Default)]
    struct RecordingSink {
        seen: Arc<Mutex<Recorded>>,
        mouse: Arc<Mutex<Vec<MouseMotion>>>,
        note: String,
        active: bool,
    }

    impl VirtualSink for RecordingSink {
        fn apply(&mut self, outputs: &[OutputState], keys: &[Key]) {
            self.seen
                .lock()
                .unwrap()
                .push((outputs.to_vec(), keys.to_vec()));
            self.active = !outputs.is_empty();
        }
        fn apply_mouse(&mut self, motion: &MouseMotion) {
            self.mouse.lock().unwrap().push(*motion);
        }
        fn active(&self) -> bool {
            self.active
        }
        fn note(&self) -> String {
            self.note.clone()
        }
    }

    fn pad(state: PadState) -> PolledPad {
        PolledPad {
            id: "fake:0".to_owned(),
            kind: ControllerKind::Ps5,
            name: "DualSense (PS5)".to_owned(),
            connection: "USB".to_owned(),
            state,
            requires_virtual: false,
        }
    }

    #[test]
    fn a_controller_buzzes_once_each_time_it_connects() {
        let pads = Arc::new(Mutex::new(vec![pad(PadState::default())]));
        let buzzes = Arc::new(Mutex::new(Vec::new()));
        let mut engine = Engine::new(
            Box::new(FakeSource {
                buzzes: buzzes.clone(),
                pads: pads.clone(),
                ..FakeSource::default()
            }),
            Box::new(RecordingSink::default()),
            ControllerProfile::default_profile(),
            true,
        );
        engine.tick(0.0);
        engine.tick(0.1);
        assert_eq!(*buzzes.lock().unwrap(), [true]);
        engine.tick(0.3);
        engine.tick(0.4);
        assert_eq!(*buzzes.lock().unwrap(), [true, false]);
        let gone = std::mem::take(&mut *pads.lock().unwrap());
        engine.tick(0.5);
        *pads.lock().unwrap() = gone;
        engine.tick(0.6);
        assert_eq!(*buzzes.lock().unwrap(), [true, false, true]);
        // Closing the launcher never leaves it running.
        engine.hush(f32::INFINITY);
        assert_eq!(buzzes.lock().unwrap().last(), Some(&false));
    }

    #[test]
    fn a_second_joycon_joins_the_first_as_the_same_player() {
        let half = |id: &str, kind| PolledPad {
            id: id.to_owned(),
            kind,
            requires_virtual: true,
            ..pad(PadState::default())
        };
        let right = half("switch2:R", ControllerKind::Switch2JoyConRight);
        let left = half("switch2:L", ControllerKind::Switch2JoyConLeft);
        let source = FakeSource {
            pads: Arc::new(Mutex::new(vec![
                right.clone(),
                half("switch2:P", ControllerKind::Switch2Pro),
            ])),
            ..FakeSource::default()
        };
        let (pads, lights, buzzes) = (
            source.pads.clone(),
            source.lights.clone(),
            source.buzzes.clone(),
        );
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(source),
            Box::new(sink),
            ControllerProfile::default_profile(),
            false,
        );
        let shown = |id: &str, player: usize| (id.to_owned(), player);
        engine.tick(0.0);
        assert_eq!(
            std::mem::take(&mut *lights.lock().unwrap()),
            [shown("switch2:R", 0), shown("switch2:P", 1)]
        );
        engine.tick(0.5);
        buzzes.lock().unwrap().clear();
        pads.lock().unwrap().push(left);
        let view = engine.tick(1.0).unwrap();
        assert_eq!(view.devices.len(), 2);
        assert_eq!(view.devices[0].kind, ControllerKind::Switch2JoyConPair);
        assert_eq!(seen.lock().unwrap().last().unwrap().0.len(), 1);
        assert_eq!(
            std::mem::take(&mut *lights.lock().unwrap()),
            [shown("switch2:L", 0), shown("switch2:R", 0)]
        );
        assert_eq!(*buzzes.lock().unwrap(), [true, true]);

        // The other one leaving is no reason to buzz again.
        engine.tick(1.5);
        buzzes.lock().unwrap().clear();
        let all = pads.lock().unwrap().clone();
        pads.lock().unwrap().retain(|pad| pad.id != "switch2:L");
        engine.tick(2.0);
        assert!(buzzes.lock().unwrap().is_empty() && lights.lock().unwrap().is_empty());

        // Disconnecting the pair lets go of both.
        *pads.lock().unwrap() = all;
        let pair = engine.tick(2.5).unwrap().devices[0].id.clone();
        engine.disconnect(&pair);
        let view = engine.tick(3.0).unwrap();
        assert_eq!((view.devices.len(), view.disconnected.len()), (1, 1));
    }

    #[test]
    fn each_joycon_of_a_pair_shows_its_own_tilt() {
        let half = |id: &str, kind, accel| PolledPad {
            id: id.to_owned(),
            kind,
            ..pad(PadState {
                accel,
                ..PadState::default()
            })
        };
        let source = FakeSource {
            pads: Arc::new(Mutex::new(vec![
                half(
                    "switch2:R",
                    ControllerKind::Switch2JoyConRight,
                    [0.0, 0.0, 1.0],
                ),
                half(
                    "switch2:L",
                    ControllerKind::Switch2JoyConLeft,
                    [-0.5, 0.0, 0.866],
                ),
            ])),
            ..FakeSource::default()
        };
        let mut engine = Engine::new(
            Box::new(source),
            Box::new(RecordingSink::default()),
            ControllerProfile::default_profile(),
            false,
        );
        let pair = engine.tick(0.0).unwrap().devices.remove(0);
        assert!(pair.tilt.unwrap().right.abs() < 0.5);
        assert!((pair.left_tilt.unwrap().right - 30.0).abs() < 0.5);
        // Setting the pair level covers both.
        engine.set_level(&pair.id);
        let pair = engine.tick(0.01).unwrap().devices.remove(0);
        assert!(pair.tilt.unwrap().leveling && pair.left_tilt.unwrap().leveling);
    }

    #[test]
    fn leaning_reaches_the_game_and_level_is_remembered() {
        let mut profile = ControllerProfile::new("Wheel");
        profile.tilt = Some(vl_core::controller::TiltControl::new(
            vl_core::controller::TiltUse::Steer,
        ));
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        // 30 degrees to the right.
        let leaning = pad(PadState {
            accel: [-0.5, 0.866, 0.0],
            ..PadState::default()
        });
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: Arc::new(Mutex::new(vec![leaning])),
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            profile,
            false,
        );
        let steered = || seen.lock().unwrap().last().unwrap().0[0].left_x;
        engine.tick(0.0);
        assert!(steered() > 0.95);
        engine.set_level("fake:0");
        for tick in 1..150 {
            engine.tick(tick as f32 * 0.008);
        }
        assert_eq!(steered(), 0.0);
        assert!(engine.new_levels().is_some_and(|levels| levels.len() == 1));
        assert!(engine.new_levels().is_none());
    }

    #[test]
    fn aiming_by_leaning_waits_for_its_button() {
        use vl_core::controller::{TiltControl, TiltUse};
        // By how much it leans to the right, and whether the trigger is pulled.
        let held = |x: f32, down: bool| {
            let mut state = PadState {
                accel: [-x, (1.0 - x * x).sqrt(), 0.0],
                ..PadState::default()
            };
            state.set_trigger(InputId::L2, if down { 1.0 } else { 0.0 });
            pad(state)
        };
        let mut control = TiltControl {
            button: Some(InputId::L2),
            ..TiltControl::new(TiltUse::Look)
        };
        let mut profile = ControllerProfile::new("Aim");
        profile.tilt = Some(control);
        let pads = Arc::new(Mutex::new(vec![held(0.5, false)]));
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: pads.clone(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            profile.clone(),
            false,
        );
        let mut now = 0.0;
        let mut look = |engine: &mut Engine, x: f32, down: bool| {
            *pads.lock().unwrap() = vec![held(x, down)];
            // Long enough to follow the lean.
            for _ in 0..400 {
                now += 0.008;
                engine.tick(now);
            }
            let out = seen.lock().unwrap().last().unwrap().0[0].clone();
            assert_eq!(out.is_down(InputId::L2), down, "it keeps its own job");
            out.right_x
        };
        assert_eq!(look(&mut engine, 0.5, false), 0.0);
        // Counted from how it is held at the press, so the view does not jump.
        assert_eq!(look(&mut engine, 0.5, true), 0.0);
        assert!(look(&mut engine, 0.0, true) < -0.9);
        assert_eq!(look(&mut engine, 0.0, false), 0.0);

        control.toggle = true;
        profile.tilt = Some(control);
        engine.set_profile(profile);
        assert_eq!(look(&mut engine, 0.0, true), 0.0);
        assert!(look(&mut engine, 0.5, false) > 0.9);
        look(&mut engine, 0.5, true);
        assert_eq!(look(&mut engine, 0.0, false), 0.0);
        // Left on when a port closes, it is off for the next one.
        look(&mut engine, 0.0, true);
        assert!(look(&mut engine, 0.5, false) > 0.9);
        engine.set_game_active(false);
        engine.set_game_active(true);
        assert_eq!(look(&mut engine, 0.5, false), 0.0);
    }

    #[test]
    fn identity_profile_does_not_create_a_virtual_pad() {
        let pads = Arc::new(Mutex::new(vec![pad(
            PadState::default().press(InputId::South)
        )]));
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads,
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            ControllerProfile::default_profile(),
            false,
        );
        engine.set_game_active(false);
        let snap = engine.tick(0.0).unwrap();
        assert_eq!(snap.devices.len(), 1);
        assert_eq!(snap.devices[0].sight, GameSight::Itself);
        assert!(!snap.applying);
        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.is_empty(), "nothing virtualized for identity");
    }

    #[test]
    fn a_port_that_supports_dualsense_gets_it_without_a_virtual_pad() {
        let pads = Arc::new(Mutex::new(vec![pad(
            PadState::default().press(InputId::South)
        )]));
        let source_pads = pads.clone();
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads,
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            ControllerProfile::default_profile(),
            false,
        );
        engine.set_game_active(true);
        engine.set_native_controllers(vec![ControllerKind::Ps4, ControllerKind::Ps5]);
        let snap = engine.tick(0.0).unwrap();
        assert_eq!(snap.devices.len(), 1);
        assert_eq!(snap.devices[0].sight, GameSight::Itself);
        assert!(!snap.applying);
        {
            let calls = seen.lock().unwrap();
            let (outputs, _) = calls.last().unwrap();
            assert!(outputs.is_empty(), "native DualSense is not virtualized");
        }

        // A controller CNF 2.0 does not support still goes through the virtual Xbox pad.
        source_pads.lock().unwrap().push(PolledPad {
            id: "switch2:0".to_owned(),
            kind: ControllerKind::Switch2Pro,
            name: "Switch 2 Pro Controller".to_owned(),
            connection: "Bluetooth".to_owned(),
            state: PadState::default(),
            requires_virtual: true,
        });
        let snap = engine.tick(0.1).unwrap();
        assert_eq!(snap.devices.len(), 2);
        assert_eq!(snap.devices[1].sight, GameSight::Virtual);
    }

    #[test]
    fn remap_profile_drives_virtual_pad_and_keys() {
        let mut profile = ControllerProfile::new("GTA 6 swap");
        profile.set_target(
            InputId::South,
            Target::Pad {
                button: InputId::East,
            },
        );
        profile.set_target(InputId::North, Target::Key { key: Key::E });
        let source_pads = Arc::new(Mutex::new(vec![pad(PadState::default()
            .press(InputId::South)
            .press(InputId::North))]));
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                buzzes: Arc::default(),
                lights: Arc::default(),
                pads: source_pads.clone(),
                note: "src".to_owned(),
            }),
            Box::new(sink),
            profile,
            false,
        );
        let snap = engine.tick(0.0).unwrap();
        assert!(snap.applying);
        assert_eq!(snap.active_profile, "GTA 6 swap");
        assert_eq!(snap.active_mappings, 2);
        assert_eq!(snap.keys, vec![Key::E]);
        assert!(snap.note.contains("src"));
        {
            let calls = seen.lock().unwrap();
            let (outputs, keys) = &calls[calls.len() - 1];
            assert_eq!(outputs.len(), 1);
            assert!(outputs[0].is_down(InputId::East));
            assert!(!outputs[0].is_down(InputId::South));
            assert_eq!(keys, &vec![Key::E]);
        }
        // Same state twice → second tick reports no change.
        assert!(engine.tick(0.0).is_none());

        // Releasing the pad releases the key and unplugs the virtual pad.
        *source_pads.lock().unwrap() = vec![pad(PadState::default())];
        let snap = engine.tick(0.016).unwrap();
        assert!(snap.keys.is_empty());
        // Identity mappings still virtualized because profile has remaps, but no button held.
        assert!(snap.applying);
        // Switching back to Default stops virtualizing.
        engine.set_profile(ControllerProfile::default_profile());
        assert!(engine.tick(0.032).unwrap().applying, "a port is running");
        engine.set_game_active(false);
        engine.tick(1.0);
        assert!(!seen.lock().unwrap().last().unwrap().0.is_empty(), "a gap");
        let snap = engine.tick(20.0).unwrap();
        assert!(!snap.applying);
        assert!(seen.lock().unwrap().last().unwrap().0.is_empty());
    }

    #[test]
    fn switch2_pad_is_virtualized_even_with_default_profile() {
        let mut p = pad(PadState::default().press(InputId::South));
        p.kind = ControllerKind::Switch2Pro;
        p.requires_virtual = true;
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: Arc::new(Mutex::new(vec![p])),
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(RecordingSink::default()),
            ControllerProfile::default_profile(),
            false,
        );
        let snap = engine.tick(0.0).unwrap();
        assert!(snap.applying);
        assert!(snap.keys.is_empty());
    }

    #[test]
    fn every_controller_plays_as_one_that_stays_while_the_port_runs() {
        let switch2 = |id: &str, state| PolledPad {
            id: id.to_owned(),
            requires_virtual: true,
            ..pad(state)
        };
        let idle = switch2("switch2:idle", PadState::default());
        let used = switch2(
            "switch2:used",
            PadState {
                left_x: -1.0,
                r2: 0.5,
                ..PadState::default().press(InputId::South)
            },
        );
        let pads = Arc::new(Mutex::new(vec![idle, used]));
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: pads.clone(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            ControllerProfile::default_profile(),
            false,
        );
        let last = || seen.lock().unwrap().last().unwrap().0.clone();
        engine.tick(0.0);
        // The one in use came second and still is player 1.
        assert_eq!(last().len(), 1);
        assert!(last()[0].is_down(InputId::South));
        assert_eq!((last()[0].left_x, last()[0].r2), (-1.0, 0.5));
        // Both drop out: the port keeps its controller, with nothing held.
        pads.lock().unwrap().clear();
        engine.tick(0.1);
        assert_eq!(last(), [OutputState::default()]);
        // One the port could see by itself takes over the same controller.
        *pads.lock().unwrap() = vec![pad(PadState::default().press(InputId::East))];
        engine.tick(0.2);
        assert!(last()[0].is_down(InputId::East));
        pads.lock().unwrap().clear();
        engine.set_game_active(false);
        engine.tick(20.0);
        assert!(last().is_empty());
    }

    #[test]
    fn only_xbox_controllers_go_to_a_port_as_they_are() {
        for (kind, sight) in [
            (ControllerKind::Xbox, GameSight::Itself),
            (ControllerKind::Ps5, GameSight::Virtual),
            (ControllerKind::Generic, GameSight::Virtual),
        ] {
            let pads = vec![PolledPad {
                kind,
                ..pad(PadState::default())
            }];
            let mut engine = Engine::new(
                Box::new(FakeSource {
                    pads: Arc::new(Mutex::new(pads)),
                    ..FakeSource::default()
                }),
                Box::new(RecordingSink::default()),
                ControllerProfile::default_profile(),
                false,
            );
            engine.set_game_active(false);
            let before = engine.tick(0.0).unwrap().devices[0].sight;
            assert_eq!(before, GameSight::Itself, "{kind:?} without a port");
            engine.set_game_active(true);
            engine.tick(0.1);
            let last = engine.last.as_ref().unwrap();
            assert_eq!(last.devices[0].sight, sight, "{kind:?} in a port");
        }
    }

    #[test]
    fn a_controller_passed_through_never_gets_a_virtual_one() {
        for (requires_virtual, sight) in [(false, GameSight::Itself), (true, GameSight::Virtual)] {
            let pads = vec![PolledPad {
                kind: ControllerKind::Ps4,
                requires_virtual,
                ..pad(PadState::default())
            }];
            let mut engine = Engine::new(
                Box::new(FakeSource {
                    pads: Arc::new(Mutex::new(pads)),
                    ..FakeSource::default()
                }),
                Box::new(RecordingSink::default()),
                ControllerProfile::default_profile(),
                false,
            );
            engine.set_direct(true);
            engine.set_game_active(true);
            engine.tick(0.1);
            let last = engine.last.as_ref().unwrap();
            assert_eq!(last.devices[0].sight, sight);
        }
    }

    #[test]
    fn demo_pad_appears_and_moves() {
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: Arc::new(Mutex::new(Vec::new())),
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(RecordingSink::default()),
            ControllerProfile::default_profile(),
            true,
        );
        let first = engine.tick(0.1).unwrap();
        assert_eq!(first.devices.len(), 1);
        assert_eq!(first.devices[0].id, demo::DEMO_ID);
        assert_eq!(first.devices[0].kind, ControllerKind::Ps5);
        let second = engine.tick(0.3).unwrap();
        assert_ne!(first.devices[0].state, second.devices[0].state);
        engine.set_demo(false);
        let gone = engine.tick(0.4).unwrap();
        assert!(gone.devices.is_empty());
    }

    #[test]
    fn the_demo_pad_never_reaches_the_virtual_pad() {
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut profile = ControllerProfile::new("Swap");
        profile.set_target(
            InputId::South,
            Target::Pad {
                button: InputId::East,
            },
        );
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: Arc::default(),
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            profile,
            true,
        );
        engine.set_game_active(true);
        for step in 0..80 {
            engine.tick(step as f32 * 0.1);
        }
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .all(|(pads, keys)| pads.is_empty() && keys.is_empty())
        );
    }

    #[test]
    fn note_combines_source_and_sink() {
        let sink = RecordingSink {
            note: "sink warning".to_owned(),
            ..RecordingSink::default()
        };
        let mut engine = Engine::new(
            Box::new(FakeSource {
                buzzes: Arc::default(),
                lights: Arc::default(),
                pads: Arc::new(Mutex::new(Vec::new())),
                note: "source note".to_owned(),
            }),
            Box::new(sink),
            ControllerProfile::default_profile(),
            false,
        );
        let snap = engine.tick(0.0).unwrap();
        assert_eq!(snap.note, "source note · sink warning");
    }

    #[test]
    fn switching_to_default_releases_held_keys() {
        let mut profile = ControllerProfile::new("hold key");
        profile.set_target(InputId::South, Target::Key { key: Key::Space });
        let pads = Arc::new(Mutex::new(vec![pad(
            PadState::default().press(InputId::South)
        )]));
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads,
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            profile,
            false,
        );
        let snap = engine.tick(0.0).unwrap();
        assert_eq!(snap.keys, vec![Key::Space]);
        engine.set_profile(ControllerProfile::default_profile());
        engine.set_game_active(false);
        let snap = engine.tick(20.0).unwrap();
        assert!(snap.keys.is_empty());
        assert!(!snap.applying);
        let last = seen.lock().unwrap().last().unwrap().clone();
        assert!(last.0.is_empty(), "virtual pad unplugged");
        assert!(last.1.is_empty(), "keyboard keys released");
    }

    #[test]
    fn keys_reach_a_game_but_never_the_launcher() {
        let mut profile = ControllerProfile::new("keys");
        profile.set_target(InputId::South, Target::Key { key: Key::Space });
        let sink = RecordingSink::default();
        let seen = sink.seen.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: Arc::new(Mutex::new(vec![pad(
                    PadState::default().press(InputId::South)
                )])),
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            profile,
            false,
        );
        engine.set_game_active(false);
        let snap = engine.tick(0.0).unwrap();
        assert_eq!(snap.keys, vec![Key::Space], "the page still shows the key");
        assert!(seen.lock().unwrap().last().unwrap().1.is_empty());
        engine.set_game_active(true);
        engine.tick(0.016);
        assert_eq!(seen.lock().unwrap().last().unwrap().1, vec![Key::Space]);
    }

    #[test]
    fn two_pads_share_the_keyboard_output() {
        let mut profile = ControllerProfile::new("two pads");
        profile.set_target(InputId::South, Target::Key { key: Key::A });
        profile.set_target(InputId::East, Target::Key { key: Key::B });
        let pads = Arc::new(Mutex::new(vec![
            pad(PadState::default().press(InputId::South)),
            PolledPad {
                id: "fake:1".to_owned(),
                state: PadState::default().press(InputId::East),
                ..pad(PadState::default())
            },
        ]));
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads,
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(RecordingSink::default()),
            profile,
            false,
        );
        let snap = engine.tick(0.0).unwrap();
        assert_eq!(snap.devices.len(), 2);
        assert_eq!(snap.keys, vec![Key::A, Key::B]);
    }

    #[test]
    fn nintendo_buttons_do_what_is_printed_on_them_and_a_pause_sends_nothing() {
        let pads = Arc::new(Mutex::new(Vec::new()));
        // The driver reports by place: the right button of a Nintendo controller says A.
        let pressed = PadState::default()
            .press(InputId::East)
            .press(InputId::West);
        for (kind, buttons) in [
            (ControllerKind::Switch2Pro, [InputId::South, InputId::North]),
            (ControllerKind::Ps5, [InputId::East, InputId::West]),
        ] {
            *pads.lock().unwrap() = vec![PolledPad {
                id: "one".to_owned(),
                kind,
                name: "Pad".to_owned(),
                connection: "USB".to_owned(),
                state: pressed.clone(),
                requires_virtual: true,
            }];
            let sink = RecordingSink::default();
            let seen = sink.seen.clone();
            let mut engine = Engine::new(
                Box::new(FakeSource {
                    pads: pads.clone(),
                    ..FakeSource::default()
                }),
                Box::new(sink),
                ControllerProfile::default(),
                false,
            );
            engine.tick(0.0);
            let bits = buttons.iter().fold(0, |bits, button| bits | button.bit());
            assert_eq!(seen.lock().unwrap().last().unwrap().0[0].buttons, bits);
            engine.set_paused(true);
            engine.tick(0.01);
            assert_eq!(seen.lock().unwrap().last().unwrap().0[0].buttons, 0);
        }
    }

    #[test]
    fn mapping_helpers_match_apply_profile() {
        let mut profile = ControllerProfile::new("swap");
        profile.set_target(
            InputId::South,
            Target::Pad {
                button: InputId::East,
            },
        );
        assert!(maps_to_button(&profile, InputId::South, InputId::East));
        assert!(!maps_to_button(&profile, InputId::South, InputId::South));
        let mapped = mapped_state(&PadState::default().press(InputId::South), &profile);
        assert!(mapped.is_down(InputId::East));
    }

    #[test]
    fn disconnect_drops_a_pad_and_reconnect_restores_it() {
        let pads = Arc::new(Mutex::new(vec![pad(
            PadState::default().press(InputId::South)
        )]));
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads,
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(RecordingSink::default()),
            ControllerProfile::default_profile(),
            false,
        );
        let first = engine.tick(0.0).unwrap();
        assert_eq!(first.devices.len(), 1);
        assert!(first.disconnected.is_empty());

        engine.disconnect("fake:0");
        let dropped = engine.tick(0.016).unwrap();
        assert!(dropped.devices.is_empty());
        assert_eq!(dropped.disconnected, vec!["fake:0".to_owned()]);

        engine.reconnect();
        let restored = engine.tick(0.032).unwrap();
        assert_eq!(restored.devices.len(), 1);
        assert!(restored.disconnected.is_empty());
    }

    #[test]
    fn mouse_control_reaches_the_sink() {
        use vl_core::controller::{MouseControl, MouseSource};
        let mut profile = ControllerProfile::new("mouse");
        profile.mouse = Some(MouseControl {
            source: MouseSource::LeftStick,
            button: Some(InputId::GR),
            sensitivity: 1.0,
            flip_tilt: false,
            toggle: false,
        });
        let mut state = PadState::default().press(InputId::GR);
        state.left_x = 1.0;
        state.set_trigger(InputId::R2, 1.0);
        let pads = Arc::new(Mutex::new(vec![pad(state.clone())]));
        let sink = RecordingSink::default();
        let mouse = sink.mouse.clone();
        let mut engine = Engine::new(
            Box::new(FakeSource {
                pads: pads.clone(),
                note: String::new(),
                ..FakeSource::default()
            }),
            Box::new(sink),
            profile.clone(),
            false,
        );
        let mut now = 0.02;
        engine.tick(0.0);
        let last = mouse.lock().unwrap().last().copied().unwrap();
        assert!(last.dx > 0.0);
        assert!(last.right && !last.left);

        // Neither a port nor the launcher is in front: the pointer belongs to someone else.
        engine.set_game_active(false);
        engine.tick(0.01);
        assert_eq!(mouse.lock().unwrap().last().unwrap().dx, 0.0);
        engine.set_launcher_front(true);
        engine.tick(0.02);
        assert!(mouse.lock().unwrap().last().unwrap().dx > 0.0);

        // With a toggle it goes on after letting go, until the next press.
        profile.mouse.as_mut().unwrap().toggle = true;
        engine.set_profile(profile);
        let mut moves = |down: bool, now: f32| {
            state.set_down(InputId::GR, down);
            *pads.lock().unwrap() = vec![pad(state.clone())];
            engine.tick(now);
            mouse.lock().unwrap().last().unwrap().dx > 0.0
        };
        let seen = [false, true, false, true, false].map(|down| {
            now += 0.01;
            moves(down, now)
        });
        assert_eq!(seen, [false, true, true, false, false]);
    }
}
