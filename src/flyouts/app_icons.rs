use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1Device, ID2D1DeviceContext};
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellItemImageFactory, SHCreateItemFromParsingName,
    SHCreateItemInKnownFolder, KF_FLAG_DEFAULT, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

use crate::native::to_wide;
use crate::render::{
    bgra_to_d2d_bitmap, create_batten_app_hicon, extract_hicon_premul_bgra, hbitmap_to_premul_bgra,
};
use crate::taskbar::extract_start_app_icon_pixels;
use crate::taskbar::jumplist::is_remote_path;

type IconPixels = (u32, u32, Vec<u8>);
const MAX_CACHED: usize = 384;
const IDLE_PAUSE_CAP: usize = 128;
const ICON_MAX_PX: u32 = 64;

struct Request {
    generation: u64,
    global_epoch: u64,
    paths: VecDeque<PathBuf>,
    replace: bool,
}

struct LoadedIcon {
    generation: u64,
    global_epoch: u64,
    path_rev: u64,
    path: PathBuf,
    pixels: Option<IconPixels>,
}

struct CachedIcon {
    bitmap: Option<ID2D1Bitmap>,
    global_epoch: u64,
    path_rev: u64,
    last_used: u64,
}

struct SharedAppIcons {
    request: mpsc::Sender<Request>,
    loaded: mpsc::Receiver<LoadedIcon>,
    generation: u64,
    device_generation: Option<u64>,
    device: Option<ID2D1Device>,
    index_generation: Option<u64>,
    cache: HashMap<PathBuf, CachedIcon>,
    access_count: u64,
    active_clients: usize,
    last_activity: Instant,
    idle_since: Option<Instant>,
}

thread_local! {
    static SHARED_APP_ICONS: Rc<RefCell<SharedAppIcons>> =
        Rc::new(RefCell::new(SharedAppIcons::new()));
}

pub(super) struct AppIcons {
    shared: Rc<RefCell<SharedAppIcons>>,
    active: bool,
    request_generation: u64,
    wanted: VecDeque<PathBuf>,
    requested: VecDeque<PathBuf>,
}

