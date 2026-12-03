use super::super::*;
use crate::profiles::{
    manager::{choose_file, Store},
    topology_key, Layout,
};
use std::{cell::Cell, io};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow,
    ImmSetCompositionWindow, CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_POINT, COMPOSITIONFORM,
    GCS_COMPSTR,
};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Act {
    Select(String),
    EditName,
    Add,
    Apply,
    Update,
    Delete,
    Bind,
    Unbind,
    Import,
    Export,
    Confirm,
    Cancel,
}

enum Confirmation {
    Update {
        name: String,
        expected: Layout,
    },
    Delete {
        name: String,
        expected: Layout,
    },
    Import {
        name: String,
        expected: Layout,
        imported: Layout,
    },
    Bind {
        key: String,
        previous: String,
        name: String,
    },
}

impl Confirmation {
    fn text(&self, zh: bool) -> String {
        match (self, zh) {
            (Self::Update { name, .. }, true) => format!("用当前任务栏布局覆盖“{name}”？"),
            (Self::Update { name, .. }, false) => {
                format!("Replace “{name}” with the current taskbar layout?")
            }
            (Self::Delete { name, .. }, true) => format!("删除“{name}”及其所有屏幕绑定？"),
            (Self::Delete { name, .. }, false) => {
                format!("Delete “{name}” and its display assignments?")
            }
            (Self::Import { name, .. }, true) => format!("用导入的文件覆盖现有布局“{name}”？"),
            (Self::Import { name, .. }, false) => {
                format!("Replace “{name}” with the imported layout?")
            }
            (Self::Bind { previous, name, .. }, true) => {
                format!("将这组屏幕的自动布局从“{previous}”改为“{name}”？")
            }
            (Self::Bind { previous, name, .. }, false) => {
                format!("Change the layout for these displays from “{previous}” to “{name}”?")
            }
        }
    }
}

fn local(zh: bool, cn: &'static str, en: &'static str) -> &'static str {
    if zh {
        cn
    } else {
        en
    }
}

#[derive(Default)]
pub(crate) struct ProfilePage {
    store: Store,
    selected: Option<String>,
    topology: Option<String>,
    display_count: usize,
    #[cfg(test)]
    fixture: bool,
    name: String,
    caret: usize,
    anchor: usize,
    editing: bool,
    dragging_name: bool,
    visible_start: Cell<usize>,
    edit_rect: Cell<Option<HitRect>>,
    ime_point: Cell<Option<(f32, f32)>>,
    confirmation: Option<Confirmation>,
    feedback: Option<(bool, String)>,
}

impl ProfilePage {
    pub(crate) fn open(&mut self, cfg: &Config) {
        self.leave();
        if let Err(e) = self.store.reload() {
            self.feedback = Some((true, e.to_string()));
        }
        let active = Layout::capture(cfg);
        let matched = self
            .store
            .entries()
            .find(|(_, layout)| **layout == active)
            .map(|(n, _)| n.to_owned());
        self.selected = matched
            .or_else(|| self.selected.take().filter(|n| self.store.get(n).is_some()))
            .or_else(|| self.store.entries().next().map(|(n, _)| n.to_owned()));
        self.refresh_displays();
    }

    pub(crate) fn refresh_displays(&mut self) {
        #[cfg(test)]
        if self.fixture {
            return;
        }
        let monitors = enumerate_monitors();
        self.display_count = monitors.len();
        self.topology = topology_key(&monitors);
    }

    pub(crate) fn leave(&mut self) {
        self.sync_focus(false);
        self.confirmation = None;
        self.feedback = None;
        self.name.clear();
        self.caret = 0;
        self.anchor = 0;
    }

    pub(crate) fn has_confirmation(&self) -> bool {
        self.confirmation.is_some()
    }
    pub(crate) fn is_editing(&self) -> bool {
        self.editing
    }

    pub(crate) fn has_name(&self) -> bool {
        !self.name.trim().is_empty()
    }

    pub(crate) fn sync_focus(&mut self, is_name: bool) {
        self.editing = is_name && self.confirmation.is_none();
        if !self.editing {
            self.dragging_name = false;
            self.anchor = self.caret;
            self.ime_point.set(None);
        }
    }

