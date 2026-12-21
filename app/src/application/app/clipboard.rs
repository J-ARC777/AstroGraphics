//! Copy, cut and paste of nodes. On the clipboard they are the text of a project, so they go from one window of the
//! app to another, and into a message.
use super::*;
use egui::Event;

#[derive(Default)]
pub(super) struct Clip {
    /// What a paste key brought.
    text: Option<String>,
    /// The menu asked for what is on the clipboard.
    wanted: bool,
    arrived: bool,
    /// Scripts leave the user's clipboard alone.
    own: String,
}

/// Text in a label, such as a line of the console, is marked.
pub(super) fn text_selected(ctx: &egui::Context) -> bool {
    ctx.plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection()
}

impl Clip {
    /// Copy, cut and paste come as events of their own. Here they become keys again, so that the user can give them
    /// other jobs. Not while they are about text.
    pub fn translate(&mut self, text: bool, events: &mut [Event]) {
        self.text = None;
        if text {
            return;
        }
        for e in events {
            let key = match e {
                Event::Copy => Key::C,
                Event::Cut => Key::X,
                Event::Paste(text) => {
                    self.text = Some(std::mem::take(text));
                    Key::V
                }
                _ => continue,
            };
            if key == Key::V && std::mem::take(&mut self.wanted) {
                self.arrived = true;
                continue;
            }
            let modifiers = Modifiers::CTRL | Modifiers::COMMAND;
            *e = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        }
    }

    /// Whether what the menu asked for is here.
    pub fn arrived(&mut self) -> bool {
        std::mem::take(&mut self.arrived)
    }
}

impl App {
    /// False when nothing is selected.
    pub(super) fn copy(&mut self, ctx: &egui::Context) -> bool {
        let ids = self.graph.selection();
        if ids.is_empty() {
            return false;
        }
        let text = project::copy(&self.level, &ids);
        if self.play.is_some() {
            self.clip.own = text;
        } else {
            ctx.copy_text(text);
        }
        self.log(format!("copied {} node{}", ids.len(), if ids.len() == 1 { "" } else { "s" }), QUIET);
        true
    }

    pub(super) fn paste(&mut self, ctx: &egui::Context) {
        let own = self.play.is_some().then(|| self.clip.own.clone());
        let Some(text) = own.or_else(|| self.clip.text.take()) else {
            self.clip.wanted = true;
            return ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        };
        let from = match project::read_copy(&text) {
            Some(Ok(doc)) if !doc.nodes.is_empty() => Arc::new(doc),
            Some(Err(e)) => return self.log(format!("error the copied nodes cannot be read: {e}"), ERROR),
            _ => return self.log("error there are no nodes on the clipboard".into(), ERROR),
        };
        let area = from.nodes.values().fold(Rect::NOTHING, |r, n| r.union(Rect::from_min_size(n.pos, n.size())));
        let mut at = match self.graph_pointer(ctx) {
            Some(p) => p - area.size() * 0.5,
            None => self.middle(),
        };
        at = Graph::on_grid(at);
        // A second copy at the same place would hide the first one.
        while self.level.nodes.values().any(|n| n.pos.distance(at) < 18.0) {
            at += vec2(36.0, 36.0);
        }
        self.graph.fit = false;
        self.edit(Edit::Paste { from, at });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_events_become_keys_again() {
        let key = |e: &Event| matches!(e, Event::Key { key: Key::V, modifiers, .. } if modifiers.command);
        let mut clip = Clip::default();
        let mut events = [Event::Copy, Event::Paste("nodes".into())];
        clip.translate(true, &mut events);
        assert_eq!(events, [Event::Copy, Event::Paste("nodes".into())], "a text field needs them");
        clip.translate(false, &mut events);
        assert!(matches!(events[0], Event::Key { key: Key::C, .. }) && key(&events[1]));
        assert_eq!((clip.arrived(), clip.text.as_deref()), (false, Some("nodes")));
        // What the menu asked for runs by itself, whatever Ctrl+V does.
        clip.wanted = true;
        let mut events = [Event::Paste("more".into())];
        clip.translate(false, &mut events);
        assert!(!key(&events[0]) && clip.arrived() && !clip.arrived());
        assert_eq!(clip.text.as_deref(), Some("more"));
    }
}
