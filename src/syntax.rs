use crate::theme::SyntaxPalette;
use gpui::{
    Font, FontStyle, FontWeight, Hsla, StrikethroughStyle, TextRun, UnderlineStyle, px,
};
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineState {
    #[default]
    Normal,
    Fence {
        ch: char,
        len: usize,
    },
    MathBlock,
}

#[derive(Clone, Debug)]
pub struct HighlightedLine {
    pub runs: Vec<TextRun>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub end_state: LineState,
}

struct LineBuilder<'a> {
    runs: Vec<TextRun>,
    font: &'a Font,
}

impl<'a> LineBuilder<'a> {
    fn new(font: &'a Font) -> Self {
        Self {
            runs: Vec::new(),
            font,
        }
    }

    fn push_run(
        &mut self,
        len: usize,
        color: Hsla,
        background_color: Option<Hsla>,
        bold: bool,
        italic: bool,
        underline: bool,
        strikethrough: bool,
    ) {
        if len == 0 {
            return;
        }
        let mut font = self.font.clone();
        font.weight = if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        font.style = if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        let underline = underline.then_some(UnderlineStyle {
            thickness: px(1.0),
            color: Some(color),
            wavy: false,
        });
        let strikethrough = strikethrough.then_some(StrikethroughStyle {
            thickness: px(1.0),
            color: Some(color),
        });
        if let Some(last) = self.runs.last_mut()
            && last.color == color
            && last.background_color == background_color
            && last.font == font
            && last.underline == underline
            && last.strikethrough == strikethrough
        {
            last.len += len;
            return;
        }
        self.runs.push(TextRun {
            len,
            font,
            color,
            background_color,
            underline,
            strikethrough,
        });
    }

    fn push_plain(&mut self, len: usize, color: Hsla) {
        self.push_run(len, color, None, false, false, false, false);
    }
}

