use super::{Duration, FigApp, Instant, TextEdit, Workspace, json, tr};
use egui::text::{CCursor, CCursorRange};
#[derive(Default)]
pub(super) struct Tools {
    pub filter: String,
    pub jump: Option<usize>,
    cursor: Option<usize>,
    pub find: String,
    replace: String,
    line: String,
    next: usize,
    checked: Option<Instant>,
    external: bool,
}
impl Tools {
    pub fn reset(&mut self) {
        self.cursor = None;
        self.next = 0;
        self.checked = None;
        self.external = false;
    }
}
fn locate(text: &str, needle: &str, next: usize) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let start = text.get(next..).and_then(|rest| rest.find(needle)).map(|n| n + next).or_else(|| text.find(needle))?;
    Some((start, start + needle.len()))
}
fn watch(w: &mut Workspace, app: &mut FigApp, ui: &mut egui::Ui, path: &str) {
    ui.ctx().request_repaint_after(Duration::from_secs(2));
    if w.tools.checked.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
        return;
    }
    w.tools.checked = Some(Instant::now());
    let Some(file) = w.file.clone() else { return };
    match app.session.execute("project.read", &json!({"path":path,"file":file})) {
        Ok(v) => {
            let disk = v["text"].as_str().unwrap_or_default();
            w.tools.external = disk != w.saved;
            if w.tools.external && w.text == w.saved {
                w.built = None;
                w.saved = disk.into();
                w.text = w.saved.clone();
                w.tools.external = false;
                w.status = tr("Reloaded changes from disk").into();
            }
        }
        Err(e) => {
            w.error = Some(e.to_string());
            w.tools.external = true;
        }
    }
}
pub(super) fn editor(w: &mut Workspace, app: &mut FigApp, ui: &mut egui::Ui, path: &str, readonly: bool) {
    watch(w, app, ui, path);
    if w.tools.external {
        ui.colored_label(
            crate::theme::Tokens::get(ui.ctx()).warning,
            tr("File changed outside Cami. Copy your edits before discarding and reloading."),
        );
    }
    let mut range = w.tools.jump.take().map(|n| {
        let i = w.text.split_inclusive(char::from(10)).take(n.saturating_sub(1)).map(str::len).sum();
        (i, i)
    });
    if !readonly
        && range.is_none()
        && let Some(at) = w.tools.cursor
    {
        range = complete(ui, &mut w.text, at);
    }
    if w.studio.find {
        let t = &mut w.tools;
        ui.horizontal_wrapped(|ui| {
            if ui.add(TextEdit::singleline(&mut t.find).desired_width(120.).hint_text(tr("Find"))).changed() {
                t.next = 0;
            }
            if ui.button(tr("Find next")).clicked() {
                range = locate(&w.text, &t.find, t.next);
                t.next = range.map_or(0, |(_, end)| end);
            }
            if !t.find.is_empty() {
                ui.label(w.text.matches(&t.find).count().to_string());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(TextEdit::singleline(&mut t.replace).desired_width(120.).hint_text(tr("Replace")));
            if ui.add_enabled(!readonly && !t.find.is_empty(), egui::Button::new(tr("Replace all"))).clicked() {
                let count = w.text.matches(&t.find).count();
                if count.saturating_mul(t.replace.len().saturating_sub(t.find.len())) + w.text.len() <= 2 * 1024 * 1024 {
                    w.text = w.text.replace(&t.find, &t.replace);
                    t.next = 0;
                } else {
                    w.error = Some("2 MiB".into());
                }
            }
            ui.add(TextEdit::singleline(&mut t.line).desired_width(48.).hint_text(tr("Line")));
            if ui.button(tr("Go to line")).clicked()
                && let Ok(line) = t.line.parse::<usize>()
                && line > 0
            {
                let start = w.text.split_inclusive('\n').take(line - 1).map(str::len).sum();
                range = Some((start, start));
            }
        });
    }
    let id = ui.make_persistent_id(("site_source", path, &w.file));
    egui::ScrollArea::both().id_salt(id).max_height(ui.available_height().max(120.)).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            let lines = w.text.bytes().filter(|b| *b == b'\n').count() + 1;
            let size = egui::TextStyle::Monospace.resolve(ui.style());
            let h = ui.fonts_mut(|f| f.row_height(&size));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(52., h * lines as f32), egui::Sense::hover());
            let first = ((ui.clip_rect().top() - rect.top()) / h) as usize;
            for n in first..lines.min(first + 2 + (ui.clip_rect().height() / h) as usize) {
                ui.painter().text(
                    rect.right_top() + egui::vec2(0., 4. + h * n as f32),
                    egui::Align2::RIGHT_TOP,
                    (n + 1).to_string(),
                    size.clone(),
                    ui.visuals().weak_text_color(),
                );
            }
            let mut output = TextEdit::multiline(&mut w.text)
                .id(id)
                .code_editor()
                .layouter(&mut highlight)
                .desired_rows(18)
                .desired_width(f32::INFINITY)
                .interactive(!readonly)
                .show(ui);
            w.tools.cursor = output.cursor_range.filter(|r| r.is_empty()).map(|r| r.primary.index.0);
            if let Some((start, end)) = range
                && let Some(prefix) = w.text.get(..start)
                && let Some(found) = w.text.get(start..end)
            {
                let a = prefix.chars().count();
                let cursor = CCursorRange::two(CCursor::new(a), CCursor::new(a + found.chars().count()));
                output.state.cursor.set_char_range(Some(cursor));
                output.state.store(ui.ctx(), id);
                output.response.request_focus();
                ui.scroll_to_rect(output.galley.pos_from_cursor(cursor.primary).translate(output.galley_pos.to_vec2()), Some(egui::Align::Center));
            }
        });
    });
}
#[test]
fn unicode_search_wraps_after_the_last_match() {
    let text = "é中é中";
    let (_, end) = locate(text, "中", 0).unwrap();
    assert_eq!(locate(text, "中", end).unwrap().1, text.len());
    assert_eq!(locate(text, "中", text.len()), locate(text, "中", 0));
}

