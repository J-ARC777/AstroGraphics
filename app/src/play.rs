//! `--play script.txt`: feeds scripted mouse and key input to the real app, for checking the UI.
//!
//! One step per line, in points: `click x y`, `rclick x y`, `drag x0 y0 x1 y1`, `key Z [ctrl]`,
//! `shot file.tif`. Every step waits until the engine is idle. The app closes at the end.
use std::collections::VecDeque;
use std::path::PathBuf;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};

pub enum Act {
    Input(Vec<Event>),
    Shot(PathBuf),
    /// Wait for cooks, and a few frames for the layout.
    Settle(u32),
}

pub struct Play {
    acts: VecDeque<Act>,
}

impl Play {
    pub fn new(script: &str) -> Self {
        let mut acts = VecDeque::new();
        for line in script.lines().map(str::trim).filter(|l| !l.is_empty()) {
            acts.push_back(Act::Settle(8));
            let words: Vec<&str> = line.split_whitespace().collect();
            let at = |i: usize| -> Pos2 { pos2(words[i].parse().unwrap(), words[i + 1].parse().unwrap()) };
            let moved = |p| Act::Input(vec![Event::PointerMoved(p)]);
            let button = |pos, button, pressed| {
                Act::Input(vec![Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }])
            };
            match words[0] {
                "click" | "rclick" => {
                    let b = if words[0] == "click" { PointerButton::Primary } else { PointerButton::Secondary };
                    acts.extend([moved(at(1)), button(at(1), b, true), button(at(1), b, false)]);
                }
                "drag" => {
                    let (a, b) = (at(1), at(3));
                    acts.extend([moved(a), button(a, PointerButton::Primary, true)]);
                    acts.extend((1..=20).map(|i| moved(a.lerp(b, i as f32 / 20.0))));
                    acts.push_back(button(b, PointerButton::Primary, false));
                }
                "key" => {
                    let key = Key::from_name(words[1]).expect("unknown key");
                    let modifiers =
                        if words.len() > 2 { Modifiers::CTRL | Modifiers::COMMAND } else { Modifiers::NONE };
                    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
                    acts.extend([Act::Input(vec![event(true)]), Act::Input(vec![event(false)])]);
                }
                "shot" => acts.push_back(Act::Shot(words[1].into())),
                other => panic!("unknown step {other}"),
            }
        }
        acts.push_back(Act::Settle(8));
        Self { acts }
    }

    /// The next thing to do this frame. `Err` once the script is over.
    pub fn next(&mut self, idle: bool) -> Result<Option<Act>, ()> {
        match self.acts.front_mut() {
            Some(Act::Settle(0)) => {
                self.acts.pop_front();
                Ok(None)
            }
            Some(Act::Settle(n)) => {
                *n -= idle as u32;
                Ok(None)
            }
            Some(_) => Ok(self.acts.pop_front()),
            None => Err(()),
        }
    }
}
