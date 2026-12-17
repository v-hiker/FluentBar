use super::*;

#[derive(Debug, Clone)]
pub struct TsfMenuItem {
    pub uid: u32,
    pub label: String,
    pub checked: bool,
    pub grayed: bool,
    pub separator: bool,
}

#[derive(Clone)]
pub enum TsfLangBarButton {
    Button(ITfLangBarItemButton),
    BitmapButton(ITfLangBarItemBitmapButton),
}

impl std::fmt::Debug for TsfLangBarButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Button(_) => write!(f, "TsfLangBarButton::Button"),
            Self::BitmapButton(_) => write!(f, "TsfLangBarButton::BitmapButton"),
        }
    }
}

impl TsfLangBarButton {
    pub fn on_menu_select(&self, uid: u32) -> bool {
        unsafe {
            match self {
                Self::Button(b) => b.OnMenuSelect(uid).is_ok(),
                Self::BitmapButton(b) => b.OnMenuSelect(uid).is_ok(),
            }
        }
    }

    pub fn on_click_hr(&self, right: bool, pt: POINT, rc: &RECT) -> HRESULT {
        let flag = if right { TF_LBI_CLK_RIGHT } else { TF_LBI_CLK_LEFT };
        unsafe {
            match self {
                Self::Button(b) => (Interface::vtable(b).OnClick)(Interface::as_raw(b), flag, pt, rc),
                Self::BitmapButton(b) => {
                    (Interface::vtable(b).OnClick)(Interface::as_raw(b), flag, pt, rc)
                }
            }
        }
    }

    pub fn on_click(&self, right: bool, pt: POINT, rc: &RECT) -> bool {
        self.on_click_hr(right, pt, rc) == S_OK
    }

    pub(super) fn init_menu(&self, menu: &ITfMenu) -> bool {
        unsafe {
            match self {
                Self::Button(b) => b.InitMenu(menu).is_ok(),
                Self::BitmapButton(b) => b.InitMenu(menu).is_ok(),
            }
        }
    }
}

pub enum TsfRightClickOutcome {
    ModernMenu {
        items: Vec<TsfMenuItem>,
        button: TsfLangBarButton,
    },
    HandledNative,
    NotHandled,
}

/// Parameters captured in `overlay_wndproc` for dispatch outside `OVERLAY_REENTRANT`.
#[derive(Debug, Clone, Copy)]
pub struct TsfRightClickRequest {
    pub hwnd: HWND,
    pub icon_rect: RECT,
    pub click_pt: POINT,
    /// Anchor for the caller's modern menu.
    #[allow(dead_code)] // Consumed by the Wave 2 caller.
    pub anchor_pt: POINT,
    pub is_top: bool,
    pub is_brand: bool,
    pub last_external_fg_tid: u32,
    pub restore_fg_hwnd: Option<HWND>,
}

pub enum TsfPreparedRightClick {
    ModernMenu {
        items: Vec<TsfMenuItem>,
        button: TsfLangBarButton,
    },
    NativePopup(PendingNativeTsfPopup),
    HandledNative,
    NotHandled,
}

pub struct PendingNativeTsfPopup {
    pub(super) hmenu: HMENU,
    pub(super) itf_menu: Option<ITfMenu>,
    pub(super) raw: *mut ManualTfMenu,
    pub(super) button: TsfLangBarButton,
    pub(super) owner_pid: u32,
    pub(super) hwnd: HWND,
    pub(super) icon_rect: RECT,
    pub(super) click_pt: POINT,
    pub(super) is_top: bool,
    pub(super) restore_fg_hwnd: Option<HWND>,
    pub(super) cleaned_up: bool,
}

impl PendingNativeTsfPopup {
    /// Displays the prepared menu on its owning thread and returns whether a command was selected.
    pub fn show_modal(mut self) -> bool {
        let cmd = unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let align = if self.is_top { TPM_TOPALIGN } else { TPM_BOTTOMALIGN };
            let y = if self.is_top {
                self.icon_rect.bottom + 4
            } else {
                self.icon_rect.top - 4
            };
            let cmd = TrackPopupMenu(
                self.hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | align
                    | TPM_RIGHTBUTTON | TPM_VERTICAL,
                self.click_pt.x,
                y,
                0,
                self.hwnd,
                None,
            )
            .0 as u32;
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            cmd
        };
        self.cleanup();
        if cmd != 0 {
            restore_tsf_external_focus(self.owner_pid, self.restore_fg_hwnd);
            let _ = self.button.on_menu_select(cmd);
        }
        cmd != 0
    }

    pub(super) fn cleanup(&mut self) {
        if !self.cleaned_up {
            self.cleaned_up = true;
            unsafe {
                let _ = DestroyMenu(self.hmenu);
                drop(self.itf_menu.take());
                tf_menu_release(self.raw.cast());
            }
        }
    }
}