fn highlight(ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _width: f32) -> std::sync::Arc<egui::Galley> {
    let text = buffer.as_str();
    let t = crate::theme::Tokens::get(ui.ctx());
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let mut start = 0;
    if text.len() < 150_000 {
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if !c.is_ascii_alphabetic() && c != '_' {
                continue;
            }
            while chars.peek().is_some_and(|(_, c)| c.is_ascii_alphanumeric() || *c == '_') {
                chars.next();
            }
            let end = chars.peek().map_or(text.len(), |(i, _)| *i);
            let color = match &text[i..end] {
                "export" | "default" | "import" | "from" | "function" | "const" | "let" | "return" | "if" | "else" | "async" | "await" | "type"
                | "interface" | "class" | "new" | "true" | "false" | "null" => t.component,
                "div" | "span" | "button" | "section" | "img" | "main" | "header" | "footer" | "className" | "string" | "number" | "boolean" => {
                    t.accent_text
                }
                _ => continue,
            };
            job.append(&text[start..i], 0., egui::TextFormat::simple(font.clone(), t.text));
            job.append(&text[i..end], 0., egui::TextFormat::simple(font.clone(), color));
            start = end;
        }
    }
    job.append(&text[start..], 0., egui::TextFormat::simple(font, t.text));
    ui.fonts_mut(|f| f.layout_job(job))
}

fn candidates(text: &str, at: usize) -> Option<(usize, Vec<String>)> {
    if text.len() > 180_000 {
        return None;
    }
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    let separator = |c: char| !c.is_alphanumeric() && c != '_';
    let prefix = text[..byte].rsplit(separator).next()?;
    if prefix.len() < 3 || text[byte..].starts_with(|c: char| !separator(c)) {
        return None;
    }
    let common = "function export import default const interface return string number boolean className onClick useState useEffect useRef useMemo useCallback display position backgroundColor alignItems justifyContent flexDirection";
    let mut words = Vec::new();
    for name in common.split_whitespace().chain(text.split(separator)) {
        if name.starts_with(prefix) && name.len() > prefix.len() && name.len() < 36 && !words.contains(&name) {
            words.push(name);
        }
        if words.len() == 4 {
            break;
        }
    }
    Some((byte - prefix.len(), words.into_iter().map(str::to_string).collect()))
}
fn complete(ui: &mut egui::Ui, text: &mut String, at: usize) -> Option<(usize, usize)> {
    let (start, words) = candidates(text, at)?;
    let mut range = None;
    if !words.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.weak(tr("Suggestions"));
            for word in words {
                if ui.small_button(&word).clicked() {
                    let end = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
                    text.replace_range(start..end, &word);
                    let next = start + word.len();
                    range = Some((next, next));
                }
            }
        });
    }
    range
}
#[test]
fn complete_after_non_ascii_text() {
    let (start, list) = candidates("á useS", 6).unwrap();
    assert_eq!(start, "á ".len());
    assert!(list.iter().any(|s| s == "useState"));
}
