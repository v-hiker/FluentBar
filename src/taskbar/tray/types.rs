use super::*;

pub(super) const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_APP_OVERFLOW_ACTION: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 21;
pub(super) const TASKBAND_HWND_PROP: &str = "TaskbandHWND";
/// Undocumented `Shell_TrayWnd` query sent by `shell32!SHQueryUserNotificationState`.
pub(super) const WM_TRAY_QUERY_USER_NOTIFICATION_STATE: u32 = 0x04EF;

pub(super) fn choose_taskband_prop_hwnd(
    explorer_taskband: Option<isize>,
    fallback_mstask_sw: isize,
) -> Option<isize> {
    explorer_taskband
        .filter(|&h| h != 0)
        .or_else(|| (fallback_mstask_sw != 0).then_some(fallback_mstask_sw))
}

pub(crate) struct HwndGuard(Option<HWND>);

impl HwndGuard {
    pub(crate) fn new(hwnd: HWND) -> Self {
        Self(Some(hwnd))
    }

    pub(crate) fn disarm(mut self) -> HWND {
        self.0.take().unwrap_or_default()
    }
}

impl Drop for HwndGuard {
    fn drop(&mut self) {
        if let Some(hwnd) = self.0.take().filter(|hwnd| !hwnd.0.is_null()) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

pub(super) const NIM_ADD: u32 = 0x0000_0000;
pub(super) const NIM_MODIFY: u32 = 0x0000_0001;
pub(super) const NIM_DELETE: u32 = 0x0000_0002;
pub(super) const NIM_SETVERSION: u32 = 0x0000_0004;

pub(super) const NIF_MESSAGE: u32 = 0x0000_0001;
pub(super) const NIF_ICON: u32 = 0x0000_0002;
pub(super) const NIF_TIP: u32 = 0x0000_0004;
pub(super) const NIF_STATE: u32 = 0x0000_0008;
pub(super) const NIF_INFO: u32 = 0x0000_0010;
pub(super) const NIF_GUID: u32 = 0x0000_0020;
pub(super) const NIF_SHOWTIP: u32 = 0x0000_0080;
pub(super) const NIS_HIDDEN: u32 = 0x0000_0001;

pub(super) const NIN_SELECT: isize = 0x0400;
pub const NIN_POPUPOPEN: u32 = 0x0406;
pub const NIN_POPUPCLOSE: u32 = 0x0407;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct NotifyIconDataWire {
    pub(super) cb_size: u32,
    pub(super) hwnd: u32,
    pub(super) u_id: u32,
    pub(super) u_flags: u32,
    pub(super) u_callback_message: u32,
    pub(super) h_icon: u32,
    pub(super) sz_tip: [u16; 128],
    pub(super) dw_state: u32,
    pub(super) dw_state_mask: u32,
    pub(super) sz_info: [u16; 256],
    pub(super) u_timeout_or_version: u32,
    pub(super) sz_info_title: [u16; 64],
    pub(super) dw_info_flags: u32,
    pub(super) guid_item: [u8; 16],
    pub(super) h_balloon_icon: u32,
}

#[repr(C)]
pub(super) struct ShellTrayDataHeader {
    pub(super) dw_unk: u32,
    pub(super) dw_message: u32,
    pub(super) nid: NotifyIconDataWire,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct WinNotifyIconIdentifier {
    pub(super) dw_magic: i32,
    pub(super) dw_message: i32,
    pub(super) cb_size: i32,
    pub(super) dw_padding: i32,
    pub(super) hwnd: u32,
    pub(super) u_id: u32,
    pub(super) guid_item: [u8; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct AppBarDataV2 {
    pub(super) cb_size: i32,
    pub(super) hwnd: u32,
    pub(super) u_callback_message: u32,
    pub(super) u_edge: u32,
    pub(super) rc: RECT,
    pub(super) l_param: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct AppBarMsgDataV3 {
    pub(super) abd: AppBarDataV2,
    pub(super) dw_message: i32,
    pub(super) dw_padding1: i32,
    pub(super) h_shared_memory: i64,
    pub(super) dw_source_process_id: i32,
    pub(super) dw_padding3: i32,
}

#[derive(Clone)]
pub struct TrayPlacementState {
    pub bar_rect: RECT,
    pub bar_edge: u32,
    pub chevron_rect: RECT,
    pub auto_hide: bool,
    pub icon_rects: HashMap<String, RECT>,
}

impl Default for TrayPlacementState {
    fn default() -> Self {
        Self {
            bar_rect: RECT {
                left: 0,
                top: 2112,
                right: 3840,
                bottom: 2160,
            },
            bar_edge: ABE_BOTTOM,
            chevron_rect: RECT::default(),
            auto_hide: false,
            icon_rects: HashMap::new(),
        }
    }
}

#[inline]
pub(super) fn make_lparam(x: i32, y: i32) -> isize {
    ((((y as i16) as u16 as usize) << 16) | ((x as i16) as u16 as usize)) as isize
}

#[derive(Debug, PartialEq, Eq)]
pub struct OwnedHicon(pub isize);

impl Drop for OwnedHicon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(self.0 as *mut _));
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TrayIconEntry {
    pub key: String,
    pub stable_id: String,
    pub owner_hwnd: isize,
    pub owner_pid: u32,
    pub u_id: u32,
    pub callback_msg: u32,
    pub hicon: isize,
    pub hicon_owner: Option<Arc<OwnedHicon>>,
    pub icon_pixels: Option<(u32, u32, Arc<Vec<u8>>)>,
    pub icon_rev: u64,
    pub tooltip: String,
    pub exe_name: String,
    pub exe_path: String,
    pub guid_str: String,
    pub hidden: bool,
    pub version: u32,
    pub show_standard_tip: bool,
    pub(crate) attention: TrayAttention,
}

impl TrayIconEntry {
    /// Compares the displayed artwork and the metadata used by tray layout and hit targets.
    pub fn visual_eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.stable_id == other.stable_id
            && self.owner_hwnd == other.owner_hwnd
            && self.owner_pid == other.owner_pid
            && self.u_id == other.u_id
            && self.callback_msg == other.callback_msg
            && self.tooltip == other.tooltip
            && self.exe_name == other.exe_name
            && self.exe_path == other.exe_path
            && self.guid_str == other.guid_str
            && self.hidden == other.hidden
            && self.version == other.version
            && self.show_standard_tip == other.show_standard_tip
            && self.attention.native_blank == other.attention.native_blank
            && (self.attention.native_blank
                || match (&self.attention.steady_art, &other.attention.steady_art) {
                    (Some(left), Some(right)) => left.revision == right.revision,
                    (None, None) => {
                        self.icon_rev == other.icon_rev
                            && self.icon_pixels == other.icon_pixels
                            && (self.icon_pixels.is_some() || self.hicon == other.hicon)
                    }
                    _ => false,
                })
    }

    pub(super) fn show_native_blank(&mut self) {
        self.attention.native_blank = true;
        self.attention.raw_hicon = 0;
        self.hicon = 0;
        self.hicon_owner = None;
        self.icon_pixels = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TrayVisual {
    Blank,
    Pixels(u64),
}

pub(super) const TRAY_BLINK_GAP: Duration = Duration::from_millis(3500);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct TrayArtwork {
    pub(super) revision: u64,
    pub(super) hicon: isize,
    pub(super) _hicon_owner: Option<Arc<OwnedHicon>>,
    pub(super) pixels: Option<(u32, u32, Arc<Vec<u8>>)>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct TrayAttention {
    pub started: Option<Instant>,
    pub active_blink: bool,
    pub blank_blink: bool,
    pub balloon_at: Option<Instant>,
    pub(super) last_balloon_hash: Option<u64>,
    pub(super) visual: Option<TrayVisual>,
    pub(super) previous_visual: Option<TrayVisual>,
    pub(super) changed_at: Option<Instant>,
    pub(super) alternating_changes: u8,
    pub(super) blank_transitions: u8,
    pub(super) last_blink_at: Option<Instant>,
    pub(super) steady_art: Option<TrayArtwork>,
    // A native blank frame keeps the tray slot but bypasses fallback artwork.
    pub(super) native_blank: bool,
    pub(super) raw_hicon: u32,
}

impl TrayAttention {
    pub(super) fn observe(
        &mut self,
        next: Option<TrayVisual>,
        balloon_hash: Option<u64>,
        modified: bool,
        now: Instant,
    ) -> bool {
        if let Some(hash) = balloon_hash {
            let fresh_balloon = self.last_balloon_hash != Some(hash)
                || self
                    .balloon_at
                    .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(60));
            if fresh_balloon {
                self.started = Some(now);
                self.balloon_at = Some(now);
                self.last_balloon_hash = Some(hash);
            }
        }
        let Some(next) = next.filter(|&visual| self.visual != Some(visual)) else {
            return false;
        };
        // Legacy messengers blink by alternating blank frames or rapid (<700ms) two-frame swaps.
        // Slow numeric/telemetry updates (>=700ms) and stray blank resets are ignored.
        let within_alt_gap = self
            .changed_at
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(700));
        let within_blank_gap = self
            .changed_at
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(1200));
        let involves_blank = next == TrayVisual::Blank || self.visual == Some(TrayVisual::Blank);
        if involves_blank && modified && self.visual.is_some() {
            self.blank_transitions = if within_blank_gap {
                self.blank_transitions.saturating_add(1)
            } else {
                1
            };
        } else if !involves_blank {
            self.blank_transitions = 0;
        }
        let alternates = self.previous_visual == Some(next) && within_alt_gap;
        self.alternating_changes = if alternates {
            self.alternating_changes.saturating_add(1)
        } else {
            0
        };
        let repeated_blink = self.alternating_changes >= 4;
        let repeated_blank_blink = self.blank_transitions >= 2;
        let was_active_blink = self.active_blink;
        if modified && self.visual.is_some() && (repeated_blank_blink || repeated_blink) {
            self.active_blink = true;
            if repeated_blank_blink {
                self.blank_blink = true;
            }
            if !was_active_blink
                || self.started.is_none()
                || self.last_blink_at.is_none_or(|at| now.duration_since(at) >= TRAY_BLINK_GAP)
            {
                self.started = Some(now);
            }
            self.last_blink_at = Some(now);
        }
        let alternating_art = modified
            && repeated_blink
            && next != TrayVisual::Blank
            && self.visual.is_some_and(|visual| visual != TrayVisual::Blank);
        if !alternating_art && next != TrayVisual::Blank {
            self.steady_art = None;
        }
        self.previous_visual = self.visual.replace(next);
        self.changed_at = Some(now);
        alternating_art && self.steady_art.is_none()
    }
}

#[derive(Default)]
pub(super) struct TrayAttentionUpdate {
    pub(super) visual: Option<TrayVisual>,
    pub(super) balloon_hash: Option<u64>,
}

#[inline]
pub fn should_show_standard_tooltip(entry: &TrayIconEntry) -> bool {
    entry.version < 4 || entry.show_standard_tip
}

#[derive(Clone)]
pub enum OverflowAction {
    RequestPinMenu {
        id: String,
        anchor: POINT,
    },
    OpenIconMenu {
        entry: TrayIconEntry,
        point: POINT,
    },
    IconClicked {
        key: String,
        owner_pid: u32,
    },
    PromoteAt {
        id: String,
        key: String,
        screen_x: i32,
        screen_y: i32,
        source_bar_idx: Option<usize>,
    },
    DragPromoteMove {
        id: String,
        key: String,
        hicon: isize,
        screen_x: i32,
        screen_y: i32,
        source_bar_idx: Option<usize>,
    },
    DragPromoteCancel,
    ReorderOverflow(Vec<(String, String)>),
    DragOutsideState(bool),
    HoverChanged(Option<(TrayIconEntry, RECT)>),
    VisibilityChanged,
}

