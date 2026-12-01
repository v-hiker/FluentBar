//! Portable taskbar layouts and local display-to-layout assignments.
use crate::config::*;
use crate::native::MonitorDesc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub mod manager;

// This allowlist is the exported file format. Account settings, app paths, shortcuts,
// pin lists, update sources, privilege and native-taskbar takeover stay with the user.
macro_rules! layout_fields {
    ($($field:ident: $ty:ty),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct Layout { $( $field: $ty ),+ }

        impl Layout {
            pub fn capture(cfg: &Config) -> Self {
                Self { $($field: cfg.$field.clone()),+ }
            }

            pub fn apply_to(&self, cfg: &mut Config) {
                $( cfg.$field = self.$field.clone(); )+
            }
        }
    }
}

layout_fields! {
    bar_style: BarStyle, bar_edge: BarEdge, icon_align: IconAlign,
    theme_mode: ThemeMode, material: BackdropMaterial, glass_opacity: f32,
    glass_blur: f32, glass_refraction: f32, glass_tint: GlassTintPreset,
    liquid_specular: bool, mica_tint_strength: f32, solid_color_preset: SolidColorPreset,
    bar_height: i32, icon_size: f32, icon_gap: f32, dock_corner_radius: f32,
    dock_margin: f32, dock_auto_width: bool, dock_padding: f32,
    dock_shadow_strength: f32, dock_highlight_strength: f32,
    magnification_enabled: bool, dock_anim_preset: DockAnimPreset, max_zoom_scale: f32,
    zoom_radius: f32, spring_response: f32, spring_bounce: f32, hover_bounce_enabled: bool,
    hover_bounce_delay_ms: u32, hover_bounce_height: f32, window_anim_style: WindowAnimStyle,
    launch_bounce: bool, animations_enabled: bool, fullscreen_avoidance: bool, auto_hide: bool,
    show_bar_search: bool, show_bar_task_view: bool, show_bar_wifi: bool,
    show_bar_bluetooth: bool, show_bar_volume: bool, show_bar_battery: bool,
    show_bar_ime: bool, show_bar_notifications: bool, multi_monitor_mode: MultiMonitorMode,
    window_scope: WindowScope, overflow_mode: TaskbarOverflowMode, search_scope: ComponentScope,
    task_view_scope: ComponentScope, tray_scope: ComponentScope, ime_scope: ComponentScope,
    qs_scope: ComponentScope, clock_scope: ComponentScope, notif_scope: ComponentScope,
    show_desktop_scope: ComponentScope, tray_outer_gap: f32, tray_inner_gap: f32,
    tray_overflow_layout: TrayOverflowLayout, tray_overflow_fixed_count: u8,
    tray_overflow_scrollable: bool, show_clock_seconds: bool, clock_show_date: bool,
    clock_single_line: bool, clock_time_format: String, clock_date_format: String,
    show_sys_monitor: bool, sys_monitor_scope: ComponentScope,
    sys_monitor_metrics: Vec<SysMonitorMetric>, sys_monitor_layout: SysMonitorLayout,
    sys_monitor_colored: bool, start_menu_layout: StartMenuLayout, start_pinned_cols: usize,
    start_pinned_rows: usize, start_all_apps_grid: bool, notif_badge_style: NotifBadgeStyle,
    notif_panel_width: i32, calendar_panel_layout: CalendarPanelLayout,
}

const FORMAT_VERSION: u32 = 1;
const MAX_PROFILES: usize = 64;
const MAX_LIBRARY_BYTES: u64 = 2 * 1024 * 1024;
const MAX_EXPORT_BYTES: u64 = 64 * 1024;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate_name(name: &str) -> io::Result<()> {
    if name.trim() != name
        || name.is_empty()
        || name.chars().count() > 64
        || name.chars().any(char::is_control)
    {
        return Err(invalid(
            "A layout name must contain 1–64 characters without control characters.",
        ));
    }
    Ok(())
}

fn validate_layout(layout: &Layout) -> io::Result<()> {
    if layout.clock_time_format.chars().count() > 128
        || layout.clock_date_format.chars().count() > 128
    {
        return Err(invalid("Clock format is too long."));
    }
    let mut cfg = Config::default();
    layout.apply_to(&mut cfg);
    if *layout != Layout::capture(&cfg.sanitized()) {
        return Err(invalid("Layout contains unsupported values."));
    }
    Ok(())
}

fn read_text(path: &Path, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("Layout document exceeds its size limit."));
    }
    String::from_utf8(bytes).map_err(|_| invalid("Layout document must use UTF-8."))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportedLayout {
    version: u32,
    name: String,
    layout: Layout,
}

