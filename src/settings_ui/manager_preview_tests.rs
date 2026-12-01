use super::*;
use crate::accessibility::{focus_control, focused_key, Control, WM_ACCESS_ACTION};
use crate::readme_screenshots::{capture_frame, save_frame_png};
use crate::taskbar::plugins::{ComponentInfo, ComponentStatus};
use std::path::PathBuf;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, MSG, PM_REMOVE};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn sample_components() -> Vec<ComponentInfo> {
    [
        (
            "TrafficMonitor",
            r"\\.\DISPLAY1",
            true,
            ComponentStatus::Hosted,
        ),
        (
            "LiteMonitor",
            r"\\.\DISPLAY2",
            true,
            ComponentStatus::DpiMismatch,
        ),
        ("XMeters", r"\\.\DISPLAY1", false, ComponentStatus::Disabled),
    ]
    .into_iter()
    .map(|(name, display, enabled, status)| ComponentInfo {
        id: format!("{}.exe", name.to_ascii_lowercase()),
        name: name.into(),
        monitor: display.into(),
        enabled,
        status,
        instances: 1,
    })
    .collect()
}

fn focus_changed_pixels(
    plain: &[u8],
    focused: &[u8],
    width: u32,
    rect: HitRect,
    scale: f32,
) -> usize {
    let stride = width as usize * 4;
    let left = (rect.x * scale).floor() as usize;
    let right = ((rect.x + rect.w) * scale).ceil() as usize;
    let top = (rect.y * scale).floor() as usize;
    let bottom = ((rect.y + rect.h) * scale).ceil() as usize;
    (top..bottom)
        .map(|y| {
            let start = y * stride + left * 4;
            let end = y * stride + right * 4;
            plain[start..end]
                .chunks_exact(4)
                .zip(focused[start..end].chunks_exact(4))
                .filter(|(before, after)| {
                    before[..3]
                        .iter()
                        .zip(&after[..3])
                        .any(|(a, b)| a.abs_diff(*b) >= 32)
                })
                .count()
        })
        .sum()
}

fn page_controls(window: &SettingsWindow, cfg: &Config) -> Vec<Control> {
    window
        .access_controls(strings(Lang::ZhCn), cfg)
        .into_iter()
        .filter(|(i, _)| {
            matches!(
                window.hits[*i].act,
                SettingAct::Profile(_) | SettingAct::Component(_)
            )
        })
        .map(|(_, control)| control)
        .collect()
}

fn has_visible_button_content(frame: &[u8], width: u32, rect: HitRect, scale: f32) -> bool {
    let stride = width as usize * 4;
    let left = ((rect.x + 5.) * scale).ceil() as usize;
    let right = ((rect.x + rect.w - 5.) * scale).floor() as usize;
    let top = ((rect.y + 4.) * scale).ceil() as usize;
    let bottom = ((rect.y + rect.h - 4.) * scale).floor() as usize;
    let mut tones = [0usize; 256];
    for y in top..bottom {
        for p in frame[y * stride + left * 4..y * stride + right * 4].chunks_exact(4) {
            let luma = (29 * u32::from(p[0]) + 150 * u32::from(p[1]) + 77 * u32::from(p[2])) / 256;
            tones[luma as usize] += 1;
        }
    }
    // Exclude the border and isolated anti-aliasing pixels when checking the drawn label.
    let low = tones.iter().position(|&count| count >= 3);
    let high = tones.iter().rposition(|&count| count >= 3);
    low.zip(high).is_some_and(|(low, high)| high - low >= 40)
}

