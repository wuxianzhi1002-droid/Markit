use crate::theme::ThemeConfig;
use atomicwrites::{AllowOverwrite, AtomicFile};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

pub const DEFAULT_CONTENT_WIDTH: f32 = 760.0;
pub const MIN_CONTENT_WIDTH: f32 = 420.0;
pub const MAX_CONTENT_WIDTH: f32 = 1600.0;
pub const DEFAULT_SPLIT_RATIO: f32 = 0.5;
pub const MIN_SPLIT_RATIO: f32 = 0.25;
pub const MAX_SPLIT_RATIO: f32 = 0.75;

pub const SAMPLE_PDF_CSS: &str = r#"/* Markit PDF 导出附加样式（仅在「导出为 PDF」时原样注入，阅读界面使用主题设置） */
@page {
  size: A4;
  margin: 18mm 16mm;
}

body {
  font-size: 15px;
  line-height: 1.65;
}

h1 {
  color: #2f52a1;
}

table th, table td {
  border-color: #dadce0;
}
"#;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub content_width: f32,
    pub full_width: bool,
    pub split_ratio: f32,
    pub split_editor_left: bool,
    pub recent_enabled: bool,
    pub theme: ThemeConfig,
    pub pdf_custom_css_enabled: bool,
    #[serde(skip)]
    pub pdf_custom_css: String,
    #[serde(skip)]
    dir: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            content_width: DEFAULT_CONTENT_WIDTH,
            full_width: false,
            split_ratio: DEFAULT_SPLIT_RATIO,
            split_editor_left: false,
            recent_enabled: true,
            theme: ThemeConfig::default(),
            pdf_custom_css_enabled: false,
            pdf_custom_css: String::new(),
            dir: None,
        }
    }
}

