//! What the app remembers on this computer, and where it keeps StarNet results.
use std::path::{Path, PathBuf};

pub struct Settings {
    file: PathBuf,
    pub results: PathBuf,
    /// Small pictures of files that were in the filmstrip.
    pub thumbs: PathBuf,
    pub recipes: PathBuf,
    /// Looks that the user saved.
    pub looks: PathBuf,
    /// The user's StarNet program.
    pub starnet: Option<PathBuf>,
    /// Size of everything in the window. 1 is the size of the design.
    pub scale: f32,
    /// How strong the dots behind the nodes are, from 0 to 100.
    pub grid: f32,
    /// The graph is in the middle, and the image at the bottom right.
    pub graph_first: bool,
    /// A node that gets selected is viewed, too.
    pub preview_selected: bool,
    /// The color of a mask over the image: a place in `TINTS`.
    pub tint: usize,
    /// Projects that were open, the last one first.
    pub recent: Vec<PathBuf>,
    pub keys: crate::application::keys::Keymap,
}

const STARNET: &str = "starnet_program ";
const SCALE: &str = "interface_scale ";
const GRID: &str = "grid_percent ";
/// Older settings had the grid from 0 to 1.
const OLD_GRID: &str = "grid_opacity ";
const LAYOUT: &str = "layout graph";
const PREVIEW: &str = "preview selected";
const TINT: &str = "mask_color ";
pub const TINTS: [(&str, [u8; 3]); 4] =
    [("GREEN", [40, 230, 70]), ("RED", [255, 40, 40]), ("BLUE", [60, 120, 255]), ("YELLOW", [250, 220, 40])];
const RECENT: &str = "recent ";
const MANY: usize = 10;
pub const USUAL_GRID: f32 = 15.0;
pub const USUAL_SCALE: f32 = 0.87;
pub const SCALES: [f32; 2] = [0.6, 2.0];

impl Settings {
    /// ASTROGRAPHICS_DATA puts everything into one folder, so that scripted runs leave the user's own alone.
    pub fn load() -> Self {
        let own = |var: &str| std::env::var_os(var).map_or(std::env::temp_dir(), PathBuf::from);
        let name = crate::NAME.to_lowercase();
        match std::env::var_os("ASTROGRAPHICS_DATA").or_else(|| std::env::var_os("NODE_EDITOR_DATA")) {
            Some(dir) => Self::from(Path::new(&dir), Path::new(&dir)),
            None => {
                adopt(&own("APPDATA"), &name);
                Self::from(&own("APPDATA").join(&name), &own("LOCALAPPDATA").join(&name))
            }
        }
    }