impl ExportedLayout {
    fn read(path: &Path) -> io::Result<Self> {
        let doc: Self =
            toml::from_str(&read_text(path, MAX_EXPORT_BYTES)?).map_err(io::Error::other)?;
        if doc.version != FORMAT_VERSION {
            return Err(invalid("Unsupported layout format version."));
        }
        validate_name(&doc.name)?;
        validate_layout(&doc.layout)?;
        Ok(doc)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    version: u32,
    presets: BTreeMap<String, Layout>,
    #[serde(default)]
    display_bindings: BTreeMap<String, String>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            presets: BTreeMap::new(),
            display_bindings: BTreeMap::new(),
        }
    }
}

impl Library {
    fn path() -> PathBuf {
        Config::config_dir().join("profiles.toml")
    }

    fn parse(text: &str) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let lib: Self = toml::from_str(text).map_err(|err| {
            if toml::from_str::<Header>(text).is_ok_and(|h| h.version != FORMAT_VERSION) {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    "Unsupported layout library version.",
                )
            } else {
                io::Error::other(err)
            }
        })?;
        lib.validate()?;
        Ok(lib)
    }

    fn validate(&self) -> io::Result<()> {
        if self.version != FORMAT_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unsupported layout library version.",
            ));
        }
        if self.presets.len() > MAX_PROFILES || self.display_bindings.len() > 256 {
            return Err(invalid("Unsupported layout library version or size."));
        }
        let mut names = std::collections::BTreeSet::new();
        for (name, layout) in &self.presets {
            validate_name(name)?;
            validate_layout(layout)?;
            if !names.insert(name.to_lowercase()) {
                return Err(invalid("Duplicate layout names."));
            }
        }
        if self
            .display_bindings
            .iter()
            .any(|(k, v)| k.is_empty() || k.len() > 4096 || !self.presets.contains_key(v))
        {
            return Err(invalid(
                "Display assignment references a missing layout or invalid topology.",
            ));
        }
        Ok(())
    }

    fn load_from(path: &Path) -> io::Result<Self> {
        let read = |p: &Path| Self::parse(&read_text(p, MAX_LIBRARY_BYTES)?);
        match read(path) {
            Ok(lib) => Ok(lib),
            Err(e) if e.kind() == io::ErrorKind::Unsupported => Err(e),
            Err(first) => match read(&path.with_extension("toml.bak")) {
                Ok(backup) => Ok(backup),
                Err(second)
                    if first.kind() == io::ErrorKind::NotFound
                        && second.kind() == io::ErrorKind::NotFound =>
                {
                    Ok(Self::default())
                }
                Err(_) => Err(first),
            },
        }
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        let body = toml::to_string_pretty(self).map_err(io::Error::other)?;
        if body.len() as u64 > MAX_LIBRARY_BYTES {
            return Err(invalid("Layout library is full."));
        }
        Config::write_toml_atomically(path, &body, Some(|text| Self::parse(text).is_ok()))
    }

    fn insert(&mut self, name: String, layout: Layout) -> io::Result<()> {
        validate_name(&name)?;
        validate_layout(&layout)?;
        if self
            .presets
            .keys()
            .any(|key| key.to_lowercase() == name.to_lowercase())
        {
            return Err(invalid("A layout with this name already exists."));
        }
        if self.presets.len() >= MAX_PROFILES {
            return Err(invalid("The layout library is full."));
        }
        self.presets.insert(name, layout);
        Ok(())
    }

    fn export(&self, name: &str, dest: &Path) -> io::Result<()> {
        let layout = self
            .presets
            .get(name)
            .ok_or_else(|| invalid("Select a layout."))?;
        // Aliases such as "..", junctions and short filenames must not overwrite live settings.
        let data_dir = Config::config_dir();
        if let Ok(actual) = dest.canonicalize() {
            for base in [data_dir.join("config.toml"), Self::path()] {
                for reserved in [
                    base.clone(),
                    base.with_extension("toml.bak"),
                    base.with_extension("toml.corrupt"),
                ] {
                    if reserved.canonicalize().is_ok_and(|p| p == actual) {
                        return Err(invalid(
                            "Choose a file outside the application's settings files.",
                        ));
                    }
                }
            }
        } else if dest.parent().and_then(|p| p.canonicalize().ok()) == data_dir.canonicalize().ok()
        {
            let filename = dest
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if matches!(
                filename.as_str(),
                "config.toml"
                    | "profiles.toml"
                    | "config.toml.bak"
                    | "profiles.toml.bak"
                    | "config.toml.corrupt"
                    | "profiles.toml.corrupt"
            ) {
                return Err(invalid(
                    "Choose a file outside the application's settings files.",
                ));
            }
        }
        let doc = ExportedLayout {
            version: FORMAT_VERSION,
            name: name.to_owned(),
            layout: layout.clone(),
        };
        Config::write_toml_atomically(
            dest,
            &toml::to_string_pretty(&doc).map_err(io::Error::other)?,
            None,
        )
    }

    fn remove(&mut self, name: &str) {
        self.presets.remove(name);
        self.display_bindings.retain(|_, v| v != name);
    }
}