    pub(crate) fn place_ime(&self, hwnd: HWND, scale: f32) {
        let Some((x, y)) = self.ime_point.get().filter(|_| self.editing) else {
            return;
        };
        unsafe {
            let context = ImmGetContext(hwnd);
            if context.0.is_null() {
                return;
            }
            let point = POINT {
                x: (x * scale).round() as i32,
                y: (y * scale).round() as i32,
            };
            let _ = ImmSetCompositionWindow(
                context,
                &COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: point,
                    ..Default::default()
                },
            );
            let _ = ImmSetCandidateWindow(
                context,
                &CANDIDATEFORM {
                    dwStyle: CFS_CANDIDATEPOS,
                    ptCurrentPos: point,
                    ..Default::default()
                },
            );
            let _ = ImmReleaseContext(hwnd, context);
        }
    }

    pub(crate) fn set_name(&mut self, value: &str) {
        self.name = value.chars().filter(|c| !c.is_control()).take(64).collect();
        self.caret = self.name.len();
        self.anchor = self.caret;
        self.visible_start.set(0);
    }

    fn first_visible(&self, engine: &RenderEngine, width: f32) -> usize {
        // Keep the viewport stable when the caret moves within the currently visible text.
        let mut start = self.visible_start.get().min(self.caret);
        while !self.name.is_char_boundary(start) {
            start -= 1;
        }
        while start < self.caret
            && engine.measure_text_width(
                &self.name[start..self.caret],
                &engine.fonts.caption_left,
                8192.,
                30.,
            ) > width - 3.
        {
            start += self.name[start..].chars().next().unwrap().len_utf8();
        }
        self.visible_start.set(start);
        start
    }

    pub(crate) fn dragging_name(&self) -> bool {
        self.dragging_name
    }

    pub(crate) fn begin_name_selection(
        &mut self,
        x: f32,
        rect: HitRect,
        extend: bool,
        engine: &RenderEngine,
    ) {
        self.sync_focus(true);
        self.dragging_name = true;
        self.edit_rect.set(Some(rect));
        self.move_name_selection(x, engine);
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub(crate) fn end_name_selection(&mut self) {
        self.dragging_name = false;
    }

    pub(crate) fn move_name_selection(&mut self, x: f32, engine: &RenderEngine) {
        let Some(rect) = self.edit_rect.get().filter(|_| self.dragging_name) else {
            return;
        };
        let inner = (rect.w - 18.).max(1.);
        let start = self.first_visible(engine, inner);
        let offset = x - rect.x - 8.;
        if self.name.is_empty() || (offset <= 0. && start == 0) {
            self.caret = start;
            return;
        }
        if offset < 0. {
            let next = self.name[..start]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i);
            self.caret = next;
            self.visible_start.set(next);
            return;
        }
        if start == self.name.len() {
            self.caret = start;
            return;
        }
        // Use the shaping engine's cluster boundaries for non-Latin and surrogate-pair text.
        let shown = &self.name[start..];
        let wide: Vec<u16> = shown.encode_utf16().collect();
        unsafe {
            let Ok(layout) = engine.dwrite_factory.CreateTextLayout(
                &wide,
                &engine.fonts.caption_left,
                8192.,
                30.,
            ) else {
                return;
            };
            let (mut trailing, mut inside, mut hit) = Default::default();
            if layout
                .HitTestPoint(offset, 15., &mut trailing, &mut inside, &mut hit)
                .is_err()
            {
                return;
            }
            let mut remaining = hit.textPosition + if trailing.as_bool() { hit.length } else { 0 };
            let mut bytes = start;
            for ch in shown.chars() {
                if remaining < ch.len_utf16() as u32 {
                    break;
                }
                remaining -= ch.len_utf16() as u32;
                bytes += ch.len_utf8();
            }
            self.caret = bytes;
        }
    }

    fn replace_selection(&mut self, value: &str) {
        let (start, end) = (self.caret.min(self.anchor), self.caret.max(self.anchor));
        let available = 64 - (self.name.chars().count() - self.name[start..end].chars().count());
        let insert: String = value
            .chars()
            .filter(|c| !c.is_control())
            .take(available)
            .collect();
        self.name.replace_range(start..end, &insert);
        self.caret = start + insert.len();
        self.anchor = self.caret;
    }

    pub(crate) fn input_char(&mut self, ch: char) -> bool {
        if !self.editing || ch.is_control() {
            return false;
        }
        self.replace_selection(ch.encode_utf8(&mut [0; 4]));
        true
    }

    pub(crate) fn input_key(&mut self, vk: u16, hwnd: HWND, _lang: Lang) -> bool {
        if vk == 0x1B && self.confirmation.take().is_some() {
            return true;
        }
        if !self.editing {
            return false;
        }
        if vk == 0x0D
            && unsafe {
                let context = ImmGetContext(hwnd);
                let composing = !context.0.is_null()
                    && ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0) > 0;
                if !context.0.is_null() {
                    let _ = ImmReleaseContext(hwnd, context);
                }
                composing
            }
        {
            return true;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift =
            unsafe { GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT.0 as i32) }
                < 0;
        let prev = self.name[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.caret
            + self.name[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match (ctrl, vk) {
            (_, 0x09 | 0x21 | 0x22 | 0x75) => {
                self.sync_focus(false);
                return false;
            }
            (_, 0x1B) => self.sync_focus(false),
            (_, 0x0D) => {
                if self.has_name() {
                    self.sync_focus(false);
                }
            }
            (true, 0x41) => {
                self.anchor = 0;
                self.caret = self.name.len();
            }
            (true, 0x56) => {
                if let Some(text) = read_text_from_clipboard(hwnd) {
                    self.replace_selection(&text);
                }
            }
            (true, 0x43 | 0x58) => {
                let range = self.caret.min(self.anchor)..self.caret.max(self.anchor);
                if !range.is_empty()
                    && copy_text_to_clipboard(hwnd, &self.name[range])
                    && vk == 0x58
                {
                    self.replace_selection("");
                }
            }
            (false, 0x08 | 0x2E) => {
                if self.caret == self.anchor {
                    self.anchor = if vk == 0x08 { prev } else { next };
                }
                self.replace_selection("");
            }
            (_, 0x24 | 0x23 | 0x25 | 0x27) => {
                self.caret = match vk {
                    0x24 => 0,
                    0x23 => self.name.len(),
                    0x25 if !shift && self.caret != self.anchor => self.caret.min(self.anchor),
                    0x27 if !shift && self.caret != self.anchor => self.caret.max(self.anchor),
                    0x25 => prev,
                    _ => next,
                };
                if !shift {
                    self.anchor = self.caret;
                }
            }
            (true, _) => {
                self.sync_focus(false);
                return false;
            }
            // The window procedure translates printable/IME keys into WM_CHAR.
            (false, _) => {}
        }
        true
    }

    fn selection(&self) -> io::Result<(String, Layout)> {
        self.selected
            .as_ref()
            .and_then(|n| self.store.get(n).map(|l| (n.clone(), l.clone())))
            .ok_or_else(|| io::Error::other("Select a layout."))
    }

    fn bound(&self) -> Option<&str> {
        self.topology.as_deref().and_then(|k| self.store.bound(k))
    }

    pub(crate) fn report_apply_result(&mut self, ok: bool, lang: Lang) {
        let zh = lang == Lang::ZhCn;
        self.feedback = Some((
            !ok,
            if ok {
                local(zh, "已应用选中的布局。", "Layout applied.")
            } else {
                local(
                    zh,
                    "应用失败，已保留原布局。",
                    "Could not apply the layout. Your previous layout was kept.",
                )
            }
            .into(),
        ));
    }

    pub(crate) fn activate(
        &mut self,
        act: Act,
        hwnd: HWND,
        cfg: &Config,
        lang: Lang,
    ) -> SettingsSideEffect {
        if self.confirmation.is_some() && !matches!(act, Act::Confirm | Act::Cancel) {
            return SettingsSideEffect::None;
        }
        self.sync_focus(matches!(act, Act::EditName));
        match self.perform(act, hwnd, cfg, lang == Lang::ZhCn) {
            Ok(Some(layout)) => SettingsSideEffect::ApplyProfile(layout),
            Ok(None) => SettingsSideEffect::None,
            Err(err) => {
                self.feedback = Some((true, err.to_string()));
                SettingsSideEffect::None
            }
        }
    }

    fn perform(
        &mut self,
        act: Act,
        hwnd: HWND,
        cfg: &Config,
        zh: bool,
    ) -> io::Result<Option<Layout>> {
        self.feedback = None;
        if matches!(act, Act::EditName) {
            return Ok(None);
        }
        if matches!(act, Act::Cancel) {
            self.confirmation = None;
            return Ok(None);
        }
        self.store.reload()?;
        let current = || Layout::capture(&cfg.clone().sanitized());
        let status = match act {
            Act::Select(name) => {
                if self.store.get(&name).is_some() {
                    self.selected = Some(name);
                }
                return Ok(None);
            }
            Act::Add => {
                let name = self.name.trim().to_owned();
                self.store.add(name.clone(), current())?;
                self.selected = Some(name);
                self.set_name("");
                local(zh, "已保存当前布局。", "Current layout saved.")
            }
            Act::Apply => return Ok(Some(self.selection()?.1)),
            Act::Update | Act::Delete => {
                let (name, expected) = self.selection()?;
                self.confirmation = Some(if matches!(act, Act::Update) {
                    Confirmation::Update { name, expected }
                } else {
                    Confirmation::Delete { name, expected }
                });
                return Ok(None);
            }
            Act::Import => {
                let Some(file) = choose_file(hwnd, false, zh)? else {
                    return Ok(None);
                };
                let (name, layout) = Store::import(&file)?;
                self.import_layout(name, layout)?;
                if self.has_confirmation() {
                    return Ok(None);
                }
                local(zh, "已导入布局。", "Layout imported.")
            }
            Act::Export => {
                let name = self.selection()?.0;
                let Some(file) = choose_file(hwnd, true, zh)? else {
                    return Ok(None);
                };
                self.store.export(&name, &file)?;
                local(zh, "已导出选中的布局。", "Selected layout exported.")
            }
            Act::Bind | Act::Unbind => {
                self.refresh_displays();
                let key = self.topology.clone().ok_or_else(|| {
                    io::Error::other(local(
                        zh,
                        "当前无法识别屏幕。",
                        "Current displays unavailable.",
                    ))
                })?;
                let previous = self.bound().map(str::to_owned);
                if matches!(act, Act::Bind) {
                    let name = self.selection()?.0;
                    if let Some(prior) = previous.as_ref().filter(|p| p.as_str() != name) {
                        self.confirmation = Some(Confirmation::Bind {
                            key,
                            previous: prior.clone(),
                            name,
                        });
                        return Ok(None);
                    }
                    self.store.bind(&key, previous.as_deref(), Some(&name))?;
                    local(zh,"下次连接此屏幕组合或启动时自动应用。","Batten will apply this layout at startup or when these displays reconnect.")
                } else {
                    self.store.bind(&key, previous.as_deref(), None)?;
                    local(zh, "已解除屏幕绑定。", "Display assignment removed.")
                }
            }
            Act::Confirm => {
                let Some(request) = self.confirmation.take() else {
                    return Ok(None);
                };
                match request {
                    Confirmation::Update { name, expected } => {
                        self.store
                            .replace_or_remove(&name, &expected, Some(current()))?;
                        local(zh, "已覆盖选中的布局。", "Selected layout updated.")
                    }
                    Confirmation::Delete { name, expected } => {
                        self.store.replace_or_remove(&name, &expected, None)?;
                        self.selected = self.store.entries().next().map(|(n, _)| n.to_owned());
                        local(zh, "已删除布局。", "Layout deleted.")
                    }
                    Confirmation::Import {
                        name,
                        expected,
                        imported,
                    } => {
                        self.store
                            .replace_or_remove(&name, &expected, Some(imported))?;
                        self.selected = Some(name);
                        local(zh, "已导入布局。", "Layout imported.")
                    }
                    Confirmation::Bind {
                        key,
                        previous,
                        name,
                    } => {
                        self.refresh_displays();
                        if self.topology.as_deref() != Some(&key) {
                            return Err(io::Error::other(local(
                                zh,
                                "屏幕组合已改变，请重新绑定。",
                                "Displays changed. Assign the layout again.",
                            )));
                        }
                        self.store.bind(&key, Some(&previous), Some(&name))?;
                        local(zh, "已更新屏幕绑定。", "Display assignment updated.")
                    }
                }
            }
            Act::EditName | Act::Cancel => unreachable!(),
        };
        self.feedback = Some((false, status.to_owned()));
        Ok(None)
    }

    fn import_layout(&mut self, name: String, layout: Layout) -> io::Result<()> {
        if let Some(name) = self.store.existing_name(&name) {
            self.confirmation = Some(Confirmation::Import {
                expected: self.store.get(&name).unwrap().clone(),
                name,
                imported: layout,
            });
        } else {
            self.store.add(name.clone(), layout)?;
            self.selected = Some(name);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn sample(lang: Lang, populated: bool) -> Self {
        let mut page = Self {
            store: Store::memory(),
            fixture: true,
            display_count: 2,
            topology: Some("sample".into()),
            ..Default::default()
        };
        if populated {
            let zh = lang == Lang::ZhCn;
            let name = local(zh, "双屏办公", "Dual-screen desk");
            let cfg = Config::default().sanitized();
            for (label, style, edge, height) in [
                (name, BarStyle::Windows11, BarEdge::Bottom, 48),
                (
                    local(zh, "专注写作", "Focus"),
                    BarStyle::FloatingDock,
                    BarEdge::Bottom,
                    44,
                ),
                (
                    local(zh, "演示", "Presentation"),
                    BarStyle::Windows11,
                    BarEdge::Top,
                    56,
                ),
            ] {
                let sample = Config {
                    bar_style: style,
                    bar_edge: edge,
                    bar_height: height,
                    ..cfg.clone()
                }
                .sanitized();
                page.store
                    .add(label.into(), Layout::capture(&sample))
                    .expect("valid sample layout");
            }
            page.store.bind("sample", None, Some(name)).unwrap();
            page.selected = Some(name.into());
        }
        page
    }
}

struct PageDraw<'a> {
    hits: &'a mut Vec<HitItem>,
    clip: (f32, f32),
    engine: &'a RenderEngine,
    dc: &'a ID2D1DeviceContext,
    fc: &'a FluentColors,
    hovered: Option<usize>,
    pressed: Option<usize>,
    zh: bool,
}

impl PageDraw<'_> {
    fn text(&self, cn: &'static str, en: &'static str) -> &'static str {
        local(self.zh, cn, en)
    }

    fn button_width(&self, label: &str) -> f32 {
        (self
            .engine
            .measure_text_width(label, &self.engine.fonts.caption_bold_center, 800., 32.)
            + 26.)
            .max(64.)
            .ceil()
    }

    fn button(&mut self, r: HitRect, label: &str, act: Act, style: ActionBtnStyle) {
        let state = SettingsWindow::item_state(self.hits.len(), self.hovered, self.pressed, false);
        SettingsWindow::draw_styled_action_btn(
            self.engine,
            self.dc,
            self.fc,
            r,
            label,
            style,
            state,
        );
        SettingsWindow::push_named_hit(
            self.hits,
            self.clip,
            r,
            SettingAct::Profile(act),
            label,
            Role::Button,
        );
    }

    fn button_flow(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        buttons: Vec<(&str, Act, ActionBtnStyle)>,
    ) -> f32 {
        let mut bx = x;
        let mut by = y;
        for (label, act, style) in buttons {
            let width = self.button_width(label).min(w);
            if bx > x && bx + width > x + w {
                bx = x;
                by += 38.;
            }
            self.button(HitRect::new(bx, by, width, 30.), label, act, style);
            bx += width + 7.;
        }
        by + 30.
    }

    fn card(&self, x: f32, y: f32, w: f32, h: f32) {
        SettingsWindow::draw_fluent_card(self.dc, x, y, w, h, self.fc);
    }

    fn line(&self, x: f32, y: f32, w: f32, text: &str) {
        draw_text(
            self.dc,
            text,
            &self.engine.fonts.body_bold_left,
            x,
            y,
            w,
            22.,
            self.fc.ink_primary,
        );
    }

    fn detail(&self, x: f32, y: f32, w: f32, text: &str, color: Rgba) -> f32 {
        let h = self
            .engine
            .measure_text_height(text, &self.engine.fonts.caption_wrap, w, 2000.)
            .ceil()
            .max(18.);
        draw_text(
            self.dc,
            text,
            &self.engine.fonts.caption_wrap,
            x,
            y,
            w,
            h + 2.,
            color,
        );
        h
    }

    fn display_card(&mut self, page: &ProfilePage, x: f32, y: &mut f32, w: f32) {
        let title = self.text("当前屏幕组合", "Current displays");
        let bound = page.bound();
        let unit = if page.display_count == 1 {
            "display"
        } else {
            "displays"
        };
        let description = match (self.zh, bound) {
            (true, Some(n)) => format!("{} 台显示器  ·  自动布局：{n}", page.display_count),
            (false, Some(n)) => format!("{} {unit}  ·  Automatic layout: {n}", page.display_count),
            (true, None) => format!("{} 台显示器  ·  尚未绑定布局", page.display_count),
            (false, None) => format!("{} {unit}  ·  No assigned layout", page.display_count),
        };
        let had_assignment = bound.is_some();
        let can_bind =
            page.topology.is_some() && page.selected.is_some() && bound != page.selected.as_deref();
        let text_x = x + 58.;
        let text_w = (w - 74.).max(30.);
        let dh = self
            .engine
            .measure_text_height(&description, &self.engine.fonts.caption_wrap, text_w, 2000.)
            .ceil()
            .max(18.);
        let stack = had_assignment && can_bind && w < 310.;
        let mut h = 52. + dh;
        if had_assignment || can_bind {
            h += if stack { 78. } else { 40. };
        }
        self.card(x, *y, w, h);
        fill_round_rect(
            self.dc,
            x + 14.,
            *y + 15.,
            32.,
            32.,
            6.,
            self.fc
                .accent
                .with_alpha(if self.fc.dark { 0.18 } else { 0.10 }),
        );
        draw_text(
            self.dc,
            "\u{E7F4}",
            &self.engine.fonts.icon_md,
            x + 14.,
            *y + 15.,
            32.,
            32.,
            self.fc.accent,
        );
        self.line(text_x, *y + 11., text_w, title);
        self.detail(
            text_x,
            *y + 36.,
            text_w,
            &description,
            self.fc.ink_secondary,
        );
        if can_bind || had_assignment {
            let mut buttons = Vec::new();
            if can_bind {
                buttons.push((
                    self.text("绑定选中布局", "Assign selected layout"),
                    Act::Bind,
                    ActionBtnStyle::Neutral,
                ));
            }
            if had_assignment {
                buttons.push((
                    self.text("解除绑定", "Remove assignment"),
                    Act::Unbind,
                    ActionBtnStyle::Neutral,
                ));
            }
            self.button_flow(x + 14., *y + 46. + dh, w - 28., buttons);
        }
        *y += h + 10.;
    }

    fn name_card(&mut self, page: &ProfilePage, x: f32, y: &mut f32, w: f32) {
        let save = self.text("保存", "Save");
        let b_width = self.button_width(save);
        let stack = w < 230.;
        self.card(x, *y, w, if stack { 126. } else { 86. });
        let title = self.text("保存当前布局", "Save current layout");
        self.line(x + 14., *y + 10., w - 28., title);
        let edit = HitRect::new(
            x + 14.,
            *y + 40.,
            if stack { w - 28. } else { w - 36. - b_width },
            32.,
        );
        let state = SettingsWindow::item_state(self.hits.len(), self.hovered, self.pressed, false);
        SettingsWindow::draw_fluent_btn(self.dc, edit, 4., self.fc, state);
        let label = self.text("布局名称", "Layout name");
        let inner = (edit.w - 18.).max(1.);
        let measure = |s: &str| {
            self.engine
                .measure_text_width(s, &self.engine.fonts.caption_left, 8192., 30.)
        };
        page.edit_rect.set(Some(edit));
        let start = page.first_visible(self.engine, inner);
        let tx = edit.x + 8.;
        let cx = tx + measure(&page.name[start..page.caret]);
        if page.editing {
            if page.anchor != page.caret {
                let ax = if page.anchor < start {
                    tx
                } else {
                    (tx + measure(&page.name[start..page.anchor])).min(tx + inner)
                };
                fill_rect(
                    self.dc,
                    ax.min(cx),
                    edit.y + 4.,
                    (ax - cx).abs(),
                    edit.h - 8.,
                    self.fc.accent.with_alpha(0.28),
                );
            }
            fill_rect(
                self.dc,
                edit.x + 2.,
                edit.y + edit.h - 2.,
                edit.w - 4.,
                2.,
                self.fc.accent,
            );
            fill_rect(
                self.dc,
                cx,
                edit.y + 7.,
                2.2,
                edit.h - 14.,
                self.fc.ink_primary,
            );
            page.ime_point.set(
                (edit.y >= self.clip.0 && edit.y + edit.h <= self.clip.1)
                    .then_some((cx, edit.y + edit.h)),
            );
        }
        let (shown, color) = if page.name.is_empty() {
            (label, self.fc.ink_secondary)
        } else {
            (&page.name[start..], self.fc.ink_primary)
        };
        crate::render::draw_text_clipped(
            self.dc,
            shown,
            &self.engine.fonts.caption_left,
            tx,
            edit.y,
            inner,
            edit.h,
            color,
        );
        SettingsWindow::push_named_hit(
            self.hits,
            self.clip,
            edit,
            SettingAct::Profile(Act::EditName),
            label,
            Role::Text(page.name.clone()),
        );
        let save_rect = if stack {
            HitRect::new(edit.x, edit.y + 39., b_width, 32.)
        } else {
            HitRect::new(edit.x + edit.w + 8., edit.y, b_width, 32.)
        };
        if page.name.trim().is_empty() {
            fill_round_rect(
                self.dc,
                save_rect.x,
                save_rect.y,
                save_rect.w,
                save_rect.h,
                5.,
                self.fc.ctrl_bg,
            );
            draw_text(
                self.dc,
                save,
                &self.engine.fonts.caption_bold_center,
                save_rect.x,
                save_rect.y,
                save_rect.w,
                save_rect.h,
                self.fc.ink_secondary,
            );
        } else {
            self.button(save_rect, save, Act::Add, ActionBtnStyle::Accent);
        }
        *y += if stack { 136. } else { 96. };
    }

    fn layout_row(
        &mut self,
        x: f32,
        y: &mut f32,
        w: f32,
        name: &str,
        layout: &Layout,
        selected: bool,
    ) {
        let name_w = (w - 58.).max(40.);
        let text_h = self
            .engine
            .measure_text_height(name, &self.engine.fonts.caption_wrap, name_w, 1500.)
            .ceil()
            .max(20.);
        let base = 42. + text_h;
        let buttons = vec![
            (
                self.text("应用", "Apply"),
                Act::Apply,
                ActionBtnStyle::Accent,
            ),
            (
                self.text("覆盖", "Update"),
                Act::Update,
                ActionBtnStyle::Neutral,
            ),
            (
                self.text("导出", "Export"),
                Act::Export,
                ActionBtnStyle::Neutral,
            ),
            (
                self.text("删除", "Delete"),
                Act::Delete,
                ActionBtnStyle::DangerSoft,
            ),
        ];
        let mut lines = 1;
        let mut row = 0.;
        for (s, _, _) in buttons.iter().filter(|_| selected) {
            let bw = self.button_width(s);
            if row > 0. && row + bw > w - 28. {
                row = 0.;
                lines += 1
            }
            row += bw + 7.;
        }
        let h = base
            + if selected {
                38. * lines as f32 + 4.
            } else {
                0.
            };
        if *y + h < self.clip.0 || *y > self.clip.1 {
            *y += h + 6.;
            return;
        }
        self.card(x, *y, w, h);
        let header = HitRect::new(x + 1., *y + 1., w - 2., base - 2.);
        let state = SettingsWindow::item_state(self.hits.len(), self.hovered, self.pressed, false);
        if selected || state != ControlVisualState::Rest {
            fill_round_rect(
                self.dc,
                header.x,
                header.y,
                header.w,
                header.h,
                5.,
                if selected {
                    self.fc.accent.with_alpha(0.075)
                } else {
                    self.fc.card_hover
                },
            );
        }
        if selected {
            fill_round_rect(self.dc, x + 1., *y + 15., 3., 25., 1.5, self.fc.accent);
        }
        let glyph = if selected { "\u{E73E}" } else { "\u{ECA5}" };
        draw_text(
            self.dc,
            glyph,
            &self.engine.fonts.icon_md,
            x + 12.,
            *y + 12.,
            26.,
            26.,
            if selected {
                self.fc.accent
            } else {
                self.fc.ink_secondary
            },
        );
        draw_text(
            self.dc,
            name,
            &self.engine.fonts.caption_wrap,
            x + 45.,
            *y + 9.,
            name_w,
            text_h + 2.,
            self.fc.ink_primary,
        );
        draw_text(
            self.dc,
            &layout.summary(self.zh),
            &self.engine.fonts.caption_left,
            x + 45.,
            *y + 11. + text_h,
            name_w,
            22.,
            self.fc.ink_secondary,
        );
        SettingsWindow::push_named_hit(
            self.hits,
            self.clip,
            header,
            SettingAct::Profile(Act::Select(name.into())),
            name,
            Role::Toggle(selected),
        );
        if selected {
            self.button_flow(x + 14., *y + base, w - 28., buttons);
        }
        *y += h + 6.;
    }
}

