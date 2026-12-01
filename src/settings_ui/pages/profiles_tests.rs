use super::*;
use std::cell::RefCell;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::Ime::{
    ImmAssociateContext, ImmCreateContext, ImmDestroyContext, ImmGetCandidateWindow,
    ImmGetCompositionWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, IsWindowVisible, PeekMessageW, SendMessageW, MSG, PM_REMOVE, WM_CHAR,
    WM_IME_CHAR,
};

fn step(page: &mut ProfilePage, act: Act, cfg: &Config) -> SettingsSideEffect {
    page.activate(act, HWND::default(), cfg, Lang::ZhCn)
}

#[test]
fn page_saves_live_layout_and_confirms_updates_imports_removals_and_assignments() {
    let scratch = crate::profiles::tests::Scratch::new();
    let path = scratch.0.join("profiles.toml");
    let cfg = Config::default().sanitized();
    let alt = Config {
        bar_edge: BarEdge::Top,
        ..cfg.clone()
    };
    let mut page = ProfilePage {
        store: Store::at(path.clone()),
        fixture: true,
        display_count: 2,
        topology: Some("dual".into()),
        ..Default::default()
    };
    page.open(&cfg);
    page.set_name("工作区");
    step(&mut page, Act::Add, &cfg);
    assert_eq!(page.selected.as_deref(), Some("工作区"));
    step(&mut page, Act::Bind, &cfg);
    assert_eq!(page.bound(), Some("工作区"));
    step(&mut page, Act::Update, &alt);
    assert!(page.has_confirmation());
    step(&mut page, Act::Cancel, &alt);
    assert!(
        matches!(step(&mut page,Act::Apply,&alt),SettingsSideEffect::ApplyProfile(v) if v==Layout::capture(&cfg))
    );
    step(&mut page, Act::Update, &alt);
    step(&mut page, Act::Confirm, &alt);
    assert!(
        matches!(step(&mut page,Act::Apply,&cfg),SettingsSideEffect::ApplyProfile(v) if v==Layout::capture(&alt))
    );
    let exported = scratch.0.join("desk.toml");
    page.store.export("工作区", &exported).unwrap();
    let (_, imported) = Store::import(&exported).unwrap();
    page.import_layout("会议".into(), imported).unwrap();
    assert_eq!(page.selected.as_deref(), Some("会议"));
    assert_eq!(page.store.entries().len(), 2);
    page.import_layout("会议".into(), Layout::capture(&cfg))
        .unwrap();
    assert!(page.has_confirmation());
    assert_eq!(page.store.get("会议"), Some(&Layout::capture(&alt)));
    step(&mut page, Act::Confirm, &cfg);
    assert_eq!(page.store.get("会议"), Some(&Layout::capture(&cfg)));
    step(&mut page, Act::Bind, &cfg);
    assert!(page.has_confirmation());
    assert_eq!(page.bound(), Some("工作区"));
    step(&mut page, Act::Confirm, &cfg);
    assert_eq!(page.bound(), Some("会议"));
    step(&mut page, Act::Delete, &cfg);
    step(&mut page, Act::Cancel, &cfg);
    assert_eq!(page.bound(), Some("会议"));
    step(&mut page, Act::Delete, &cfg);
    step(&mut page, Act::Confirm, &cfg);
    assert_eq!(page.bound(), None);
    assert_eq!(page.selected.as_deref(), Some("工作区"));
    let mut check = Store::at(path);
    check.reload().unwrap();
    assert_eq!(check.get("工作区"), Some(&Layout::capture(&alt)));
    assert!(check.get("会议").is_none());
}

#[test]
fn failed_writes_and_stale_confirmations_preserve_the_file_and_page() {
    let cfg = Config::default().sanitized();
    let scratch = crate::profiles::tests::Scratch::new();
    let path = scratch.0.join("profiles.toml");
    let mut page = ProfilePage {
        store: Store::at(path.clone()),
        fixture: true,
        ..Default::default()
    };
    page.set_name("Desk");
    step(&mut page, Act::Add, &cfg);
    step(&mut page, Act::Delete, &cfg);
    let new = Layout::capture(&Config {
        bar_edge: BarEdge::Top,
        ..cfg.clone()
    });
    Store::at(path.clone())
        .replace_or_remove("Desk", &Layout::capture(&cfg), Some(new.clone()))
        .unwrap();
    step(&mut page, Act::Confirm, &cfg);
    assert!(page.feedback.as_ref().unwrap().0);
    assert_eq!(page.store.get("Desk"), Some(&new));
    std::fs::write(&path, "version = 2\nchanged_schema = true\n").unwrap();
    page.set_name("Keep my input");
    step(&mut page, Act::Add, &cfg);
    assert!(page.feedback.as_ref().unwrap().0);
    assert_eq!(page.name, "Keep my input");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "version = 2\nchanged_schema = true\n"
    );
}

