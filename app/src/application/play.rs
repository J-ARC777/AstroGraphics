//! `--play script.txt`: feeds scripted mouse and key input to the real app, for checking the UI.
//!
//! One step per line, in points: `click x y [shift | alt]`, `rclick x y`, `drag x0 y0 x1 y1 [shift]`, `rdrag`, `move x y`,
//! `hold x0 y0 x1 y1` and `release x y` (a drag in two parts), `wheel x y points`,
//! `key Z [ctrl] [shift]`, `down Z` (again: the key repeats), `up Z`, `wait` (some frames more), `type text`, `size w h`, `shot file.tif`. Every step waits until the engine
//! is idle, unless it begins with `!`. The app closes at the end.
//! `rest seconds` leaves the app alone, and `stir seconds x y` moves the mouse about near a place. Both print how many
//! frames the app drew.
//! Repeat the option to play several scripts, or one many times: each starts afresh in the same window.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};

pub enum Act {
    Input(Vec<Event>),
    Shot(PathBuf),
    /// Counts the frames for some seconds, with the mouse moving about a place or without any input.
    Count(f32, Option<Pos2>),
    Size(egui::Vec2),
    /// Back to how the app starts.
    Restart,
    /// Wait for cooks, and a few frames for the layout.
    Settle(u32),
}

pub struct Play {
    acts: VecDeque<Act>,
    count: Option<Count>,
}

struct Count {
    since: Instant,
    seconds: f32,
    frames: u32,
    near: Option<Pos2>,
}

impl Play {
    pub fn load(path: &Path) -> Self {
        eprintln!("play {}", path.display());
        Self::new(&std::fs::read_to_string(path).expect("no script"))
    }

    pub fn new(script: &str) -> Self {
        let mut acts = VecDeque::new();
        for line in script.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let now = line.strip_prefix('!');
            if now.is_none() {
                acts.push_back(Act::Settle(8));
            }
            let line = now.unwrap_or(line);
            let words: Vec<&str> = line.split_whitespace().collect();
            let at = |i: usize| -> Pos2 { pos2(words[i].parse().unwrap(), words[i + 1].parse().unwrap()) };
            let moved = |p| Act::Input(vec![Event::PointerMoved(p)]);
            let modifiers = match words.last() {
                Some(&"shift") => Modifiers::SHIFT,
                Some(&"alt") => Modifiers::ALT,
                _ => Modifiers::NONE,
            };
            let button = |pos, button, pressed| {
                let click = Event::PointerButton { pos, button, pressed, modifiers };
                Act::Input(vec![Event::ModifiersChanged(modifiers), click])
            };
            match words[0] {
                "click" | "rclick" => {
                    let b = if words[0] == "click" { PointerButton::Primary } else { PointerButton::Secondary };
                    acts.extend([moved(at(1)), button(at(1), b, true), button(at(1), b, false)]);
                }
                "drag" | "rdrag" => {
                    let (a, b) = (at(1), at(3));
                    let with = if words[0] == "drag" { PointerButton::Primary } else { PointerButton::Secondary };
                    acts.extend([moved(a), button(a, with, true)]);
                    acts.extend((1..=20).map(|i| moved(a.lerp(b, i as f32 / 20.0))));
                    acts.push_back(button(b, with, false));
                }
                "hold" => {
                    let (a, b) = (at(1), at(3));
                    acts.extend([moved(a), button(a, PointerButton::Primary, true)]);
                    acts.extend((1..=20).map(|i| moved(a.lerp(b, i as f32 / 20.0))));
                }
                "release" => acts.push_back(button(at(1), PointerButton::Primary, false)),
                "wheel" => {
                    let delta = egui::vec2(0.0, words[3].parse::<f32>().unwrap() / 40.0);
                    let unit = egui::MouseWheelUnit::Line;
                    let (phase, source) = (egui::TouchPhase::Move, egui::MouseWheelSource::Unknown);
                    acts.extend([
                        moved(at(1)),
                        Act::Input(vec![Event::MouseWheel { unit, delta, phase, source, modifiers }]),
                    ]);
                }
                "dclick" => {
                    acts.push_back(moved(at(1)));
                    for _ in 0..2 {
                        acts.extend([true, false].map(|on| button(at(1), PointerButton::Primary, on)));
                    }
                }
                "move" => acts.push_back(moved(at(1))),
                "type" => acts.push_back(Act::Input(vec![Event::Text(line[4..].trim().into())])),
                "key" => {
                    let key = Key::from_name(words[1]).expect("unknown key");
                    let mut modifiers = Modifiers::NONE;
                    for w in &words[2..] {
                        modifiers |= match *w {
                            "ctrl" => Modifiers::CTRL | Modifiers::COMMAND,
                            "shift" => Modifiers::SHIFT,
                            "alt" => Modifiers::ALT,
                            other => panic!("unknown key {other}"),
                        };
                    }
                    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
                    acts.extend([Act::Input(vec![event(true)]), Act::Input(vec![event(false)])]);
                }
                "down" | "up" => {
                    let key = Key::from_name(words[1]).expect("unknown key");
                    let (pressed, modifiers) = (words[0] == "down", Modifiers::NONE);
                    let event = Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
                    acts.push_back(Act::Input(vec![event]));
                }
                "wait" => acts.extend((0..40).map(|_| Act::Settle(1))),
                "size" => acts.push_back(Act::Size(at(1).to_vec2())),
                "rest" => acts.push_back(Act::Count(words[1].parse().unwrap(), None)),
                "stir" => acts.push_back(Act::Count(words[1].parse().unwrap(), Some(at(2)))),
                "shot" => acts.push_back(Act::Shot(words[1].into())),
                other => panic!("unknown step {other}"),
            }
        }
        acts.push_back(Act::Settle(8));
        Self { acts, count: None }
    }

    /// Starts over first. The window gets its size before that, because the panels keep theirs.
    pub fn afresh(mut self, size: egui::Vec2) -> Self {
        for act in [Act::Restart, Act::Settle(8), Act::Size(size)] {
            self.acts.push_front(act);
        }
        self
    }

    pub fn counting(&self) -> bool {
        self.count.is_some()
    }

    pub fn count(&mut self, seconds: f32, near: Option<Pos2>) {
        self.count = Some(Count { since: Instant::now(), seconds, frames: 0, near });
    }

    /// While frames are counted: where the mouse is now, if it moves.
    pub fn counted(&mut self) -> Option<Option<Pos2>> {
        let c = self.count.as_mut()?;
        if c.since.elapsed().as_secs_f32() >= c.seconds {
            let what = if c.near.is_some() { "stir" } else { "rest" };
            eprintln!("{what}: {} frames in {} s", c.frames, c.seconds);
            self.count = None;
            return None;
        }
        c.frames += 1;
        let turn = c.since.elapsed().as_secs_f32() * 5.0;
        Some(c.near.map(|p| p + egui::vec2(turn.sin() * 40.0, turn.cos() * 2.0)))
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
