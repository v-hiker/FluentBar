use super::*;

pub(super) const TILE_ROW_HEIGHT: i32 = 82;
pub(super) const MEDIA_CARD_HEIGHT: i32 = 134;
pub(super) const MEDIA_TIMELINE_HEIGHT: i32 = 24;
pub(super) const MEDIA_CARD_GAP: i32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum WifiSubTab {
    #[default]
    Available,
    Known,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AudioSubTab {
    #[default]
    Output,
    Input,
    Apps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QsPage {
    Main,
    Bluetooth,
    Audio,
    Wifi,
    Projection,
    Accessibility,
    Peripherals,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum QsControlId {
    MediaActivateSource,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaPrevSession,
    MediaNextSession,
    MediaSeekSlider,
    TileMain(QuickTileKind),
    TileChevron(QuickTileKind),
    TileRemove(QuickTileKind),
    TileDrag(usize),
    AddTileBtn,
    AddCatalogTile(QuickTileKind),
    BrightnessSlider(String),
    MasterMute,
    MasterVolSlider,
    AudioSubChevron,
    FooterFluentSettings,
    FooterResetTiles,
    FooterDoneEdit,
    FooterEditMode,
    FooterWinSettings,
    SubBack,
    BtRadioToggle,
    BtDeviceRow(u64),
    BtDeviceAction(u64),
    BtDeviceDrop(u64),
    BtMoreSettings,
    BtRefresh,
    AudioOutput(String),
    AudioInput(String),
    AudioSubMasterMute,
    AudioSubMasterVolSlider,
    InputMute,
    InputVolSlider,
    AppMute(String),
    AppVolSlider(String),
    SavedAppAudioToggle,
    SavedAppMute(String),
    SavedAppVolSlider(String),
    SavedAppRemove(String),
    AudioMoreSettings,
    AudioRefresh,
    WifiRadioToggle,
    WifiConnectedCard,
    WifiInfo,
    WifiPortalLogin,
    WifiConnectedAutoConnect,
    WifiConnectedForget,
    WifiDisconnect,
    WifiNetworkRow(String),
    WifiConnect(String),
    WifiNetAutoConnect(String),
    WifiNetForget(String),
    WifiEntUserInput,
    WifiEntSettings,
    WifiPwInput,
    WifiPwReveal,
    WifiPwAutoConnect,
    WifiPwSubmit,
    WifiPwCancel,
    WifiHiddenRow,
    WifiHiddenSsidInput,
    WifiHiddenSec(u8),
    WifiHiddenPassInput,
    WifiHiddenSubmit,
    WifiHiddenCancel,
    WifiSavedRow(String),
    WifiSavedConnect(String),
    WifiSavedAutoConnect(String),
    WifiSavedForget(String),
    WifiMoreSettings,
    WifiScan,
    ProjOption(u8),
    ProjMoreSettings,
    A11yItem(u8),
    A11yMoreSettings,
    FooterPeripherals,
    PeripheralsRefresh,
    PeripheralsMoreSettings,
    WifiTab(u8),
    AudioTab(u8),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum QsAction {
    OpenFluentSettings,
    OpenWinSettings,
    OpenWinUri(&'static str),
    BackMain,
    OpenPage(QsPage),
    ToggleBtRadio,
    ToggleBtDevice(u64, bool),
    RefreshBt,
    RefreshAudio,
    RefreshPeripherals,
    OpenWinBtSettings,
    ToggleWifiRadio,
    ScanWifi,
    ToggleWifiExpand(WifiExpandedTarget),
    OpenWifiPortal,
    ConnectWifi(String),
    ConnectWifiWithAuto(String),
    SetWifiAutoConnect {
        profile_name: String,
        auto_connect: bool,
    },
    ForgetWifi(String),
    FocusWifiInput(WifiInputField),
    ToggleWifiPwReveal,
    ToggleWifiPwAutoConnect,
    SubmitWifiPassword,
    SubmitWifiEnterprise,
    SetWifiHiddenSec(WifiHiddenSecurity),
    SubmitWifiHidden,
    CancelWifiPassword,
    DisconnectWifi,
    CyclePowerMode,
    OpenNightLight,
    ToggleDnd,
    RunScreenshot,
    LockScreen,
    ToggleMute,
    SetMasterVol,
    ToggleInputMute,
    SetInputVol,
    SetDefaultAudio(String, bool),
    SetAppVol(String),
    ToggleAppMute(String),
    ToggleSavedAppAudio,
    SetSavedAppVol(String),
    ToggleSavedAppMute(String),
    RemoveSavedAppAudio(String),
    SetBrightness(String),
    MediaActivateSource,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaSeek(u64),
    MediaCycleSession(i32),
    ToggleEditMode,
    ToggleAddPicker,
    RemoveTile(QuickTileKind),
    AddTile(QuickTileKind),
    ResetDefaultTiles,
    SetProjection(DisplayTopology),
    LaunchA11y(&'static str),
    SetWifiTab(WifiSubTab),
    SetAudioTab(AudioSubTab),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum QsTileOp {
    Add(QuickTileKind),
    Remove(QuickTileKind),
    Move(QuickTileKind, i32),
    Reorder(usize, usize),
    Reset,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct QsTileDragState {
    pub(super) from_idx: usize,
    pub(super) target_idx: usize,
    pub(super) count: usize,
    pub(super) grid_x: f32,
    pub(super) grid_y: f32,
    pub(super) tile_w: f32,
    pub(super) col_gap: f32,
    pub(super) row_h: f32,
    pub(super) pill_h: f32,
    pub(super) grab_dx: f32,
    pub(super) grab_dy: f32,
    pub(super) cursor_x: f32,
    pub(super) cursor_y: f32,
}

pub(super) fn compute_qs_grid_drop_index(
    cx: f32,
    cy: f32,
    grid_x: f32,
    grid_y: f32,
    tile_w: f32,
    col_gap: f32,
    row_h: f32,
    count: usize,
) -> usize {
    if count <= 1 {
        return 0;
    }
    let step_x = (tile_w + col_gap).max(1.0);
    let col = (((cx - grid_x) / step_x).floor() as isize).clamp(0, 2) as usize;
    let max_row = (count - 1) / 3;
    let row = (((cy - grid_y) / row_h.max(1.0)).floor() as isize).clamp(0, max_row as isize) as usize;
    (row * 3 + col).min(count - 1)
}

pub(super) fn qs_reorder_visual_slot(idx: usize, from_idx: usize, target_idx: usize) -> usize {
    if from_idx < target_idx && idx > from_idx && idx <= target_idx {
        idx - 1
    } else if from_idx > target_idx && idx >= target_idx && idx < from_idx {
        idx + 1
    } else {
        idx
    }
}

pub enum QsSideEffect {
    None,
    OpenFluentSettings,
    ToggleDnd,
    TileOp(QsTileOp),
    ActivateMediaSource {
        aumid: String,
        app_name: String,
        title: String,
        artist: String,
    },
}

#[derive(Clone)]
pub(super) struct HitItem {
    pub(super) id: QsControlId,
    pub(super) rect: HitRect,
    pub(super) action: Option<QsAction>,
    pub(super) is_slider: bool,
}

#[derive(Default)]
pub(super) struct QsInteraction {
    pub(super) hits: Vec<HitItem>,
    pub(super) hovered_id: Option<QsControlId>,
    pub(super) pressed_id: Option<QsControlId>,
    pub(super) dragging_slider_id: Option<QsControlId>,
    pub(super) last_cursor: Option<(f32, f32)>,
}

impl QsInteraction {
    pub(super) fn hit_test_id(&self, x: f32, y: f32) -> Option<QsControlId> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.id.clone())
    }

    pub(super) fn hit_test_actionable(&self, x: f32, y: f32) -> Option<&HitItem> {
        self.hits
            .iter()
            .rev()
            .find(|h| !h.is_slider && h.action.is_some() && h.rect.contains(x, y))
    }

    pub(super) fn find_by_id(&self, id: &QsControlId) -> Option<&HitItem> {
        self.hits.iter().find(|h| &h.id == id)
    }

    pub(super) fn ctrl_state(&self, id: &QsControlId) -> ControlVisualState {
        if self.dragging_slider_id.as_ref() == Some(id) {
            ControlVisualState::Dragging
        } else if self.pressed_id.as_ref() == Some(id) {
            ControlVisualState::Pressed
        } else if self.hovered_id.as_ref() == Some(id) {
            ControlVisualState::Hover
        } else {
            ControlVisualState::Rest
        }
    }

    pub(super) fn recompute_hover(&mut self) -> bool {
        let next = self
            .last_cursor
            .and_then(|(x, y)| self.hit_test_id(x, y));
        if next != self.hovered_id {
            self.hovered_id = next;
            true
        } else {
            false
        }
    }

    pub(super) fn clear_pointer(&mut self) {
        self.hovered_id = None;
        self.pressed_id = None;
        self.dragging_slider_id = None;
        self.last_cursor = None;
    }

    pub(super) fn push_hit(
        &mut self,
        id: QsControlId,
        rect: HitRect,
        action: Option<QsAction>,
        is_slider: bool,
    ) {
        self.hits.push(HitItem {
            id,
            rect,
            action,
            is_slider,
        });
    }
}