impl Drop for PendingNativeTsfPopup {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[repr(C)]
pub(super) struct ManualTfMenu {
    pub(super) vtable: *const ITfMenu_Vtbl,
    pub(super) ref_count: AtomicU32,
    pub(super) hmenu: HMENU,
    pub(super) item_count: usize,
    pub(super) items: Vec<TsfMenuItem>,
    pub(super) has_submenu: bool,
    pub(super) has_bitmap: bool,
}

pub(super) static TF_MENU_VTBL: ITfMenu_Vtbl = ITfMenu_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: tf_menu_qi,
        AddRef: tf_menu_addref,
        Release: tf_menu_release,
    },
    AddMenuItem: tf_menu_add_item,
};

impl ManualTfMenu {
    pub(super) fn alloc(hmenu: HMENU) -> *mut Self {
        Box::into_raw(Box::new(Self {
            vtable: &TF_MENU_VTBL,
            ref_count: AtomicU32::new(1),
            hmenu,
            item_count: 0,
            items: Vec::new(),
            has_submenu: false,
            has_bitmap: false,
        }))
    }
}

pub(super) unsafe extern "system" fn tf_menu_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = &*riid;
    if *id == IUnknown::IID || *id == ITfMenu::IID {
        *ppv = this;
        tf_menu_addref(this);
        return S_OK;
    }
    *ppv = std::ptr::null_mut();
    E_NOINTERFACE
}

pub(super) unsafe extern "system" fn tf_menu_addref(this: *mut c_void) -> u32 {
    let me = &*(this as *const ManualTfMenu);
    me.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

pub(super) unsafe extern "system" fn tf_menu_release(this: *mut c_void) -> u32 {
    let me = &*(this as *const ManualTfMenu);
    let prev = me.ref_count.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut ManualTfMenu));
        0
    } else {
        prev - 1
    }
}