pub fn highlight_line(
    line: &str,
    start_state: LineState,
    palette: &SyntaxPalette,
    font: &Font,
) -> HighlightedLine {
    let mut b = LineBuilder::new(font);
    let indent = leading_spaces(line, 3);
    let trimmed = &line[indent..];

    match start_state {
        LineState::Fence { ch, len } => {
            if is_closing_fence(trimmed, ch, len) {
                b.push_plain(line.len(), palette.marker);
                return HighlightedLine {
                    runs: b.runs,
                    end_state: LineState::Normal,
                };
            }
            b.push_run(
                line.len(),
                palette.code_text,
                Some(palette.code_bg),
                false,
                false,
                false,
                false,
            );
            return HighlightedLine {
                runs: b.runs,
                end_state: start_state,
            };
        }
        LineState::MathBlock => {
            let stripped = trimmed.trim_end_matches([' ', '\t']);
            if stripped == "$$" {
                b.push_plain(indent, palette.text);
                b.push_plain(2, palette.red);
                b.push_plain(line.len() - indent - 2, palette.text);
                return HighlightedLine {
                    runs: b.runs,
                    end_state: LineState::Normal,
                };
            }
            if let Some(body) = stripped.strip_suffix("$$")
                && !body.ends_with('\\')
            {
                let close_start = line.len() - (trimmed.len() - body.len());
                b.push_run(
                    close_start,
                    palette.math_text,
                    Some(palette.math_bg),
                    false,
                    false,
                    false,
                    false,
                );
                b.push_plain(2, palette.red);
                b.push_plain(line.len() - close_start - 2, palette.text);
                return HighlightedLine {
                    runs: b.runs,
                    end_state: LineState::Normal,
                };
            }
            b.push_run(
                line.len(),
                palette.math_text,
                Some(palette.math_bg),
                false,
                false,
                false,
                false,
            );
            return HighlightedLine {
                runs: b.runs,
                end_state: LineState::MathBlock,
            };
        }
        LineState::Normal => {}
    }

    if let Some((ch, len, marker_end)) = opening_fence(trimmed) {
        b.push_plain(indent, palette.text);
        b.push_plain(marker_end, palette.marker);
        let info = &trimmed[marker_end..];
        let ws = info.len() - info.trim_start().len();
        b.push_plain(ws, palette.text);
        let rest = &info[ws..];
        let rest_trimmed = rest.trim_end();
        if !rest_trimmed.is_empty() {
            b.push_plain(rest_trimmed.len(), palette.red);
            b.push_plain(rest.len() - rest_trimmed.len(), palette.text);
        } else {
            b.push_plain(rest.len(), palette.text);
        }
        return HighlightedLine {
            runs: b.runs,
            end_state: LineState::Fence { ch, len },
        };
    }

    let stripped = trimmed.trim_end_matches([' ', '\t']);
    if stripped == "$$" {
        b.push_plain(indent, palette.text);
        b.push_plain(2, palette.red);
        b.push_plain(line.len() - indent - 2, palette.text);
        return HighlightedLine {
            runs: b.runs,
            end_state: LineState::MathBlock,
        };
    }
    if stripped.starts_with("$$") && stripped.ends_with("$$") && stripped.len() >= 4 {
        let inner = &stripped[2..stripped.len() - 2];
        if !inner.ends_with('\\') {
            b.push_plain(indent, palette.text);
            b.push_plain(2, palette.red);
            b.push_run(
                inner.len(),
                palette.math_text,
                Some(palette.math_bg),
                false,
                false,
                false,
                false,
            );
            b.push_plain(2, palette.red);
            b.push_plain(line.len() - indent - stripped.len(), palette.text);
            return HighlightedLine {
                runs: b.runs,
                end_state: LineState::Normal,
            };
        }
    }

    if is_thematic_break(trimmed) || is_table_separator(trimmed) {
        b.push_plain(line.len(), palette.marker);
        return HighlightedLine {
            runs: b.runs,
            end_state: LineState::Normal,
        };
    }

    if let Some(marker_end) = heading_marker_end(trimmed) {
        b.push_plain(indent, palette.text);
        b.push_run(marker_end, palette.heading_marker, None, true, false, false, false);
        b.push_run(
            trimmed.len() - marker_end,
            palette.heading,
            None,
            true,
            false,
            false,
            false,
        );
        return HighlightedLine {
            runs: b.runs,
            end_state: LineState::Normal,
        };
    }

    if let Some(quote_end) = blockquote_prefix_end(trimmed) {
        b.push_plain(indent, palette.text);
        b.push_plain(quote_end, palette.link);
        let rest = &trimmed[quote_end..];
        let table_pipes = looks_like_table_row(rest);
        highlight_inline(&mut b, rest, palette.quote, table_pipes, palette);
        return HighlightedLine {
            runs: b.runs,
            end_state: LineState::Normal,
        };
    }

    if let Some(list_end) = list_marker_end(trimmed) {
        b.push_plain(indent, palette.text);
        b.push_plain(list_end, palette.red);
        let mut rest = &trimmed[list_end..];
        if let Some(task_end) = task_marker_end(rest) {
            b.push_plain(task_end, palette.red);
            rest = &rest[task_end..];
        }
        highlight_inline(&mut b, rest, palette.text, false, palette);
        return HighlightedLine {
            runs: b.runs,
            end_state: LineState::Normal,
        };
    }

    let table_pipes = looks_like_table_row(line);
    highlight_inline(&mut b, line, palette.text, table_pipes, palette);
    HighlightedLine {
        runs: b.runs,
        end_state: LineState::Normal,
    }
}

#[derive(Clone)]
struct CachedEntry {
    line_hash: u64,
    start_state: LineState,
    is_dark: bool,
    font: Font,
    highlighted: HighlightedLine,
}

#[derive(Default)]
pub struct SyntaxCache {
    start_states: Vec<LineState>,
    entries: Vec<Option<CachedEntry>>,
    is_dark: bool,
    font: Font,
}

impl SyntaxCache {
    pub fn reset_theme(&mut self, is_dark: bool, font: Font) {
        if self.is_dark != is_dark || self.font != font {
            self.is_dark = is_dark;
            self.font = font;
            self.entries.clear();
        }
    }

