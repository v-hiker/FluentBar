use super::*;

#[repr(C)]
pub(super) struct IInputSwitchControlVtblLegacy {
    pub(super) base: IUnknown_Vtbl,
    pub(super) init: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub(super) set_callback: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(super) show_input_switch: unsafe extern "system" fn(*mut c_void, *const RECT) -> HRESULT,
    pub(super) get_profile_count: unsafe extern "system" fn(*mut c_void, *mut u32, *mut BOOL) -> HRESULT,
    pub(super) get_current_profile: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(super) register_hotkeys: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub(super) click_ime_mode_item: unsafe extern "system" fn(*mut c_void, i32, POINT, *const RECT) -> HRESULT,
    pub(super) force_hide: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub(super) show_touch_keyboard_input_switch:
        unsafe extern "system" fn(*mut c_void, *const RECT, i32, i32, u32, i32) -> HRESULT,
    pub(super) get_context_flags: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub(super) set_context_override_mode: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub(super) get_current_ime_mode_item: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(super) activate_input_profile: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    pub(super) set_user_sid: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

#[repr(C)]
pub(super) struct IInputSwitchControlVtblSv2 {
    pub(super) base: IUnknown_Vtbl,
    pub(super) init: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub(super) set_callback: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(super) show_input_switch: unsafe extern "system" fn(*mut c_void, *const RECT) -> HRESULT,
    pub(super) get_profile_count: unsafe extern "system" fn(*mut c_void, *mut u32, *mut BOOL) -> HRESULT,
    pub(super) get_current_profile: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(super) register_hotkeys: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub(super) click_ime_mode_item: unsafe extern "system" fn(*mut c_void, i32, POINT, *const RECT) -> HRESULT,
    pub(super) click_ime_mode_item_with_anchor:
        unsafe extern "system" fn(*mut c_void, i32, *mut c_void) -> HRESULT,
    pub(super) force_hide: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub(super) show_touch_keyboard_input_switch:
        unsafe extern "system" fn(*mut c_void, *const RECT, i32, i32, u32, i32) -> HRESULT,
    pub(super) get_context_flags: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub(super) set_context_override_mode: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub(super) get_current_ime_mode_item: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(super) activate_input_profile: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    pub(super) set_user_sid: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(super) struct InputSwitchProfileDataSv2 {
    pub(super) hkl: u32,
    pub(super) short_language_name: PWSTR,
    pub(super) language_name: PWSTR,
    pub(super) short_layout_name: PWSTR,
    pub(super) layout_name: PWSTR,
    pub(super) short_layout_is_diff: BOOL,
    pub(super) is_ime: BOOL,
    pub(super) desktop_incompat_ime: BOOL,
    pub(super) immersive_incompat_ime: BOOL,
    pub(super) _gap_ni: [u8; 8],
    pub(super) bcp47: PWSTR,
    pub(super) font_face_name: PWSTR,
    pub(super) font_size_adjustment: i32,
    pub(super) font_baseline_adjustment: i32,
    pub(super) font_vertical: BOOL,
    pub(super) ime_icon_file_name: PWSTR,
    pub(super) ime_icon_index: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(super) struct InputSwitchProfileDataLegacy {
    pub(super) hkl: u32,
    pub(super) short_language_name: PWSTR,
    pub(super) language_name: PWSTR,
    pub(super) short_layout_name: PWSTR,
    pub(super) layout_name: PWSTR,
    pub(super) short_layout_is_diff: BOOL,
    pub(super) is_ime: BOOL,
    pub(super) desktop_incompat_ime: BOOL,
    pub(super) immersive_incompat_ime: BOOL,
    pub(super) bcp47: PWSTR,
    pub(super) font_face_name: PWSTR,
    pub(super) font_size_adjustment: i32,
    pub(super) font_baseline_adjustment: i32,
    pub(super) font_vertical: BOOL,
    pub(super) ime_icon_file_name: PWSTR,
    pub(super) ime_icon_index: i32,
}

#[repr(C)]
union InputSwitchProfileBuffer {
    sv2: InputSwitchProfileDataSv2,
    legacy: InputSwitchProfileDataLegacy,
    _guard: [u8; 256],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(super) struct InputSwitchImeModeData {
    pub(super) tooltip: PWSTR,
    pub(super) hicon: HICON,
    pub(super) disabled: BOOL,
    pub(super) hidden: BOOL,
    pub(super) icon_glyph: PWSTR,
    pub(super) reserved: *mut c_void,
}

#[repr(C)]
union InputSwitchImeModeBuffer {
    data: InputSwitchImeModeData,
    _guard: [u8; 128],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InputSwitchSnapshot {
    pub hkl: u32,
    pub lang_id: u16,
    pub short_lang: String,
    pub layout_name: String,
    pub is_ime: bool,
    pub bcp47: String,
    pub icon_file: String,
    pub icon_index: i32,
}

impl InputSwitchSnapshot {
    pub(crate) fn is_meaningful(&self) -> bool {
        let has_identity = !self.layout_name.is_empty()
            || !self.bcp47.is_empty()
            || !self.icon_file.is_empty()
            || !self.short_lang.is_empty();
        if !has_identity {
            return false;
        }
        self.is_ime || self.hkl != 0 || self.lang_id != 0
    }
}

pub(crate) fn bcp47_to_lang_id(tag: &str) -> u16 {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let wide = to_wide(trimmed);
    let lcid = unsafe { LocaleNameToLCID(PCWSTR(wide.as_ptr()), 0) };
    if lcid != 0 && lcid != 0x1000 {
        return (lcid & 0xFFFF) as u16;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("zh-hans") || lower.starts_with("zh-cn") || lower.starts_with("zh-sg") {
        0x0804
    } else if lower.starts_with("zh-hant") || lower.starts_with("zh-tw") {
        0x0404
    } else if lower.starts_with("zh-hk") {
        0x0C04
    } else if lower.starts_with("zh-mo") {
        0x1404
    } else if lower.starts_with("zh") {
        0x0804
    } else if lower.starts_with("en-us") {
        0x0409
    } else if lower.starts_with("en-gb") {
        0x0809
    } else if lower.starts_with("en") {
        0x0409
    } else if lower.starts_with("ja") {
        0x0411
    } else if lower.starts_with("ko") {
        0x0412
    } else if lower.starts_with("de") {
        0x0407
    } else if lower.starts_with("fr") {
        0x040C
    } else if lower.starts_with("es") {
        0x040A
    } else if lower.starts_with("ru") {
        0x0419
    } else if lower.starts_with("it") {
        0x0410
    } else if lower.starts_with("pt") {
        0x0416
    } else {
        0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InputSwitchModeSnapshot {
    pub tooltip: String,
    pub disabled: bool,
    pub hidden: bool,
    pub glyph: String,
    pub has_icon: bool,
    pub icon: Option<ImeModeIcon>,
}

pub(super) static IME_LAST_SWITCH_SNAPSHOT: Mutex<Option<InputSwitchSnapshot>> = Mutex::new(None);
pub(super) static IME_INPUT_SWITCH_EVENT_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) fn store_last_input_switch_snapshot(snap: Option<InputSwitchSnapshot>) {
    if let Ok(mut guard) = IME_LAST_SWITCH_SNAPSHOT.lock() {
        *guard = snap;
    }
}

pub(super) fn load_last_input_switch_snapshot() -> Option<InputSwitchSnapshot> {
    IME_LAST_SWITCH_SNAPSHOT
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

pub(super) unsafe fn take_co_task_pwstr(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(ptr.0, 1024);
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let out = String::from_utf16_lossy(&slice[..len]).trim().to_string();
    CoTaskMemFree(Some(ptr.0 as *const c_void));
    out
}

#[repr(C)]
pub(super) struct IInputSwitchCallbackVtbl {
    pub(super) base: IUnknown_Vtbl,
    pub(super) on_update_profile: unsafe extern "system" fn(*mut c_void, *const c_void) -> HRESULT,
    pub(super) on_update_tsf_floating_flags: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub(super) on_profile_count_change: unsafe extern "system" fn(*mut c_void, u32, BOOL) -> HRESULT,
    pub(super) on_show_hide: unsafe extern "system" fn(*mut c_void, BOOL, BOOL, BOOL) -> HRESULT,
    pub(super) on_ime_mode_item_update: unsafe extern "system" fn(*mut c_void, *const c_void) -> HRESULT,
    pub(super) on_modality_selected: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub(super) on_context_flags_change: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub(super) on_touch_keyboard_manual_invoke: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub(super) _extra: [unsafe extern "system" fn(*mut c_void, usize, usize, usize) -> HRESULT; 16],
}

#[repr(C)]
pub(super) struct InputSwitchCallbackObj {
    pub(super) vtbl: *const IInputSwitchCallbackVtbl,
    pub(super) refs: AtomicU32,
}

pub(super) static INPUT_SWITCH_CALLBACK_VTBL: IInputSwitchCallbackVtbl = IInputSwitchCallbackVtbl {
    base: IUnknown_Vtbl {
        QueryInterface: input_switch_cb_qi,
        AddRef: input_switch_cb_addref,
        Release: input_switch_cb_release,
    },
    on_update_profile: input_switch_cb_on_update_profile,
    on_update_tsf_floating_flags: input_switch_cb_on_u32_wake,
    on_profile_count_change: input_switch_cb_on_profile_count_change,
    on_show_hide: input_switch_cb_on_show_hide,
    on_ime_mode_item_update: input_switch_cb_on_ime_mode_item_update,
    on_modality_selected: input_switch_cb_on_i32,
    on_context_flags_change: input_switch_cb_on_u32_wake,
    on_touch_keyboard_manual_invoke: input_switch_cb_on_void,
    _extra: [input_switch_cb_on_extra; 16],
};

pub(super) unsafe extern "system" fn input_switch_cb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_NOINTERFACE;
    }
    let iid = *riid;
    if iid == IUnknown::IID || iid == IID_IINPUT_SWITCH_CALLBACK {
        *ppv = this;
        input_switch_cb_addref(this);
        S_OK
    } else {
        E_NOINTERFACE
    }
}

pub(super) unsafe extern "system" fn input_switch_cb_addref(this: *mut c_void) -> u32 {
    let obj = &*(this as *const InputSwitchCallbackObj);
    obj.refs.fetch_add(1, Ordering::Relaxed) + 1
}

pub(super) unsafe extern "system" fn input_switch_cb_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const InputSwitchCallbackObj);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut InputSwitchCallbackObj));
    }
    prev.saturating_sub(1)
}

pub(super) unsafe extern "system" fn input_switch_cb_on_update_profile(
    _this: *mut c_void,
    _data: *const c_void,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_profile_count_change(
    _this: *mut c_void,
    _count: u32,
    _ime_visible: BOOL,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_ime_mode_item_update(
    _this: *mut c_void,
    _data: *const c_void,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_u32_wake(_this: *mut c_void, _: u32) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_extra(
    _this: *mut c_void,
    _: usize,
    _: usize,
    _: usize,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_show_hide(
    _this: *mut c_void,
    _: BOOL,
    _: BOOL,
    _: BOOL,
) -> HRESULT {
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_i32(_this: *mut c_void, _: i32) -> HRESULT {
    S_OK
}

pub(super) unsafe extern "system" fn input_switch_cb_on_void(_this: *mut c_void) -> HRESULT {
    S_OK
}

pub(super) struct InputSwitchClient {
    pub(super) raw: NonNull<c_void>,
    pub(super) is_sv2: bool,
    pub(super) callback: *mut InputSwitchCallbackObj,
}

impl InputSwitchClient {
    pub(super) fn new(with_callback: bool) -> Option<Self> {
        let ver = crate::native::compat::os_capabilities().version;
        let is_sv2 = input_switch_uses_sv2_abi(ver.major, ver.build);
        unsafe {
            let unk = CoCreateInstance::<_, IUnknown>(
                &CLSID_INPUT_SWITCH_CONTROL,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .ok()?;
            let mut iface_raw: *mut c_void = std::ptr::null_mut();
            let qi_hr = (Interface::vtable(&unk).QueryInterface)(
                Interface::as_raw(&unk),
                &IID_IINPUT_SWITCH_CONTROL,
                &mut iface_raw,
            );
            drop(unk);
            let raw = if qi_hr.is_ok() {
                NonNull::new(iface_raw)?
            } else {
                return None;
            };

            let init_fn = if is_sv2 {
                (*(raw.as_ptr() as *const *const IInputSwitchControlVtblSv2))
                    .as_ref()?
                    .init
            } else {
                (*(raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy))
                    .as_ref()?
                    .init
            };

            let init_hr = if is_sv2 {
                let hr = init_fn(raw.as_ptr(), ISCT_IDL_DESKTOP_XAML);
                if hr.is_ok() {
                    hr
                } else {
                    init_fn(raw.as_ptr(), ISCT_IDL_DESKTOP)
                }
            } else {
                init_fn(raw.as_ptr(), ISCT_IDL_DESKTOP)
            };
            if init_hr.is_err() {
                let release_fn = (*(raw.as_ptr() as *const *const IUnknown_Vtbl))
                    .as_ref()
                    .map(|v| v.Release);
                if let Some(rel) = release_fn {
                    rel(raw.as_ptr());
                }
                return None;
            }

            let mut callback = std::ptr::null_mut();
            if with_callback {
                let cb_ptr = Box::into_raw(Box::new(InputSwitchCallbackObj {
                    vtbl: &INPUT_SWITCH_CALLBACK_VTBL,
                    refs: AtomicU32::new(1),
                }));
                let set_cb_fn = if is_sv2 {
                    (*(raw.as_ptr() as *const *const IInputSwitchControlVtblSv2))
                        .as_ref()?
                        .set_callback
                } else {
                    (*(raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy))
                        .as_ref()?
                        .set_callback
                };
                if set_cb_fn(raw.as_ptr(), cb_ptr as *mut c_void).is_ok() {
                    callback = cb_ptr;
                } else {
                    input_switch_cb_release(cb_ptr as *mut c_void);
                }
            }

            Some(Self {
                raw,
                is_sv2,
                callback,
            })
        }
    }

    pub(super) fn get_current_profile(&self) -> Option<InputSwitchSnapshot> {
        unsafe {
            let mut buf: InputSwitchProfileBuffer = std::mem::zeroed();
            let hr = if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.get_current_profile)(self.raw.as_ptr(), &mut buf as *mut _ as *mut c_void)
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.get_current_profile)(self.raw.as_ptr(), &mut buf as *mut _ as *mut c_void)
            };
            if hr.is_err() {
                return None;
            }
            if self.is_sv2 {
                let d = buf.sv2;
                let short_lang = take_co_task_pwstr(d.short_language_name);
                let _lang_name = take_co_task_pwstr(d.language_name);
                let _short_layout = take_co_task_pwstr(d.short_layout_name);
                let layout_name = take_co_task_pwstr(d.layout_name);
                let bcp47 = take_co_task_pwstr(d.bcp47);
                let _font_face = take_co_task_pwstr(d.font_face_name);
                let icon_file = take_co_task_pwstr(d.ime_icon_file_name);
                let icon_index = if icon_file.is_empty() { 0 } else { d.ime_icon_index };
                let raw_lang_id = (d.hkl & 0xFFFF) as u16;
                let lang_id = if raw_lang_id != 0 {
                    raw_lang_id
                } else {
                    bcp47_to_lang_id(&bcp47)
                };
                let is_ime = d.is_ime.as_bool()
                    || (d.hkl == 0 && (!layout_name.is_empty() || !icon_file.is_empty()));
                Some(InputSwitchSnapshot {
                    hkl: d.hkl,
                    lang_id,
                    short_lang,
                    layout_name,
                    is_ime,
                    bcp47,
                    icon_file,
                    icon_index,
                })
            } else {
                let d = buf.legacy;
                let short_lang = take_co_task_pwstr(d.short_language_name);
                let _lang_name = take_co_task_pwstr(d.language_name);
                let _short_layout = take_co_task_pwstr(d.short_layout_name);
                let layout_name = take_co_task_pwstr(d.layout_name);
                let bcp47 = take_co_task_pwstr(d.bcp47);
                let _font_face = take_co_task_pwstr(d.font_face_name);
                let icon_file = take_co_task_pwstr(d.ime_icon_file_name);
                let icon_index = if icon_file.is_empty() { 0 } else { d.ime_icon_index };
                let raw_lang_id = (d.hkl & 0xFFFF) as u16;
                let lang_id = if raw_lang_id != 0 {
                    raw_lang_id
                } else {
                    bcp47_to_lang_id(&bcp47)
                };
                let is_ime = d.is_ime.as_bool()
                    || (d.hkl == 0 && (!layout_name.is_empty() || !icon_file.is_empty()));
                Some(InputSwitchSnapshot {
                    hkl: d.hkl,
                    lang_id,
                    short_lang,
                    layout_name,
                    is_ime,
                    bcp47,
                    icon_file,
                    icon_index,
                })
            }
        }
    }

    pub(super) fn get_current_ime_mode_item(&self) -> Option<InputSwitchModeSnapshot> {
        unsafe {
            let mut buf: InputSwitchImeModeBuffer = std::mem::zeroed();
            let hr = if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.get_current_ime_mode_item)(
                    self.raw.as_ptr(),
                    &mut buf as *mut _ as *mut c_void,
                )
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.get_current_ime_mode_item)(
                    self.raw.as_ptr(),
                    &mut buf as *mut _ as *mut c_void,
                )
            };
            if hr.is_err() {
                return None;
            }
            let d = buf.data;
            let tooltip = take_co_task_pwstr(d.tooltip);
            let glyph = take_co_task_pwstr(d.icon_glyph);
            let has_icon = !d.hicon.0.is_null();
            let icon = if has_icon {
                let extracted = extract_hicon_premul_bgra(d.hicon).map(|(w, h, bgra)| {
                    let hash = hash_bytes_fnv1a(&bgra);
                    ImeModeIcon {
                        w,
                        h,
                        hash,
                        text_color_icon: false,
                        bgra,
                    }
                });
                let _ = DestroyIcon(d.hicon);
                extracted
            } else {
                None
            };
            Some(InputSwitchModeSnapshot {
                tooltip,
                disabled: d.disabled.as_bool(),
                hidden: d.hidden.as_bool(),
                glyph,
                has_icon,
                icon,
            })
        }
    }

    pub(super) fn click_ime_mode_item(&self, click_type: i32, pt: POINT, rect: &RECT) -> HRESULT {
        unsafe {
            if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.click_ime_mode_item)(self.raw.as_ptr(), click_type, pt, rect)
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.click_ime_mode_item)(self.raw.as_ptr(), click_type, pt, rect)
            }
        }
    }

    pub(super) fn activate_input_profile(&self, tip_str: &str) -> bool {
        let wide = to_wide(tip_str);
        unsafe {
            let hr = if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.activate_input_profile)(self.raw.as_ptr(), PCWSTR(wide.as_ptr()))
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.activate_input_profile)(self.raw.as_ptr(), PCWSTR(wide.as_ptr()))
            };
            hr.is_ok()
        }
    }
}

