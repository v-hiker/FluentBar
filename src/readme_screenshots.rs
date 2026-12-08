use std::{
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GENERIC_WRITE, POINT, RECT};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

use crate::config::{BackdropMaterial, Config, LanguagePref, QuickTileKind, ThemeMode};
use crate::flyouts::{quick_settings::QuickSettingsFlyout, PopupEvent};
use crate::native::MonitorDesc;
use crate::render::{DCompSurface, RenderEngine};
use crate::services::{MediaArtwork, MediaInfo, MediaTimeline, MonitorBrightnessInfo, SystemState};
use crate::settings_ui::{SettingsEv, SettingsWindow};

// Read the renderer's frame before Present. The owning window stays hidden.
pub(crate) fn capture_frame(surface: &DCompSurface) -> (u32, u32, Vec<u8>) {
    assert!(!unsafe { IsWindowVisible(surface.hwnd) }.as_bool());
    assert!(surface.in_draw.replace(false));
    unsafe {
        surface.dc.EndDraw(None, None).expect("finish drawing");
        let source: ID3D11Texture2D = surface.swap_chain.GetBuffer(0).expect("get back buffer");
        let mut desc = Default::default();
        source.GetDesc(&mut desc);
        assert_eq!(desc.Format, DXGI_FORMAT_B8G8R8A8_UNORM);
        let device = source.GetDevice().expect("get frame device");
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut staging = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut staging))
            .expect("create staging texture");
        let staging = staging.expect("staging texture");
        let context = device.GetImmediateContext().expect("get readback context");
        context.CopyResource(&staging, &source);
        let mut mapped = Default::default();
        context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .expect("map frame");
        let row_bytes = desc.Width as usize * 4;
        assert!(!mapped.pData.is_null() && mapped.RowPitch as usize >= row_bytes);
        let mut pixels = Vec::with_capacity(row_bytes * desc.Height as usize);
        for row in 0..desc.Height as usize {
            let start = mapped
                .pData
                .cast::<u8>()
                .add(row * mapped.RowPitch as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(start, row_bytes));
        }
        context.Unmap(&staging, 0);
        assert!(
            pixels.chunks_exact(4).any(|p| p[3] >= 128),
            "rendered frame is empty"
        );
        (desc.Width, desc.Height, pixels)
    }
}

fn save_png(
    surface: &DCompSurface,
    path: &Path,
    background_bgr: [u8; 3],
) -> windows::core::Result<()> {
    save_frame_png(capture_frame(surface), path, background_bgr)
}

pub(crate) fn save_frame_png(
    (width, height, mut pixels): (u32, u32, Vec<u8>),
    path: &Path,
    background_bgr: [u8; 3],
) -> windows::core::Result<()> {
    for pixel in pixels.chunks_exact_mut(4) {
        let inverse_alpha = 255 - u16::from(pixel[3]);
        for (source, background) in pixel[..3].iter_mut().zip(background_bgr) {
            let blended = u16::from(*source) + (u16::from(background) * inverse_alpha + 127) / 255;
            *source = blended.min(255) as u8;
        }
        pixel[3] = 255;
    }

    let filename: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(PCWSTR(filename.as_ptr()), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.expect("PNG frame");
        frame.Initialize(options.as_ref())?;
        frame.SetSize(width, height)?;
        let mut pixel_format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut pixel_format)?;
        assert_eq!(pixel_format, GUID_WICPixelFormat32bppBGRA);
        frame.WritePixels(height, width * 4, &pixels)?;
        frame.Commit()?;
        encoder.Commit()
    }
}

fn quick_settings_demo() -> SystemState {
    let pixels = (0u8..64)
        .flat_map(|y| (0u8..64).flat_map(move |x| [128 + y, 72 + x * 2, 208 - y, 255]))
        .collect();
    SystemState {
        wifi_available: true,
        wifi_enabled: true,
        wifi_ssid: "Studio Wi-Fi".into(),
        wifi_signal: 82,
        bt_available: true,
        audio_available: true,
        master_volume: 0.43,
        displays: vec![MonitorBrightnessInfo {
            id: "demo-display".into(),
            label: "Display".into(),
            is_internal: true,
            is_primary: true,
            supported: true,
            current: 62,
            min: 0,
            max: 100,
        }],
        media: MediaInfo {
            active: true,
            playing: true,
            paused: false,
            title: "After the Rain".into(),
            artist: "Batten Demo".into(),
            album: String::new(),
            source_name: "Media Player".into(),
            timeline: Some(MediaTimeline::new(242_000, 86_000, Instant::now(), None)),
            artwork: Some(Arc::new(MediaArtwork {
                width: 64,
                height: 64,
                pixels,
            })),
            can_play_pause: true,
            can_previous: true,
            can_next: true,
            ..MediaInfo::default()
        },
        ..SystemState::default()
    }
}

#[test]
#[ignore = "writes README screenshots when explicitly requested by the screenshot workflow"]
fn quick_settings_and_settings_readme_screenshots() {
    struct ComApartment;
    impl Drop for ComApartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .expect("initialize COM");
    let _com = ComApartment;
    let engine = RenderEngine::new().expect("create screenshot render engine");
    let output = std::env::var_os("BATTEN_README_SCREENSHOTS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("Batten-readme-screenshots"));
    fs::create_dir_all(&output).expect("create screenshot directory");

    let mut cfg = Config {
        language: LanguagePref::EnUs,
        theme_mode: ThemeMode::Light,
        animations_enabled: false,
        material: BackdropMaterial::LiquidGlass,
        show_bar_task_view: true,
        ..Config::default()
    };
    unsafe fn on_settings(_: usize, _: SettingsEv) {}
    let mut settings =
        SettingsWindow::new(&engine, 0, on_settings).expect("create hidden settings");
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let apps = [
        ("batten.exe", PathBuf::from("batten.exe")),
        ("explorer.exe", windows.join("explorer.exe")),
        ("notepad.exe", windows.join("System32/notepad.exe")),
        (
            "chrome.exe",
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        ),
        ("regedit.exe", windows.join("regedit.exe")),
    ];
    settings.set_preview_apps(
        apps.into_iter()
            .map(|(name, path)| (name.to_owned(), path.to_string_lossy().into_owned(), 0))
            .collect(),
    );
    let frame = settings
        .render_readme_preview(&engine, &cfg)
        .expect("render taskbar settings");
    save_png(frame, &output.join("taskbar-settings.png"), [248, 245, 242])
        .expect("save taskbar settings");

    cfg.theme_mode = ThemeMode::Dark;
    cfg.material = BackdropMaterial::Mica;
    cfg.quick_tiles = vec![
        QuickTileKind::Wifi,
        QuickTileKind::Bluetooth,
        QuickTileKind::Projection,
        QuickTileKind::Accessibility,
        QuickTileKind::NightLight,
        QuickTileKind::PowerMode,
    ];
    let monitor = MonitorDesc {
        handle: 0,
        bounds: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 120,
        is_primary: true,
        device_name: "Screenshot".into(),
        refresh_hz: 60,
    };
    unsafe fn on_popup(_: usize, _: PopupEvent) {}
    let mut quick_settings =
        QuickSettingsFlyout::new(&engine, 0, on_popup).expect("create hidden quick settings");
    quick_settings.set_readme_viewport(POINT { x: 1800, y: 1030 }, monitor);
    quick_settings.render(&engine, &cfg, &quick_settings_demo());
    save_png(
        &quick_settings.host.surface,
        &output.join("quick-settings.png"),
        [45, 34, 27],
    )
    .expect("save quick settings");
    println!("README screenshots captured in {}", output.display());
}