    pub fn sync_lines(
        &mut self,
        text: &str,
        line_starts: &[usize],
        dirty_from_line: usize,
        force_all: bool,
    ) {
        let count = line_starts.len();
        self.start_states.resize(count, LineState::Normal);
        self.entries.resize(count, None);

        let start = if force_all {
            0
        } else {
            dirty_from_line.min(count.saturating_sub(1))
        };
        for ix in start..count {
            let line = slice_line(text, line_starts, ix);
            let st = self.start_states[ix];
            let next_st = next_line_state(line, st);
            if ix + 1 < count {
                let changed = self.start_states[ix + 1] != next_st;
                self.start_states[ix + 1] = next_st;
                if !force_all && !changed && ix > dirty_from_line {
                    break;
                }
            }
        }
    }

    pub fn invalidate_from(&mut self, line_ix: usize) {
        if line_ix < self.entries.len() {
            for slot in &mut self.entries[line_ix..] {
                *slot = None;
            }
        }
    }

    pub fn runs_for_line(
        &mut self,
        line_ix: usize,
        line: &str,
        palette: &SyntaxPalette,
        font: &Font,
    ) -> Vec<TextRun> {
        self.reset_theme(palette.is_dark, font.clone());
        let start_state = self
            .start_states
            .get(line_ix)
            .copied()
            .unwrap_or(LineState::Normal);
        let line_hash = hash_str(line);
        if let Some(Some(entry)) = self.entries.get(line_ix)
            && entry.line_hash == line_hash
            && entry.start_state == start_state
            && entry.is_dark == palette.is_dark
            && &entry.font == font
        {
            return entry.highlighted.runs.clone();
        }
        let highlighted = highlight_line(line, start_state, palette, font);
        let runs = highlighted.runs.clone();
        if line_ix >= self.entries.len() {
            self.entries.resize(line_ix + 1, None);
        }
        self.entries[line_ix] = Some(CachedEntry {
            line_hash,
            start_state,
            is_dark: palette.is_dark,
            font: font.clone(),
            highlighted,
        });
        runs
    }
}

pub fn slice_line<'a>(text: &'a str, line_starts: &[usize], line_ix: usize) -> &'a str {
    let start = line_starts[line_ix];
    let end = line_starts.get(line_ix + 1).copied().unwrap_or(text.len());
    text[start..end].trim_end_matches(['\r', '\n'])
}

