//! What the app remembers on this computer, and where it keeps StarNet results.
use std::path::{Path, PathBuf};

pub struct Settings {
    file: PathBuf,
    pub results: PathBuf,
    /// The user's StarNet program.
    pub starnet: Option<PathBuf>,
}

const STARNET: &str = "starnet_program ";

impl Settings {
    /// NODE_EDITOR_DATA puts everything into one folder, so that scripted runs leave the user's own alone.
    pub fn load() -> Self {
        let own = |var: &str| std::env::var_os(var).map_or(std::env::temp_dir(), PathBuf::from).join("node-editor");
        match std::env::var_os("NODE_EDITOR_DATA") {
            Some(dir) => Self::from(Path::new(&dir), Path::new(&dir)),
            None => Self::from(&own("APPDATA"), &own("LOCALAPPDATA")),
        }
    }

    fn from(settings: &Path, data: &Path) -> Self {
        let file = settings.join("settings.txt");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let starnet = text.lines().find_map(|l| l.strip_prefix(STARNET)).map(|p| p.trim().into());
        Self { file, results: data.join("results"), starnet }
    }

    pub fn set_starnet(&mut self, program: PathBuf) -> Result<(), String> {
        if !program.is_file() {
            return Err(format!("{} is not a file", program.display()));
        }
        let text = format!("{STARNET}{}\n", program.display());
        self.starnet = Some(program);
        let folder = self.file.parent().unwrap_or(Path::new("."));
        (std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&self.file, text)))
            .map_err(|e| format!("{}: {e}", self.file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_remembered() {
        let dir = std::env::temp_dir().join(format!("node-editor-settings-{}", std::process::id()));
        let mut s = Settings::from(&dir, &dir);
        assert!(s.starnet.is_none());
        assert!(s.set_starnet(dir.join("missing.exe")).is_err() && s.starnet.is_none());
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("star net.exe");
        std::fs::write(&program, "").unwrap();
        s.set_starnet(program.clone()).unwrap();
        assert_eq!(Settings::from(&dir, &dir).starnet, Some(program));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