    fn from(settings: &Path, data: &Path) -> Self {
        let file = settings.join("settings.txt");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let starnet = text.lines().find_map(|l| l.strip_prefix(STARNET)).map(|p| p.trim().into());
        let scale = text.lines().find_map(|l| l.strip_prefix(SCALE)?.trim().parse::<f32>().ok());
        let scale = scale.filter(|s| s.is_finite()).unwrap_or(USUAL_SCALE).clamp(SCALES[0], SCALES[1]);
        let number = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.trim().parse::<f32>().ok());
        let grid = number(GRID).or(number(OLD_GRID).map(|g| g * 100.0));
        let grid = grid.filter(|s| s.is_finite()).unwrap_or(USUAL_GRID).clamp(0.0, 100.0);
        Self {
            file,
            results: data.join("results"),
            thumbs: data.join("thumbs"),
            recipes: crate::application::recipes::folder_of(settings),
            looks: settings.join("looks"),
            starnet,
            scale,
            grid,
            graph_first: text.lines().any(|l| l.trim() == LAYOUT),
            preview_selected: text.lines().any(|l| l.trim() == PREVIEW),
            tint: text
                .lines()
                .find_map(|l| l.strip_prefix(TINT))
                .and_then(|n| TINTS.iter().position(|t| t.0 == n.trim()))
                .unwrap_or(0),
            recent: text.lines().filter_map(|l| l.strip_prefix(RECENT)).take(MANY).map(|p| p.trim().into()).collect(),
            keys: crate::application::keys::Keymap::read(&text),
        }
    }

    pub fn set_starnet(&mut self, program: PathBuf) -> Result<(), String> {
        if !program.is_file() {
            return Err(format!("{} is not a file", program.display()));
        }
        self.starnet = Some(program);
        self.save()
    }

    /// Puts a project at the top of the list.
    pub fn remember(&mut self, project: &Path) -> Result<(), String> {
        if self.recent.first().is_some_and(|p| p == project) {
            return Ok(());
        }
        self.recent.retain(|p| p != project);
        self.recent.insert(0, project.into());
        self.recent.truncate(MANY);
        self.save()
    }

    /// Returns the size that was set.
    pub fn set_scale(&mut self, scale: f32) -> Result<f32, String> {
        self.scale = ((scale * 100.0).round() / 100.0).clamp(SCALES[0], SCALES[1]);
        self.save().map(|_| self.scale)
    }

    pub fn save(&self) -> Result<(), String> {
        let mut text = format!("{SCALE}{}\n{GRID}{}\n", self.scale, self.grid);
        if self.graph_first {
            text += &format!("{LAYOUT}\n");
        }
        if self.preview_selected {
            text += &format!("{PREVIEW}\n");
        }
        if self.tint > 0 {
            text += &format!("{TINT}{}\n", TINTS[self.tint].0);
        }
        if let Some(p) = &self.starnet {
            text += &format!("{STARNET}{}\n", p.display());
        }
        for p in &self.recent {
            text += &format!("{RECENT}{}\n", p.display());
        }
        for line in self.keys.lines() {
            text += &format!("{line}\n");
        }
        let folder = self.file.parent().unwrap_or(Path::new("."));
        (std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&self.file, text)))
            .map_err(|e| format!("{}: {e}", self.file.display()))
    }
}

/// Takes over the settings from when the app had another name. The old folder stays: projects link to the
/// StarNet results that lie in one like it.
fn adopt(folder: &Path, name: &str) {
    let new = folder.join(name).join("settings.txt");
    let old = folder.join("node-editor").join("settings.txt");
    if !new.exists() && old.exists() {
        let _ = std::fs::create_dir_all(folder.join(name)).and_then(|_| std::fs::copy(old, new));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_and_the_size_are_remembered() {
        let dir = std::env::temp_dir().join(format!("node-editor-settings-{}", std::process::id()));
        let mut s = Settings::from(&dir, &dir);
        assert!(s.starnet.is_none());
        assert!(s.set_starnet(dir.join("missing.exe")).is_err() && s.starnet.is_none());
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("star net.exe");
        std::fs::write(&program, "").unwrap();
        s.set_starnet(program.clone()).unwrap();
        assert_eq!(s.set_scale(9.0), Ok(2.0));
        for i in (0..12).chain([5]) {
            s.remember(&dir.join(format!("my project {i}"))).unwrap();
        }
        let again = Settings::from(&dir, &dir);
        assert_eq!((again.starnet, again.scale), (Some(program), 2.0));
        let names: Vec<_> = [5, 11, 10, 9, 8, 7, 6, 4, 3, 2].map(|i| dir.join(format!("my project {i}"))).into();
        assert_eq!(again.recent, names);
        // The same program under another name.
        std::fs::create_dir_all(dir.join("node-editor")).unwrap();
        std::fs::copy(dir.join("settings.txt"), dir.join("node-editor/settings.txt")).unwrap();
        adopt(&dir, "new");
        assert_eq!(Settings::from(&dir.join("new"), &dir).scale, 2.0);
        std::fs::write(dir.join("new/settings.txt"), "").unwrap();
        adopt(&dir, "new");
        assert_eq!(Settings::from(&dir.join("new"), &dir).scale, USUAL_SCALE, "only once");
        // The grid went from 0 to 1 before, and from 0 to 100 now.
        std::fs::write(dir.join("new/settings.txt"), "grid_opacity 0.3\n").unwrap();
        let mut s = Settings::from(&dir.join("new"), &dir);
        assert!((s.grid - 30.0).abs() < 1e-4);
        s.grid = 40.0;
        s.save().unwrap();
        assert_eq!(Settings::from(&dir.join("new"), &dir).grid, 40.0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