impl SharedAppIcons {
    fn new() -> Self {
        let (request, requests) = mpsc::channel::<Request>();
        let (sender, loaded) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("flyout-app-icons".into())
            .spawn(move || {
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                while let Ok(mut batch) = requests.recv() {
                    loop {
                        while let Ok(mut newest) = requests.try_recv() {
                            if !newest.replace && newest.generation == batch.generation {
                                // Prioritize the latest frame while retaining other clients' work.
                                batch.paths.retain(|path| !newest.paths.contains(path));
                                newest.paths.append(&mut batch.paths);
                            }
                            batch = newest;
                        }
                        let Some(path) = batch.paths.pop_front() else {
                            break;
                        };
                        let path_rev = crate::taskbar::path_icon_revision(&path.to_string_lossy());
                        let pixels = com.then(|| extract_app_icon_pixels_64(&path)).flatten();
                        if sender
                            .send(LoadedIcon {
                                generation: batch.generation,
                                global_epoch: batch.global_epoch,
                                path_rev,
                                path,
                                pixels,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                if com {
                    unsafe { CoUninitialize() };
                }
            });
        Self {
            request,
            loaded,
            generation: 0,
            device_generation: None,
            device: None,
            index_generation: None,
            cache: HashMap::new(),
            access_count: 0,
            active_clients: 0,
            last_activity: Instant::now(),
            idle_since: None,
        }
    }

    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.cache.clear();
        self.access_count = 0;
    }

    #[cfg(test)]
    fn cache_icon(&mut self, path: PathBuf, bitmap: Option<ID2D1Bitmap>) {
        let global_epoch = crate::taskbar::global_icon_epoch();
        let path_rev = crate::taskbar::path_icon_revision(&path.to_string_lossy());
        self.cache_icon_versioned(path, bitmap, global_epoch, path_rev);
    }

    fn cache_icon_versioned(
        &mut self,
        path: PathBuf,
        bitmap: Option<ID2D1Bitmap>,
        global_epoch: u64,
        path_rev: u64,
    ) {
        if !self.cache.contains_key(&path) {
            self.trim_to(MAX_CACHED - 1);
        }
        self.access_count = self.access_count.wrapping_add(1);
        self.cache.insert(
            path,
            CachedIcon {
                bitmap,
                global_epoch,
                path_rev,
                last_used: self.access_count,
            },
        );
    }

    fn trim_to(&mut self, cap: usize) {
        while self.cache.len() > cap {
            let oldest = self
                .cache
                .iter()
                .max_by_key(|(_, icon)| self.access_count.wrapping_sub(icon.last_used))
                .map(|(path, _)| path.clone());
            if let Some(oldest) = oldest {
                self.cache.remove(&oldest);
            }
        }
    }

    fn trim_if_idle(&mut self, max_idle: Duration) -> usize {
        if self.idle_since.unwrap_or(self.last_activity).elapsed() < max_idle
            || self.cache.is_empty()
        {
            return 0;
        }
        let evicted = self.cache.len();
        self.invalidate();
        self.device = None;
        self.idle_since = None;
        let _ = self.request.send(Request {
            generation: self.generation,
            global_epoch: crate::taskbar::global_icon_epoch(),
            paths: VecDeque::new(),
            replace: true,
        });
        evicted
    }
}

impl AppIcons {
    pub fn new() -> Self {
        let shared = SHARED_APP_ICONS.with(Rc::clone);
        let request_generation = shared.borrow().generation;
        Self {
            shared,
            active: false,
            request_generation,
            wanted: VecDeque::new(),
            requested: VecDeque::new(),
        }
    }

    pub fn sync_device_generation(&mut self, device_gen: u64) -> bool {
        let mut shared = self.shared.borrow_mut();
        if shared.device_generation == Some(device_gen) {
            return false;
        }
        let had_prev = shared.device_generation.replace(device_gen).is_some();
        if had_prev {
            shared.invalidate();
            self.request_generation = shared.generation;
            self.wanted.clear();
            self.requested.clear();
        }
        had_prev
    }

    pub fn sync_index_generation(&mut self, index_gen: u64, clear_on_change: bool) -> bool {
        let mut shared = self.shared.borrow_mut();
        if shared.index_generation == Some(index_gen) {
            return false;
        }
        let had_prev = shared.index_generation.replace(index_gen).is_some();
        if had_prev && clear_on_change {
            let before = shared.cache.len();
            shared.cache.retain(|_, icon| icon.bitmap.is_some());
            return shared.cache.len() != before;
        }
        false
    }

    pub fn evict_paths(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let mut shared = self.shared.borrow_mut();
        for path in paths {
            shared.cache.remove(path);
            self.requested.retain(|req| req != path);
        }
    }

    pub fn prefetch(&mut self, paths: Vec<PathBuf>) {
        let mut shared = self.shared.borrow_mut();
        let cur_epoch = crate::taskbar::global_icon_epoch();
        let mut queue = VecDeque::new();
        for path in paths {
            if path.as_os_str().is_empty()
                || queue.iter().any(|existing| existing == &path)
            {
                continue;
            }
            let cur_rev = crate::taskbar::path_icon_revision(&path.to_string_lossy());
            let is_fresh = shared
                .cache
                .get(&path)
                .is_some_and(|icon| icon.global_epoch == cur_epoch && icon.path_rev == cur_rev);
            if is_fresh {
                continue;
            }
            queue.push_back(path);
        }
        if queue.is_empty() {
            return;
        }
        shared.last_activity = Instant::now();
        if shared.active_clients == 0 {
            shared.idle_since.get_or_insert_with(Instant::now);
        }
        let _ = shared.request.send(Request {
            generation: shared.generation,
            global_epoch: cur_epoch,
            paths: queue,
            replace: false,
        });
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "explicit reset API for icon cache clients")
    )]
    pub fn clear(&mut self) {
        self.shared.borrow_mut().invalidate();
        self.pause();
    }

    pub fn pause(&mut self) {
        self.wanted.clear();
        let last_client = {
            let mut shared = self.shared.borrow_mut();
            if self.active {
                self.active = false;
                shared.active_clients -= 1;
            }
            if shared.active_clients == 0 {
                shared.idle_since.get_or_insert_with(Instant::now);
                shared.trim_to(IDLE_PAUSE_CAP);
                true
            } else {
                false
            }
        };
        if last_client {
            self.finish_frame();
        }
        self.requested.clear();
    }

    pub fn begin_frame(&mut self) {
        let mut shared = self.shared.borrow_mut();
        if !self.active {
            self.active = true;
            shared.active_clients += 1;
        }
        shared.idle_since = None;
        shared.last_activity = Instant::now();
        self.wanted.clear();
    }

    pub fn get(&mut self, path: &Path) -> Option<ID2D1Bitmap> {
        let cur_epoch = crate::taskbar::global_icon_epoch();
        let cur_rev = crate::taskbar::path_icon_revision(&path.to_string_lossy());
        let mut shared = self.shared.borrow_mut();
        let next_access = shared.access_count.wrapping_add(1);
        if let Some(icon) = shared.cache.get_mut(path) {
            icon.last_used = next_access;
            let bitmap = icon.bitmap.clone();
            let is_fresh = icon.global_epoch == cur_epoch && icon.path_rev == cur_rev;
            shared.access_count = next_access;
            if is_fresh {
                return bitmap;
            }
            if !self.wanted.iter().any(|wanted| wanted == path) {
                self.wanted.push_back(path.to_owned());
            }
            return bitmap;
        }
        if !self.wanted.iter().any(|wanted| wanted == path) {
            self.wanted.push_back(path.to_owned());
        }
        None
    }

    pub fn finish_frame(&mut self) {
        let shared = self.shared.borrow();
        if self.wanted == self.requested
            && self.request_generation == shared.generation
            && shared.active_clients != 0
        {
            return;
        }
        self.request_generation = shared.generation;
        self.requested.clone_from(&self.wanted);
        if shared
            .request
            .send(Request {
                generation: shared.generation,
                global_epoch: crate::taskbar::global_icon_epoch(),
                paths: self.requested.clone(),
                replace: shared.active_clients <= 1,
            })
            .is_err()
        {
            self.requested.clear();
        }
    }

    pub fn waiting(&self) -> bool {
        !self.requested.is_empty()
    }

    pub fn collect(&mut self, dc: &ID2D1DeviceContext) -> bool {
        let mut shared = self.shared.borrow_mut();
        // A recovered surface can have its own device and generation counter.
        if let Ok(device) = unsafe { dc.GetDevice() } {
            if shared
                .device
                .as_ref()
                .is_some_and(|previous| previous != &device)
            {
                shared.invalidate();
            }
            shared.device = Some(device);
        }
        let mut changed = self.active && self.request_generation != shared.generation;
        if self.request_generation != shared.generation {
            self.request_generation = shared.generation;
            self.wanted.clear();
            self.requested.clear();
        }
        let cur_epoch = crate::taskbar::global_icon_epoch();
        let before = self.requested.len();
        self.requested.retain(|path| {
            let cur_rev = crate::taskbar::path_icon_revision(&path.to_string_lossy());
            !shared
                .cache
                .get(path)
                .is_some_and(|icon| icon.global_epoch == cur_epoch && icon.path_rev == cur_rev)
        });
        changed |= self.requested.len() != before;
        while let Ok(icon) = shared.loaded.try_recv() {
            if icon.generation != shared.generation {
                continue;
            }
            let already_fresh = shared.cache.get(&icon.path).is_some_and(|existing| {
                existing.global_epoch == icon.global_epoch && existing.path_rev == icon.path_rev
            });
            if already_fresh {
                continue;
            }
            changed |= self.requested.contains(&icon.path);
            self.requested.retain(|path| *path != icon.path);
            let bitmap = icon.pixels.and_then(|(width, height, pixels)| {
                bgra_to_d2d_bitmap(dc, width, height, &pixels, None)
            });
            shared.cache_icon_versioned(icon.path, bitmap, icon.global_epoch, icon.path_rev);
        }
        changed
    }

    pub fn trim_if_idle(&mut self, max_idle: Duration) -> usize {
        let mut shared = self.shared.borrow_mut();
        if shared.active_clients == 0 {
            shared.trim_if_idle(max_idle)
        } else {
            0
        }
    }
}

impl Drop for AppIcons {
    fn drop(&mut self) {
        if self.active {
            self.pause();
        }
    }
}

pub(super) fn trim_shared_if_idle(max_idle: Duration, any_flyout_visible: bool) -> usize {
    if any_flyout_visible {
        return 0;
    }
    SHARED_APP_ICONS.with(|shared| shared.borrow_mut().trim_if_idle(max_idle))
}

fn extract_app_icon_pixels_64(path: &Path) -> Option<IconPixels> {
    let source = path.to_string_lossy();
    let apps_folder = source.starts_with("appsfolder:");
    let source = match source.strip_prefix("appsfolder:") {
        Some(id) => id.to_owned(),
        None => source.replace('/', "\\"),
    };
    if source.is_empty() || is_remote_path(&source) {
        return None;
    }

    let size = ICON_MAX_PX as i32;
    let limit =
        |(width, height, pixels)| downscale_bgra_max_dim(width, height, pixels, ICON_MAX_PX);
    unsafe {
        if !apps_folder
            && Path::new(&source)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("batten.exe"))
        {
            let icon = create_batten_app_hicon(size);
            if !icon.0.is_null() {
                let pixels = extract_hicon_premul_bgra(icon);
                let _ = DestroyIcon(icon);
                if let Some(pixels) = pixels.and_then(limit) {
                    return Some(pixels);
                }
            }
        }
        if !apps_folder {
            if let Some(pixels) =
                crate::taskbar::extract_direct_file_icon_pixels(&source, size).and_then(limit)
            {
                return Some(pixels);
            }
        }
        let wide = to_wide(&source);
        let name = PCWSTR(wide.as_ptr());
        let factory: windows::core::Result<IShellItemImageFactory> = if apps_folder {
            SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, name)
        } else {
            SHCreateItemFromParsingName(name, None)
        };
        if let Ok(bitmap) = factory
            .and_then(|factory| factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY))
        {
            let pixels = hbitmap_to_premul_bgra(bitmap);
            let _ = DeleteObject(bitmap);
            if let Some(pixels) = pixels.and_then(limit) {
                return Some(pixels);
            }
        }
    }
    if apps_folder {
        None
    } else {
        extract_start_app_icon_pixels(path).and_then(limit)
    }
}

