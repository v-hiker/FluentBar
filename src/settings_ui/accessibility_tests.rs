use super::*;
use crate::accessibility::{focus_control, focused_key, Control, WM_ACCESS_ACTION};
use std::{cell::RefCell, collections::VecDeque};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_DOWN, VK_F6, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, MSG, PM_REMOVE};

thread_local! {
    static EVENTS: RefCell<VecDeque<SettingsEv>> = const { RefCell::new(VecDeque::new()) };
}

unsafe fn collect(_: usize, ev: SettingsEv) {
    EVENTS.with(|events| events.borrow_mut().push_back(ev));
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Session {
    window: SettingsWindow,
    engine: RenderEngine,
    cfg: Config,
    _com: Apartment,
}

impl Session {
    fn new(height: i32) -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let apartment = Apartment;
        let engine = RenderEngine::new().unwrap();
        let mut window = SettingsWindow::new(&engine, 0, collect).unwrap();
        let cfg = Config {
            language: LanguagePref::EnUs,
            ..Default::default()
        };
        window.h_log = height;
        window.h_px = height;
        window.visible = true;
        window.saved_baseline = Some(cfg.clone());
        EVENTS.with(|events| events.borrow_mut().clear());
        assert!(!unsafe { IsWindowVisible(window.hwnd) }.as_bool());
        assert!(window.render_and_present_checked(&engine, &cfg));
        Self {
            window,
            engine,
            cfg,
            _com: apartment,
        }
    }

    fn dispatch(&mut self) {
        for _ in 0..100 {
            if let Some(ev) = EVENTS.with(|events| events.borrow_mut().pop_front()) {
                self.window.handle_event(ev, &self.engine, &mut self.cfg);
                continue;
            }
            let mut msg = MSG::default();
            unsafe {
                if !PeekMessageW(
                    &mut msg,
                    self.window.hwnd,
                    WM_ACCESS_ACTION,
                    WM_ACCESS_ACTION,
                    PM_REMOVE,
                )
                .as_bool()
                {
                    return;
                }
                DispatchMessageW(&msg);
            }
        }
        panic!("settings keyboard messages did not settle");
    }

    fn key(&mut self, vk: VIRTUAL_KEY) {
        unsafe {
            SendMessageW(
                self.window.hwnd,
                WM_KEYDOWN,
                WPARAM(vk.0 as usize),
                LPARAM(0),
            );
        }
        self.dispatch();
    }

    fn controls(&self) -> Vec<(usize, Control)> {
        self.window
            .access_controls(strings(Lang::resolve(self.cfg.language)), &self.cfg)
    }

    fn control(&self, act: &SettingAct) -> Option<Control> {
        self.controls()
            .into_iter()
            .find(|(i, _)| &self.window.hits[*i].act == act)
            .map(|(_, c)| c)
    }

    fn focus(&mut self, act: SettingAct) -> String {
        let c = self
            .control(&act)
            .unwrap_or_else(|| panic!("control missing: {act:?}"));
        assert!(focus_control(self.window.hwnd, &c.key));
        self.dispatch();
        assert_eq!(
            focused_key(self.window.hwnd).as_deref(),
            Some(c.key.as_str())
        );
        c.key
    }

    fn focused_act(&self) -> Option<SettingAct> {
        let key = focused_key(self.window.hwnd)?;
        self.controls()
            .into_iter()
            .find(|(_, c)| c.key == key)
            .map(|(i, _)| self.window.hits[i].act.clone())
    }

    fn tab_to(&mut self, target: SettingAct) {
        for _ in 0..=self.controls().len() {
            if self.focused_act().as_ref() == Some(&target) {
                return;
            }
            self.key(VK_TAB);
        }
        panic!("Tab did not reach {target:?}");
    }

    fn find_on_page(&mut self, tab: SettingsTab, act: &SettingAct) -> Control {
        self.window.tab = tab;
        self.window.center_scroll_y = 0.;
        self.window.render_and_present(&self.engine, &self.cfg);
        crate::accessibility::clear_focus(self.window.hwnd);
        for _ in 0..16 {
            if let Some(control) = self.control(act) {
                return control;
            }
            let before = self.window.center_scroll_y;
            self.key(VK_NEXT);
            if self.window.center_scroll_y == before {
                break;
            }
        }
        panic!("missing {act:?} on {tab:?}");
    }
}