fn hash_str(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

pub fn next_line_state(line: &str, start_state: LineState) -> LineState {
    let indent = leading_spaces(line, 3);
    let trimmed = &line[indent..];
    match start_state {
        LineState::Fence { ch, len } => {
            if is_closing_fence(trimmed, ch, len) {
                LineState::Normal
            } else {
                start_state
            }
        }
        LineState::MathBlock => {
            let stripped = trimmed.trim_end_matches([' ', '\t']);
            if stripped == "$$"
                || stripped
                    .strip_suffix("$$")
                    .is_some_and(|body| !body.ends_with('\\'))
            {
                LineState::Normal
            } else {
                LineState::MathBlock
            }
        }
        LineState::Normal => {
            if let Some((ch, len, _)) = opening_fence(trimmed) {
                LineState::Fence { ch, len }
            } else if trimmed.trim_end_matches([' ', '\t']) == "$$" {
                LineState::MathBlock
            } else {
                LineState::Normal
            }
        }
    }
}

fn leading_spaces(line: &str, max: usize) -> usize {
    line.bytes().take(max).take_while(|b| *b == b' ').count()
}

fn opening_fence(trimmed: &str) -> Option<(char, usize, usize)> {
    let first = trimmed.as_bytes().first().copied()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let len = trimmed.bytes().take_while(|b| *b == first).count();
    if len < 3 {
        return None;
    }
    if first == b'`' && trimmed[len..].contains('`') {
        return None;
    }
    Some((first as char, len, len))
}

fn is_closing_fence(trimmed: &str, fence_char: char, min_len: usize) -> bool {
    let target = fence_char as u8;
    let len = trimmed.bytes().take_while(|b| *b == target).count();
    len >= min_len && trimmed[len..].bytes().all(|b| b == b' ' || b == b'\t')
}

fn is_thematic_break(trimmed: &str) -> bool {
    let mut marker = None;
    let mut count = 0;
    for byte in trimmed.bytes() {
        match byte {
            b' ' | b'\t' => {}
            b'-' | b'*' | b'_' => {
                if let Some(existing) = marker {
                    if existing != byte {
                        return false;
                    }
                } else {
                    marker = Some(byte);
                }
                count += 1;
            }
            _ => return false,
        }
    }
    count >= 3
}

fn is_table_separator(trimmed: &str) -> bool {
    let s = trimmed.trim_end_matches([' ', '\t']);
    if !s.contains('-') || !s.contains('|') {
        return false;
    }
    s.bytes()
        .all(|b| matches!(b, b'|' | b'-' | b':' | b' ' | b'\t'))
}

fn heading_marker_end(trimmed: &str) -> Option<usize> {
    let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    match trimmed.as_bytes().get(hashes) {
        None | Some(b' ' | b'\t') => Some(hashes),
        _ => None,
    }
}

fn blockquote_prefix_end(trimmed: &str) -> Option<usize> {
    if !trimmed.starts_with('>') {
        return None;
    }
    let mut index = 0;
    let bytes = trimmed.as_bytes();
    while index < bytes.len() && bytes[index] == b'>' {
        index += 1;
        while index < bytes.len() && (bytes[index] == b' ' || bytes[index] == b'\t') {
            if bytes.get(index + 1) == Some(&b'>') {
                index += 1;
            } else {
                break;
            }
        }
    }
    Some(index)
}

fn list_marker_end(trimmed: &str) -> Option<usize> {
    let bytes = trimmed.as_bytes();
    let first = *bytes.first()?;
    if matches!(first, b'-' | b'*' | b'+') && matches!(bytes.get(1), Some(b' ' | b'\t')) {
        return Some(1);
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && digits <= 9
        && matches!(bytes.get(digits), Some(b'.' | b')'))
        && matches!(bytes.get(digits + 1), Some(b' ' | b'\t'))
    {
        return Some(digits + 1);
    }
    None
}

fn task_marker_end(rest: &str) -> Option<usize> {
    let ws = rest.bytes().take_while(|b| *b == b' ' || *b == b'\t').count();
    let tail = rest.get(ws..)?;
    let bytes = tail.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'['
        && matches!(bytes[1], b' ' | b'x' | b'X')
        && bytes[2] == b']'
        && (bytes.len() == 3 || matches!(bytes[3], b' ' | b'\t'))
    {
        Some(ws + 3)
    } else {
        None
    }
}

fn looks_like_table_row(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with('|') || line.contains(" | ") || line.matches('|').count() >= 2
}

fn is_word_char_before(s: &str, index: usize) -> bool {
    s[..index]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
}

fn is_word_char_after(s: &str, index: usize) -> bool {
    s[index..]
        .chars()
        .next()
        .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
}

fn highlight_inline(
    b: &mut LineBuilder<'_>,
    s: &str,
    base: Hsla,
    table_pipes: bool,
    p: &SyntaxPalette,
) {
    let bytes = s.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let ch_b = bytes[i];

        if ch_b == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_punctuation() {
            b.push_plain(1, p.marker);
            b.push_plain(1, base);
            i += 2;
            continue;
        }

        if s[i..].starts_with("<!--")
            && let Some(end_rel) = s[i + 4..].find("-->")
        {
            let end = i + 4 + end_rel + 3;
            b.push_plain(end - i, p.marker);
            i = end;
            continue;
        }

        if ch_b == b'`' {
            let ticks = bytes[i..].iter().take_while(|c| **c == b'`').count();
            if let Some(end) = find_closing_ticks(s, i + ticks, ticks) {
                b.push_run(end - i, p.code_text, Some(p.code_bg), false, false, false, false);
                i = end;
                continue;
            }
        }

        if ch_b == b'$' {
            if bytes.get(i + 1) == Some(&b'$') {
                if let Some(end_rel) = find_unescaped(s, i + 2, "$$") {
                    let close = i + 2 + end_rel;
                    b.push_plain(2, p.red);
                    b.push_run(
                        close - (i + 2),
                        p.math_text,
                        Some(p.math_bg),
                        false,
                        false,
                        false,
                        false,
                    );
                    b.push_plain(2, p.red);
                    i = close + 2;
                    continue;
                }
            } else if let Some(close) = find_inline_math_end(s, i) {
                b.push_plain(1, p.red);
                b.push_run(
                    close - (i + 1),
                    p.math_text,
                    Some(p.math_bg),
                    false,
                    false,
                    false,
                    false,
                );
                b.push_plain(1, p.red);
                i = close + 1;
                continue;
            }
        }

        if ch_b == b'!'
            && bytes.get(i + 1) == Some(&b'[')
            && let Some((label_end, url_start, url_end)) = parse_link(s, i + 1)
        {
            b.push_plain(1, p.red);
            b.push_plain(1, p.marker);
            b.push_run(label_end - (i + 2), p.link, None, false, false, true, false);
            b.push_plain(2, p.marker);
            b.push_plain(url_end - url_start, p.link_url);
            b.push_plain(1, p.marker);
            i = url_end + 1;
            continue;
        }
        if ch_b == b'['
            && let Some((label_end, url_start, url_end)) = parse_link(s, i)
        {
            b.push_plain(1, p.marker);
            b.push_run(label_end - (i + 1), p.link, None, false, false, true, false);
            b.push_plain(2, p.marker);
            b.push_plain(url_end - url_start, p.link_url);
            b.push_plain(1, p.marker);
            i = url_end + 1;
            continue;
        }

        if (ch_b == b'*' || ch_b == b'_')
            && let Some((delim, end, italics)) = parse_emphasis(s, i, ch_b)
        {
            let is_bold = delim.len() >= 2;
            let color = if is_bold { p.bold } else { p.italic };
            b.push_run(end - i, color, None, is_bold, italics, false, false);
            i = end;
            continue;
        }
        if s[i..].starts_with("~~")
            && let Some(close_rel) = find_delimiter(s, i + 2, "~~", false)
        {
            let end = i + 2 + close_rel + 2;
            b.push_run(end - i, p.marker, None, false, false, false, true);
            i = end;
            continue;
        }

        if table_pipes && ch_b == b'|' {
            b.push_plain(1, p.marker);
            i += 1;
            continue;
        }

        if ch_b == b'<'
            && let Some(next) = bytes.get(i + 1).copied()
            && (next.is_ascii_alphabetic() || next == b'/' || next == b'!')
            && let Some(gt_rel) = s[i + 1..].find('>')
        {
            let candidate = &s[i..i + 1 + gt_rel + 1];
            if !candidate[1..].contains('<') {
                b.push_plain(candidate.len(), p.code_text);
                i += candidate.len();
                continue;
            }
        }

        let ch = s[i..].chars().next().unwrap();
        let next = i + ch.len_utf8();
        b.push_plain(next - i, base);
        i = next;
    }
}

fn find_closing_ticks(s: &str, start: usize, ticks: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run = bytes[i..].iter().take_while(|c| **c == b'`').count();
            if run == ticks {
                return Some(i + run);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

fn find_unescaped(s: &str, start: usize, needle: &str) -> Option<usize> {
    let mut offset = start;
    while let Some(rel) = s[offset..].find(needle) {
        let pos = offset + rel;
        let backslashes = s[..pos].bytes().rev().take_while(|b| *b == b'\\').count();
        if backslashes % 2 == 0 {
            return Some(pos - start);
        }
        offset = pos + needle.len();
    }
    None
}

fn find_inline_math_end(s: &str, open: usize) -> Option<usize> {
    let after_open = s.get(open + 1..)?;
    let first = after_open.chars().next()?;
    if first.is_whitespace() || first == '$' {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = open + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if let Some(next) = s[i + 1..].chars().next() {
                i += 1 + next.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'$' {
            if bytes.get(i + 1) == Some(&b'$') {
                i += 2;
                continue;
            }
            let prev = s[..i].chars().next_back()?;
            let next_is_digit = s[i + 1..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_digit());
            if !prev.is_whitespace() && !next_is_digit {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn parse_link(s: &str, open_bracket: usize) -> Option<(usize, usize, usize)> {
    let bytes = s.as_bytes();
    let mut i = open_bracket + 1;
    let mut depth = 1usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                if let Some(next) = s[i + 1..].chars().next() {
                    i += 1 + next.len_utf8();
                } else {
                    i += 1;
                }
            }
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    if depth != 0 || bytes.get(i + 1) != Some(&b'(') {
        return None;
    }
    let label_end = i;
    let url_start = i + 2;
    let mut j = url_start;
    let mut paren_depth = 1usize;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                if let Some(next) = s[j + 1..].chars().next() {
                    j += 1 + next.len_utf8();
                } else {
                    j += 1;
                }
            }
            b'(' => {
                paren_depth += 1;
                j += 1;
            }
            b')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    return Some((label_end, url_start, j));
                }
                j += 1;
            }
            _ => j += 1,
        }
    }
    None
}

fn parse_emphasis(s: &str, start: usize, ch: u8) -> Option<(&'static str, usize, bool)> {
    let run = s.as_bytes()[start..].iter().take_while(|b| **b == ch).count();
    let check_boundary = ch == b'_';
    if check_boundary && is_word_char_before(s, start) {
        return None;
    }
    let candidates: &[(&str, bool)] = match (ch, run) {
        (b'*', 3..) => &[("***", true), ("**", false), ("*", true)],
        (b'*', 2) => &[("**", false), ("*", true)],
        (b'*', 1) => &[("*", true)],
        (b'_', 3..) => &[("___", true), ("__", false), ("_", true)],
        (b'_', 2) => &[("__", false), ("_", true)],
        (b'_', 1) => &[("_", true)],
        _ => return None,
    };
    for &(delim, italics) in candidates {
        if let Some(close_rel) = find_delimiter(s, start + delim.len(), delim, check_boundary) {
            return Some((delim, start + delim.len() + close_rel + delim.len(), italics));
        }
    }
    None
}

fn find_delimiter(s: &str, start: usize, delim: &str, check_boundary: bool) -> Option<usize> {
    let inner = s.get(start..)?;
    if inner.starts_with(char::is_whitespace) {
        return None;
    }
    let mut offset = start;
    while let Some(rel) = s[offset..].find(delim) {
        let pos = offset + rel;
        let end = pos + delim.len();
        let backslashes = s[..pos].bytes().rev().take_while(|b| *b == b'\\').count();
        let prev_ok = pos > start
            && s[..pos]
                .chars()
                .next_back()
                .is_some_and(|ch| !ch.is_whitespace());
        let boundary_ok = !check_boundary || !is_word_char_after(s, end);
        if backslashes % 2 == 0 && prev_ok && boundary_ok {
            return Some(pos - start);
        }
        offset = pos + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_at<'a>(line: &str, runs: &'a [TextRun], needle: &str) -> &'a TextRun {
        let target = line
            .find(needle)
            .unwrap_or_else(|| panic!("missing {needle} in {line}"));
        let mut cursor = 0usize;
        for run in runs {
            let end = cursor + run.len;
            if cursor <= target && target < end {
                return run;
            }
            cursor = end;
        }
        panic!("byte {target} out of range {cursor}");
    }

    #[test]
    fn preserves_exact_utf8_byte_lengths_and_state_transitions() {
        let lines = [
            "# 标题 Title",
            "正文 **粗体** *斜体* ***粗斜*** ~~删除~~ `code` $a+b$",
            "> 引用 [链接](https://example.com) ![图](a.png)",
            "- [x] 任务",
            "```rust",
            "fn main() {}",
            "```",
            "$$",
            "E = mc^2",
            "$$",
        ];
        let palette = SyntaxPalette::for_mode(false);
        let font = Font::default();
        let mut state = LineState::Normal;
        for line in lines {
            let out = highlight_line(line, state, &palette, &font);
            let total: usize = out.runs.iter().map(|r| r.len).sum();
            assert_eq!(total, line.len(), "byte sum mismatch on {line}");
            state = out.end_state;
        }
        assert_eq!(state, LineState::Normal);
    }

    #[test]
    fn colors_distinct_markdown_constructs() {
        let palette = SyntaxPalette::for_mode(false);
        let font = Font::default();
        let h = "# 标题";
        let hr = highlight_line(h, LineState::Normal, &palette, &font).runs;
        assert_eq!(run_at(h, &hr, "#").color, palette.heading_marker);
        assert_eq!(run_at(h, &hr, "标题").color, palette.heading);

        let body = "**粗体** *斜体* `code` $a+b$ [链接](https://example.com)";
        let br = highlight_line(body, LineState::Normal, &palette, &font).runs;
        assert_eq!(run_at(body, &br, "**粗体**").color, palette.bold);
        assert_eq!(run_at(body, &br, "*斜体*").color, palette.italic);
        assert_eq!(run_at(body, &br, "`code`").color, palette.code_text);
        assert_eq!(run_at(body, &br, "a+b").color, palette.math_text);
        assert_eq!(run_at(body, &br, "链接").color, palette.link);
        assert_eq!(run_at(body, &br, "https://example.com").color, palette.link_url);

        let task = "- [x] 任务";
        let tr = highlight_line(task, LineState::Normal, &palette, &font).runs;
        assert_eq!(run_at(task, &tr, "[x]").color, palette.red);

        let code = "fn f() {}";
        let cr = highlight_line(
            code,
            LineState::Fence { ch: '`', len: 3 },
            &palette,
            &font,
        )
        .runs;
        assert_eq!(run_at(code, &cr, "fn f() {}").color, palette.code_text);
    }

    #[test]
    fn does_not_italicize_intraword_underscores_in_filenames() {
        let palette = SyntaxPalette::for_mode(false);
        let font = Font::default();
        let sample = "VisNIR_Grating_vs_Eight_Laser_Screening_20261223_Report.md";
        let runs = highlight_line(sample, LineState::Normal, &palette, &font).runs;
        assert_eq!(run_at(sample, &runs, "Grating").color, palette.text);
        assert!(runs.iter().all(|r| r.font.style == FontStyle::Normal));
    }

    #[test]
    fn incremental_syntax_cache_propagates_fence_changes() {
        let palette = SyntaxPalette::for_mode(false);
        let font = Font::default();
        let text = "```rust\nlet x = 1;\n```\n# 标题\n";
        let starts = vec![0, 8, 19, 23];
        let mut cache = SyntaxCache::default();
        cache.sync_lines(text, &starts, 0, true);
        let inside = cache.runs_for_line(1, slice_line(text, &starts, 1), &palette, &font);
        assert_eq!(inside[0].color, palette.code_text);
        let after = cache.runs_for_line(3, slice_line(text, &starts, 3), &palette, &font);
        assert_eq!(after[0].color, palette.heading_marker);

        // Also ensure leading normal/empty lines don't short-circuit a full sync.
        let text2 = "### 标题\n\n- item\n\n```rust\nlet y = 2;\n```\n";
        let starts2 = vec![0, 11, 12, 19, 20, 28, 39];
        let mut cache2 = SyntaxCache::default();
        cache2.sync_lines(text2, &starts2, 0, true);
        let inside2 = cache2.runs_for_line(5, slice_line(text2, &starts2, 5), &palette, &font);
        assert_eq!(inside2[0].color, palette.code_text);
    }
}