pub(super) unsafe extern "system" fn tf_menu_add_item(
    this: *mut c_void,
    uid: u32,
    dwflags: u32,
    hbmp: HBITMAP,
    _hbmpmask: HBITMAP,
    pch: PCWSTR,
    cch: u32,
    ppmenu: *mut *mut c_void,
) -> HRESULT {
    let me = &mut *(this as *mut ManualTfMenu);
    if !ppmenu.is_null() {
        *ppmenu = std::ptr::null_mut();
    }
    if (dwflags & TF_LBMENUF_SEPARATOR) != 0 {
        if !me.hmenu.0.is_null() {
            let _ = AppendMenuW(me.hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        me.items.push(TsfMenuItem {
            uid: 0,
            label: String::new(),
            checked: false,
            grayed: false,
            separator: true,
        });
        me.item_count += 1;
        return S_OK;
    }

    let label_slice = if !pch.0.is_null() && cch > 0 {
        std::slice::from_raw_parts(pch.0, cch as usize)
    } else {
        &[]
    };
    let label = String::from_utf16_lossy(label_slice).trim_end_matches('\0').to_string();
    let mut label_w = label_slice.to_vec();
    label_w.push(0);

    let checked = (dwflags & (TF_LBMENUF_CHECKED | TF_LBMENUF_RADIOCHECKED)) != 0;
    let grayed = (dwflags & TF_LBMENUF_GRAYED) != 0;
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }
    if grayed {
        flags |= MF_GRAYED;
    }

    if (dwflags & TF_LBMENUF_SUBMENU) != 0 && !ppmenu.is_null() {
        me.has_submenu = true;
        if !me.hmenu.0.is_null() {
            if let Ok(sub_hmenu) = CreatePopupMenu() {
                if AppendMenuW(
                    me.hmenu,
                    flags | MF_POPUP,
                    sub_hmenu.0 as usize,
                    PCWSTR(label_w.as_ptr()),
                ).is_ok() {
                    *ppmenu = ManualTfMenu::alloc(sub_hmenu).cast();
                    me.item_count += 1;
                    return S_OK;
                }
                let _ = DestroyMenu(sub_hmenu);
            }
        }
    }

    if !me.hmenu.0.is_null() {
        let _ = AppendMenuW(me.hmenu, flags, uid as usize, PCWSTR(label_w.as_ptr()));
        if !hbmp.0.is_null() {
            me.has_bitmap = true;
            let _ = SetMenuItemBitmaps(me.hmenu, uid, MF_BYCOMMAND, hbmp, hbmp);
        }
    } else if !hbmp.0.is_null() {
        me.has_bitmap = true;
    }
    me.items.push(TsfMenuItem {
        uid,
        label,
        checked,
        grayed,
        separator: false,
    });
    me.item_count += 1;
    S_OK
}

// Built-in Windows Language/Correction/Keyboard & Help LangBar CLSIDs (we want the active TIP items first)
pub(super) const GUID_MS_SYSTEM_LANGBAR: GUID = GUID::from_u128(0xBEBACC94_5CD3_4662_A1E0_F33199493669);
pub(super) const GUID_MS_LANGBAR_HELP: GUID = GUID::from_u128(0x5D997390_8320_400A_88E5_35B0C120F90B);

pub(super) unsafe fn collect_target_tsf_tids(extra_tid: u32) -> Vec<(u32, u32)> {
    let mut tids: Vec<(u32, u32)> = Vec::new();
    let self_pid = GetCurrentProcessId();
    fn push_tid_pid(tids: &mut Vec<(u32, u32)>, tid: u32, pid: u32) {
        if tid != 0 && !tids.iter().any(|&(t, _)| t == tid) {
            tids.push((tid, pid));
        }
    }
    unsafe fn push_hwnd(tids: &mut Vec<(u32, u32)>, self_pid: u32, hwnd: HWND) {
        if !hwnd.0.is_null() && !IsHungAppWindow(hwnd).as_bool() {
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != self_pid {
                push_tid_pid(tids, tid, pid);
            }
        }
    }

    let mut gti = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(0, &mut gti).is_ok() {
        push_hwnd(&mut tids, self_pid, gti.hwndFocus);
        push_hwnd(&mut tids, self_pid, gti.hwndActive);
    }
    if extra_tid != 0 {
        let mut gti_ext = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(extra_tid, &mut gti_ext).is_ok() {
            push_hwnd(&mut tids, self_pid, gti_ext.hwndFocus);
            push_hwnd(&mut tids, self_pid, gti_ext.hwndActive);
        }
    }
    push_hwnd(&mut tids, self_pid, GetForegroundWindow());
    push_tid_pid(&mut tids, extra_tid, 0);
    tids
}

pub(super) unsafe fn collect_candidate_langbar_tids(extra_tid: u32) -> Vec<(u32, u32)> {
    let mut tids = collect_target_tsf_tids(extra_tid);
    let self_pid = GetCurrentProcessId();

    // Fallback: scan up to 16 visible non-shell desktop top-level windows in Z-order
    // so right-clicking the taskbar after clicking the desktop still finds the active IME thread.
    let mut cur = GetTopWindow(None).unwrap_or_default();
    let mut inspected = 0usize;
    while !cur.0.is_null() && tids.len() < 16 && inspected < 48 {
        inspected += 1;
        if IsWindowVisible(cur).as_bool() {
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(cur, Some(&mut pid));
            if pid != self_pid && tid != 0 {
                let mut cls = [0u16; 64];
                let clen = GetClassNameW(cur, &mut cls) as usize;
                let cname = String::from_utf16_lossy(&cls[..clen]);
                if !matches!(
                    cname.as_str(),
                    "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
                ) {
                    if !tids.iter().any(|&(t, _)| t == tid) {
                        tids.push((tid, pid));
                    }
                }
            }
        }
        cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
    }
    tids
}

pub(super) unsafe fn collect_candidate_langbar_buttons(
    extra_tid: u32,
) -> Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)> {
    let active_clsid = load_last_input_switch_snapshot()
        .filter(InputSwitchSnapshot::is_meaningful)
        .and_then(|snap| {
            let profiles = enumerate_enabled_ime_profiles();
            match_input_switch_snapshot_to_profile(&snap, &profiles)
                .map(|idx| profiles[idx].clsid)
                .filter(|c| *c != GUID::zeroed())
        })
        .or_else(|| {
            CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .ok()
            .and_then(|m| {
                let mut active = TF_INPUTPROCESSORPROFILE::default();
                m.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active)
                    .ok()
                    .map(|_| active.clsid)
            })
        });

    let Ok(lbm) =
        CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
    else {
        return Vec::new();
    };

    let mut items: Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)> = Vec::new();
    let mut seen_keys: HashSet<(u32, [u8; 16], [u8; 16])> = HashSet::new();

    fn guid_key(g: &GUID) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&g.data1.to_le_bytes());
        b[4..6].copy_from_slice(&g.data2.to_le_bytes());
        b[6..8].copy_from_slice(&g.data3.to_le_bytes());
        b[8..16].copy_from_slice(&g.data4);
        b
    }

    unsafe fn push_item(
        item: ITfLangBarItem,
        owner_pid: u32,
        tid_rank: u32,
        seen_keys: &mut HashSet<(u32, [u8; 16], [u8; 16])>,
        items: &mut Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)>,
    ) {
        let mut info = TF_LANGBARITEMINFO::default();
        if item.GetInfo(&mut info).is_ok() {
            if info.clsidService == GUID_MS_SYSTEM_LANGBAR
                || info.clsidService == GUID_MS_LANGBAR_HELP
            {
                return;
            }
            let status = item.GetStatus().unwrap_or(0);
            if (status & TF_LBI_STATUS_DISABLED) != 0
                || ((status & TF_LBI_STATUS_HIDDEN) != 0 && info.guidItem != GUID_LBI_INPUTMODE)
            {
                return;
            }
            let key = (
                owner_pid,
                guid_key(&info.clsidService),
                guid_key(&info.guidItem),
            );
            if !seen_keys.insert(key) {
                return;
            }
            let btn_opt = item
                .cast::<ITfLangBarItemButton>()
                .map(TsfLangBarButton::Button)
                .or_else(|_| {
                    item.cast::<ITfLangBarItemBitmapButton>()
                        .map(TsfLangBarButton::BitmapButton)
                });
            if let Ok(btn) = btn_opt {
                items.push((info, btn, owner_pid, tid_rank));
            }
        }
    }

    unsafe fn scan_mgr(
        mgr: &ITfLangBarItemMgr,
        owner_pid: u32,
        tid_rank: u32,
        seen_keys: &mut HashSet<(u32, [u8; 16], [u8; 16])>,
        items: &mut Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)>,
    ) {
        // Query GUID_LBI_INPUTMODE directly first: several modern Chinese TIPs register it
        // in TSF without exposing it through EnumItems().
        if let Ok(input_mode) = mgr.GetItem(&GUID_LBI_INPUTMODE) {
            push_item(input_mode, owner_pid, tid_rank, seen_keys, items);
        }
        let Ok(enumerator) = mgr.EnumItems() else {
            return;
        };
        let mut buf: [Option<ITfLangBarItem>; 16] = Default::default();
        let mut fetched = 0u32;
        while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
            for item in buf.iter_mut().take(fetched as usize).filter_map(|x| x.take()) {
                push_item(item, owner_pid, tid_rank, seen_keys, items);
            }
            fetched = 0;
        }
    }

    let mut tids_with_items = 0usize;
    for (tid_rank, (tid, owner_pid)) in collect_candidate_langbar_tids(extra_tid)
        .into_iter()
        .enumerate()
    {
        let mut imgr: Option<ITfLangBarItemMgr> = None;
        let mut out_tid = 0u32;
        if lbm
            .GetThreadLangBarItemMgr(tid, &mut imgr, &mut out_tid)
            .is_ok()
        {
            if let Some(mgr) = imgr {
                let before = items.len();
                scan_mgr(&mgr, owner_pid, tid_rank as u32, &mut seen_keys, &mut items);
                if items.len() > before {
                    tids_with_items += 1;
                    let found_exact = items[before..].iter().any(|(info, _, _, _)| {
                        info.guidItem == GUID_LBI_INPUTMODE
                            && active_clsid
                                .is_some_and(|c| c != GUID::zeroed() && info.clsidService == c)
                    });
                    if found_exact || tids_with_items >= 4 {
                        break;
                    }
                }
            }
        }
    }

    if items.is_empty() {
        let self_pid = GetCurrentProcessId();
        let self_tid = GetCurrentThreadId();
        let mut imgr: Option<ITfLangBarItemMgr> = None;
        let mut out_tid = 0u32;
        if lbm
            .GetThreadLangBarItemMgr(self_tid, &mut imgr, &mut out_tid)
            .is_ok()
        {
            if let Some(mgr) = imgr {
                scan_mgr(&mgr, self_pid, 100, &mut seen_keys, &mut items);
            }
        }
        if items.is_empty() {
            if let Ok(tm) = CoCreateInstance::<_, ITfThreadMgr>(
                &CLSID_TF_ThreadMgr,
                None,
                CLSCTX_INPROC_SERVER,
            ) {
                if let Ok(mgr) = tm.cast::<ITfLangBarItemMgr>() {
                    scan_mgr(&mgr, self_pid, 101, &mut seen_keys, &mut items);
                }
            }
        }
    }

    items.sort_by_key(|(info, _, _, tid_rank)| {
        let matches_active = active_clsid
            .is_some_and(|c| c != GUID::zeroed() && info.clsidService == c);
        let is_input_mode = info.guidItem == GUID_LBI_INPUTMODE;
        let prio_exact = if matches_active && is_input_mode {
            0
        } else if matches_active {
            1
        } else if is_input_mode {
            2
        } else {
            3
        };
        let prio_style = if (info.dwStyle & TF_LBI_STYLE_BTN_MENU) != 0 {
            0
        } else {
            1
        };
        (prio_exact, *tid_rank, prio_style)
    });
    items
}