#[test]
fn settings_keyboard_pages_and_activates_controls_in_a_hidden_window() {
    let mut session = Session::new(480);
    session.key(VK_F6);
    assert!(matches!(session.focused_act(), Some(SettingAct::Tab(_))));
    session.key(VK_NEXT);
    assert!(session.window.nav_scroll_y > 0.0);
    assert!(matches!(session.focused_act(), Some(SettingAct::Tab(_))));
    assert!(session
        .control(&SettingAct::Tab(SettingsTab::About))
        .is_some());
    session.key(VK_PRIOR);
    assert_eq!(session.window.nav_scroll_y, 0.);

    session.focus(SettingAct::Tab(SettingsTab::Clock));
    session.key(VK_RETURN);
    assert_eq!(session.window.tab, SettingsTab::Clock);
    session.key(VK_F6);
    assert!(!matches!(
        session.focused_act(),
        None | Some(SettingAct::Tab(_))
    ));
    let first = session.focused_act();
    session.key(VK_TAB);
    assert_ne!(session.focused_act(), first);
    let before = session.cfg.clock_show_date;
    for _ in 0..8 {
        if session.control(&SettingAct::ToggleClockShowDate).is_some() {
            break;
        }
        session.key(VK_NEXT);
    }
    session.focus(SettingAct::ToggleClockShowDate);
    session.key(VK_SPACE);
    assert_eq!(session.cfg.clock_show_date, !before);
    assert_eq!(
        session
            .control(&SettingAct::ToggleClockShowDate)
            .unwrap()
            .role,
        Role::Toggle(!before)
    );
    let page = session.window.center_scroll_y;
    session.key(VK_NEXT);
    assert!(session.window.center_scroll_y > page);
    assert!(session.focused_act().is_some());
    session.key(VK_PRIOR);
    assert!(session.window.center_scroll_y <= page);
    assert!(!unsafe { IsWindowVisible(session.window.hwnd) }.as_bool());
}

#[test]
fn settings_keyboard_returns_focus_after_a_dropdown_or_draft_confirmation() {
    let mut session = Session::new(960);
    session.window.tab = SettingsTab::Taskbar;
    assert!(session.window.render_and_present_checked(&session.engine, &session.cfg));
    let trigger = SettingAct::ToggleCombo(ComboId::WinAnim);
    let key = session.focus(trigger.clone());
    session.key(VK_RETURN);
    assert_eq!(session.window.open_combo, Some(ComboId::WinAnim));
    assert!(matches!(
        session.focused_act(),
        Some(SettingAct::WinAnim(_))
    ));
    assert!(session.controls().iter().all(|(i, c)| matches!(
        session.window.hits[*i].act,
        SettingAct::WinAnim(_)
    ) && !c.name.is_empty()));
    session.key(VK_DOWN);
    session.key(VK_ESCAPE);
    assert_eq!(session.window.open_combo, None);
    assert_eq!(focused_key(session.window.hwnd), Some(key.clone()));

    let orig_anim = session.cfg.window_anim_style;
    session.key(VK_RETURN);
    session.key(VK_DOWN);
    let Some(SettingAct::WinAnim(selected)) = session.focused_act() else {
        panic!("no window animation selected");
    };
    session.key(VK_RETURN);
    assert_eq!(session.cfg.window_anim_style, selected);
    assert_eq!(session.window.open_combo, None);
    assert_eq!(focused_key(session.window.hwnd), Some(key));
    assert!(!session.window.undo_stack.is_empty());

    // Undo button restores the previous window animation cleanly and stays on page
    session.focus(SettingAct::Undo);
    session.key(VK_RETURN);
    assert_eq!(session.cfg.window_anim_style, orig_anim);

    // Escape flushes pending autosave and closes cleanly with zero confirmation modal
    session.key(VK_ESCAPE);
    assert!(!session.window.pending_close_confirm);
    assert!(!session.window.visible);
    assert!(!unsafe { IsWindowVisible(session.window.hwnd) }.as_bool());
}

