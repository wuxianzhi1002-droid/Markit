use gpui::App;
use std::path::Path;

pub const MARKDOWN_EXTENSIONS: &[&str] = &[".md", ".markdown", ".mdown", ".mkd", ".mmd"];

#[derive(Clone, Debug)]
pub struct AssocResult {
    pub message: String,
    pub is_error: bool,
}

pub fn platform_assoc_button_label() -> &'static str {
    if cfg!(windows) {
        "注册并打开系统设置"
    } else if cfg!(target_os = "macos") {
        "查看设置说明"
    } else {
        "设为默认应用"
    }
}

/// Pure registry mapping for Windows HKCU file associations (no admin required).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn build_windows_reg_entries(exe_path: &Path) -> Vec<(String, String, String)> {
    let exe = exe_path.to_string_lossy();
    let open_cmd = format!("\"{exe}\" \"%1\"");
    let icon = format!("{exe},0");
    let prog_id = "Markit.Markdown";
    let app_key = r"HKCU\Software\Classes\Applications\Markit.exe";
    let prog_key = r"HKCU\Software\Classes\Markit.Markdown";
    let cap_key = r"HKCU\Software\Markit\Capabilities";

    let mut entries = vec![
        (app_key.to_owned(), "FriendlyAppName".to_owned(), "Markit".to_owned()),
        (format!(r"{app_key}\DefaultIcon"), String::new(), icon.clone()),
        (format!(r"{app_key}\shell\open\command"), String::new(), open_cmd.clone()),
        (prog_key.to_owned(), String::new(), "Markdown Document".to_owned()),
        (format!(r"{prog_key}\DefaultIcon"), String::new(), icon),
        (format!(r"{prog_key}\shell\open\command"), String::new(), open_cmd),
        (cap_key.to_owned(), "ApplicationName".to_owned(), "Markit".to_owned()),
        (
            cap_key.to_owned(),
            "ApplicationDescription".to_owned(),
            "Markit — fast pure-Rust Markdown reader and editor".to_owned(),
        ),
        (
            r"HKCU\Software\RegisteredApplications".to_owned(),
            "Markit".to_owned(),
            r"Software\Markit\Capabilities".to_owned(),
        ),
    ];

    for ext in MARKDOWN_EXTENSIONS {
        entries.push((format!(r"{app_key}\SupportedTypes"), (*ext).to_owned(), String::new()));
        entries.push((
            format!(r"HKCU\Software\Classes\{ext}\OpenWithProgids"),
            prog_id.to_owned(),
            String::new(),
        ));
        entries.push((
            format!(r"{cap_key}\FileAssociations"),
            (*ext).to_owned(),
            prog_id.to_owned(),
        ));
    }
    entries
}

#[cfg(all(not(windows), not(target_os = "macos")))]
const LINUX_MIME_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="text/markdown">
    <comment>Markdown Document</comment>
    <glob pattern="*.md"/>
    <glob pattern="*.markdown"/>
    <glob pattern="*.mdown"/>
    <glob pattern="*.mkd"/>
    <glob pattern="*.mmd"/>
  </mime-type>
</mime-info>
"#;

#[cfg(windows)]
pub fn register_file_associations(cx: &mut App) -> AssocResult {
    use std::{os::windows::process::CommandExt, process::Command};

    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(err) => {
            return AssocResult {
                message: format!("无法获取当前程序路径：{err}"),
                is_error: true,
            };
        }
    };
    let entries = build_windows_reg_entries(&exe_path);
    for (key, name, value) in entries {
        let mut cmd = Command::new("reg.exe");
        cmd.arg("add").arg(&key);
        if name.is_empty() {
            cmd.arg("/ve");
        } else {
            cmd.arg("/v").arg(&name);
        }
        cmd.arg("/t").arg("REG_SZ").arg("/d").arg(&value).arg("/f");
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        match cmd.output() {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                return AssocResult {
                    message: format!("写入注册表失败（{key}）：{}", err.trim()),
                    is_error: true,
                };
            }
            Err(err) => {
                return AssocResult {
                    message: format!("无法调用 reg.exe：{err}"),
                    is_error: true,
                };
            }
        }
    }
    cx.open_url("ms-settings:defaultapps");
    AssocResult {
        message: "已写入当前用户 .md 关联并打开系统默认应用设置".to_owned(),
        is_error: false,
    }
}

