//! Gamepad input via gilrs. Works with Xbox and DualSense controllers;
//! the UI adapts its button hints to the connected pad.

use gilrs::{Axis, Button, EventType, Gilrs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKind {
    Xbox,
    DualSense,
    Generic,
    None,
}

impl PadKind {
    /// (confirm, back, alt, remove) hint glyphs for this pad.
    pub fn hints(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            PadKind::Xbox => ("A", "B", "X", "Y"),
            PadKind::DualSense => ("✕", "○", "□", "△"),
            PadKind::Generic => ("A", "B", "X", "Y"),
            PadKind::None => ("Enter", "Esc", "R", "Del"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Back,
    Alt,    // X / □ — rescan Steam
    Remove, // Y / △ — remove from library
}

pub struct Gamepads {
    gilrs: Option<Gilrs>,
    pub kind: PadKind,
    pub name: Option<String>,
    axis_cooldown: f32,
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: Gilrs::new().ok(),
            kind: PadKind::None,
            name: None,
            axis_cooldown: 0.0,
        }
    }

    /// Poll events; call every frame. `dt` is seconds since last frame.
    pub fn poll(&mut self, dt: f32) -> Vec<Nav> {
        let mut actions = Vec::new();
        self.axis_cooldown = (self.axis_cooldown - dt).max(0.0);
        let Some(gilrs) = &mut self.gilrs else {
            return actions;
        };
        while let Some(event) = gilrs.next_event() {
            match event.event {
                EventType::ButtonPressed(button, _) => match button {
                    Button::DPadLeft => actions.push(Nav::Left),
                    Button::DPadRight => actions.push(Nav::Right),
                    Button::DPadUp => actions.push(Nav::Up),
                    Button::DPadDown => actions.push(Nav::Down),
                    Button::South => actions.push(Nav::Confirm),
                    Button::East => actions.push(Nav::Back),
                    Button::West => actions.push(Nav::Alt),
                    Button::North => actions.push(Nav::Remove),
                    _ => {}
                },
                EventType::AxisChanged(axis, value, _) => {
                    if self.axis_cooldown > 0.0 {
                        continue;
                    }
                    let action = match axis {
                        Axis::LeftStickX if value < -0.6 => Some(Nav::Left),
                        Axis::LeftStickX if value > 0.6 => Some(Nav::Right),
                        Axis::LeftStickY if value > 0.6 => Some(Nav::Up),
                        Axis::LeftStickY if value < -0.6 => Some(Nav::Down),
                        _ => None,
                    };
                    if let Some(a) = action {
                        actions.push(a);
                        self.axis_cooldown = 0.22;
                    }
                }
                _ => {}
            }
        }
        // Refresh connected pad identity for hints/status.
        let mut found = (PadKind::None, None);
        for (_id, pad) in gilrs.gamepads() {
            if pad.is_connected() {
                let name = pad.name().to_string();
                let lower = name.to_lowercase();
                let kind = if lower.contains("dualsense") || lower.contains("dualshock") {
                    PadKind::DualSense
                } else if lower.contains("xbox") || lower.contains("xinput") {
                    PadKind::Xbox
                } else {
                    PadKind::Generic
                };
                found = (kind, Some(name));
                break;
            }
        }
        self.kind = found.0;
        self.name = found.1;
        actions
    }
}
