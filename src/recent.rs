use atomicwrites::{AllowOverwrite, AtomicFile};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const LIMIT: usize = 15;

pub struct RecentFiles {
    pub paths: Vec<PathBuf>,
    storage: Option<PathBuf>,
}

impl RecentFiles {
    pub fn for_user() -> Self {
        let storage = if cfg!(test) {
            None
        } else {
            crate::settings::app_data_dir().map(|root| root.join("recent.json"))
        };
        Self::load(storage)
    }

    fn load(storage: Option<PathBuf>) -> Self {
        let mut paths: Vec<PathBuf> = storage
            .as_ref()
            .and_then(|file| fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        paths.truncate(LIMIT);
        Self { paths, storage }
    }

    pub fn record(&mut self, path: &Path) -> io::Result<()> {
        self.paths.retain(|previous| previous != path);
        self.paths.insert(0, path.to_path_buf());
        self.paths.truncate(LIMIT);

        if let Some(file) = &self.storage {
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            let bytes = serde_json::to_vec(&self.paths)?;
            AtomicFile::new(file, AllowOverwrite).write(|output| output.write_all(&bytes))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_bounded_most_recent_list_across_restarts() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let storage = Some(dir.path().join("settings/recent.json"));
        let mut recent = RecentFiles::load(storage.clone());
        for index in 0..(LIMIT + 3) {
            recent.record(&dir.path().join(format!("文档 {index}.md")))?;
        }
        let reopened = dir.path().join("文档 4.md");
        recent.record(&reopened)?;

        let reloaded = RecentFiles::load(storage);
        assert_eq!(reloaded.paths, recent.paths);
        assert_eq!(reloaded.paths.len(), LIMIT);
        assert_eq!(reloaded.paths.first(), Some(&reopened));
        assert_eq!(reloaded.paths.iter().filter(|p| **p == reopened).count(), 1);
        Ok(())
    }
}
