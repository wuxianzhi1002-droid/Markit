use atomicwrites::{AllowOverwrite, AtomicFile};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};
use std::{
    fs,
    io::{self, Write},
    ops::Range,
    path::{Path, PathBuf},
};

pub enum Node {
    Group(Tag<'static>, Vec<Node>),
    Leaf(Event<'static>),
}

impl Node {
    pub fn append_text(&self, output: &mut String) {
        match self {
            Self::Group(_, nodes) => {
                for node in nodes {
                    node.append_text(output);
                }
            }
            Self::Leaf(
                Event::Text(text)
                | Event::Code(text)
                | Event::InlineMath(text)
                | Event::DisplayMath(text),
            ) => output.push_str(text),
            Self::Leaf(Event::SoftBreak | Event::HardBreak) => output.push(' '),
            _ => {}
        }
    }
}

pub struct Section {
    pub node: Node,
    pub text: String,
    pub source: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadingEntry {
    pub section_ix: usize,
    pub depth: usize,
    pub text: String,
    pub source_start: usize,
}

pub fn heading_depth(level: HeadingLevel) -> usize {
    level as usize - 1
}

pub fn outline(sections: &[Section]) -> Vec<HeadingEntry> {
    let mut entries = Vec::new();
    for (section_ix, section) in sections.iter().enumerate() {
        if let Node::Group(Tag::Heading { level, .. }, _) = &section.node {
            let text = section.text.trim();
            if !text.is_empty() {
                entries.push(HeadingEntry {
                    section_ix,
                    depth: heading_depth(*level),
                    text: text.to_owned(),
                    source_start: section.source.start,
                });
            }
        }
    }
    entries
}

pub fn section_for_byte(sections: &[Section], byte: usize) -> usize {
    if sections.is_empty() {
        return 0;
    }
    let idx = sections.partition_point(|section| section.source.end <= byte);
    idx.min(sections.len() - 1)
}

pub fn parse(text: &str) -> Vec<Section> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM;
    let mut sections = Vec::new();
    let mut stack = Vec::<(Tag<'static>, Vec<Node>, Range<usize>)>::new();
    for (event, source) in Parser::new_ext(text, options).into_offset_iter() {
        let (node, source) = match event.into_static() {
            Event::Start(tag) => {
                stack.push((tag, Vec::new(), source));
                continue;
            }
            Event::End(_) => {
                let (tag, children, source) = stack.pop().expect("balanced Markdown events");
                (Node::Group(tag, children), source)
            }
            leaf => (Node::Leaf(leaf), source),
        };
        if let Some((_, children, _)) = stack.last_mut() {
            children.push(node);
        } else {
            let mut text = String::new();
            node.append_text(&mut text);
            sections.push(Section { node, text, source });
        }
    }
    sections
}

pub struct Document {
    pub path: PathBuf,
    pub text: String,
    saved_text: String,
    saved_bytes: Vec<u8>,
    has_bom: bool,
    uses_crlf: bool,
}

impl Document {
    pub fn empty() -> Self {
        Self {
            path: PathBuf::new(),
            text: String::new(),
            saved_text: String::new(),
            saved_bytes: Vec::new(),
            has_bom: false,
            uses_crlf: false,
        }
    }

    pub fn is_open(&self) -> bool {
        !self.path.as_os_str().is_empty()
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let path = fs::canonicalize(path)?;
        let saved_bytes = fs::read(&path)?;
        let contents = std::str::from_utf8(&saved_bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "文件需要使用 UTF-8 编码。"))?;
        let has_bom = contents.starts_with('\u{feff}');
        let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
        let uses_crlf = contents.contains("\r\n")
            && contents
                .match_indices('\n')
                .all(|(index, _)| index > 0 && contents.as_bytes()[index - 1] == b'\r');
        let text = if uses_crlf {
            contents.replace("\r\n", "\n")
        } else {
            contents.to_owned()
        };
        Ok(Self {
            path: normalize_windows_path(path),
            saved_text: text.clone(),
            saved_bytes,
            text,
            has_bom,
            uses_crlf,
        })
    }

    pub fn name(&self) -> String {
        if !self.is_open() {
            return "未命名.md".to_owned();
        }
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    pub fn short_path(&self, max_parents: usize) -> String {
        if !self.is_open() {
            return "Markit".to_owned();
        }
        short_path(&self.path, max_parents)
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    pub fn save(&mut self) -> io::Result<()> {
        if !self.is_open() || !self.dirty() {
            return Ok(());
        }
        if fs::read(&self.path)? != self.saved_bytes {
            return Err(io::Error::other(
                "文件已在其他程序中更改。请使用「另存为」保留本次编辑。",
            ));
        }
        self.write(&self.path.clone())
    }

    pub fn save_as(&mut self, path: &Path) -> io::Result<()> {
        if self.is_open()
            && fs::canonicalize(path).is_ok_and(|actual| normalize_windows_path(actual) == self.path)
        {
            return self.save();
        }
        self.write(path)?;
        self.path = normalize_windows_path(fs::canonicalize(path)?);
        Ok(())
    }

    fn write(&mut self, path: &Path) -> io::Result<()> {
        let content = if self.uses_crlf {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        let mut bytes = Vec::new();
        if self.has_bom {
            bytes.extend_from_slice(b"\xef\xbb\xbf");
        }
        bytes.extend_from_slice(content.as_bytes());
        AtomicFile::new(path, AllowOverwrite)
            .write(|file| file.write_all(&bytes))
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.saved_text.clone_from(&self.text);
        self.saved_bytes = bytes;
        Ok(())
    }
}

pub fn short_path(path: &Path, max_parents: usize) -> String {
    use std::path::Component;
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    if max_parents == 0 {
        return filename;
    }
    let Some(parent) = path.parent() else {
        return filename;
    };
    let parents: Vec<String> = parent
        .components()
        .filter_map(|component| match component {
            Component::Prefix(prefix) => Some(prefix.as_os_str().to_string_lossy().into_owned()),
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parents.is_empty() {
        return filename;
    }
    let mut parts = Vec::new();
    if parents.len() > max_parents {
        parts.push("…".to_owned());
        parts.extend_from_slice(&parents[parents.len() - max_parents..]);
    } else {
        parts.extend(parents);
    }
    parts.push(filename);
    parts.join(std::path::MAIN_SEPARATOR_STR)
}

fn normalize_windows_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut components = path.components();
        if let Some(Component::Prefix(prefix)) = components.next() {
            match prefix.kind() {
                Prefix::VerbatimDisk(drive) => {
                    return PathBuf::from(format!("{}:", char::from(drive))).join(components);
                }
                Prefix::VerbatimUNC(server, share) => {
                    return PathBuf::from(r"\\")
                        .join(server)
                        .join(share)
                        .join(components);
                }
                _ => {}
            }
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_utf8_bom_and_windows_line_endings_without_reformatting() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("中文 笔记.md");
        fs::write(&file, "\u{feff}# 标题\r\n\r\n| 格式 |\r\n")?;
        let mut document = Document::open(&file)?;
        assert!(!document.dirty());
        document.text.push_str("正文\n");
        document.save()?;
        assert_eq!(
            fs::read_to_string(file)?,
            "\u{feff}# 标题\r\n\r\n| 格式 |\r\n正文\r\n"
        );
        Ok(())
    }

    #[test]
    fn refuses_to_overwrite_an_external_change() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("note.md");
        fs::write(&file, "before")?;
        let mut document = Document::open(&file)?;
        document.text.push_str(" local edit");
        fs::write(&file, "external edit")?;
        assert!(document.save().is_err());
        assert!(document.dirty());
        assert_eq!(fs::read_to_string(file)?, "external edit");
        Ok(())
    }

    #[test]
    fn extracts_outline_and_maps_bytes_to_sections() {
        let md = "# 一级\n\n第一段\n\n## 二级\n\n第二段\n";
        let sections = parse(md);
        let entries = outline(&sections);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].depth, 0);
        assert_eq!(entries[0].text, "一级");
        assert_eq!(entries[1].depth, 1);
        assert_eq!(entries[1].text, "二级");
        assert_eq!(section_for_byte(&sections, 0), 0);
        let second_para = md.find("第二段").unwrap();
        assert_eq!(section_for_byte(&sections, second_para), 3);
        assert_eq!(section_for_byte(&sections, md.len() + 10), 3);
    }

    #[test]
    fn shortens_paths_to_at_most_three_parent_levels() {
        let sep = std::path::MAIN_SEPARATOR_STR;
        assert_eq!(short_path(Path::new("report.md"), 3), "report.md");
        assert_eq!(
            short_path(Path::new("a/report.md"), 3),
            format!("a{sep}report.md")
        );
        assert_eq!(
            short_path(Path::new("a/b/c/report.md"), 3),
            format!("a{sep}b{sep}c{sep}report.md")
        );
        assert_eq!(
            short_path(Path::new("root/a/b/中文目录/report.md"), 3),
            format!("…{sep}a{sep}b{sep}中文目录{sep}report.md")
        );
        #[cfg(windows)]
        {
            assert_eq!(short_path(Path::new(r"C:\report.md"), 3), r"C:\report.md");
            assert_eq!(
                short_path(Path::new(r"C:\one\two\report.md"), 3),
                r"C:\one\two\report.md"
            );
            assert_eq!(
                short_path(Path::new(r"C:\one\two\three\four\report.md"), 3),
                r"…\two\three\four\report.md"
            );
            assert_eq!(
                short_path(Path::new(r"\\server\share\a\report.md"), 3),
                r"\\server\share\a\report.md"
            );
            assert_eq!(
                short_path(Path::new(r"\\server\share\a\b\c\report.md"), 3),
                r"…\a\b\c\report.md"
            );
        }
    }
}
