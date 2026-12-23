//! Text editing state and visual composition shared by native and WASM hosts.
use crate::{
    control_state::TextEdit,
    template::{Content, Text},
};
use themoretheless_tokenizer_markdown::{SyntaxKind as MarkdownKind, parse as parse_markdown};
pub(crate) const MAX_VALUE_BYTES: usize = 100_000;
fn next_semantic_revision() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    allocate_semantic_revision(&NEXT)
}
fn allocate_semantic_revision(counter: &std::sync::atomic::AtomicU32) -> u32 {
    use std::sync::atomic::Ordering::Relaxed;
    // Zero disables transport caching permanently after the finite key space is exhausted.
    counter
        .try_update(Relaxed, Relaxed, |value| Some(value.saturating_add(1)))
        .expect("update always returns Some")
        .checked_add(1)
        .unwrap_or(0)
}

fn clamp_char_boundary(s: &str, byte: usize) -> usize {
    let mut at = byte.min(s.len());
    while at > 0 && !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

pub(crate) use crate::template::Input;
#[derive(Clone)]
pub(crate) struct Editor {
    pub spec: Input,
    pub model: TextEdit,
    pub base: Vec<Content>,
    pub preedit: String,
    pub preedit_cursor: Option<(usize, usize)>,
    offset: [f32; 2],
    manual_scroll: bool,
    preferred_x: Option<f32>,
    focused: bool,
    reduced: bool,
    phase: f32,
    fades: Vec<(std::ops::Range<usize>, f32)>,
    dirty: bool,
    pub semantic_revision: u32,
}
struct VisualRowContext<'a> {
    out: &'a mut Vec<Content>,
    focused: bool,
    selection: &'a std::ops::Range<usize>,
    px: f32,
    lh: f32,
    min_y: f32,
    max_y: f32,
}