pub fn should_try_tsf_right_onclick_first(dw_style: u32, _is_input_mode: bool) -> bool {
    (dw_style & TF_LBI_STYLE_BTN_BUTTON) != 0 || (dw_style & TF_LBI_STYLE_BTN_MENU) == 0
}

#[allow(dead_code)]
pub fn try_native_tsf_left_click(
    icon_rect: RECT,
    anchor_pt: POINT,
    last_external_fg_tid: u32,
) -> bool {
    try_native_tsf_left_click_with_com(icon_rect, anchor_pt, last_external_fg_tid, None, || false)
}

pub(super) fn try_native_tsf_left_click_with_com(
    icon_rect: RECT,
    anchor_pt: POINT,
    last_external_fg_tid: u32,
    cached_lbm: Option<&ITfLangBarMgr>,
    is_stopped: impl Fn() -> bool,
) -> bool {
    unsafe fn try_tid(
        lbm: &ITfLangBarMgr,
        icon_rect: RECT,
        anchor_pt: POINT,
        tid: u32,
        owner_pid: u32,
        is_stopped: &impl Fn() -> bool,
    ) -> bool {
        let mut imgr: Option<ITfLangBarItemMgr> = None;
        let mut out_tid = 0u32;
        if lbm.GetThreadLangBarItemMgr(tid, &mut imgr, &mut out_tid).is_err() || is_stopped() {
            return false;
        }
        let Some(mgr) = imgr else {
            return false;
        };
        let Some(item) = find_tsf_input_mode_item(&mgr) else {
            return false;
        };
        if is_stopped() {
            return false;
        }
        let status = item.GetStatus().unwrap_or(0);
        if (status & TF_LBI_STATUS_DISABLED) != 0 || is_stopped() {
            return false;
        }
        let btn_opt = item
            .cast::<ITfLangBarItemButton>()
            .map(TsfLangBarButton::Button)
            .or_else(|_| {
                item.cast::<ITfLangBarItemBitmapButton>()
                    .map(TsfLangBarButton::BitmapButton)
            });
        if let Ok(btn) = btn_opt {
            if is_stopped() {
                return false;
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if owner_pid != 0 {
                let _ = AllowSetForegroundWindow(owner_pid);
            }
            if btn.on_click_hr(false, anchor_pt, &icon_rect) == S_OK {
                return true;
            }
        }
        false
    }

    unsafe {
        let owned_lbm;
        let lbm = if let Some(l) = cached_lbm {
            l
        } else {
            let Ok(created) =
                CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
            else {
                return false;
            };
            owned_lbm = created;
            &owned_lbm
        };
        let primary_tids = collect_target_tsf_tids(last_external_fg_tid);
        for &(tid, owner_pid) in &primary_tids {
            if is_stopped() {
                break;
            }
            if try_tid(lbm, icon_rect, anchor_pt, tid, owner_pid, &is_stopped) {
                return true;
            }
        }
        false
    }
}

pub fn try_native_tsf_right_click(
    hwnd: HWND,
    icon_rect: RECT,
    click_pt: POINT,
    is_top: bool,
    last_external_fg_tid: u32,
    restore_fg_hwnd: Option<HWND>,
) -> TsfRightClickOutcome {
    run_native_tsf_right_click(&TsfRightClickRequest {
        hwnd,
        icon_rect,
        click_pt,
        anchor_pt: click_pt,
        is_top,
        is_brand: false,
        last_external_fg_tid,
        restore_fg_hwnd,
    })
}

pub fn run_native_tsf_right_click(req: &TsfRightClickRequest) -> TsfRightClickOutcome {
    match prepare_native_tsf_right_click(req) {
        TsfPreparedRightClick::ModernMenu { items, button } => {
            TsfRightClickOutcome::ModernMenu { items, button }
        }
        TsfPreparedRightClick::NativePopup(popup) => {
            let _ = popup.show_modal();
            TsfRightClickOutcome::HandledNative
        }
        TsfPreparedRightClick::HandledNative => TsfRightClickOutcome::HandledNative,
        TsfPreparedRightClick::NotHandled => TsfRightClickOutcome::NotHandled,
    }
}

pub(super) fn restore_tsf_external_focus(owner_pid: u32, restore_fg_hwnd: Option<HWND>) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if owner_pid != 0 {
            let _ = AllowSetForegroundWindow(owner_pid);
        }
        if let Some(ext) = restore_fg_hwnd {
            if !ext.0.is_null() && IsWindow(ext).as_bool() && IsWindowVisible(ext).as_bool() {
                let mut ext_pid = 0;
                GetWindowThreadProcessId(ext, Some(&mut ext_pid));
                if owner_pid == 0 || ext_pid == owner_pid {
                    let _ = SetForegroundWindow(ext);
                }
            }
        }
    }
}