#[test]
fn embedded_managers_render_populated_and_empty_pages_with_visible_keyboard_focus() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let _com = Apartment;
    let engine = RenderEngine::new().expect("create Direct2D engine");
    unsafe fn ignore_event(_: usize, _: SettingsEv) {}
    let mut window = SettingsWindow::new(&engine, 0, ignore_event).unwrap();
    let output = std::env::var_os("BATTEN_MANAGER_PREVIEWS_DIR").map(PathBuf::from);
    if let Some(dir) = &output {
        std::fs::create_dir_all(dir).unwrap();
    }

    for page in [ManagerPage::Profiles, ManagerPage::Components] {
        let profiles = page == ManagerPage::Profiles;
        let file = if profiles {
            "layout-presets-light"
        } else {
            "components-dark"
        };
        let cfg = Config {
            language: LanguagePref::ZhCn,
            theme_mode: if profiles {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            animations_enabled: false,
            ..Default::default()
        };
        window.saved_baseline = Some(cfg.clone());
        window.tab = if profiles {
            SettingsTab::MultiMonitor
        } else {
            SettingsTab::Tray
        };
        window.manager_page = Some(page);
        window.display_hz = 60;
        for (populated, width, height, scale, variant) in [
            (true, 1220, 790, 1.0, ""),
            (false, 920, 650, 1.0, "-empty"),
            (true, 720, 540, 1.5, "-compact-150"),
        ] {
            window.profile_page = pages::profiles::ProfilePage::sample(Lang::ZhCn, populated);
            window.component_page = Default::default();
            window.component_page.update(if populated {
                sample_components()
            } else {
                Vec::new()
            });
            window.center_scroll_y = 0.;
            window.w_log = width;
            window.h_log = height;
            window.scale = scale;
            window.w_px = (width as f32 * scale).round() as i32;
            window.h_px = (height as f32 * scale).round() as i32;
            crate::accessibility::clear_focus(window.hwnd);
            assert!(!unsafe { IsWindowVisible(window.hwnd) }.as_bool());
            window.render(&engine, &cfg);
            let (w, h, plain) = capture_frame(&window.surface);
            assert_eq!((w, h), (window.w_px as u32, window.h_px as u32));
            let controls = page_controls(&window, &cfg);
            assert!(
                !controls.is_empty(),
                "{file}{variant}: no management controls"
            );
            if !profiles && populated && variant.is_empty() {
                for name in ["TrafficMonitor", "LiteMonitor", "XMeters"] {
                    assert!(
                        controls.iter().any(|c| c.name.contains(name)),
                        "missing {name}"
                    );
                }
            }
            for c in &controls {
                assert!(!c.name.trim().is_empty(), "unnamed {}", c.key);
                assert!(
                    c.rect.w > 0.
                        && c.rect.h > 0.
                        && c.rect.x >= 0.
                        && c.rect.x + c.rect.w <= width as f32 + 0.01,
                    "{file}{variant}: horizontal overflow on {}",
                    c.name
                );
            }
            let target = controls
                .iter()
                .find(|c| {
                    c.enabled
                        && c.rect.y >= HEADER_H
                        && c.rect.y + c.rect.h < height as f32
                        && c.rect.w >= 32.
                        && c.rect.h >= 20.
                })
                .expect("visible keyboard target");
            assert!(
                has_visible_button_content(&plain, w, target.rect, scale),
                "{file}{variant}: button content has no visible contrast for {}",
                target.name
            );
            assert!(focus_control(window.hwnd, &target.key));
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(
                    &mut msg,
                    window.hwnd,
                    WM_ACCESS_ACTION,
                    WM_ACCESS_ACTION,
                    PM_REMOVE,
                )
                .as_bool()
                {
                    DispatchMessageW(&msg);
                }
            }
            assert_eq!(
                focused_key(window.hwnd).as_deref(),
                Some(target.key.as_str())
            );
            window.render(&engine, &cfg);
            let (_, _, focused) = capture_frame(&window.surface);
            assert!(
                focus_changed_pixels(&plain, &focused, w, target.rect, scale) > 24,
                "{file}{variant}: no visible focus ring for {}",
                target.name
            );
            if let Some(dir) = &output {
                let pixels = if variant == "-compact-150" {
                    focused
                } else {
                    plain
                };
                let bg = if profiles {
                    [248, 245, 242]
                } else {
                    [37, 31, 27]
                };
                save_frame_png(
                    (w, h, pixels),
                    &dir.join(format!("{file}{variant}-zh.png")),
                    bg,
                )
                .unwrap();
            }
        }
    }
}