/// HMONITORs and enumeration order change between sessions. Match the display arrangement
/// using physical targets, placement, dimensions, scale, primary display, and projection mode.
pub fn topology_key(monitors: &[MonitorDesc]) -> Option<String> {
    if monitors.is_empty() {
        return None;
    }
    Some(topology_signature(
        monitors,
        crate::native::query_display_topology(),
        &crate::native::displays::monitor_device_paths(),
    ))
}

fn topology_signature(
    monitors: &[MonitorDesc],
    mode: Option<crate::native::DisplayTopology>,
    device_paths: &HashMap<String, Vec<String>>,
) -> String {
    let mut entries: Vec<_> = monitors
        .iter()
        .map(|m| {
            let source = m.device_name.to_lowercase();
            let identity = match device_paths
                .get(&source)
                .filter(|targets| !targets.is_empty())
            {
                Some(targets) => format!("display:{targets:?}"),
                None => format!("source:{source}"),
            };
            format!(
                "{}:{}:{},{},{},{}@{}",
                identity,
                m.is_primary as u8,
                m.bounds.left,
                m.bounds.top,
                m.width_px(),
                m.height_px(),
                m.dpi
            )
        })
        .collect();
    entries.sort();
    format!("{mode:?}/{}", entries.join("|"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::native::DisplayTopology;
    use std::fs;
    use windows::Win32::Foundation::RECT;

    pub(crate) struct Scratch(pub PathBuf);
    impl Scratch {
        pub(crate) fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            loop {
                let nonce = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let root = std::env::temp_dir()
                    .join(format!("batten-profiles-{}-{nonce}", std::process::id()));
                match fs::create_dir(&root) {
                    Ok(()) => return Self(root),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("create scratch directory: {e}"),
                }
            }
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn layout_changes_only_visual_preferences() {
        let mut source = Config::default();
        source.bar_height = 68;
        source.bar_edge = BarEdge::Top;
        source.auto_hide = true;
        source.tray_scope = ComponentScope::Hidden;
        source.pinned_order = vec!["work-only".into()];
        let layout = Layout::capture(&source.sanitized());
        let mut local = Config::default();
        local.run_as_admin = true;
        local.autostart = true;
        local.hide_native_taskbar = false;
        local.github_repo = "me/updates".into();
        local.pinned_order = vec!["personal".into()];
        layout.apply_to(&mut local);
        assert_eq!(Layout::capture(&local), layout);
        assert!(local.run_as_admin && local.autostart);
        assert!(!local.hide_native_taskbar);
        assert_eq!(local.github_repo, "me/updates");
        assert_eq!(local.pinned_order, ["personal"]);
    }

    #[test]
    fn library_roundtrip_recovers_backup_and_retains_corrupt_revision() {
        let tmp = Scratch::new();
        let path = tmp.0.join("profiles.toml");
        let mut lib = Library::load_from(&path).unwrap();
        let layout = Layout::capture(&Config::default().sanitized());
        lib.insert("工作".into(), layout.clone()).unwrap();
        lib.display_bindings.insert("screen1".into(), "工作".into());
        lib.save_to(&path).unwrap();
        lib.insert("游戏".into(), layout).unwrap();
        lib.save_to(&path).unwrap();
        assert_eq!(Library::load_from(&path).unwrap().presets.len(), 2);
        fs::write(&path, "broken [").unwrap();
        let mut restored = Library::load_from(&path).unwrap();
        assert_eq!(restored.presets.len(), 1);
        assert_eq!(restored.display_bindings["screen1"], "工作");
        restored.remove("工作");
        restored.save_to(&path).unwrap();
        assert!(Library::load_from(&path)
            .unwrap()
            .display_bindings
            .is_empty());
        assert_eq!(
            fs::read_to_string(path.with_extension("toml.corrupt")).unwrap(),
            "broken ["
        );
    }

    #[test]
    fn exchange_validates_version_values_and_keeps_machine_bindings_local() {
        let tmp = Scratch::new();
        let file = tmp.0.join("export.toml");
        let cfg = Config::default().sanitized();
        let layout = Layout::capture(&cfg);
        let mut lib = Library::default();
        lib.insert("Day".into(), layout.clone()).unwrap();
        assert!(lib.insert("DAY".into(), layout.clone()).is_err());
        lib.display_bindings
            .insert("private-display".into(), "Day".into());
        lib.export("Day", &file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("private-display") && !text.contains("run_as_admin"));
        let imported = ExportedLayout::read(&file).unwrap();
        assert_eq!(imported.layout, layout);
        assert_eq!(imported.name, "Day");
        for bad in [
            text.replace("version = 1", "version = 9"),
            text.replace(
                &format!("bar_height = {}", cfg.bar_height),
                "bar_height = -7",
            ),
            format!("{text}\nrun_as_admin = true\n"),
            "a".repeat(MAX_EXPORT_BYTES as usize + 1),
        ] {
            fs::write(&file, bad).unwrap();
            assert!(ExportedLayout::read(&file).is_err());
        }
        assert_eq!(lib.presets["Day"], layout);
    }

    #[test]
    fn invalid_changes_and_newer_library_versions_keep_the_existing_files() {
        let tmp = Scratch::new();
        let path = tmp.0.join("profiles.toml");
        let mut lib = Library::default();
        lib.insert(
            "Desk".into(),
            Layout::capture(&Config::default().sanitized()),
        )
        .unwrap();
        lib.save_to(&path).unwrap();
        let saved = fs::read(&path).unwrap();
        lib.display_bindings
            .insert("primary".into(), "missing-layout".into());
        assert!(lib.save_to(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), saved);
        fs::write(path.with_extension("toml.bak"), &saved).unwrap();
        fs::write(&path, "version = 2\nnew_schema = true\n").unwrap();
        assert_eq!(
            Library::load_from(&path).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

    #[test]
    fn topology_ignores_handles_and_order_but_tracks_monitor_placement_and_projection() {
        let first = MonitorDesc {
            handle: 5,
            bounds: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 144,
        };
        let mut second = first.clone();
        second.is_primary = false;
        second.device_name = "DISPLAY2".into();
        second.bounds.left = 1920;
        second.bounds.right = 3840;
        let mode = Some(DisplayTopology::Extend);
        let paths = HashMap::new();
        let key = topology_signature(&[first.clone(), second.clone()], mode, &paths);
        second.handle = 42;
        assert_eq!(
            key,
            topology_signature(&[second.clone(), first.clone()], mode, &paths)
        );
        assert_ne!(
            key,
            topology_signature(
                &[second.clone(), first.clone()],
                Some(DisplayTopology::Clone),
                &paths,
            )
        );
        second.bounds.top += 70;
        assert_ne!(key, topology_signature(&[first, second], mode, &paths));
        assert!(topology_key(&[]).is_none());
    }

    #[test]
    fn physical_targets_disambiguate_replacements_and_follow_gdi_renumbering_and_mirror_sets() {
        let mut screen = MonitorDesc {
            handle: 0,
            bounds: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        let mode = Some(DisplayTopology::External);
        let paths = |source: &str, targets: &[&str]| {
            HashMap::from([(
                source.to_owned(),
                targets.iter().map(|s| s.to_string()).collect(),
            )])
        };
        let desk = topology_signature(
            std::slice::from_ref(&screen),
            mode,
            &paths("display1", &["desktop-panel"]),
        );
        let tv = topology_signature(
            std::slice::from_ref(&screen),
            mode,
            &paths("display1", &["living-room-tv"]),
        );
        assert_ne!(desk, tv);
        screen.device_name = "DISPLAY3".into();
        assert_eq!(
            desk,
            topology_signature(
                std::slice::from_ref(&screen),
                mode,
                &paths("display3", &["desktop-panel"])
            )
        );
        let clone_mode = Some(DisplayTopology::Clone);
        let combo = topology_signature(
            std::slice::from_ref(&screen),
            clone_mode,
            &paths("display3", &["desktop-panel", "projector"]),
        );
        assert_ne!(
            combo,
            topology_signature(
                std::slice::from_ref(&screen),
                clone_mode,
                &paths("display3", &["desktop-panel", "living-room-tv"])
            )
        );
    }
}

pub fn automatic_layout(key: &str) -> Result<Option<Layout>, String> {
    let lib = Library::load_from(&Library::path()).map_err(|e| e.to_string())?;
    Ok(lib
        .display_bindings
        .get(key)
        .and_then(|name| lib.presets.get(name))
        .cloned())
}
