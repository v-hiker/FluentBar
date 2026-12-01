use super::*;
use crate::accessibility::{Action, Request};
use crate::config::{Config, LanguagePref};
use crate::i18n::strings;
use crate::settings_ui::{ManagerPage, SettingsEv, SettingsTab};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

fn fixture(enabled: bool, status: ComponentStatus) -> ComponentInfo {
    ComponentInfo {
        id: "display2|component.exe|widget".into(),
        name: "Monitor widget".into(),
        monitor: r"\\.\DISPLAY2".into(),
        enabled,
        status,
        instances: 2,
    }
}

#[test]
fn component_page_retains_status_and_resolves_a_toggle_against_the_current_snapshot() {
    let mut page = ComponentPage::default();
    let row = fixture(true, ComponentStatus::Hosted);
    let act = Act::Toggle(row.id.clone());
    assert!(matches!(
        page.activate(act.clone()),
        SettingsSideEffect::None
    ));
    assert!(page.update(vec![]));
    assert!(!page.update(vec![]));
    assert!(page.update(vec![row.clone()]));
    assert!(!page.update(vec![row.clone()]));
    assert!(
        matches!(page.activate(act.clone()), SettingsSideEffect::ToggleComponent(id, false) if id == row.id)
    );
    let error = Some("SetParent · 0x80070005".to_owned());
    assert!(page.set_error(error.clone()));
    assert!(!page.set_error(error.clone()));
    assert!(page.update(vec![fixture(false, ComponentStatus::Offline)]));
    assert_eq!(page.error, error);
    assert!(
        matches!(page.activate(act.clone()), SettingsSideEffect::ToggleComponent(id, true) if id == row.id)
    );
    assert!(page.set_error(None));
    assert!(page.update(vec![]));
    assert!(matches!(page.activate(act), SettingsSideEffect::None));
    assert!(matches!(
        page.activate(Act::Refresh),
        SettingsSideEffect::RefreshComponents
    ));
}

#[test]
fn component_page_draws_compact_empty_states_and_accessible_component_actions() {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe fn callback(_: usize, _: SettingsEv) {}
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let _com = Apartment;
    let engine = RenderEngine::new().unwrap();
    let mut window = SettingsWindow::new(&engine, 0, callback).unwrap();
    window.visible = true;
    window.tab = SettingsTab::Tray;
    let mut cfg = Config {
        language: LanguagePref::EnUs,
        ..Config::default()
    };
    window.saved_baseline = Some(cfg.clone());
    assert!(matches!(
        window.enter_manager(ManagerPage::Components, &engine, &cfg),
        SettingsSideEffect::RefreshComponents
    ));
    assert!(matches!(
        window.handle_event(SettingsEv::RefreshComponents, &engine, &mut cfg),
        SettingsSideEffect::RefreshComponents
    ));

    let controls = |win: &SettingsWindow, cfg: &Config| {
        win.access_controls(strings(Lang::resolve(cfg.language)), cfg)
            .into_iter()
            .filter_map(|(i, c)| match &win.hits[i].act {
                SettingAct::Component(act) => Some((act.clone(), c)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let refresh_name = |win: &SettingsWindow, cfg: &Config| {
        let controls = controls(win, cfg);
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].0, Act::Refresh);
        controls[0].1.name.clone()
    };
    assert!(window.render_and_present_checked(&engine, &cfg));
    assert!(refresh_name(&window, &cfg).contains("Looking for components"));
    window.component_page.update(vec![]);
    assert!(window.render_and_present_checked(&engine, &cfg));
    assert!(refresh_name(&window, &cfg).contains("No compatible components"));
    window
        .component_page
        .set_error(Some("Inventory error · 0x80004005".into()));
    assert!(window.render_and_present_checked(&engine, &cfg));
    assert!(refresh_name(&window, &cfg).contains("Inventory error · 0x80004005"));

    let row = fixture(
        true,
        ComponentStatus::Failed("SetParent", 0x80070005u32 as i32),
    );
    let other = ComponentInfo {
        id: "secondary-widget".into(),
        name: "Second widget".into(),
        ..fixture(false, ComponentStatus::Offline)
    };
    window
        .component_page
        .update(vec![row.clone(), other.clone()]);
    window.component_page.set_error(None);
    for (width, lang, display, action) in [
        (
            1120,
            LanguagePref::EnUs,
            "Display 2 · 2 windows",
            "Disable management",
        ),
        (440, LanguagePref::ZhCn, "显示器 2 · 2 个窗口", "停用管理"),
    ] {
        window.w_log = width;
        window.w_px = width;
        cfg.language = lang;
        assert!(window.render_and_present_checked(&engine, &cfg));
        let controls = controls(&window, &cfg);
        assert_eq!(controls.len(), 3);
        let (act, c) = controls
            .iter()
            .find(|(act, _)| *act == Act::Toggle(row.id.clone()))
            .unwrap();
        let key = c.key.clone();
        for detail in ["Monitor widget", display, "0x80070005", "SetParent", action] {
            assert!(c.name.contains(detail), "{detail}: {}", c.name);
        }
        assert!(c.rect.w > 0. && c.rect.x + c.rect.w <= width as f32);
        let effect = window.handle_event(
            SettingsEv::Access(Request {
                key,
                action: Action::Invoke,
            }),
            &engine,
            &mut cfg,
        );
        assert!(matches!(effect, SettingsSideEffect::ToggleComponent(id, false) if id == row.id));
        assert_eq!(*act, Act::Toggle(row.id.clone()));
        assert!(!unsafe { IsWindowVisible(window.hwnd) }.as_bool());
    }
    assert_eq!(display_label("Desk monitor", false), "Desk monitor");
    assert_eq!(display_label("", true), "未知显示器");
    window.back_from_manager(&engine, &cfg);
    assert!(!window.viewing_components());
    assert!(matches!(
        window.handle_event(SettingsEv::RefreshComponents, &engine, &mut cfg),
        SettingsSideEffect::None
    ));
    assert!(matches!(
        window.enter_manager(ManagerPage::Components, &engine, &cfg),
        SettingsSideEffect::RefreshComponents
    ));
    window.hide();
    assert!(matches!(
        window.handle_event(SettingsEv::RefreshComponents, &engine, &mut cfg),
        SettingsSideEffect::None
    ));
}