impl Drop for InputSwitchClient {
    fn drop(&mut self) {
        unsafe {
            if !self.callback.is_null() {
                if self.is_sv2 {
                    let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                    let _ = (vtbl.set_callback)(self.raw.as_ptr(), std::ptr::null_mut());
                } else {
                    let vtbl =
                        &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                    let _ = (vtbl.set_callback)(self.raw.as_ptr(), std::ptr::null_mut());
                }
                input_switch_cb_release(self.callback as *mut c_void);
                self.callback = std::ptr::null_mut();
            }
            let unk_vtbl = &*(*(self.raw.as_ptr() as *const *const IUnknown_Vtbl));
            (unk_vtbl.Release)(self.raw.as_ptr());
        }
    }
}

pub(crate) fn expand_env_vars_in_path(path: &str) -> String {
    let trimmed = path.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut rest = trimmed;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after_start[end + 1..];
        } else {
            out.push('%');
            out.push_str(after_start);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn normalize_ime_icon_path(path: &str) -> String {
    let expanded = expand_env_vars_in_path(path);
    if expanded.is_empty() {
        return String::new();
    }
    expanded.replace('/', "\\").to_ascii_lowercase()
}

pub(super) fn lookup_tip_registry_by_snapshot(
    lang_id: u16,
    snap: &InputSwitchSnapshot,
) -> Option<(String, String, i32)> {
    if lang_id == 0 {
        return None;
    }
    let target_name = snap.layout_name.trim();
    let target_icon = normalize_ime_icon_path(&snap.icon_file);
    let mut seen: HashSet<(u128, u128)> = HashSet::new();
    let mut candidates: Vec<(String, String, i32)> = Vec::new();

    for (root, base) in [
        (HKEY_CURRENT_USER, "Software\\Microsoft\\CTF\\TIP"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\CTF\\TIP"),
    ] {
        for clsid_str in enum_reg_subkeys(root, base) {
            let Some(svc) = parse_braced_guid(&clsid_str) else {
                continue;
            };
            let lp_path = format!("{base}\\{clsid_str}\\LanguageProfile\\0x{lang_id:08X}");
            for prof_str in enum_reg_subkeys(root, &lp_path) {
                let Some(gp) = parse_braced_guid(&prof_str) else {
                    continue;
                };
                if !seen.insert((svc.to_u128(), gp.to_u128())) {
                    continue;
                }
                if let Some(info) = read_tip_registry_info(lang_id, &svc, &gp) {
                    if !target_name.is_empty() && info.0.trim().eq_ignore_ascii_case(target_name) {
                        return Some(info);
                    }
                    candidates.push(info);
                }
            }
        }
    }

    if !target_icon.is_empty() {
        let path_matches: Vec<(String, String, i32)> = candidates
            .iter()
            .filter(|(_, ifile, _)| normalize_ime_icon_path(ifile) == target_icon)
            .cloned()
            .collect();
        if let Some(exact) = path_matches
            .iter()
            .find(|(_, _, iidx)| *iidx == snap.icon_index)
            .cloned()
        {
            return Some(exact);
        }
        if path_matches.len() == 1 {
            return path_matches.into_iter().next();
        }
    }

    if !target_name.is_empty() {
        let target_lower = target_name.to_ascii_lowercase();
        let fuzzy: Vec<(String, String, i32)> = candidates
            .into_iter()
            .filter(|(desc, _, _)| {
                let d = desc.trim().to_ascii_lowercase();
                !d.is_empty() && (d.contains(&target_lower) || target_lower.contains(&d))
            })
            .collect();
        if fuzzy.len() == 1 {
            return fuzzy.into_iter().next();
        }
    }

    None
}

pub(crate) fn match_input_switch_snapshot_to_profile(
    snap: &InputSwitchSnapshot,
    profiles: &[ImeProfileInfo],
) -> Option<usize> {
    if !snap.is_meaningful() {
        return None;
    }
    if snap.is_ime {
        let name_norm = snap.layout_name.trim();
        let icon_norm = normalize_ime_icon_path(&snap.icon_file);
        let tip_indices: Vec<usize> = profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR
                    && (snap.lang_id == 0 || p.lang_id == snap.lang_id)
            })
            .map(|(i, _)| i)
            .collect();

        if !icon_norm.is_empty() && !name_norm.is_empty() {
            if let Some(&idx) = tip_indices.iter().find(|&&i| {
                let p = &profiles[i];
                normalize_ime_icon_path(&p.icon_file) == icon_norm
                    && p.icon_index == snap.icon_index
                    && p.description.trim().eq_ignore_ascii_case(name_norm)
            }) {
                return Some(idx);
            }
        }
        if !name_norm.is_empty() {
            let exact_name: Vec<usize> = tip_indices
                .iter()
                .copied()
                .filter(|&i| profiles[i].description.trim().eq_ignore_ascii_case(name_norm))
                .collect();
            if let Some(&idx) = exact_name.iter().find(|&&i| profiles[i].enabled) {
                return Some(idx);
            }
            if let Some(&idx) = exact_name.first() {
                return Some(idx);
            }
        }
        if !icon_norm.is_empty() {
            let icon_matches: Vec<usize> = tip_indices
                .iter()
                .copied()
                .filter(|&i| {
                    normalize_ime_icon_path(&profiles[i].icon_file) == icon_norm
                        && profiles[i].icon_index == snap.icon_index
                })
                .collect();
            if icon_matches.len() == 1 {
                return Some(icon_matches[0]);
            }
            let enabled_icon: Vec<usize> = icon_matches
                .iter()
                .copied()
                .filter(|&i| profiles[i].enabled)
                .collect();
            if enabled_icon.len() == 1 {
                return Some(enabled_icon[0]);
            }
            if icon_matches.is_empty() {
                let path_only: Vec<usize> = tip_indices
                    .iter()
                    .copied()
                    .filter(|&i| normalize_ime_icon_path(&profiles[i].icon_file) == icon_norm)
                    .collect();
                if path_only.len() == 1 {
                    return Some(path_only[0]);
                }
                let enabled_path_only: Vec<usize> = path_only
                    .iter()
                    .copied()
                    .filter(|&i| profiles[i].enabled)
                    .collect();
                if enabled_path_only.len() == 1 {
                    return Some(enabled_path_only[0]);
                }
            }
        }
        if !name_norm.is_empty() {
            let name_lower = name_norm.to_ascii_lowercase();
            let fuzzy_enabled: Vec<usize> = tip_indices
                .iter()
                .copied()
                .filter(|&i| {
                    if !profiles[i].enabled {
                        return false;
                    }
                    let d = profiles[i].description.trim().to_ascii_lowercase();
                    !d.is_empty() && (d.contains(&name_lower) || name_lower.contains(&d))
                })
                .collect();
            if fuzzy_enabled.len() == 1 {
                return Some(fuzzy_enabled[0]);
            }
        }
        None
    } else {
        let kbd_indices: Vec<usize> = profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| p.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT)
            .map(|(i, _)| i)
            .collect();
        if let Some(&idx) = kbd_indices
            .iter()
            .find(|&&i| ((profiles[i].hkl as usize) & 0xFFFF_FFFF) as u32 == snap.hkl)
        {
            return Some(idx);
        }
        let target_klid = hkl_to_klid(snap.hkl as isize, snap.lang_id);
        if let Some(&idx) = kbd_indices.iter().find(|&&i| {
            profiles[i].lang_id == snap.lang_id
                && hkl_to_klid(profiles[i].hkl, profiles[i].lang_id) == target_klid
        }) {
            return Some(idx);
        }
        let same_lang: Vec<usize> = kbd_indices
            .iter()
            .copied()
            .filter(|&i| profiles[i].lang_id == snap.lang_id)
            .collect();
        if same_lang.len() == 1 {
            return Some(same_lang[0]);
        }
        None
    }
}