fn downscale_bgra_max_dim(
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    max_dim: u32,
) -> Option<IconPixels> {
    if width == 0
        || height == 0
        || max_dim == 0
        || pixels.len()
            != (width as usize)
                .checked_mul(height as usize)?
                .checked_mul(4)?
    {
        return None;
    }
    let largest = u64::from(width.max(height));
    if largest <= u64::from(max_dim) {
        return Some((width, height, pixels));
    }
    let (w, h) = (u64::from(width), u64::from(height));
    let resize = |dim: u64| ((dim * u64::from(max_dim) + largest / 2) / largest).max(1);
    let (new_w, new_h) = (resize(w), resize(h));
    let mut resized = Vec::with_capacity((new_w * new_h * 4) as usize);

    // Measure overlap in integer units so fractional edges contribute their full area.
    let area = u128::from(w * h);
    for y in 0..new_h {
        let (top, bottom) = (y * h, (y + 1) * h);
        for x in 0..new_w {
            let (left, right) = (x * w, (x + 1) * w);
            let mut sums = [0u128; 4];
            for sy in top / new_h..bottom.div_ceil(new_h) {
                let dy = bottom.min((sy + 1) * new_h) - top.max(sy * new_h);
                for sx in left / new_w..right.div_ceil(new_w) {
                    let dx = right.min((sx + 1) * new_w) - left.max(sx * new_w);
                    let weight = u128::from(dx * dy);
                    let offset = ((sy * w + sx) * 4) as usize;
                    for (sum, &channel) in sums.iter_mut().zip(&pixels[offset..offset + 4]) {
                        *sum += u128::from(channel) * weight;
                    }
                }
            }
            resized.extend(sums.map(|sum| ((sum + area / 2) / area) as u8));
        }
    }
    Some((new_w as u32, new_h as u32, resized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_evicts_the_least_recently_used_icon() {
        let mut icons = AppIcons::new();
        icons.clear();
        for i in 0..MAX_CACHED {
            icons
                .shared
                .borrow_mut()
                .cache_icon(PathBuf::from(format!("app-{i}")), None);
        }
        assert!(icons.get(Path::new("app-0")).is_none());
        assert!(icons.wanted.is_empty());
        let mut shared = icons.shared.borrow_mut();
        shared.cache_icon(PathBuf::from("new-app"), None);
        assert!(shared.cache.contains_key(Path::new("app-0")));
        assert!(!shared.cache.contains_key(Path::new("app-1")));
        assert_eq!(shared.cache.len(), MAX_CACHED);
    }

    #[test]
    fn icons_share_cached_entries_on_the_same_thread() {
        let mut start = AppIcons::new();
        start.clear();
        assert!(!start.sync_device_generation(0));
        assert!(!start.sync_index_generation(0, true));
        start
            .shared
            .borrow_mut()
            .cache_icon(PathBuf::from("cached-app"), None);

        let mut launcher = AppIcons::new();
        assert!(Rc::ptr_eq(&start.shared, &launcher.shared));
        assert!(!launcher.sync_device_generation(0));
        assert!(!launcher.sync_index_generation(0, true));
        assert!(launcher.get(Path::new("cached-app")).is_none());
        assert!(launcher.wanted.is_empty());
    }

    #[test]
    fn pause_trims_to_the_warm_cache_and_idle_trim_frees_it() {
        let mut icons = AppIcons::new();
        icons.clear();
        icons.begin_frame();
        for i in 0..=IDLE_PAUSE_CAP {
            icons
                .shared
                .borrow_mut()
                .cache_icon(PathBuf::from(format!("app-{i}")), None);
        }
        assert_eq!(icons.trim_if_idle(Duration::ZERO), 0);
        let mut second = AppIcons::new();
        second.begin_frame();
        icons.pause();
        assert_eq!(icons.shared.borrow().cache.len(), IDLE_PAUSE_CAP + 1);
        second.pause();
        assert_eq!(icons.shared.borrow().cache.len(), IDLE_PAUSE_CAP);
        assert!(!icons.shared.borrow().cache.contains_key(Path::new("app-0")));
        assert_eq!(trim_shared_if_idle(Duration::ZERO, true), 0);
        assert_eq!(icons.trim_if_idle(Duration::ZERO), IDLE_PAUSE_CAP);
        assert_eq!(trim_shared_if_idle(Duration::ZERO, false), 0);
        assert!(icons.shared.borrow().cache.is_empty());
        second.begin_frame();
        drop(second);
        assert_eq!(icons.shared.borrow().active_clients, 0);
        icons
            .shared
            .borrow_mut()
            .cache_icon(PathBuf::from("warm-app"), None);
        assert_eq!(trim_shared_if_idle(Duration::ZERO, false), 1);
    }

    #[test]
    fn downscale_limits_large_icons_and_preserves_small_icons() {
        let small = vec![7; 32 * 32 * 4];
        assert_eq!(
            downscale_bgra_max_dim(32, 32, small.clone(), 64),
            Some((32, 32, small))
        );

        let large = [0, 0, 128, 128, 0, 0, 0, 0].repeat(128 * 64);
        let scaled = downscale_bgra_max_dim(128, 128, large, 64).unwrap();
        assert_eq!(scaled, (64, 64, [0, 0, 64, 64].repeat(64 * 64)));
        assert_eq!(
            downscale_bgra_max_dim(129, 65, vec![0; 129 * 65 * 4], 64).map(|(w, h, _)| (w, h)),
            Some((64, 32)),
        );
    }

    #[test]
    fn sync_index_generation_preserves_valid_bitmaps_and_evicts_changed_paths() {
        let engine = crate::render::RenderEngine::new().unwrap();
        let dc = unsafe { engine.d2d_device.CreateDeviceContext(Default::default()) }.unwrap();
        let bmp = bgra_to_d2d_bitmap(&dc, 2, 2, &[255; 16], None).unwrap();

        let mut icons = AppIcons::new();
        icons.clear();
        assert!(!icons.sync_index_generation(1, true));

        let valid_path = PathBuf::from("C:\\keep.lnk");
        let missing_path = PathBuf::from("C:\\missing.lnk");
        let stale_path = PathBuf::from("C:\\stale.lnk");
        {
            let mut shared = icons.shared.borrow_mut();
            shared.cache_icon(valid_path.clone(), Some(bmp.clone()));
            shared.cache_icon(stale_path.clone(), Some(bmp));
            shared.cache_icon(missing_path.clone(), None);
        }

        assert!(icons.sync_index_generation(2, true));
        {
            let shared = icons.shared.borrow();
            assert!(shared.cache.contains_key(&valid_path));
            assert!(shared.cache.contains_key(&stale_path));
            assert!(!shared.cache.contains_key(&missing_path));
        }

        icons.evict_paths(std::slice::from_ref(&stale_path));
        {
            let shared = icons.shared.borrow();
            assert!(shared.cache.contains_key(&valid_path));
            assert!(!shared.cache.contains_key(&stale_path));
        }
    }

    #[test]
    fn prefetch_does_not_block_idle_trim() {
        let mut icons = AppIcons::new();
        icons.clear();
        icons.prefetch(vec![PathBuf::from("C:\\Windows\\notepad.exe")]);
        {
            let mut shared = icons.shared.borrow_mut();
            assert_eq!(shared.active_clients, 0);
            shared.cache_icon(PathBuf::from("C:\\Windows\\notepad.exe"), None);
        }
        assert_eq!(trim_shared_if_idle(Duration::ZERO, false), 1);
    }
}