impl SettingsWindow {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::settings_ui) fn draw_profiles_page(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        lang: Lang,
        page: &ProfilePage,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let zh = lang == Lang::ZhCn;
        let mut d = PageDraw {
            hits,
            clip,
            engine,
            dc,
            fc,
            hovered,
            pressed,
            zh,
        };
        if let Some(confirm) = &page.confirmation {
            *y = y.max(clip.0 + 2.);
            let text = confirm.text(zh);
            let th = engine
                .measure_text_height(&text, &engine.fonts.caption_wrap, w - 30., 2000.)
                .ceil()
                .max(18.);
            d.card(x, *y, w, th + 100.);
            d.line(
                x + 15.,
                *y + 10.,
                w - 30.,
                d.text("确认变更", "Confirm change"),
            );
            d.detail(x + 15., *y + 38., w - 30., &text, fc.ink_primary);
            d.button_flow(
                x + 15.,
                *y + 49. + th,
                w - 30.,
                vec![
                    (
                        d.text("取消", "Cancel"),
                        Act::Cancel,
                        ActionBtnStyle::Neutral,
                    ),
                    (
                        d.text("确认", "Confirm"),
                        Act::Confirm,
                        if matches!(confirm, Confirmation::Delete { .. }) {
                            ActionBtnStyle::DangerSoft
                        } else {
                            ActionBtnStyle::Accent
                        },
                    ),
                ],
            );
            *y += th + 110.;
            return;
        }
        if let Some((error, message)) = &page.feedback {
            *y += d.detail(
                x + 3.,
                *y,
                w - 6.,
                message,
                if *error { fc.danger } else { fc.accent },
            ) + 10.;
        }
        d.display_card(page, x, y, w);
        d.name_card(page, x, y, w);
        let import = d.text("导入布局…", "Import layout…");
        let bw = d.button_width(import);
        let group = if zh {
            format!("已保存的布局（{}）", page.store.entries().len())
        } else {
            format!("Saved layouts ({})", page.store.entries().len())
        };
        d.line(x + 2., *y + 5., w - bw - 12., &group);
        d.button(
            HitRect::new(x + w - bw, *y, bw, 30.),
            import,
            Act::Import,
            ActionBtnStyle::Neutral,
        );
        *y += 39.;
        if page.store.entries().len() == 0 {
            let body = d.text(
                "输入名称保存当前任务栏布局，或导入已有的布局文件。",
                "Save your current taskbar layout above or import a layout file.",
            );
            let dh = engine
                .measure_text_height(body, &engine.fonts.caption_wrap, w - 28., 2000.)
                .ceil()
                .max(18.);
            d.card(x, *y, w, 58. + dh);
            d.line(
                x + 14.,
                *y + 11.,
                w - 28.,
                d.text("尚未保存布局", "No saved layouts"),
            );
            d.detail(x + 14., *y + 38., w - 28., body, fc.ink_secondary);
            *y += dh + 66.;
        }
        for (name, layout) in page.store.entries() {
            d.layout_row(
                x,
                y,
                w,
                name,
                layout,
                page.selected.as_deref() == Some(name),
            );
        }
    }
}

#[cfg(test)]
#[path = "profiles_tests.rs"]
mod tests;