pub(crate) fn apply_input_switch_active_profile(
    profiles: &mut [ImeProfileInfo],
    snap: &InputSwitchSnapshot,
) -> bool {
    let Some(idx) = match_input_switch_snapshot_to_profile(snap, profiles) else {
        return false;
    };
    for (i, p) in profiles.iter_mut().enumerate() {
        p.is_active = i == idx;
    }
    true
}

pub(crate) fn infer_native_mode_from_input_switch_mode(
    mode: &InputSwitchModeSnapshot,
) -> Option<bool> {
    if let Some(ch) = mode.glyph.chars().next() {
        match ch {
            '\u{E97E}' | '\u{E97F}' => return Some(false),
            '\u{E97D}' | '\u{E981}' | '\u{E984}' | '\u{E985}'
            | '\u{E986}' | '\u{E987}' | '\u{E988}' | '\u{E989}' | '\u{E98A}' => return Some(true),
            _ => {}
        }
    }
    let tip = mode.tooltip.trim().to_ascii_lowercase();
    if tip.is_empty() {
        return None;
    }
    if tip.contains("中/英") || tip.contains("中英") || tip.contains("chinese/english") {
        return None;
    }
    let has_en = tip.contains("english")
        || tip.contains("英文")
        || tip.contains("alphanumeric")
        || tip.contains("半角英数");
    let has_native = tip.contains("中文")
        || tip.contains("chinese")
        || tip.contains("hiragana")
        || tip.contains("平仮名");
    match (has_native, has_en) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TsfModeProbe {
    Present,
    Absent,
    Unavailable,
}

pub fn is_cjk_lang_id(lang_id: u16) -> bool {
    matches!(lang_id & 0x03FF, 0x04 | 0x11 | 0x12)
}

pub fn ime_lang_short_code(lang_id: u16) -> String {
    match lang_id & 0x03FF {
        0x04 => "ZH".to_string(),
        0x09 => "EN".to_string(),
        0x11 => "JP".to_string(),
        0x12 => "KO".to_string(),
        0x07 => "DE".to_string(),
        0x0C => "FR".to_string(),
        0x0A => "ES".to_string(),
        0x19 => "RU".to_string(),
        0x10 => "IT".to_string(),
        0x16 => "PT".to_string(),
        _ => "KB".to_string(),
    }
}

pub fn fallback_mode_label(lang_id: u16, is_native_mode: bool) -> &'static str {
    match lang_id & 0x03FF {
        0x04 => {
            if is_native_mode {
                "中"
            } else {
                "英"
            }
        }
        0x11 => {
            if is_native_mode {
                "あ"
            } else {
                "A"
            }
        }
        0x12 => {
            if is_native_mode {
                "한"
            } else {
                "A"
            }
        }
        _ => {
            if is_native_mode {
                "IME"
            } else {
                "A"
            }
        }
    }
}

