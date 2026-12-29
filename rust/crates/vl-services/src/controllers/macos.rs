//! Controllers on a Mac, read with Apple's GameController framework. Ports read them by
//! themselves, so there is no virtual controller; this shows them in the launcher and moves
//! around in it.
#![allow(unsafe_code)]

use objc2::rc::{Retained, autoreleasepool};
use objc2_game_controller::{
    GCController, GCControllerButtonInput, GCControllerDirectionPad, GCDevice, GCExtendedGamepad,
};
use vl_core::controller::{ControllerKind, InputId, PadState};

use super::engine::{PadSource, PolledPad, VirtualSink};

pub struct Source {
    /// Controllers that are connected, by their object, and the number they got.
    known: Vec<(usize, usize)>,
}

impl Source {
    pub fn new() -> Self {
        // SAFETY: a class property without conditions. The launcher shows live input, and its
        // HOME shortcut works, while a port is in front.
        unsafe { GCController::setShouldMonitorBackgroundEvents(true) };
        Self { known: Vec::new() }
    }

    fn number(&mut self, object: usize) -> usize {
        if let Some((_, number)) = self.known.iter().find(|(known, _)| *known == object) {
            return *number;
        }
        let free = (0..)
            .find(|number| self.known.iter().all(|(_, taken)| taken != number))
            .unwrap_or_default();
        self.known.push((object, free));
        free
    }
}

impl PadSource for Source {
    fn poll(&mut self) -> Vec<PolledPad> {
        autoreleasepool(|_| {
            // SAFETY: reading the list and the current values is allowed from any thread; the
            // framework updates them on the main one.
            let found = unsafe { GCController::controllers() };
            let mut here = Vec::new();
            let mut pads = Vec::new();
            for controller in found.iter() {
                let object = Retained::as_ptr(&controller) as usize;
                // SAFETY: as above.
                let Some(gamepad) = (unsafe { controller.extendedGamepad() }) else {
                    continue;
                };
                here.push(object);
                let number = self.number(object);
                // SAFETY: as above.
                let (category, vendor, battery) = unsafe {
                    (
                        controller.productCategory().to_string(),
                        controller.vendorName().map(|name| name.to_string()),
                        controller.battery().map(|battery| battery.batteryLevel()),
                    )
                };
                let kind = kind_of(&category);
                let mut state = read(&gamepad);
                // It says 0 for a controller that does not tell.
                state.battery = battery
                    .filter(|level| *level > 0.0)
                    .map(|level| (level.min(1.0) * 100.0).round() as u8);
                pads.push(PolledPad {
                    id: format!("mac-{number}"),
                    kind,
                    name: match kind {
                        ControllerKind::Generic => vendor
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or(category),
                        kind => kind.display_name().to_owned(),
                    },
                    connection: "Mac".to_owned(),
                    state,
                    requires_virtual: false,
                });
            }
            self.known.retain(|(object, _)| here.contains(object));
            pads
        })
    }
}

pub struct Sink;

impl VirtualSink for Sink {
    fn apply(
        &mut self,
        _outputs: &[vl_core::controller::OutputState],
        _keys: &[vl_core::controller::Key],
    ) {
    }
}

fn kind_of(category: &str) -> ControllerKind {
    let category = category.to_lowercase();
    if category.contains("dualsense") {
        ControllerKind::Ps5
    } else if category.contains("dualshock") {
        ControllerKind::Ps4
    } else if category.contains("xbox") {
        ControllerKind::Xbox
    } else {
        ControllerKind::Generic
    }
}

fn read(pad: &GCExtendedGamepad) -> PadState {
    let mut state = PadState::default();
    // SAFETY: plain reads of the current values.
    unsafe {
        let dpad = pad.dpad();
        for (input, button) in [
            (InputId::South, Some(pad.buttonA())),
            (InputId::East, Some(pad.buttonB())),
            (InputId::West, Some(pad.buttonX())),
            (InputId::North, Some(pad.buttonY())),
            (InputId::DpadUp, Some(dpad.up())),
            (InputId::DpadDown, Some(dpad.down())),
            (InputId::DpadLeft, Some(dpad.left())),
            (InputId::DpadRight, Some(dpad.right())),
            (InputId::L1, Some(pad.leftShoulder())),
            (InputId::R1, Some(pad.rightShoulder())),
            (InputId::L3, pad.leftThumbstickButton()),
            (InputId::R3, pad.rightThumbstickButton()),
            (InputId::Start, Some(pad.buttonMenu())),
            (InputId::Back, pad.buttonOptions()),
            (InputId::Guide, pad.buttonHome()),
        ] {
            if button.is_some_and(|button: Retained<GCControllerButtonInput>| button.isPressed()) {
                state.set_down(input, true);
            }
        }
        state.set_trigger(InputId::L2, pad.leftTrigger().value());
        state.set_trigger(InputId::R2, pad.rightTrigger().value());
        (state.left_x, state.left_y) = stick(&pad.leftThumbstick());
        (state.right_x, state.right_y) = stick(&pad.rightThumbstick());
    }
    state
}

fn stick(stick: &GCControllerDirectionPad) -> (f32, f32) {
    // SAFETY: plain reads of the current values.
    unsafe { (stick.xAxis().value(), stick.yAxis().value()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controllers_are_told_apart_and_reading_them_is_safe() {
        assert_eq!(kind_of("DualSense"), ControllerKind::Ps5);
        assert_eq!(kind_of("DualSense Edge"), ControllerKind::Ps5);
        assert_eq!(kind_of("DualShock 4"), ControllerKind::Ps4);
        assert_eq!(kind_of("Xbox One"), ControllerKind::Xbox);
        assert_eq!(kind_of("Switch Pro Controller"), ControllerKind::Generic);
        let mut source = Source::new();
        assert_eq!(source.poll().len(), source.known.len());
        assert_eq!(
            (source.number(7), source.number(9), source.number(7)),
            (0, 1, 0)
        );
    }
}