#[test]
fn settings_keyboard_exposes_localized_actions_and_changes_slider_values() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_END, VK_HOME, VK_RIGHT};
    let mut session = Session::new(600);
    for (tab, act) in [
        (SettingsTab::Shape, SettingAct::BarHeight),
        (SettingsTab::Taskbar, SettingAct::ReplayCurve),
        (
            SettingsTab::StartMenu,
            SettingAct::ToggleStartShowAccountName,
        ),
        (SettingsTab::Tray, SettingAct::ManageComponents),
        (SettingsTab::AutoHide, SettingAct::ToggleAutoHide),
        (SettingsTab::MultiMonitor, SettingAct::ManageProfiles),
        (SettingsTab::Notifications, SettingAct::ToggleNotifBannerSquircle),
    ] {
        session.cfg.language = LanguagePref::ZhCn;
        let zh = session.find_on_page(tab, &act);
        session.cfg.language = LanguagePref::EnUs;
        let en = session.find_on_page(tab, &act);
        assert_eq!(zh.key, en.key);
        assert_eq!(zh.role, en.role);
        assert!(!zh.name.is_empty() && !en.name.is_empty());
        assert_ne!(zh.name, en.name, "{act:?}");
    }
    session.window.notif_sub_tab = NotifSubTab::Center;
    session.cfg.language = LanguagePref::ZhCn;
    let zh_to = session.find_on_page(SettingsTab::Notifications, &SettingAct::ToggleNotifTakeover);
    let zh_pw = session.find_on_page(SettingsTab::Notifications, &SettingAct::NotifPanelWidth);
    session.cfg.language = LanguagePref::EnUs;
    let en_to = session.find_on_page(SettingsTab::Notifications, &SettingAct::ToggleNotifTakeover);
    let en_pw = session.find_on_page(SettingsTab::Notifications, &SettingAct::NotifPanelWidth);
    assert_ne!(zh_to.name, en_to.name);
    assert_ne!(zh_pw.name, en_pw.name);
    session.focus(SettingAct::NotifPanelWidth);
    for (key, expected) in [(VK_HOME, 340), (VK_RIGHT, 341), (VK_END, 520)] {
        session.key(key);
        assert_eq!(session.cfg.notif_panel_width, expected);
        assert_eq!(
            session.control(&SettingAct::NotifPanelWidth).unwrap().role,
            Role::Slider {
                value: expected as f64,
                min: 340.,
                max: 520.,
                step: 1.
            }
        );
    }
}