#[cfg(target_os = "macos")]
pub fn register_file_associations(_cx: &mut App) -> AssocResult {
    AssocResult {
        message: "应用包已内置 Markdown UTI 声明；请在访达中右键 .md 文件 → 显示简介 → 打开方式选 Markit → 全部更改".to_owned(),
        is_error: false,
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn register_file_associations(_cx: &mut App) -> AssocResult {
    use std::{fs, path::PathBuf, process::Command};

    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let Some(data_dir) = data_home else {
        return AssocResult {
            message: "无法确定 XDG 数据目录，无法写入文件关联。".to_owned(),
            is_error: true,
        };
    };

    let mime_dir = data_dir.join("mime");
    let pkg_dir = mime_dir.join("packages");
    let apps_dir = data_dir.join("applications");
    let system_desktop = PathBuf::from("/usr/share/applications/markit.desktop");
    let user_desktop = apps_dir.join("markit.desktop");

    if let Err(err) = fs::create_dir_all(&pkg_dir) {
        return AssocResult {
            message: format!("无法创建 MIME 目录：{err}"),
            is_error: true,
        };
    }
    if let Err(err) = fs::write(pkg_dir.join("markit.xml"), LINUX_MIME_XML) {
        return AssocResult {
            message: format!("无法写入 markit.xml：{err}"),
            is_error: true,
        };
    }

    if !system_desktop.is_file() && !user_desktop.is_file() {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(err) => {
                return AssocResult {
                    message: format!("无法获取当前程序路径：{err}"),
                    is_error: true,
                };
            }
        };
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=Markit\nExec=\"{}\" %U\nIcon=markit\nTerminal=false\nCategories=Office;Utility;TextEditor;\nMimeType=text/markdown;text/x-markdown;\nStartupWMClass=markit\n",
            exe.display()
        );
        if fs::create_dir_all(&apps_dir).is_ok() {
            let _ = fs::write(&user_desktop, desktop);
        }
    }

    let _ = Command::new("update-mime-database").arg(&mime_dir).status();
    let _ = Command::new("update-desktop-database").arg(&apps_dir).status();

    match Command::new("xdg-mime")
        .args(["default", "markit.desktop", "text/markdown", "text/x-markdown"])
        .output()
    {
        Ok(out) if out.status.success() => AssocResult {
            message: "已将 Markit 设为 text/markdown 默认应用".to_owned(),
            is_error: false,
        },
        Ok(out) => AssocResult {
            message: format!(
                "xdg-mime 设置失败：{}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            is_error: true,
        },
        Err(err) => AssocResult {
            message: format!("未找到 xdg-mime 工具：{err}"),
            is_error: true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_reg_entries_cover_all_extensions_and_capabilities() {
        let exe = Path::new(r"C:\Program Files\中文路径\Markit.exe");
        let entries = build_windows_reg_entries(exe);

        let has = |key: &str, name: &str, val: &str| {
            entries.iter().any(|(k, n, v)| k == key && n == name && v == val)
        };
        assert!(has(
            r"HKCU\Software\RegisteredApplications",
            "Markit",
            r"Software\Markit\Capabilities"
        ));
        assert!(has(
            r"HKCU\Software\Classes\Markit.Markdown\shell\open\command",
            "",
            r#""C:\Program Files\中文路径\Markit.exe" "%1""#
        ));
        for ext in MARKDOWN_EXTENSIONS {
            assert!(has(
                r"HKCU\Software\Markit\Capabilities\FileAssociations",
                ext,
                "Markit.Markdown"
            ));
            assert!(has(
                &format!(r"HKCU\Software\Classes\{ext}\OpenWithProgids"),
                "Markit.Markdown",
                ""
            ));
            assert!(has(
                r"HKCU\Software\Classes\Applications\Markit.exe\SupportedTypes",
                ext,
                ""
            ));
        }
    }
}