#[test]
fn hidden_settings_window_commits_chinese_ime_text_and_positions_candidates() {
    thread_local! { static CHARS:RefCell<Vec<char>>=const {RefCell::new(Vec::new())}; }
    unsafe fn collect(_: usize, ev: SettingsEv) {
        if let SettingsEv::Char(c) = ev {
            CHARS.with(|chars| chars.borrow_mut().push(c));
        }
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _com = Apartment;
    let engine = RenderEngine::new().unwrap();
    let mut window = SettingsWindow::new(&engine, 0, collect).unwrap();
    let hwnd = window.hwnd;
    assert!(!unsafe { IsWindowVisible(hwnd).as_bool() });
    let mut cfg = Config {
        language: LanguagePref::ZhCn,
        ..Default::default()
    }
    .sanitized();
    window.manager_page = Some(ManagerPage::Profiles);
    let page = &mut window.profile_page;
    *page = ProfilePage::sample(Lang::ZhCn, false);
    page.sync_focus(true);
    page.ime_point.set(Some((31., 47.)));
    unsafe {
        // Attach a private IME context to this HWND to leave the thread's shared
        // and user's active input-method context untouched.
        let context = ImmCreateContext();
        assert!(!context.0.is_null());
        let previous = ImmAssociateContext(hwnd, context);
        assert!(page.input_key(0x0D, hwnd, Lang::ZhCn));
        assert!(page.is_editing(), "an empty name stays in its editor");
        page.place_ime(hwnd, 1.5);
        let mut composition = COMPOSITIONFORM::default();
        let mut candidate = CANDIDATEFORM::default();
        assert!(ImmGetCompositionWindow(context, &mut composition).as_bool());
        assert!(ImmGetCandidateWindow(context, 0, &mut candidate).as_bool());
        assert_eq!(
            (composition.ptCurrentPos.x, composition.ptCurrentPos.y),
            (47, 71)
        );
        assert_eq!(
            (candidate.ptCurrentPos.x, candidate.ptCurrentPos.y),
            (47, 71)
        );
        for unit in "双屏𠮷".encode_utf16() {
            SendMessageW(hwnd, WM_IME_CHAR, WPARAM(unit as usize), LPARAM(0));
        }
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, hwnd, WM_CHAR, WM_CHAR, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        ImmAssociateContext(hwnd, previous);
        assert!(ImmDestroyContext(context).as_bool());
    }
    let chars = CHARS.with(|q| std::mem::take(&mut *q.borrow_mut()));
    assert_eq!(chars.iter().collect::<String>(), "双屏𠮷");
    for ch in chars {
        window.handle_event(SettingsEv::Char(ch), &engine, &mut cfg);
    }
    assert_eq!(window.profile_page.name, "双屏𠮷");
    let page = &mut window.profile_page;
    assert!(page.input_key(0x25, hwnd, Lang::ZhCn));
    assert!(page.input_key(0x08, hwnd, Lang::ZhCn));
    assert_eq!(page.name, "双𠮷");
    page.set_name(&"宽".repeat(72));
    assert_eq!(page.name.chars().count(), 64);
    assert!(page.input_key(0x0D, hwnd, Lang::ZhCn));
    assert!(
        page.has_name() && !page.is_editing(),
        "Enter leaves a completed name ready to save"
    );
    assert!(!page.input_char('改'));
}

#[test]
fn hidden_settings_mouse_drag_and_shift_click_replace_mixed_and_scrolled_names() {
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_SHIFT};
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_CANCELMODE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    };
    thread_local! { static POINTER:RefCell<Vec<SettingsEv>>=const {RefCell::new(Vec::new())}; }
    unsafe fn collect(_: usize, ev: SettingsEv) {
        if matches!(
            ev,
            SettingsEv::Down(..) | SettingsEv::Move(..) | SettingsEv::Up(..) | SettingsEv::Cancel
        ) {
            POINTER.with(|q| q.borrow_mut().push(ev));
        }
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _com = Apartment;
    let engine = RenderEngine::new().unwrap();
    let mut window = SettingsWindow::new(&engine, 0, collect).unwrap();
    let hwnd = window.hwnd;
    let scale = 1.5;
    window.scale = scale;
    unsafe {
        (*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WndUd))
            .scale
            .set(scale);
    }
    window.w_log = 920;
    window.h_log = 650;
    window.w_px = 1380;
    window.h_px = 975;
    window.tab = SettingsTab::MultiMonitor;
    window.manager_page = Some(ManagerPage::Profiles);
    window.profile_page = ProfilePage::sample(Lang::ZhCn, false);
    let mut cfg = Config::default().sanitized();
    window.saved_baseline = Some(cfg.clone());
    window.render(&engine, &cfg);
    assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
    let hit = window
        .hits
        .iter()
        .find(|h| h.act == SettingAct::Profile(Act::EditName))
        .expect("name editor hit")
        .rect;
    let left = hit.x + 8.;
    let center_y = hit.y + hit.h * 0.5;
    let pointer = |window: &mut SettingsWindow, cfg: &mut Config, msg, keys, x: f32| {
        let px = (x * scale).round() as i16 as u16 as u32;
        let py = (center_y * scale).round() as i16 as u16 as u32;
        unsafe {
            SendMessageW(hwnd, msg, WPARAM(keys), LPARAM(((py << 16) | px) as isize));
        }
        let events = POINTER.with(|q| std::mem::take(&mut *q.borrow_mut()));
        assert!(!events.is_empty());
        for ev in events {
            window.handle_event(ev, &engine, cfg);
        }
    };
    let pos = |s: &str| left + engine.measure_text_width(s, &engine.fonts.caption_left, 8192., 30.);
    let down = MK_LBUTTON.0 as usize;
    let shift = MK_SHIFT.0 as usize;
    pointer(&mut window, &mut cfg, WM_LBUTTONDOWN, down, left + 20.);
    pointer(&mut window, &mut cfg, WM_LBUTTONUP, 0, left + 20.);
    assert!(window.profile_page.is_editing());
    assert_eq!(window.profile_page.caret, 0);
    for ch in "A双𠮷B".chars() {
        window.handle_event(SettingsEv::Char(ch), &engine, &mut cfg);
    }
    window.render(&engine, &cfg);
    pointer(&mut window, &mut cfg, WM_LBUTTONDOWN, down, pos("A"));
    pointer(&mut window, &mut cfg, WM_MOUSEMOVE, down, pos("A双𠮷"));
    pointer(&mut window, &mut cfg, WM_LBUTTONUP, 0, pos("A双𠮷"));
    window.handle_event(SettingsEv::Char('新'), &engine, &mut cfg);
    assert_eq!(window.profile_page.name, "A新B");

    pointer(&mut window, &mut cfg, WM_LBUTTONDOWN, down, pos("A新"));
    pointer(&mut window, &mut cfg, WM_LBUTTONUP, 0, pos("A新"));
    pointer(
        &mut window,
        &mut cfg,
        WM_LBUTTONDOWN,
        down | shift,
        pos("A"),
    );
    pointer(&mut window, &mut cfg, WM_LBUTTONUP, shift, pos("A"));
    window.handle_event(SettingsEv::Char('𠮷'), &engine, &mut cfg);
    assert_eq!(window.profile_page.name, "A𠮷B");

    let prefix = "宽".repeat(60);
    window.profile_page.set_name(&format!("{prefix}A双𠮷B"));
    window.render(&engine, &cfg);
    let start = window.profile_page.visible_start.get();
    assert!(start > 0, "long name scrolls horizontally");
    let visible_prefix = &prefix[start..];
    let first = pos(&format!("{visible_prefix}A"));
    let last = pos(&format!("{visible_prefix}A双𠮷"));
    pointer(&mut window, &mut cfg, WM_LBUTTONDOWN, down, first);
    pointer(&mut window, &mut cfg, WM_MOUSEMOVE, down, last);
    pointer(&mut window, &mut cfg, WM_LBUTTONUP, 0, last);
    window.handle_event(SettingsEv::Char('替'), &engine, &mut cfg);
    assert_eq!(window.profile_page.name, format!("{prefix}A替B"));
    pointer(&mut window, &mut cfg, WM_LBUTTONDOWN, down, left);
    pointer(&mut window, &mut cfg, WM_CANCELMODE, 0, left);
    assert!(!window.profile_page.dragging_name());
    for key in [0x75, 0x21, 0x22] {
        window.profile_page.sync_focus(true);
        assert!(!window.profile_page.input_key(key, hwnd, Lang::ZhCn));
        assert!(!window.profile_page.is_editing());
    }
}