pub fn app_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let dir = root.join("Markit");
        let legacy = root.join("MarkdownReaderRust");
        if !dir.exists() && legacy.is_dir() && fs::create_dir_all(&dir).is_ok() {
            for name in ["settings.json", "custom.css", "recent.json"] {
                let src = legacy.join(name);
                let dst = dir.join(name);
                if src.is_file() && !dst.exists() {
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
        Some(dir)
    }
    #[cfg(target_os = "macos")]
    {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let base = home.join("Library/Application Support");
        let dir = base.join("Markit");
        let legacy = base.join("MarkIt");
        if !dir.exists() && legacy.is_dir() && fs::create_dir_all(&dir).is_ok() {
            for name in ["settings.json", "custom.css", "recent.json"] {
                let src = legacy.join(name);
                let dst = dir.join(name);
                if src.is_file() && !dst.exists() {
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
        Some(dir)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            Some(PathBuf::from(xdg).join("Markit"))
        } else {
            Some(PathBuf::from(std::env::var_os("HOME")?).join(".config/Markit"))
        }
    }
}

impl Settings {
    pub fn for_user() -> Self {
        let dir = if cfg!(test) { None } else { app_data_dir() };
        Self::load(dir)
    }

    pub fn load(dir: Option<PathBuf>) -> Self {
        let mut settings = Self {
            dir,
            ..Default::default()
        };
        let Some(root) = settings.dir.clone() else {
            return settings;
        };
        if let Ok(bytes) = fs::read(root.join("settings.json"))
            && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
        {
            if let Ok(mut parsed) = serde_json::from_value::<Settings>(value.clone()) {
                if value.get("pdf_custom_css_enabled").is_none()
                    && let Some(legacy) = value.get("custom_css_enabled").and_then(Value::as_bool)
                {
                    parsed.pdf_custom_css_enabled = legacy;
                }
                if parsed.theme.cjk_font.trim().is_empty()
                    && parsed.theme.latin_font.trim().is_empty()
                    && !parsed.theme.body_font.trim().is_empty()
                {
                    parsed.theme.cjk_font = parsed.theme.body_font.trim().to_owned();
                    parsed.theme.body_font.clear();
                }
                parsed.dir = Some(root.clone());
                settings = parsed;
            }
        }
        settings.clamp();
        if let Ok(css) = fs::read_to_string(root.join("custom.css")) {
            settings.pdf_custom_css = css;
        }
        settings
    }

    pub fn clamp(&mut self) {
        if !self.content_width.is_finite() {
            self.content_width = DEFAULT_CONTENT_WIDTH;
        }
        self.content_width = self
            .content_width
            .clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
        if !self.split_ratio.is_finite() {
            self.split_ratio = DEFAULT_SPLIT_RATIO;
        }
        self.split_ratio = self.split_ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
        self.theme.clamp();
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(root) = &self.dir else {
            return Ok(());
        };
        fs::create_dir_all(root)?;
        let mut copy = self.clone();
        copy.clamp();
        let bytes = serde_json::to_vec_pretty(&copy)?;
        AtomicFile::new(root.join("settings.json"), AllowOverwrite)
            .write(|output| output.write_all(&bytes))
            .map_err(|error| io::Error::other(error.to_string()))
    }

    pub fn css_file_path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|root| root.join("custom.css"))
    }

    pub fn ensure_css_file(&self) -> io::Result<PathBuf> {
        let file = self
            .css_file_path()
            .ok_or_else(|| io::Error::other("无法确定本地 CSS 文件路径。"))?;
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        if !file.exists() {
            let content = if self.pdf_custom_css.trim().is_empty() {
                SAMPLE_PDF_CSS
            } else {
                &self.pdf_custom_css
            };
            AtomicFile::new(&file, AllowOverwrite)
                .write(|output| output.write_all(content.as_bytes()))
                .map_err(|error| io::Error::other(error.to_string()))?;
        }
        Ok(file)
    }

    pub fn reload_css(&mut self) -> io::Result<()> {
        let Some(file) = self.css_file_path() else {
            return Ok(());
        };
        if file.is_file() {
            self.pdf_custom_css = fs::read_to_string(file)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn save_css(&self) -> io::Result<()> {
        let Some(file) = self.css_file_path() else {
            return Ok(());
        };
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        AtomicFile::new(&file, AllowOverwrite)
            .write(|output| output.write_all(self.pdf_custom_css.as_bytes()))
            .map_err(|error| io::Error::other(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreset;

    #[test]
    fn settings_theme_and_pdf_css_roundtrip() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = Some(dir.path().join("cfg"));
        let mut settings = Settings::load(root.clone());
        settings.content_width = 920.0;
        settings.full_width = true;
        settings.split_ratio = 0.38;
        settings.split_editor_left = true;
        settings.recent_enabled = false;
        settings.theme.preset = ThemePreset::Dark;
        settings.theme.body_size = 18.0;
        settings.theme.cjk_font = "Microsoft YaHei UI".to_owned();
        settings.theme.latin_font = "Segoe UI".to_owned();
        settings.theme.mono_font = "Consolas".to_owned();
        settings.pdf_custom_css_enabled = true;
        settings.pdf_custom_css = "body { color: #333333; }\n".to_owned();
        settings.save()?;
        settings.save_css()?;

        let reloaded = Settings::load(root.clone());
        assert_eq!(reloaded.content_width, 920.0);
        assert!(reloaded.full_width);
        assert!((reloaded.split_ratio - 0.38).abs() < 0.001);
        assert!(reloaded.split_editor_left);
        assert!(!reloaded.recent_enabled);
        assert_eq!(reloaded.theme.preset, ThemePreset::Dark);
        assert_eq!(reloaded.theme.body_size, 18.0);
        assert_eq!(reloaded.theme.code_size, 18.0);
        assert_eq!(reloaded.theme.cjk_font, "Microsoft YaHei UI");
        assert_eq!(reloaded.theme.latin_font, "Segoe UI");
        assert_eq!(reloaded.theme.mono_font, "Consolas");
        assert!(reloaded.pdf_custom_css_enabled);
        assert_eq!(reloaded.pdf_custom_css, "body { color: #333333; }\n");

        let css_path = reloaded.ensure_css_file()?;
        fs::write(&css_path, "h1 { color: #0550ae; }\n")?;
        let mut after_edit = Settings::load(root);
        after_edit.reload_css()?;
        assert_eq!(after_edit.pdf_custom_css, "h1 { color: #0550ae; }\n");
        Ok(())
    }

    #[test]
    fn migrates_legacy_custom_css_flag_and_clamps_ranges() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("settings.json"),
            r#"{"content_width": 99999, "split_ratio": 0.01, "custom_css_enabled": true, "arke_enabled": true}"#,
        )?;
        let loaded = Settings::load(Some(dir.path().to_path_buf()));
        assert_eq!(loaded.content_width, MAX_CONTENT_WIDTH);
        assert_eq!(loaded.split_ratio, MIN_SPLIT_RATIO);
        assert!(!loaded.split_editor_left);
        assert!(loaded.recent_enabled);
        assert!(loaded.pdf_custom_css_enabled);
        Ok(())
    }
}