pub fn prepare_native_tsf_right_click(req: &TsfRightClickRequest) -> TsfPreparedRightClick {
    unsafe {
        for (info, btn, owner_pid, _) in collect_candidate_langbar_buttons(req.last_external_fg_tid) {
            let try_click_first =
                should_try_tsf_right_onclick_first(info.dwStyle, info.guidItem == GUID_LBI_INPUTMODE);
            if try_click_first {
                restore_tsf_external_focus(owner_pid, req.restore_fg_hwnd);
                if btn.on_click_hr(true, req.click_pt, &req.icon_rect) == S_OK {
                    return TsfPreparedRightClick::HandledNative;
                }
            }

            if let Ok(hmenu) = CreatePopupMenu() {
                let raw = ManualTfMenu::alloc(hmenu);
                tf_menu_addref(raw as *mut c_void);
                let popup = PendingNativeTsfPopup {
                    hmenu,
                    itf_menu: Some(ITfMenu::from_raw(raw.cast())),
                    raw,
                    button: btn.clone(),
                    owner_pid,
                    hwnd: req.hwnd,
                    icon_rect: req.icon_rect,
                    click_pt: req.click_pt,
                    is_top: req.is_top,
                    restore_fg_hwnd: req.restore_fg_hwnd,
                    cleaned_up: false,
                };
                if popup.itf_menu.as_ref().is_some_and(|menu| btn.init_menu(menu))
                    && (*raw).item_count > 0
                {
                    if !(*raw).has_submenu && !(*raw).has_bitmap && !(*raw).items.is_empty() {
                        return TsfPreparedRightClick::ModernMenu {
                            items: std::mem::take(&mut (*raw).items),
                            button: btn,
                        };
                    }
                    return TsfPreparedRightClick::NativePopup(popup);
                }
            }

            if !try_click_first {
                restore_tsf_external_focus(owner_pid, req.restore_fg_hwnd);
                if btn.on_click_hr(true, req.click_pt, &req.icon_rect) == S_OK {
                    return TsfPreparedRightClick::HandledNative;
                }
            }
        }

        TsfPreparedRightClick::NotHandled
    }
}

/// Legacy helper kept for compatibility; routes left/right click through foreground TSF LangBar items.
#[allow(dead_code)]
pub fn try_native_tsf_click(
    hwnd: HWND,
    icon_rect: RECT,
    anchor_pt: POINT,
    is_top: bool,
    right_click: bool,
) -> bool {
    if right_click {
        match try_native_tsf_right_click(hwnd, icon_rect, anchor_pt, is_top, 0, None) {
            TsfRightClickOutcome::ModernMenu { button, .. } => {
                button.on_click(true, anchor_pt, &icon_rect)
            }
            TsfRightClickOutcome::HandledNative => true,
            TsfRightClickOutcome::NotHandled => false,
        }
    } else {
        try_native_tsf_left_click(icon_rect, anchor_pt, 0)
    }
}