pub fn should_show_ime_mode_button(
    is_tip_profile: bool,
    hkl_is_imm_ime: bool,
    lang_id: u16,
    tsf_probe: TsfModeProbe,
) -> bool {
    if tsf_probe == TsfModeProbe::Present {
        return true;
    }
    if !is_tip_profile && !hkl_is_imm_ime {
        return false;
    }
    is_cjk_lang_id(lang_id)
}

pub(super) fn hash_bytes_fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub(super) unsafe fn find_tsf_input_mode_item(imgr: &ITfLangBarItemMgr) -> Option<ITfLangBarItem> {
    if let Ok(item) = imgr.GetItem(&GUID_LBI_INPUTMODE) {
        return Some(item);
    }
    let Ok(enumerator) = imgr.EnumItems() else {
        return None;
    };
    let mut buf: [Option<ITfLangBarItem>; 16] = Default::default();
    let mut fetched = 0u32;
    while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
        for item in buf.iter_mut().take(fetched as usize).filter_map(|x| x.take()) {
            let mut info = TF_LANGBARITEMINFO::default();
            if item.GetInfo(&mut info).is_ok() {
                if info.clsidService == GUID_MS_SYSTEM_LANGBAR
                    || info.clsidService == GUID_MS_LANGBAR_HELP
                {
                    continue;
                }
                if info.guidItem == GUID_LBI_INPUTMODE {
                    return Some(item);
                }
            }
        }
        fetched = 0;
    }
    None
}