impl Editor {
    pub(crate) fn new(spec: Input, base: Vec<Content>) -> Result<Self, String> {
        let model = TextEdit::with_multiline(spec.value.clone(), spec.multiline)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            spec,
            model,
            base,
            preedit: String::new(),
            preedit_cursor: None,
            offset: [0.; 2],
            manual_scroll: false,
            preferred_x: None,
            focused: false,
            reduced: false,
            phase: 0.,
            fades: Vec::new(),
            dirty: true,
            semantic_revision: next_semantic_revision(),
        })
    }
    pub(crate) fn needs_content(&self, focused: bool) -> bool {
        self.dirty || self.focused != focused
    }
    pub(crate) fn invalidate_content(&mut self) {
        self.dirty = true;
    }
    pub(crate) fn set_preedit(&mut self, text: &str) {
        self.set_preedit_with_cursor(text, None);
    }
    pub(crate) fn set_preedit_with_cursor(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        if self.spec.read_only && !text.is_empty() {
            return;
        }
        let cursor = cursor.filter(|_| !text.is_empty()).map(|(a, b)| {
            let a = clamp_char_boundary(text, a);
            let b = clamp_char_boundary(text, b);
            (a.min(b), a.max(b))
        });
        if self.preedit != text || self.preedit_cursor != cursor {
            self.preedit.clear();
            self.preedit.push_str(text);
            self.preedit_cursor = cursor;
            self.dirty = true;
        }
    }
    fn clear_preedit(&mut self) {
        self.preedit.clear();
        self.preedit_cursor = None;
    }
    fn preedit_caret_offset(&self) -> f32 {
        if self.preedit.is_empty() {
            return 0.;
        }
        match self.preedit_cursor {
            Some((start, _)) => self.width(&self.preedit[..start]),
            None => self.width(&self.preedit),
        }
    }
    pub(crate) fn is_animating(&self) -> bool {
        !self.reduced && (self.focused || !self.fades.is_empty())
    }
    pub(crate) fn reduced_motion(&mut self, reduced: bool) {
        self.dirty |= self.reduced != reduced;
        self.reduced = reduced;
        if reduced {
            self.fades.clear();
            self.phase = 0.;
        }
    }
    pub(crate) fn tick(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0. || self.reduced {
            return;
        }
        let before = (self.spec.color[3] as f32 * self.caret_alpha()).round() as u8;
        if self.focused {
            self.phase = (self.phase + dt) % 1100.;
        }
        self.dirty |= !self.fades.is_empty()
            || (self.focused
                && before != (self.spec.color[3] as f32 * self.caret_alpha()).round() as u8);
        for (_, age) in &mut self.fades {
            *age += dt;
        }
        self.fades.retain(|(_, age)| *age < 220.);
    }
    fn caret_alpha(&self) -> f32 {
        if self.reduced {
            1.
        } else {
            (1. + (self.phase / 1100. * std::f32::consts::TAU).cos()) * 0.5
        }
    }
    fn width(&self, s: &str) -> f32 {
        crate::text::measure_line_in(self.spec.font_family, s, self.spec.font_size)[0]
    }
    fn gutter_width(&self) -> f32 {
        if !self.spec.multiline || !self.spec.line_numbers {
            return 0.;
        }
        let line_count = self.model.value().bytes().filter(|&b| b == b'\n').count() + 1;
        let digits = line_count.max(10).ilog10() as usize + 1;
        let ch_w =
            crate::text::measure_text_in(crate::text::FontFamily::Mono, "8", self.spec.font_size)
                .max(7.);
        (digits as f32 * ch_w + 22.).ceil()
    }
    fn text_area_width(&self) -> f32 {
        (self.spec.bounds[2] - self.gutter_width()).max(1.)
    }
    fn row_align_x(&self, line: &str) -> f32 {
        if crate::text::resolve_direction(line, self.spec.direction)
            == crate::text::ResolvedDirection::Rtl
        {
            (self.text_area_width() - self.width(line)).max(0.)
        } else {
            0.
        }
    }
    /// Where the caret stands on `line` for a byte offset into it. A line with right-to-left
    /// text is laid out in visual order; any other line is a plain prefix width.
    fn caret_on(&self, line: &str, offset: usize) -> f32 {
        let align = self.row_align_x(line);
        let pos = if crate::text::has_rtl(line)
            || crate::text::resolve_direction(line, self.spec.direction)
                == crate::text::ResolvedDirection::Rtl
        {
            let clusters = crate::text::visual_line_with_dir(
                self.spec.font_family,
                line,
                self.spec.font_size,
                self.spec.direction,
            );
            crate::text::caret_x(&clusters, offset)
        } else {
            self.width(&line[..offset])
        };
        align + pos
    }
    fn line_height(&self) -> f32 {
        if self.spec.font_family == crate::text::FontFamily::Mono {
            (self.spec.font_size * 1.6).round()
        } else {
            self.spec.font_size * 1.5
        }
    }
    fn caret_point(&self) -> [f32; 2] {
        let wrapped = (self.spec.multiline && self.spec.wrap).then(|| {
            crate::text::wrap_text_ranges_in(
                self.spec.font_family,
                self.model.value(),
                self.spec.font_size,
                self.text_area_width(),
            )
        });
        self.caret_point_with_ranges(wrapped.as_deref())
    }
    fn caret_point_with_ranges(
        &self,
        wrapped: Option<&[(std::ops::Range<usize>, f32)]>,
    ) -> [f32; 2] {
        if let Some(lines) = wrapped {
            let caret = self.model.caret();
            for (row, (byte_range, _)) in lines.iter().enumerate().rev() {
                if caret >= byte_range.start && (caret <= byte_range.end || row + 1 == lines.len())
                {
                    let end = caret.min(byte_range.end);
                    return [
                        self.caret_on(
                            &self.model.value()[byte_range.clone()],
                            end - byte_range.start,
                        ),
                        row as f32 * self.line_height(),
                    ];
                }
            }
        }
        let (value, caret) = (self.model.value(), self.model.caret());
        let prefix = &value[..caret];
        let start = prefix.rfind('\n').map_or(0, |at| at + 1);
        let end = value[caret..]
            .find('\n')
            .map_or(value.len(), |at| caret + at);
        [
            self.caret_on(&value[start..end], caret - start),
            prefix.bytes().filter(|b| *b == b'\n').count() as f32 * self.line_height(),
        ]
    }
    fn top(&self) -> f32 {
        if self.spec.multiline {
            0.
        } else {
            (self.spec.bounds[3] - self.line_height()) * 0.5
        }
    }
    pub(crate) fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        if !self.spec.multiline {
            return false;
        }
        let lh = self.line_height();
        let value = self.model.value();
        let (rows, max_w) = if self.spec.wrap {
            let wrapped = crate::text::wrap_text_ranges_in(
                self.spec.font_family,
                value,
                self.spec.font_size,
                self.text_area_width(),
            );
            (wrapped.len().max(1), 0.0_f32)
        } else {
            let mut count = 0usize;
            let mut widest = 0.0_f32;
            for line in value.split('\n') {
                count += 1;
                widest = widest.max(self.width(line.strip_suffix('\r').unwrap_or(line)));
            }
            (count.max(1), widest + 24.)
        };
        let max_x = if self.spec.wrap {
            0.
        } else {
            (max_w - self.text_area_width()).max(0.)
        };
        let max_y = (rows as f32 * lh - self.spec.bounds[3] + lh * 0.5).max(0.);
        let next = [
            (self.offset[0] + dx).clamp(0., max_x),
            (self.offset[1] + dy).clamp(0., max_y),
        ];
        if (next[0] - self.offset[0]).abs() > 0.01 || (next[1] - self.offset[1]).abs() > 0.01 {
            self.offset = next;
            self.manual_scroll = true;
            self.dirty = true;
            true
        } else {
            false
        }
    }
    pub(crate) fn preserve_scroll_from(&mut self, prev: &Self) {
        self.offset = prev.offset;
        self.manual_scroll = prev.manual_scroll;
    }
    pub(crate) fn hit(&mut self, x: f32, y: f32, extend: bool) {
        if self.spec.multiline && self.spec.wrap {
            self.hit_soft_wrapped(x, y, extend);
            return;
        }
        self.semantic_revision = next_semantic_revision();
        self.manual_scroll = false;
        self.preferred_x = None;
        self.phase = 0.;
        self.dirty = true;
        let gutter = self.gutter_width();
        let x = x - self.spec.bounds[0] - gutter + self.offset[0];
        let row = ((y - self.spec.bounds[1] - self.top() + self.offset[1]) / self.line_height())
            .floor()
            .max(0.) as usize;
        let mut lines = self.model.value().split('\n');
        let mut line = lines.next().unwrap_or("");
        let mut start = 0;
        for next in lines.take(row) {
            start += line.len() + 1;
            line = next;
        }
        // split('\n') leaves CR attached to its row, but CRLF is one cluster.
        // Exclude the CR from hit targets only when a following LF exists.
        if start + line.len() < self.model.value().len() {
            line = line.strip_suffix('\r').unwrap_or(line);
        }
        let local_x = x - self.row_align_x(line);
        let pos = if crate::text::has_rtl(line)
            || crate::text::resolve_direction(line, self.spec.direction)
                == crate::text::ResolvedDirection::Rtl
        {
            let clusters = crate::text::visual_line_with_dir(
                self.spec.font_family,
                line,
                self.spec.font_size,
                self.spec.direction,
            );
            crate::text::hit_visual(&clusters, local_x)
        } else {
            crate::text::hit_grapheme_in(self.spec.font_family, line, self.spec.font_size, local_x)
        };
        let anchor = if extend {
            self.model.anchor()
        } else {
            start + pos
        };
        let _ = self.model.set_selection(anchor, start + pos);
    }
    pub(crate) fn select_utf16(&mut self, anchor: u32, caret: u32) -> bool {
        self.select_utf16_in_value(anchor, caret, true)
    }
    pub(crate) fn select_original_utf16(&mut self, anchor: u32, caret: u32) -> bool {
        self.select_utf16_in_value(anchor, caret, false)
    }
    fn select_utf16_in_value(&mut self, anchor: u32, caret: u32, normalized: bool) -> bool {
        let byte = |offset: u32, ceil: bool| {
            let mut units = 0;
            let mut chars = self.model.value().char_indices().peekable();
            while let Some((at, ch)) = chars.next() {
                if units >= offset {
                    return at;
                }
                units += ch.len_utf16() as u32;
                let mut end = at + ch.len_utf8();
                if normalized && ch == '\r' && chars.peek().is_some_and(|(_, next)| *next == '\n') {
                    end = chars.next().unwrap().0 + 1;
                }
                if units >= offset {
                    return if units > offset && !ceil { at } else { end };
                }
            }
            self.model.value().len()
        };
        let (a, c) = (byte(anchor, anchor >= caret), byte(caret, caret >= anchor));
        let old = (self.model.anchor(), self.model.caret());
        self.model
            .set_selection(a, c)
            .expect("mapped scalar boundaries");
        let range = self.model.grapheme_selection();
        let (a, c) = if anchor > caret {
            (range.end, range.start)
        } else {
            (range.start, range.end)
        };
        self.model.set_selection(a, c).expect("grapheme boundaries");
        let changed = old != (a, c);
        if changed {
            self.semantic_revision = next_semantic_revision();
            self.manual_scroll = false;
            self.phase = 0.;
            self.preferred_x = None;
            self.dirty = true;
        }
        changed
    }
    pub(crate) fn word_key(&mut self, key: &str, shift: bool) -> bool {
        if !matches!(key, "ArrowLeft" | "ArrowRight" | "Backspace" | "Delete") {
            return false;
        }
        if self.spec.read_only && matches!(key, "Backspace" | "Delete") {
            return true;
        }
        self.manual_scroll = false;
        self.preferred_x = None;
        self.phase = 0.;
        self.dirty = true;
        match key {
            "ArrowLeft" => {
                self.model.move_words_dictionary(-1, shift);
            }
            "ArrowRight" => {
                self.model.move_words_dictionary(1, shift);
            }
            "Backspace" => {
                self.fades.clear();
                self.model.backspace_word_dictionary();
            }
            "Delete" => {
                self.fades.clear();
                self.model.delete_word_dictionary();
            }
            _ => unreachable!(),
        }
        self.semantic_revision = next_semantic_revision();
        self.clear_preedit();
        true
    }
    /// Moves the caret one stop left or right as the line is drawn, when the line has
    /// right-to-left text; past its end the caret goes on to the neighbouring line. Returns
    /// `false` for any other line, which moves in the order of the text.
    fn move_on_screen(&mut self, right: bool, extend: bool) -> bool {
        if self.spec.multiline && self.spec.wrap {
            return false;
        }
        let (value, caret) = (self.model.value(), self.model.caret());
        let selection = self.model.selection();
        if !extend && !selection.is_empty() {
            return false;
        }
        let start = value[..caret].rfind('\n').map_or(0, |at| at + 1);
        let end = value[caret..]
            .find('\n')
            .map_or(value.len(), |at| caret + at);
        let line = value[start..end]
            .strip_suffix('\r')
            .unwrap_or(&value[start..end]);
        let line_rtl = crate::text::resolve_direction(line, self.spec.direction)
            == crate::text::ResolvedDirection::Rtl;
        if (!crate::text::has_rtl(line) && !line_rtl) || caret - start > line.len() {
            return false;
        }
        let clusters = crate::text::visual_line_with_dir(
            self.spec.font_family,
            line,
            self.spec.font_size,
            self.spec.direction,
        );
        let target = match crate::text::step_visual(&clusters, caret - start, right) {
            Some(offset) => start + offset,
            None if right && end < value.len() => end + 1,
            None if !right && start > 0 => {
                let before = start - 1;
                before - usize::from(value[..before].ends_with('\r'))
            }
            None => caret,
        };
        let anchor = if extend { self.model.anchor() } else { target };
        let _ = self.model.set_selection(anchor, target);
        true
    }
    pub(crate) fn key(&mut self, key: &str, shift: bool, command: bool) -> bool {
        if self.spec.read_only
            && (matches!(key, "Backspace" | "Delete" | "Enter")
                || command && matches!(key.to_ascii_lowercase().as_str(), "z" | "y"))
        {
            return true;
        }
        self.phase = 0.;
        self.dirty = true;
        if command {
            if matches!(key.to_lowercase().as_str(), "z" | "y") {
                self.fades.clear();
            }
            match key.to_lowercase().as_str() {
                "backspace" => {
                    self.fades.clear();
                    self.model.delete_to_line_edge(false);
                }
                "delete" => {
                    self.fades.clear();
                    self.model.delete_to_line_edge(true);
                }
                "a" => {
                    self.model.select_all();
                }
                "z" => {
                    if shift {
                        self.model.redo();
                    } else {
                        self.model.undo();
                    }
                }
                "y" => {
                    self.model.redo();
                }
                _ => return false,
            }
            self.manual_scroll = false;
            self.preferred_x = None;
            self.semantic_revision = next_semantic_revision();
            self.clear_preedit();
            return true;
        }
        match key {
            "Backspace" => {
                self.fades.clear();
                self.model.backspace_grapheme();
            }
            "Delete" => {
                self.fades.clear();
                self.model.delete_grapheme();
            }
            "ArrowLeft" | "ArrowRight" => {
                let right = key == "ArrowRight";
                if !self.move_on_screen(right, shift) {
                    self.model.move_graphemes(if right { 1 } else { -1 }, shift);
                }
            }
            "Home" | "End" => {
                let pos = self.model.caret();
                let value = self.model.value();
                let target = if key == "Home" {
                    value[..pos].rfind('\n').map_or(0, |i| i + 1)
                } else {
                    value[pos..].find('\n').map_or(value.len(), |i| {
                        let end = pos + i;
                        if value[..end].ends_with('\r') {
                            end - 1
                        } else {
                            end
                        }
                    })
                };
                let anchor = if shift { self.model.anchor() } else { target };
                let _ = self.model.set_selection(anchor, target);
            }
            "ArrowUp" | "ArrowDown" => {
                let p = self.caret_point();
                let desired = self.preferred_x.unwrap_or(p[0]);
                let y = p[1]
                    + if key == "ArrowUp" {
                        -self.line_height()
                    } else {
                        self.line_height()
                    };
                self.hit(
                    self.spec.bounds[0] + self.gutter_width() + desired - self.offset[0],
                    self.spec.bounds[1] + self.top() + y - self.offset[1]
                        + self.line_height() * 0.5,
                    shift,
                );
                self.preferred_x = Some(desired);
            }
            "Enter" => {
                if self.spec.multiline {
                    self.insert("\n");
                }
            }
            _ => return false,
        }
        if !matches!(key, "ArrowUp" | "ArrowDown") {
            self.preferred_x = None;
        }
        self.manual_scroll = false;
        self.semantic_revision = next_semantic_revision();
        self.clear_preedit();
        true
    }
    pub(crate) fn insert(&mut self, text: &str) {
        if self.spec.read_only {
            return;
        }
        self.semantic_revision = next_semantic_revision();
        self.manual_scroll = false;
        self.preferred_x = None;
        self.dirty = true;
        self.clear_preedit();
        let clean = text.replace("\r\n", "\n").replace('\r', "\n");
        let clean = if self.spec.multiline {
            clean
        } else {
            clean.replace('\n', " ")
        };
        if self.model.value().len() - self.model.grapheme_selection().len() + clean.len()
            <= MAX_VALUE_BYTES
        {
            let selected = self.model.grapheme_selection();
            // Existing characters keep their age when an insertion shifts their byte offsets.
            self.fades
                .retain(|(range, _)| range.end <= selected.start || range.start >= selected.end);
            for (range, _) in &mut self.fades {
                if range.start >= selected.end {
                    range.start = range.start - selected.len() + clean.len();
                    range.end = range.end - selected.len() + clean.len();
                }
            }
            let _ = self.model.insert_graphemes(&clean);
            if !self.reduced
                && self.spec.syntax != crate::template::SyntaxMode::Code
                && !clean.is_empty()
            {
                self.fades
                    .push((selected.start..selected.start + clean.len(), 0.));
            }
            self.phase = 0.;
        }
    }
    fn push_visual_row(
        &self,
        ctx: &mut VisualRowContext<'_>,
        py: f32,
        start: usize,
        line: &str,
        in_block_comment: &mut bool,
        md_spans: Option<&[(std::ops::Range<usize>, [u8; 4])]>,
    ) {
        let align = self.row_align_x(line);
        let row_rtl = crate::text::has_rtl(line)
            || crate::text::resolve_direction(line, self.spec.direction)
                == crate::text::ResolvedDirection::Rtl;
        if ctx.focused && !ctx.selection.is_empty() {
            let a = ctx.selection.start.max(start);
            let b = ctx.selection.end.min(start + line.len());
            if row_rtl && a <= b && ctx.selection.end > start {
                let clusters = crate::text::visual_line_with_dir(
                    self.spec.font_family,
                    line,
                    self.spec.font_size,
                    self.spec.direction,
                );
                for [left, right] in crate::text::selection_spans(&clusters, a - start..b - start) {
                    ctx.out.push(rect(
                        ctx.px + align + left,
                        py,
                        right - left,
                        ctx.lh,
                        [222, 106, 25, 90],
                    ));
                }
                if ctx.selection.end > start + line.len() {
                    let end = self.width(line);
                    ctx.out.push(rect(
                        ctx.px + align + end,
                        py,
                        5.,
                        ctx.lh,
                        [222, 106, 25, 90],
                    ));
                }
            } else if a <= b
                && ctx.selection.end > start
                && ctx.selection.start <= start + line.len()
            {
                let left = self.width(&line[..a.saturating_sub(start).min(line.len())]);
                let right = self.width(&line[..b.saturating_sub(start).min(line.len())]);
                ctx.out.push(rect(
                    ctx.px + align + left,
                    py,
                    (right - left).max(if ctx.selection.end > start + line.len() {
                        5.
                    } else {
                        0.
                    }),
                    ctx.lh,
                    [222, 106, 25, 90],
                ));
            }
        }
        let code_mode = self.spec.syntax == crate::template::SyntaxMode::Code && !row_rtl;
        let markdown_mode = self.spec.syntax == crate::template::SyntaxMode::Markdown && !row_rtl;
        let code_spans = if code_mode {
            Some(tokenize_code_line(line, self.spec.color, in_block_comment))
        } else if markdown_mode {
            md_spans.map(|all| markdown_row_spans(all, start, line.len(), self.spec.color))
        } else {
            None
        };
        if py + ctx.lh <= ctx.min_y || py >= ctx.max_y {
            return;
        }
        if let Some(spans) = code_spans {
            for (range, color) in spans {
                let text = &line[range.clone()];
                if text.bytes().all(|b| b == b' ') {
                    continue;
                }
                if self.fades.is_empty() {
                    ctx.out.push(Content::Text {
                        bounds: [
                            ctx.px + align + self.width(&line[..range.start]),
                            py,
                            self.width(text),
                            ctx.lh,
                        ],
                        text: Text {
                            family: self.spec.font_family,
                            text: text.into(),
                            font_size: self.spec.font_size,
                            color,
                            direction: self.spec.direction,
                        },
                    });
                    continue;
                }
                let mut cuts = vec![range.start, range.end];
                for (f, _) in &self.fades {
                    let fs = f.start.saturating_sub(start).clamp(range.start, range.end);
                    let fe = f.end.saturating_sub(start).clamp(range.start, range.end);
                    if fs < fe {
                        cuts.push(fs);
                        cuts.push(fe);
                    }
                }
                cuts.sort_unstable();
                cuts.dedup();
                for run in cuts.windows(2) {
                    let sub = &line[run[0]..run[1]];
                    if sub.bytes().all(|b| b == b' ') {
                        continue;
                    }
                    let mut run_color = color;
                    if let Some((_, age)) = self
                        .fades
                        .iter()
                        .find(|(f, _)| f.contains(&(start + run[0])))
                    {
                        let t = (*age / 220.).clamp(0., 1.);
                        run_color[3] = (run_color[3] as f32 * t * t * (3. - 2. * t)).round() as u8;
                    }
                    ctx.out.push(Content::Text {
                        bounds: [
                            ctx.px + align + self.width(&line[..run[0]]),
                            py,
                            self.width(sub),
                            ctx.lh,
                        ],
                        text: Text {
                            family: self.spec.font_family,
                            text: sub.into(),
                            font_size: self.spec.font_size,
                            color: run_color,
                            direction: self.spec.direction,
                        },
                    });
                }
            }
            return;
        }
        // A line with right-to-left text is drawn whole: its pieces do not sit at prefix widths.
        if self.fades.is_empty() || row_rtl {
            ctx.out.push(Content::Text {
                bounds: [ctx.px + align, py, self.width(line), ctx.lh],
                text: Text {
                    family: self.spec.font_family,
                    text: line.into(),
                    font_size: self.spec.font_size,
                    color: self.spec.color,
                    direction: self.spec.direction,
                },
            });
        } else {
            let mut cuts = vec![0, line.len()];
            for (range, _) in &self.fades {
                if range.start < start + line.len() && range.end > start {
                    cuts.push(range.start.saturating_sub(start));
                    cuts.push((range.end - start).min(line.len()));
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            for run in cuts.windows(2) {
                let text = &line[run[0]..run[1]];
                let mut color = self.spec.color;
                if let Some((_, age)) = self
                    .fades
                    .iter()
                    .find(|(range, _)| range.contains(&(start + run[0])))
                {
                    let t = (*age / 220.).clamp(0., 1.);
                    color[3] = (color[3] as f32 * t * t * (3. - 2. * t)).round() as u8;
                }
                ctx.out.push(Content::Text {
                    bounds: [
                        ctx.px + align + self.width(&line[..run[0]]),
                        py,
                        self.width(text),
                        ctx.lh,
                    ],
                    text: Text {
                        family: self.spec.font_family,
                        text: text.into(),
                        font_size: self.spec.font_size,
                        color,
                        direction: self.spec.direction,
                    },
                });
            }
        }
    }
    pub(crate) fn content(&mut self, focused: bool) -> Vec<Content> {
        if focused != self.focused {
            self.phase = 0.;
            self.focused = focused;
            self.preferred_x = None;
        }
        let mut out = self.base.clone();
        let [x, y, w, h] = self.spec.bounds;
        let lh = self.line_height();
        let gutter = self.gutter_width();
        let text_x = x + gutter;
        let text_w = (w - gutter).max(1.);
        let wrapped = (self.spec.multiline && self.spec.wrap).then(|| {
            crate::text::wrap_text_ranges_in(
                self.spec.font_family,
                self.model.value(),
                self.spec.font_size,
                text_w,
            )
        });
        let p = self.caret_point_with_ranges(wrapped.as_deref());
        if focused && !self.manual_scroll {
            if wrapped.is_some() {
                self.offset[0] = 0.;
            } else {
                let pre_extent = self.width(&self.preedit).max(self.preedit_caret_offset());
                self.offset[0] = self.offset[0]
                    .min(p[0])
                    .max((p[0] + pre_extent + 2. - text_w).max(0.));
            }
            self.offset[1] = self.offset[1].min(p[1]).max((p[1] + lh - h).max(0.));
        }
        out.push(Content::Clip {
            bounds: [x, y, w, h],
            radius: 0.,
        });
        let value = self.model.value();
        let md_spans = (self.spec.syntax == crate::template::SyntaxMode::Markdown)
            .then(|| markdown_spans(value, self.spec.color));
        let selection = self.model.selection();
        let caret = self.model.caret();
        let active_row = value[..caret].bytes().filter(|&b| b == b'\n').count();
        if gutter > 0. && focused && selection.is_empty() {
            let active_py = y + self.top() + p[1] - self.offset[1];
            if active_py + lh > y && active_py < y + h {
                out.push(rect(text_x, active_py, text_w, lh, [40, 38, 35, 180]));
            }
        }
        out.push(Content::Clip {
            bounds: [text_x, y, text_w, h],
            radius: 0.,
        });
        let px = text_x - self.offset[0];
        let mut in_block_comment = false;
        {
            let mut row_ctx = VisualRowContext {
                out: &mut out,
                focused,
                selection: &selection,
                px,
                lh,
                min_y: y,
                max_y: y + h,
            };
            if let Some(wrapped) = &wrapped {
                for (row, (byte_range, _)) in wrapped.iter().enumerate() {
                    let py = y + self.top() + row as f32 * lh - self.offset[1];
                    self.push_visual_row(
                        &mut row_ctx,
                        py,
                        byte_range.start,
                        &value[byte_range.clone()],
                        &mut in_block_comment,
                        md_spans.as_deref(),
                    );
                }
            } else {
                let mut start = 0;
                for (row, line) in value.split('\n').enumerate() {
                    let raw_len = line.len();
                    let line = if start + raw_len < value.len() {
                        line.strip_suffix('\r').unwrap_or(line)
                    } else {
                        line
                    };
                    let py = y + self.top() + row as f32 * lh - self.offset[1];
                    self.push_visual_row(
                        &mut row_ctx,
                        py,
                        start,
                        line,
                        &mut in_block_comment,
                        md_spans.as_deref(),
                    );
                    start += raw_len + 1;
                }
            }
        }
        if value.is_empty() && self.preedit.is_empty() {
            let align = self.row_align_x(&self.spec.placeholder);
            out.push(Content::Text {
                bounds: [
                    text_x + align,
                    y + self.top(),
                    self.width(&self.spec.placeholder),
                    lh,
                ],
                text: Text {
                    family: self.spec.font_family,
                    text: self.spec.placeholder.clone(),
                    font_size: self.spec.font_size,
                    color: self.spec.placeholder_color,
                    direction: self.spec.direction,
                },
            });
        }
        if focused {
            let cx = text_x + p[0] - self.offset[0];
            let cy = y + self.top() + p[1] - self.offset[1];
            let pre = self.width(&self.preedit);
            if !self.preedit.is_empty() {
                if let Some((start, end)) = self.preedit_cursor.filter(|(s, e)| e > s) {
                    let x0 = self.width(&self.preedit[..start]);
                    let x1 = self.width(&self.preedit[..end]);
                    out.push(rect(cx + x0, cy, x1 - x0, lh, [110, 150, 255, 70]));
                    out.push(rect(cx + x0, cy + lh - 2., x1 - x0, 2., self.spec.color));
                }
                out.push(Content::Text {
                    bounds: [cx, cy, pre, lh],
                    text: Text {
                        family: self.spec.font_family,
                        text: self.preedit.clone(),
                        font_size: self.spec.font_size,
                        color: self.spec.color,
                        direction: self.spec.direction,
                    },
                });
                out.push(rect(cx, cy + lh - 1., pre, 1., self.spec.color));
            }
            let caret_offset = self.preedit_caret_offset();
            let mut color = if gutter > 0. {
                [0xe2, 0x9a, 0x5a, 255]
            } else {
                self.spec.color
            };
            color[3] = (color[3] as f32 * self.caret_alpha()).round() as u8;
            out.push(rect(cx + caret_offset, cy, 1.5, lh, color));
        }
        out.push(Content::ClipEnd);
        if gutter > 0. {
            out.push(rect(x, y, gutter - 6., h, [27, 26, 24, 255]));
            // A wrapped logical line spans several visual rows; its number stands on the first.
            let mut visual_row = 0;
            let line_starts =
                std::iter::once(0).chain(value.match_indices('\n').map(|(at, _)| at + 1));
            for (row, line_start) in line_starts.enumerate() {
                if let Some(wrapped) = &wrapped {
                    while wrapped
                        .get(visual_row)
                        .is_some_and(|(range, _)| range.start < line_start)
                    {
                        visual_row += 1;
                    }
                } else {
                    visual_row = row;
                }
                let py = y + self.top() + visual_row as f32 * lh - self.offset[1];
                if py + lh <= y || py >= y + h {
                    continue;
                }
                let num_str = (row + 1).to_string();
                let nw = crate::text::measure_text_in(
                    crate::text::FontFamily::Mono,
                    &num_str,
                    self.spec.font_size,
                );
                let color = if focused && row == active_row {
                    [172, 166, 157, 255]
                } else {
                    [109, 105, 98, 255]
                };
                out.push(Content::Text {
                    bounds: [x + (gutter - 12. - nw).max(4.), py, nw, lh],
                    text: Text {
                        family: crate::text::FontFamily::Mono,
                        text: num_str,
                        font_size: self.spec.font_size,
                        color,
                        direction: crate::text::TextDirection::Ltr,
                    },
                });
            }
        }
        out.push(Content::ClipEnd);
        self.dirty = false;
        out
    }
    pub(crate) fn caret_rect(&self) -> [f32; 4] {
        let p = self.caret_point();
        [
            self.spec.bounds[0] + self.gutter_width() + p[0] + self.preedit_caret_offset()
                - self.offset[0],
            self.spec.bounds[1] + self.top() + p[1] - self.offset[1],
            1.,
            self.line_height(),
        ]
    }
    /// Computes visual soft-wrapped lines for this editor's current value constrained by its bounding width.
    pub(crate) fn soft_wrapped_lines(&self) -> Vec<crate::text::SoftWrappedLine> {
        crate::text::wrap_shaped_text_in(
            self.spec.font_family,
            self.model.value(),
            self.spec.font_size,
            self.text_area_width(),
        )
    }
    /// Hit-tests `(x, y)` in visual soft-wrapped layout coordinates and updates the editor selection/caret.
    pub(crate) fn hit_soft_wrapped(&mut self, x: f32, y: f32, extend: bool) {
        self.semantic_revision = next_semantic_revision();
        self.manual_scroll = false;
        self.preferred_x = None;
        self.phase = 0.;
        self.dirty = true;
        let lx = x - self.spec.bounds[0] - self.gutter_width();
        let ly = y - self.spec.bounds[1] - self.top() + self.offset[1];
        let target = crate::text::hit_wrapped_text_in(
            self.spec.font_family,
            self.model.value(),
            self.spec.font_size,
            self.text_area_width(),
            self.line_height(),
            lx,
            ly,
        );
        let anchor = if extend { self.model.anchor() } else { target };
        let _ = self.model.set_selection(anchor, target);
    }
}

fn is_code_keyword(word: &str) -> bool {
    matches!(
        word,
        "match"
            | "foreach"
            | "yield"
            | "continue"
            | "break"
            | "fn"
            | "return"
            | "ret"
            | "struct"
            | "trait"
            | "impl"
            | "type"
            | "Self"
            | "with"
            | "int"
            | "f32"
            | "f64"
            | "str"
            | "Geometry"
            | "in"
            | "by"
            | "count"
            | "where"
            | "validate"
            | "param"
            | "range"
            | "show"
            | "module"
            | "function"
            | "let"
            | "each"
            | "for"
            | "if"
            | "else"
            | "assert"
            | "echo"
            | "include"
            | "use"
            | "true"
            | "false"
            | "undef"
    )
}

/// Markdown token colors via `themoretheless-tokenizer-markdown` (lossless, full-document
/// lexer so front matter and fenced code are recognised across lines).
fn markdown_color(kind: MarkdownKind, default: [u8; 4]) -> [u8; 4] {
    const ACCENT: [u8; 4] = [0xf2, 0x85, 0x3a, 255];
    const WARM: [u8; 4] = [0xff, 0xac, 0x72, 255];
    const TEXT: [u8; 4] = [0xef, 0xec, 0xe4, 255];
    const SOFT: [u8; 4] = [0xd6, 0xd0, 0xc4, 255];
    const MUTED: [u8; 4] = [0x8f, 0x89, 0x7d, 255];
    const CODE: [u8; 4] = [0x9f, 0xd0, 0xa8, 255];
    const LINK: [u8; 4] = [0x7a, 0xb8, 0xf5, 255];
    const WARN: [u8; 4] = [0xe6, 0xb9, 0x6d, 255];
    match kind {
        MarkdownKind::HeadingMarker
        | MarkdownKind::SetextUnderline
        | MarkdownKind::ListMarker
        | MarkdownKind::ThematicBreak => ACCENT,
        MarkdownKind::HeadingText => WARM,
        MarkdownKind::Strong | MarkdownKind::Emphasis | MarkdownKind::Strikethrough => TEXT,
        MarkdownKind::CodeSpan | MarkdownKind::CodeBlockLine | MarkdownKind::FenceInfo => CODE,
        MarkdownKind::CodeFenceMarker
        | MarkdownKind::TablePipe
        | MarkdownKind::TableDelimiter
        | MarkdownKind::FrontMatterDelimiter
        | MarkdownKind::BlockquoteMarker => MUTED,
        MarkdownKind::FrontMatter => SOFT,
        MarkdownKind::LinkLabel
        | MarkdownKind::LinkDestination
        | MarkdownKind::LinkText
        | MarkdownKind::Autolink
        | MarkdownKind::EmailAutolink
        | MarkdownKind::FootnoteRef
        | MarkdownKind::FootnoteDefinitionLabel => LINK,
        MarkdownKind::ImageMarker | MarkdownKind::HtmlBlock | MarkdownKind::HtmlInline => WARN,
        MarkdownKind::Punctuation => [0x9b, 0x96, 0x8e, 255],
        _ => default,
    }
}

fn markdown_spans(value: &str, default: [u8; 4]) -> Vec<(std::ops::Range<usize>, [u8; 4])> {
    let parsed = parse_markdown(value);
    let mut out: Vec<(std::ops::Range<usize>, [u8; 4])> = Vec::new();
    let mut push = |range: std::ops::Range<usize>, color: [u8; 4]| {
        if range.is_empty() {
            return;
        }
        if let Some((prev_range, prev_color)) = out.last_mut() {
            if *prev_color == color && prev_range.end == range.start {
                prev_range.end = range.end;
                return;
            }
        }
        out.push((range, color));
    };
    for token in parsed.lexed().tokens() {
        let range = token.span.start..token.span.end;
        let color = if token.has_error() {
            [0xf8, 0x5b, 0x4d, 255]
        } else {
            markdown_color(token.kind, default)
        };
        push(range, color);
    }
    out
}

fn markdown_row_spans(
    all: &[(std::ops::Range<usize>, [u8; 4])],
    start: usize,
    len: usize,
    default: [u8; 4],
) -> Vec<(std::ops::Range<usize>, [u8; 4])> {
    let end = start + len;
    let mut out: Vec<(std::ops::Range<usize>, [u8; 4])> = Vec::new();
    let mut push = |range: std::ops::Range<usize>, color: [u8; 4]| {
        if range.is_empty() {
            return;
        }
        if let Some((prev_range, prev_color)) = out.last_mut() {
            if *prev_color == color && prev_range.end == range.start {
                prev_range.end = range.end;
                return;
            }
        }
        out.push((range, color));
    };
    let mut at = start;
    for (range, color) in all {
        if range.end <= start {
            continue;
        }
        if range.start >= end {
            break;
        }
        let a = range.start.max(start);
        let b = range.end.min(end);
        if a > at {
            push(at - start..a - start, default);
            at = a;
        }
        if b > a {
            push(a - start..b - start, *color);
            at = b;
        }
    }
    if at < end {
        push(at - start..len, default);
    }
    out
}

fn tokenize_code_line(
    line: &str,
    default_color: [u8; 4],
    in_block_comment: &mut bool,
) -> Vec<(std::ops::Range<usize>, [u8; 4])> {
    const COMMENT: [u8; 4] = [0x7c, 0x77, 0x6f, 255];
    const KEYWORD: [u8; 4] = [0x7a, 0xb8, 0xf5, 255];
    const LITERAL: [u8; 4] = [0x9f, 0xd0, 0xa8, 255];
    const FUNCTION: [u8; 4] = [0xe6, 0xc0, 0x7b, 255];
    const PROPERTY: [u8; 4] = [0xeb, 0xb0, 0x67, 255];
    const OPERATOR: [u8; 4] = [0x9b, 0x96, 0x8e, 255];

    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out: Vec<(std::ops::Range<usize>, [u8; 4])> = Vec::new();
    let mut push = |range: std::ops::Range<usize>, color: [u8; 4]| {
        if range.is_empty() {
            return;
        }
        if let Some((prev_range, prev_color)) = out.last_mut() {
            if *prev_color == color && prev_range.end == range.start {
                prev_range.end = range.end;
                return;
            }
        }
        out.push((range, color));
    };

    let mut i = 0;
    while i < len {
        if *in_block_comment {
            if let Some(rel) = line[i..].find("*/") {
                let end = i + rel + 2;
                push(i..end, COMMENT);
                *in_block_comment = false;
                i = end;
            } else {
                push(i..len, COMMENT);
                return out;
            }
            continue;
        }

        let b = bytes[i];
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            push(i..len, COMMENT);
            break;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            if let Some(rel) = line[i + 2..].find("*/") {
                let end = i + 2 + rel + 2;
                push(i..end, COMMENT);
                i = end;
            } else {
                *in_block_comment = true;
                push(i..len, COMMENT);
                break;
            }
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(len);
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            let rest = line[i..].trim_start_matches([' ', '\t']);
            let color = if rest.starts_with(':') {
                PROPERTY
            } else {
                LITERAL
            };
            push(start..i, color);
            continue;
        }
        if b.is_ascii_digit() || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            if b == b'.' {
                i += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            } else {
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i < len && bytes[i] == b'.' && !(i + 1 < len && bytes[i + 1] == b'.') {
                    i += 1;
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            if i < len && matches!(bytes[i], b'e' | b'E') {
                let mut exp = i + 1;
                if exp < len && matches!(bytes[exp], b'+' | b'-') {
                    exp += 1;
                }
                if exp < len && bytes[exp].is_ascii_digit() {
                    i = exp + 1;
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            for unit in ["deg", "rad", "mm", "cm", "in", "m"] {
                if line[i..].starts_with(unit) {
                    let after = i + unit.len();
                    let boundary = after == len
                        || !(bytes[after].is_ascii_alphanumeric()
                            || bytes[after] == b'_'
                            || bytes[after] == b'$');
                    if boundary {
                        i = after;
                        break;
                    }
                }
            }
            push(start..i, LITERAL);
            continue;
        }
        if b.is_ascii_alphabetic()
            || b == b'_'
            || (b == b'$'
                && i + 1 < len
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_'))
            || (b == b'@'
                && i + 1 < len
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_'))
        {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'$')) {
                i += 1;
            }
            let word = &line[start..i];
            let rest = line[i..].trim_start_matches([' ', '\t']);
            let prev_non_space = line.as_bytes()[..start]
                .iter()
                .rev()
                .find(|&&c| c != b' ' && c != b'\t')
                .copied();
            let is_named_arg = rest.starts_with(':') && !rest.starts_with("::");
            let color = if word.starts_with('@') || (!is_named_arg && is_code_keyword(word)) {
                KEYWORD
            } else if rest.starts_with('(') {
                FUNCTION
            } else if ((rest.starts_with('=')
                && !rest.starts_with("==")
                && !rest.starts_with("=>"))
                && prev_non_space != Some(b'.'))
                || (is_named_arg && prev_non_space != Some(b'.'))
            {
                PROPERTY
            } else {
                default_color
            };
            push(start..i, color);
            continue;
        }
        if line[i..].starts_with("..<") {
            push(i..i + 3, OPERATOR);
            i += 3;
            continue;
        }
        if line[i..].starts_with("..") || line[i..].starts_with("=>") {
            push(i..i + 2, OPERATOR);
            i += 2;
            continue;
        }
        if matches!(
            b,
            b'+' | b'-'
                | b'*'
                | b'/'
                | b'%'
                | b'='
                | b'!'
                | b'<'
                | b'>'
                | b'?'
                | b':'
                | b'&'
                | b'|'
                | b'^'
        ) {
            let start = i;
            i += 1;
            while i < len
                && matches!(
                    bytes[i],
                    b'+' | b'-'
                        | b'*'
                        | b'/'
                        | b'%'
                        | b'='
                        | b'!'
                        | b'<'
                        | b'>'
                        | b'?'
                        | b':'
                        | b'&'
                        | b'|'
                        | b'^'
                )
            {
                i += 1;
            }
            push(start..i, OPERATOR);
            continue;
        }
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        push(i..i + ch_len, default_color);
        i += ch_len;
    }
    out
}
fn rect(x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) -> Content {
    Content::Shape {
        points: vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
        color,
    }
}

#[cfg(test)]
mod animation_tests;

#[cfg(test)]
mod semantic_epoch_tests;

#[cfg(test)]
mod markdown_highlight_tests {
    use super::*;

    const DEFAULT: [u8; 4] = [0xc9, 0xc3, 0xb7, 255];

    #[test]
    fn markdown_spans_cover_utf8_source_and_color_constructs() {
        let src = "---\nname: demo\n---\n\n# Заголовок\n\n- `code` и **bold**\n";
        let spans = markdown_spans(src, DEFAULT);
        assert_eq!(spans.first().expect("spans").0.start, 0);
        let mut end = 0;
        for (range, _) in &spans {
            assert_eq!(range.start, end, "spans must be contiguous");
            end = range.end;
        }
        assert_eq!(end, src.len(), "spans must cover the whole UTF-8 source");
        let color_at = |needle: &str| {
            let at = src.find(needle).unwrap();
            spans
                .iter()
                .find(|(range, _)| range.contains(&at))
                .expect("span at needle")
                .1
        };
        assert_eq!(color_at("#"), [0xf2, 0x85, 0x3a, 255]);
        assert_eq!(color_at("`code`"), [0x9f, 0xd0, 0xa8, 255]);
        assert_eq!(color_at("**bold**"), [0xef, 0xec, 0xe4, 255]);
    }
}