#[test]
fn settings_keyboard_returns_to_the_trigger_after_an_owned_window_closes() {
    use windows::Win32::UI::WindowsAndMessaging::{WM_KILLFOCUS, WM_SETFOCUS};
    let mut session = Session::new(600);
    session.find_on_page(SettingsTab::Updates, &SettingAct::InstallLocalUpdate);
    let origin = session.focus(SettingAct::InstallLocalUpdate);
    let owner = session.window.hwnd;
    unsafe {
        let popup = CreateWindowExW(
            Default::default(),
            windows::core::w!("STATIC"),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            16,
            16,
            owner,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(!IsWindowVisible(popup).as_bool());
        SendMessageW(owner, WM_KILLFOCUS, WPARAM(popup.0 as usize), LPARAM(0));
        assert!(focused_key(owner).is_none());
        DestroyWindow(popup).unwrap();
        SendMessageW(owner, WM_SETFOCUS, WPARAM(0), LPARAM(0));
    }
    session.dispatch();
    assert_eq!(focused_key(owner), Some(origin));
    assert!(!unsafe { IsWindowVisible(owner) }.as_bool());
}

#[test]
fn settings_keyboard_enters_components_and_returns_to_the_tray_entry() {
    let mut session = Session::new(650);
    session.key(VK_F6);
    session.tab_to(SettingAct::Tab(SettingsTab::Tray));
    session.key(VK_RETURN);
    assert_eq!(session.window.tab, SettingsTab::Tray);
    session.key(VK_F6);
    session.tab_to(SettingAct::ManageComponents);
    let entry = focused_key(session.window.hwnd).unwrap();

    for return_key in [VK_ESCAPE, VK_RETURN] {
        session.key(VK_RETURN);
        assert!(session.window.viewing_components());
        assert_eq!(session.focused_act(), Some(SettingAct::BackFromManager));
        assert!(session.control(&SettingAct::ManageComponents).is_none());
        if return_key == VK_ESCAPE {
            session.tab_to(SettingAct::Component(components::Act::Refresh));
        }
        session.key(return_key);
        assert!(!session.window.viewing_components());
        assert!(session.window.visible);
        assert_eq!(session.window.tab, SettingsTab::Tray);
        assert_eq!(focused_key(session.window.hwnd).as_ref(), Some(&entry));
        assert_eq!(session.focused_act(), Some(SettingAct::ManageComponents));
    }

    session.key(VK_RETURN);
    session.key(VK_F6);
    session.tab_to(SettingAct::Tab(SettingsTab::Clock));
    session.key(VK_RETURN);
    assert_eq!(session.window.tab, SettingsTab::Clock);
    assert!(!session.window.viewing_components());
    assert!(session.control(&SettingAct::BackFromManager).is_none());
    session.tab_to(SettingAct::Tab(SettingsTab::Tray));
    session.key(VK_RETURN);
    assert!(session.control(&SettingAct::ManageComponents).is_some());
    assert!(!session.window.viewing_components());
    assert!(!unsafe { IsWindowVisible(session.window.hwnd) }.as_bool());
}

#[test]
fn settings_msaa_writes_and_reads_the_chinese_layout_name_separately_from_search() {
    use windows::core::{Interface, BSTR, VARIANT};
    use windows::Win32::UI::Accessibility::{
        AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_TEXT,
    };
    use windows::Win32::UI::WindowsAndMessaging::OBJID_CLIENT;

    fn edit(accessible: &IAccessible, label: &str) -> VARIANT {
        unsafe {
            for id in 1..=accessible.accChildCount().unwrap() {
                let child = VARIANT::from(id);
                if accessible.get_accName(&child).unwrap().to_string() == label {
                    assert_eq!(
                        i32::try_from(&accessible.get_accRole(&child).unwrap()).unwrap(),
                        ROLE_SYSTEM_TEXT as i32
                    );
                    return child;
                }
            }
        }
        panic!("missing accessible edit: {label}");
    }

    let mut session = Session::new(720);
    session.cfg.language = LanguagePref::ZhCn;
    session.window.tab = SettingsTab::MultiMonitor;
    session.window.manager_page = Some(ManagerPage::Profiles);
    session.window.profile_page = pages::profiles::ProfilePage::sample(Lang::ZhCn, false);
    assert!(session
        .window
        .render_and_present_checked(&session.engine, &session.cfg));

    unsafe {
        let mut raw = std::ptr::null_mut();
        AccessibleObjectFromWindow(
            session.window.hwnd,
            OBJID_CLIENT.0 as u32,
            &IAccessible::IID,
            &mut raw,
        )
        .unwrap();
        let accessible = IAccessible::from_raw(raw);
        accessible
            .put_accValue(&edit(&accessible, "搜索设置"), &BSTR::from("时钟"))
            .unwrap();
        session.dispatch();
        assert_eq!(
            accessible
                .get_accValue(&edit(&accessible, "搜索设置"))
                .unwrap()
                .to_string(),
            "时钟"
        );
        assert!(accessible
            .get_accValue(&edit(&accessible, "布局名称"))
            .unwrap()
            .is_empty());
        let name = "双屏办公 · 方案𠮷";
        accessible
            .put_accValue(&edit(&accessible, "布局名称"), &BSTR::from(name))
            .unwrap();
        session.dispatch();
        assert_eq!(
            accessible
                .get_accValue(&edit(&accessible, "布局名称"))
                .unwrap()
                .to_string(),
            name
        );
        assert_eq!(
            accessible
                .get_accValue(&edit(&accessible, "搜索设置"))
                .unwrap()
                .to_string(),
            "时钟"
        );
        assert_eq!(session.window.search_query, "时钟");
        assert!(!IsWindowVisible(session.window.hwnd).as_bool());
    }
}

#[test]
fn settings_keyboard_cancels_layout_deletion_and_restores_focus_in_a_short_window() {
    use pages::profiles::{Act, ProfilePage};

    let mut session = Session::new(360);
    session.cfg.language = LanguagePref::ZhCn;
    session.window.tab = SettingsTab::MultiMonitor;
    session.window.manager_page = Some(ManagerPage::Profiles);
    session.window.profile_page = ProfilePage::sample(Lang::ZhCn, true);
    assert!(session
        .window
        .render_and_present_checked(&session.engine, &session.cfg));

    let delete = SettingAct::Profile(Act::Delete);
    assert!(
        session.control(&delete).is_none(),
        "fixture should require scrolling to Delete"
    );
    for _ in 0..8 {
        session.key(VK_NEXT);
        if session.control(&delete).is_some() {
            break;
        }
    }
    session.tab_to(delete.clone());
    let origin = focused_key(session.window.hwnd).unwrap();
    let offset = session.window.center_scroll_y;
    assert!(offset > 0.);
    for cancel in [VK_RETURN, VK_ESCAPE] {
        session.key(VK_RETURN);
        assert!(session.window.profile_page.has_confirmation());
        assert_eq!(
            session.focused_act(),
            Some(SettingAct::Profile(Act::Cancel))
        );
        assert!(session.control(&delete).is_none());
        session.key(cancel);
        assert!(!session.window.profile_page.has_confirmation());
        assert_eq!(session.window.manager_page, Some(ManagerPage::Profiles));
        assert_eq!(session.window.center_scroll_y, offset);
        assert_eq!(focused_key(session.window.hwnd).as_ref(), Some(&origin));
        assert_eq!(session.focused_act(), Some(delete.clone()));
    }

    let selected = SettingAct::Profile(Act::Select("双屏办公".into()));
    assert_eq!(
        session
            .control(&selected)
            .expect("selected layout retained")
            .role,
        Role::Toggle(true)
    );
    assert!(!unsafe { IsWindowVisible(session.window.hwnd) }.as_bool());
}