#[allow(dead_code)]
pub(super) unsafe fn probe_tsf_input_mode(
    target_hwnd: HWND,
    target_tid: u32,
    cached_lbm: Option<&ITfLangBarMgr>,
) -> (TsfModeProbe, Option<ImeModeIcon>, String, String, Option<GUID>) {
    if target_tid == 0 || (!target_hwnd.0.is_null() && IsHungAppWindow(target_hwnd).as_bool()) {
        return (
            TsfModeProbe::Unavailable,
            None,
            String::new(),
            String::new(),
            None,
        );
    }
    let owned_lbm;
    let lbm = if let Some(l) = cached_lbm {
        l
    } else {
        let Ok(created) =
            CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
        else {
            return (
                TsfModeProbe::Unavailable,
                None,
                String::new(),
                String::new(),
                None,
            );
        };
        owned_lbm = created;
        &owned_lbm
    };
    let mut imgr_opt: Option<ITfLangBarItemMgr> = None;
    let mut out_tid = 0u32;
    if lbm
        .GetThreadLangBarItemMgr(target_tid, &mut imgr_opt, &mut out_tid)
        .is_err()
    {
        return (
            TsfModeProbe::Unavailable,
            None,
            String::new(),
            String::new(),
            None,
        );
    }
    let Some(imgr) = imgr_opt else {
        return (
            TsfModeProbe::Unavailable,
            None,
            String::new(),
            String::new(),
            None,
        );
    };
    let Some(item) = find_tsf_input_mode_item(&imgr) else {
        return (
            TsfModeProbe::Absent,
            None,
            String::new(),
            String::new(),
            None,
        );
    };
    let status = item.GetStatus().unwrap_or(0);
    if (status & TF_LBI_STATUS_DISABLED) != 0 {
        return (
            TsfModeProbe::Absent,
            None,
            String::new(),
            String::new(),
            None,
        );
    }

    let mut info = TF_LANGBARITEMINFO::default();
    let got_info = item.GetInfo(&mut info).is_ok();
    let svc_clsid = if got_info && info.clsidService != GUID::zeroed() {
        Some(info.clsidService)
    } else {
        None
    };
    let text_color_icon = got_info && (info.dwStyle & TF_LBI_STYLE_TEXTCOLORICON) != 0;
    let tooltip = item
        .GetTooltipString()
        .ok()
        .map(|b| b.to_string().trim().to_string())
        .unwrap_or_default();

    let mut mode_text = String::new();
    let mut mode_icon: Option<ImeModeIcon> = None;

    if let Ok(btn) = item.cast::<ITfLangBarItemButton>() {
        if let Ok(txt) = btn.GetText() {
            let t = txt.to_string().trim().to_string();
            if !t.is_empty() && t.chars().count() <= 3 {
                mode_text = t;
            }
        }
        if let Ok(hicon) = btn.GetIcon() {
            if !hicon.0.is_null() {
                if let Some((w, h, bgra)) = extract_hicon_premul_bgra(hicon) {
                    let hash = hash_bytes_fnv1a(&bgra);
                    mode_icon = Some(ImeModeIcon {
                        w,
                        h,
                        hash,
                        text_color_icon,
                        bgra,
                    });
                }
                let _ = DestroyIcon(hicon);
            }
        }
    } else if let Ok(bmp_btn) = item.cast::<ITfLangBarItemBitmapButton>() {
        if let Ok(txt) = bmp_btn.GetText() {
            let t = txt.to_string().trim().to_string();
            if !t.is_empty() && t.chars().count() <= 3 {
                mode_text = t;
            }
        }
    }

    (TsfModeProbe::Present, mode_icon, mode_text, tooltip, svc_clsid)
}

