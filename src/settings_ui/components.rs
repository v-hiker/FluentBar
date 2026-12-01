use super::{
    draw_text, ActionBtnStyle, FluentColors, HitItem, HitRect, Lang, RenderEngine, Role,
    SettingAct, SettingsSideEffect, SettingsWindow,
};
use crate::taskbar::plugins::{ComponentInfo, ComponentStatus};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Refresh,
    Toggle(String),
}

#[derive(Default)]
pub struct ComponentPage {
    rows: Option<Vec<ComponentInfo>>,
    error: Option<String>,
}

impl ComponentPage {
    pub fn update(&mut self, rows: Vec<ComponentInfo>) -> bool {
        if self.rows.as_ref() == Some(&rows) {
            return false;
        }
        self.rows = Some(rows);
        true
    }

    pub fn set_error(&mut self, error: Option<String>) -> bool {
        if self.error == error {
            return false;
        }
        self.error = error;
        true
    }

    pub(super) fn activate(&self, act: Act) -> SettingsSideEffect {
        match act {
            Act::Refresh => SettingsSideEffect::RefreshComponents,
            Act::Toggle(id) => self
                .rows
                .as_deref()
                .unwrap_or_default()
                .iter()
                .find(|row| row.id == id)
                .map_or(SettingsSideEffect::None, |row| {
                    SettingsSideEffect::ToggleComponent(id, !row.enabled)
                }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &self,
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        lang: Lang,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let zh = lang == Lang::ZhCn;
        let refresh_label = if zh { "刷新" } else { "Refresh" };
        let rows = self.rows.as_deref().unwrap_or_default();
        let notice = if let Some(error) = &self.error {
            let title = if zh {
                "组件操作未完成"
            } else {
                "Component action failed"
            };
            Some(("\u{E7BA}", title, error.as_str()))
        } else if rows.is_empty() {
            let (title, desc) = match (self.rows.is_some(), zh) {
                (true, true) => (
                    "暂无兼容组件",
                    "启动兼容的组件并将其停靠到任务栏后，就会显示在这里。",
                ),
                (true, false) => (
                    "No compatible components found",
                    "Components appear here when they are running and docked to a taskbar.",
                ),
                (false, true) => ("正在查找组件", "检查各显示器上的任务栏。"),
                (false, false) => (
                    "Looking for components",
                    "Checking taskbars across your displays.",
                ),
            };
            Some(("\u{E74C}", title, desc))
        } else {
            None
        };
        if let Some((icon, title, desc)) = notice {
            let index = hits.len();
            SettingsWindow::draw_card_action(
                hits,
                clip,
                engine,
                dc,
                fc,
                hovered,
                pressed,
                x,
                y,
                w,
                icon,
                title,
                desc,
                refresh_label,
                fc.ink_primary,
                SettingAct::Component(Act::Refresh),
            );
            if let Some(hit) = hits.get_mut(index) {
                hit.semantics = Some((format!("{title} · {desc} · {refresh_label}"), Role::Button));
            }
        }
        if rows.is_empty() {
            return;
        }

        let count = if zh {
            format!("{} 个组件", rows.len())
        } else if rows.len() == 1 {
            "1 component".to_owned()
        } else {
            format!("{} components", rows.len())
        };
        draw_text(
            dc,
            &count,
            &engine.fonts.body_bold_left,
            x,
            *y,
            (w - 94.).max(1.),
            32.,
            fc.ink_primary,
        );
        if self.error.is_none() {
            draw_button(
                hits,
                clip,
                engine,
                dc,
                fc,
                hovered,
                pressed,
                HitRect::new(x + w - 84., *y, 84., 30.),
                refresh_label,
                refresh_label,
                Act::Refresh,
            );
        }
        *y += 40.;

        for row in rows {
            let display = display_label(&row.monitor, zh);
            let detail = if row.instances > 1 {
                if zh {
                    format!("{display} · {} 个窗口", row.instances)
                } else {
                    format!("{display} · {} windows", row.instances)
                }
            } else {
                display
            };
            let status = row.status.label(zh);
            let button = match (row.enabled, zh) {
                (true, true) => "停用管理",
                (false, true) => "启用管理",
                (true, false) => "Disable management",
                (false, false) => "Enable management",
            };
            let button_w =
                (engine.measure_text_width(button, &engine.fonts.caption_bold_center, 240., 32.)
                    + 26.)
                    .max(86.);
            let stacked = w - button_w < 172.;
            let inner_w = (w - 32.).max(1.);
            let name_w = if stacked {
                inner_w
            } else {
                (inner_w - button_w - 14.).max(1.)
            };
            let name_wraps =
                engine.measure_text_width(&row.name, &engine.fonts.body_bold_left, 1024., 30.)
                    > name_w;
            let name_font = if name_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            };
            let name_h = engine
                .measure_text_height(&row.name, name_font, name_w, 512.)
                .ceil()
                .max(20.);
            let detail_h = engine
                .measure_text_height(&detail, &engine.fonts.caption_wrap, name_w, 256.)
                .ceil()
                .max(16.);
            let status_h = engine
                .measure_text_height(&status, &engine.fonts.caption_wrap, inner_w, 1024.)
                .ceil()
                .max(18.);
            let status_y = *y + 12. + name_h + 2. + detail_h + 7.;
            let bottom = status_y + status_h + 12.;
            let height = bottom - *y + if stacked { 40. } else { 0. };
            if *y < clip.1 && *y + height > clip.0 {
                SettingsWindow::draw_fluent_card(dc, x, *y, w, height, fc);
                draw_text(
                    dc,
                    &row.name,
                    name_font,
                    x + 16.,
                    *y + 12.,
                    name_w,
                    name_h,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &detail,
                    &engine.fonts.caption_wrap,
                    x + 16.,
                    *y + 14. + name_h,
                    name_w,
                    detail_h,
                    fc.ink_secondary,
                );
                let status_color = match row.status {
                    ComponentStatus::Hosted | ComponentStatus::Positioned => fc.accent,
                    ComponentStatus::Failed(..)
                    | ComponentStatus::AccessDenied
                    | ComponentStatus::DpiMismatch
                    | ComponentStatus::ParentMismatch
                    | ComponentStatus::OwnerUnavailable => fc.danger,
                    _ => fc.ink_secondary,
                };
                draw_text(
                    dc,
                    &status,
                    &engine.fonts.caption_wrap,
                    x + 16.,
                    status_y,
                    inner_w,
                    status_h,
                    status_color,
                );
                let button_rect = if stacked {
                    HitRect::new(x + 16., bottom, button_w.min(inner_w), 30.)
                } else {
                    HitRect::new(x + w - 16. - button_w, *y + 14., button_w, 30.)
                };
                draw_button(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    button_rect,
                    button,
                    &format!("{} · {detail} · {status} · {button}", row.name),
                    Act::Toggle(row.id.clone()),
                );
            }
            *y += height + 8.;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    hits: &mut Vec<HitItem>,
    clip: (f32, f32),
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    fc: &FluentColors,
    hovered: Option<usize>,
    pressed: Option<usize>,
    rect: HitRect,
    label: &str,
    accessible_name: &str,
    act: Act,
) {
    let state = SettingsWindow::item_state(hits.len(), hovered, pressed, false);
    SettingsWindow::draw_styled_action_btn(
        engine,
        dc,
        fc,
        rect,
        label,
        ActionBtnStyle::Neutral,
        state,
    );
    SettingsWindow::push_named_hit(
        hits,
        clip,
        rect,
        SettingAct::Component(act),
        accessible_name,
        Role::Button,
    );
}

fn display_label(name: &str, zh: bool) -> String {
    let prefix = if zh { "显示器" } else { "Display" };
    if name.is_empty() {
        return if zh {
            "未知显示器"
        } else {
            "Unknown display"
        }
        .into();
    }
    if let Some(number) = name
        .strip_prefix(r"\\.\DISPLAY")
        .filter(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    {
        format!("{prefix} {number}")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
#[path = "components_tests.rs"]
mod tests;