pub(super) fn foreground_is_chinese_mode(focus_hwnd: HWND, top_hwnd: HWND) -> Option<bool> {
    unsafe {
        let mut ime_wnd = if !focus_hwnd.0.is_null() {
            ImmGetDefaultIMEWnd(focus_hwnd)
        } else {
            HWND::default()
        };
        if ime_wnd.0.is_null() && !top_hwnd.0.is_null() && top_hwnd != focus_hwnd {
            ime_wnd = ImmGetDefaultIMEWnd(top_hwnd);
        }
        if !ime_wnd.0.is_null() && !IsHungAppWindow(ime_wnd).as_bool() {
            let mut open_val = 0usize;
            let got_open = SendMessageTimeoutW(
                ime_wnd,
                WM_IME_CONTROL,
                WPARAM(IMC_GETOPENSTATUS),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                25,
                Some(&mut open_val),
            )
            .0 != 0;
            if got_open {
                if open_val == 0 {
                    return Some(false);
                }
                let mut conv_val = 0usize;
                if SendMessageTimeoutW(
                    ime_wnd,
                    WM_IME_CONTROL,
                    WPARAM(IMC_GETCONVERSIONMODE),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    25,
                    Some(&mut conv_val),
                )
                .0 != 0
                {
                    return Some((conv_val & 0x0001) != 0);
                }
                return Some(true);
            }
        }
        None
    }
}

pub(super) fn resolve_ime_target_windows(fallback_fg_hwnd: Option<HWND>) -> (HWND, HWND) {
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut top_hwnd = GetForegroundWindow();
        let top_is_self = if !top_hwnd.0.is_null() {
            let mut p = 0u32;
            let _ = GetWindowThreadProcessId(top_hwnd, Some(&mut p));
            p == self_pid
        } else {
            true
        };
        if top_is_self {
            if let Some(fb) = fallback_fg_hwnd {
                if !fb.0.is_null() && IsWindow(fb).as_bool() {
                    let mut p = 0u32;
                    let _ = GetWindowThreadProcessId(fb, Some(&mut p));
                    if p != self_pid {
                        top_hwnd = fb;
                    }
                }
            }
        }

        let top_tid = if !top_hwnd.0.is_null() {
            GetWindowThreadProcessId(top_hwnd, None)
        } else {
            0
        };
        let mut focus_hwnd = top_hwnd;
        if top_tid != 0 {
            let mut gti = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(top_tid, &mut gti).is_ok() {
                if !gti.hwndFocus.0.is_null() {
                    focus_hwnd = gti.hwndFocus;
                } else if !gti.hwndActive.0.is_null() {
                    focus_hwnd = gti.hwndActive;
                }
            }
        }
        (top_hwnd, focus_hwnd)
    }
}

pub(super) fn query_foreground_imm_chinese_mode(fallback_fg_hwnd: Option<HWND>) -> Option<bool> {
    let (top_hwnd, focus_hwnd) = resolve_ime_target_windows(fallback_fg_hwnd);
    foreground_is_chinese_mode(focus_hwnd, top_hwnd)
}

pub(crate) fn resolve_ime_is_chinese_mode(
    has_mode_button: bool,
    mode_hint_is_native: Option<bool>,
    imm_is_chinese: Option<bool>,
    prev_same_lang_zh: Option<bool>,
    lang_id: u16,
) -> bool {
    if !has_mode_button {
        return false;
    }
    mode_hint_is_native
        .or(imm_is_chinese)
        .or(prev_same_lang_zh)
        .unwrap_or_else(|| is_cjk_lang_id(lang_id))
}

pub(super) unsafe fn is_usable_tsf_langbar_item(item: &ITfLangBarItem) -> Option<TF_LANGBARITEMINFO> {
    let status = item.GetStatus().unwrap_or(0);
    if (status & (TF_LBI_STATUS_HIDDEN | TF_LBI_STATUS_DISABLED)) != 0 {
        return None;
    }
    let mut info = TF_LANGBARITEMINFO::default();
    if item.GetInfo(&mut info).is_ok()
        && info.clsidService != GUID::zeroed()
        && info.clsidService != GUID_MS_SYSTEM_LANGBAR
        && info.clsidService != GUID_MS_LANGBAR_HELP
    {
        Some(info)
    } else {
        None
    }
}

pub(super) unsafe fn probe_tsf_service_clsid(
    target_hwnd: HWND,
    target_tid: u32,
    cached_lbm: Option<&ITfLangBarMgr>,
) -> Option<GUID> {
    if target_tid == 0 || (!target_hwnd.0.is_null() && IsHungAppWindow(target_hwnd).as_bool()) {
        return None;
    }
    let owned_lbm;
    let lbm = if let Some(l) = cached_lbm {
        l
    } else {
        owned_lbm =
            CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
                .ok()?;
        &owned_lbm
    };
    let mut imgr_opt: Option<ITfLangBarItemMgr> = None;
    let mut out_tid = 0u32;
    lbm.GetThreadLangBarItemMgr(target_tid, &mut imgr_opt, &mut out_tid)
        .ok()?;
    let imgr = imgr_opt?;
    if let Ok(item) = imgr.GetItem(&GUID_LBI_INPUTMODE) {
        if let Some(info) = is_usable_tsf_langbar_item(&item) {
            return Some(info.clsidService);
        }
    }
    let enumerator = imgr.EnumItems().ok()?;
    let mut buf: [Option<ITfLangBarItem>; 16] = Default::default();
    let mut fetched = 0u32;
    let mut fallback_clsid: Option<GUID> = None;
    while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
        for item in buf.iter_mut().take(fetched as usize).filter_map(|x| x.take()) {
            if let Some(info) = is_usable_tsf_langbar_item(&item) {
                if info.guidItem == GUID_LBI_INPUTMODE {
                    return Some(info.clsidService);
                }
                if fallback_clsid.is_none() {
                    fallback_clsid = Some(info.clsidService);
                }
            }
        }
        fetched = 0;
    }
    fallback_clsid
}

pub fn query_ime_status_for(fallback_fg_hwnd: Option<HWND>) -> ImeStatus {
    query_ime_status_inner(fallback_fg_hwnd, None, None, None, false, None)
}

pub(super) fn query_ime_status_inner(
    fallback_fg_hwnd: Option<HWND>,
    cached_prof_mgr: Option<&ITfInputProcessorProfileMgr>,
    cached_lbm: Option<&ITfLangBarMgr>,
    cached_input_switch: Option<&InputSwitchClient>,
    allow_update_cache: bool,
    prev_status: Option<&ImeStatus>,
) -> ImeStatus {
    unsafe {
        let (top_hwnd, focus_hwnd) = resolve_ime_target_windows(fallback_fg_hwnd);
        let top_tid = if !top_hwnd.0.is_null() {
            GetWindowThreadProcessId(top_hwnd, None)
        } else {
            0
        };
        let focus_tid = if !focus_hwnd.0.is_null() {
            let t = GetWindowThreadProcessId(focus_hwnd, None);
            if t != 0 { t } else { top_tid }
        } else {
            top_tid
        };

        let hkl = GetKeyboardLayout(focus_tid);
        let hkl_lang_id = ((hkl.0 as usize) & 0xFFFF) as u16;
        let hkl_is_imm_ime = ImmIsIME(hkl).as_bool();

        let mut lang_id = hkl_lang_id;
        let mut is_tip_profile = false;
        let mut profile_name = String::new();
        let mut icon_file = String::new();
        let mut icon_index = 0i32;

        let switch_snap = if let Some(sw) = cached_input_switch {
            let s = sw
                .get_current_profile()
                .filter(InputSwitchSnapshot::is_meaningful);
            if let Some(ref snap) = s {
                if allow_update_cache {
                    store_last_input_switch_snapshot(Some(snap.clone()));
                }
            }
            s
        } else if IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) == 0 {
            InputSwitchClient::new(false)
                .and_then(|sw| sw.get_current_profile())
                .filter(InputSwitchSnapshot::is_meaningful)
        } else {
            load_last_input_switch_snapshot().filter(InputSwitchSnapshot::is_meaningful)
        };

        let (mut tsf_probe, mut mode_icon, mut mode_text, mut mode_tooltip) =
            (TsfModeProbe::Unavailable, None::<ImeModeIcon>, String::new(), String::new());
        let mut mode_hint_is_native: Option<bool> = None;

        if let Some(ref snap) = switch_snap {
            if snap.lang_id != 0 {
                lang_id = snap.lang_id;
            }
            is_tip_profile = snap.is_ime;
            if snap.is_ime {
                let reg_match = lookup_tip_registry_by_snapshot(lang_id, snap);
                if let Some((reg_desc, reg_icon, reg_idx)) = reg_match {
                    let has_reg_icon = !reg_icon.is_empty();
                    profile_name = if !snap.layout_name.is_empty() {
                        snap.layout_name.clone()
                    } else {
                        reg_desc
                    };
                    icon_file = if has_reg_icon {
                        reg_icon
                    } else {
                        snap.icon_file.clone()
                    };
                    icon_index = if has_reg_icon {
                        reg_idx
                    } else if icon_file.is_empty() {
                        0
                    } else {
                        snap.icon_index
                    };
                } else {
                    profile_name = snap.layout_name.clone();
                    icon_file = snap.icon_file.clone();
                    icon_index = if icon_file.is_empty() {
                        0
                    } else {
                        snap.icon_index
                    };
                }
            } else {
                profile_name = if !snap.layout_name.is_empty() {
                    snap.layout_name.clone()
                } else {
                    fallback_ime_desc(lang_id, false)
                };
                icon_file.clear();
                icon_index = 0;
            }

            if let Some(ms) = cached_input_switch.and_then(|sw| sw.get_current_ime_mode_item()) {
                tsf_probe = if ms.hidden {
                    TsfModeProbe::Absent
                } else if !ms.disabled
                    && (ms.has_icon || !ms.glyph.is_empty() || !ms.tooltip.is_empty())
                {
                    TsfModeProbe::Present
                } else {
                    TsfModeProbe::Unavailable
                };
                if !ms.tooltip.is_empty() {
                    mode_tooltip = ms.tooltip.clone();
                }
                mode_hint_is_native = infer_native_mode_from_input_switch_mode(&ms);
                if !ms.hidden && !ms.disabled && (ms.glyph.is_empty() || mode_hint_is_native.is_none()) {
                    mode_icon = ms.icon;
                }
            }
        } else {
            let tsf_clsid = probe_tsf_service_clsid(focus_hwnd, focus_tid, cached_lbm);
            if let Some(svc) = tsf_clsid {
                is_tip_profile = true;
                for prof_str in enum_reg_subkeys(
                    HKEY_LOCAL_MACHINE,
                    &format!(
                        "SOFTWARE\\Microsoft\\CTF\\TIP\\{}\\LanguageProfile\\0x{:08X}",
                        guid_to_braced_str(&svc),
                        lang_id
                    ),
                ) {
                    if let Some(gp) = parse_braced_guid(&prof_str) {
                        if let Some((desc, ifile, iidx)) = read_tip_registry_info(lang_id, &svc, &gp)
                        {
                            if !desc.is_empty() {
                                profile_name = desc;
                            }
                            if !ifile.is_empty() {
                                icon_file = ifile;
                                icon_index = iidx;
                            }
                            break;
                        }
                    }
                }
            }

            if profile_name.is_empty() {
                let owned_prof;
                let prof_mgr = if let Some(m) = cached_prof_mgr {
                    Some(m)
                } else if let Ok(created) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                    &CLSID_TF_InputProcessorProfiles,
                    None,
                    CLSCTX_INPROC_SERVER,
                ) {
                    owned_prof = created;
                    Some(&owned_prof)
                } else {
                    None
                };
                if let Some(mgr) = prof_mgr {
                    let mut active = TF_INPUTPROCESSORPROFILE::default();
                    if mgr.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active).is_ok()
                        && (hkl_lang_id == 0 || active.langid == hkl_lang_id)
                    {
                        if active.langid != 0 {
                            lang_id = active.langid;
                        }
                        if !is_tip_profile {
                            is_tip_profile = active.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR
                                && active.clsid != GUID::zeroed();
                        }
                        if is_tip_profile {
                            if let Some((desc, ifile, iidx)) =
                                read_tip_registry_info(lang_id, &active.clsid, &active.guidProfile)
                            {
                                if profile_name.is_empty() && !desc.is_empty() {
                                    profile_name = desc;
                                }
                                if icon_file.is_empty() && !ifile.is_empty() {
                                    icon_file = ifile;
                                    icon_index = iidx;
                                }
                            }
                        }
                    }
                }
            }
        }

        let has_mode_button =
            should_show_ime_mode_button(is_tip_profile, hkl_is_imm_ime, lang_id, tsf_probe);

        let lang_short = ime_lang_short_code(lang_id);
        let imm_zh = has_mode_button
            .then(|| foreground_is_chinese_mode(focus_hwnd, top_hwnd))
            .flatten();
        let prev_same_lang_zh = prev_status
            .filter(|prev| prev.has_mode_button && prev.lang_short == lang_short)
            .map(|prev| prev.is_chinese_mode);
        let is_chinese_mode = resolve_ime_is_chinese_mode(
            has_mode_button,
            mode_hint_is_native,
            imm_zh,
            prev_same_lang_zh,
            lang_id,
        );

        if has_mode_button {
            if mode_text.is_empty() && mode_icon.is_none() {
                mode_text = fallback_mode_label(lang_id, is_chinese_mode).to_string();
            }
        } else {
            mode_icon = None;
            mode_text.clear();
            mode_tooltip.clear();
        }

        if profile_name.is_empty() {
            profile_name = fallback_ime_desc(lang_id, is_tip_profile);
        }

        ImeStatus {
            has_mode_button,
            is_chinese_mode,
            mode_text,
            mode_tooltip,
            mode_icon,
            profile_name,
            icon_file,
            icon_index,
            lang_short,
        }
    }
}

pub fn query_ime_status() -> ImeStatus {
    query_ime_status_for(None)
}

pub(super) const TF_IPP_FLAG_ACTIVE: u32 = 0x0001;
pub(super) const TF_IPP_FLAG_ENABLED: u32 = 0x0002;
pub(super) const TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR: u32 = 0x0004;
pub(super) const TF_PROFILETYPE_INPUTPROCESSOR: u32 = 0x0001;
pub(super) const TF_PROFILETYPE_KEYBOARDLAYOUT: u32 = 0x0002;
pub(super) const TF_IPPMF_ENABLEPROFILE: u32 = 0x0000_0001;
pub(super) const TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE: u32 = 0x0000_0004;
pub(super) const TF_IPPMF_FORSESSION: u32 = 0x2000_0000;
pub(super) const ILOT_UNINSTALL: u32 = 0x0000_0001;

// Tablet PC Correction / System helper CLSID that should not clutter user IME lists
pub(super) const GUID_CORRECTION_WIDGET_CLSID: GUID = GUID::from_u128(0x8613E14C_D0C0_4161_AC0F_1DD2563286BC);

