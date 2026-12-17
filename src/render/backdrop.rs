use super::*;

/// Maps `(material, glass_blur)` to a WinRT Composition Gaussian blur sigma in DIPs.
pub fn compute_glass_blur_sigma(material: BackdropMaterial, glass_blur: f32) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    match material {
        BackdropMaterial::LiquidGlass => b.powf(1.25) * 14.0,
        BackdropMaterial::Acrylic => b.powf(1.15) * 28.0,
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Computes DPI-aware Gaussian blur sigma (in physical pixels) for the taskbar / floating dock backdrop.
pub fn compute_bar_glass_blur_sigma(
    material: BackdropMaterial,
    glass_blur: f32,
    dpi_scale: f32,
) -> f32 {
    let base = compute_glass_blur_sigma(material, glass_blur);
    if base <= 0.0 {
        return 0.0;
    }
    (base * dpi_scale.clamp(1.0, 2.5)).clamp(0.0, 56.0)
}

/// Computes DPI-aware blur radius (in physical pixels) for multi-line flyouts and popups.
/// Stronger baseline diffusion prevents background text from bleeding through large surfaces.
pub fn compute_popup_glass_blur_sigma(
    material: BackdropMaterial,
    glass_blur: f32,
    dpi_scale: f32,
) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    if b <= 0.01 {
        return 0.0;
    }
    let sc = dpi_scale.clamp(1.0, 2.5);
    match material {
        BackdropMaterial::LiquidGlass => ((2.5 + b.powf(1.20) * 15.0) * sc).clamp(0.0, 44.0),
        BackdropMaterial::Acrylic => ((6.0 + b.powf(1.12) * 24.0) * sc).clamp(0.0, 54.0),
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Maps `(material, glass_blur)` to the WinRT `HostBackdropBrush` visual opacity (`0.0..=1.0`).
/// Because Windows 11 `HostBackdropBrush` carries a built-in DWM baseline blur, blending the
/// backdrop visual opacity smoothly from `0.0` (razor-sharp desktop pixels) to `1.0` (full blur)
/// keeps low blur values genuinely clear like Atrium's `BlurMix`.
pub fn compute_glass_backdrop_opacity(material: BackdropMaterial, glass_blur: f32) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    if b <= 0.01 {
        return 0.0;
    }
    match material {
        BackdropMaterial::LiquidGlass => {
            let t = ((b - 0.01) / 0.29).clamp(0.0, 1.0);
            (t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0)
        }
        BackdropMaterial::Acrylic => (b * 1.55).clamp(0.0, 1.0),
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Popup backdrop visual opacity (`0.0..=1.0`): locks to `1.0` once blur >= 8% so unblurred
/// sharp background strokes never bleed directly behind foreground popup text.
pub fn compute_popup_glass_backdrop_opacity(material: BackdropMaterial, glass_blur: f32) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    if b <= 0.01 {
        return 0.0;
    }
    match material {
        BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic => {
            if b >= 0.08 {
                1.0
            } else {
                (b / 0.08).clamp(0.0, 1.0)
            }
        }
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Returns true when the live desktop bar requires a WinRT backdrop host (non-zero blur opacity).
pub fn needs_glass_backdrop_host(
    material: BackdropMaterial,
    glass_blur: f32,
    _highlight: f32,
    _liquid_specular: bool,
) -> bool {
    matches!(material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic)
        && compute_glass_backdrop_opacity(material, glass_blur) > 0.01
}

/// Maps `(material, highlight, liquid_specular)` to a D2D1 Saturation vibrancy factor (>= 1.0).
pub fn compute_glass_vibrancy_saturation(
    material: BackdropMaterial,
    highlight: f32,
    liquid_specular: bool,
) -> f32 {
    if !liquid_specular {
        return 1.0;
    }
    let hi = highlight.clamp(0.0, 1.0);
    match material {
        BackdropMaterial::LiquidGlass => 1.0 + 0.24 * hi,
        BackdropMaterial::Acrylic => 1.0 + 0.08 * hi,
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 1.0,
    }
}

/// Maps `(material, highlight, liquid_specular, dark)` to a flyout vibrancy saturation factor,
/// boosting underlying color luminosity on dark glass so blurred backdrops glow instead of turning gray.
pub fn compute_popup_glass_vibrancy_saturation(
    material: BackdropMaterial,
    highlight: f32,
    liquid_specular: bool,
    dark: bool,
) -> f32 {
    if !liquid_specular {
        return 1.0;
    }
    let hi = highlight.clamp(0.0, 1.0);
    if dark {
        match material {
            BackdropMaterial::LiquidGlass => 1.0 + 0.40 * hi,
            BackdropMaterial::Acrylic => 1.0 + 0.16 * hi,
            BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 1.0,
        }
    } else {
        compute_glass_vibrancy_saturation(material, hi, liquid_specular)
    }
}

/// Exact-radius WinRT Composition host backdrop blur for FloatingDock HWNDs and popups.
pub struct RoundedBackdropHost {
    hwnd: HWND,
    _target: Option<windows::UI::Composition::Desktop::DesktopWindowTarget>,
    visual: Option<windows::UI::Composition::SpriteVisual>,
    round_clip: Option<windows::UI::Composition::CompositionGeometricClip>,
    round_geom: Option<windows::UI::Composition::CompositionRoundedRectangleGeometry>,
    owned_brush: Option<windows::UI::Composition::CompositionBrush>,
    owned_factory: Option<windows::UI::Composition::CompositionEffectFactory>,
    // Declared LAST so every child WinRT object drops before the shared Compositor session.
    session: std::rc::Rc<WinrtCompositorSession>,
    w_px: f32,
    h_px: f32,
    radius_px: f32,
    sigma: f32,
    saturation: f32,
    opacity: f32,
}

struct BuiltBackdropBrush {
    brush: windows::UI::Composition::CompositionBrush,
    owned_brush: Option<windows::UI::Composition::CompositionBrush>,
    owned_factory: Option<windows::UI::Composition::CompositionEffectFactory>,
    active_sat: f32,
}

#[windows::core::implement(
    windows::Graphics::Effects::IGraphicsEffect,
    windows::Graphics::Effects::IGraphicsEffectSource,
    windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop
)]
struct CompSaturationEffect {
    name: std::sync::Mutex<windows::core::HSTRING>,
    saturation: f32,
    source: windows::Graphics::Effects::IGraphicsEffectSource,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for CompSaturationEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for CompSaturationEffect_Impl {
    fn Name(&self) -> windows_core::Result<windows_core::HSTRING> {
        Ok(self.name.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn SetName(&self, name: &windows_core::HSTRING) -> windows_core::Result<()> {
        if let Ok(mut g) = self.name.lock() {
            *g = name.clone();
        }
        Ok(())
    }
}

impl windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop_Impl
    for CompSaturationEffect_Impl
{
    fn GetEffectId(&self) -> windows_core::Result<windows_core::GUID> {
        Ok(windows::Win32::Graphics::Direct2D::CLSID_D2D1Saturation)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &windows_core::PCWSTR,
        _index: *mut u32,
        _mapping: *mut windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows_core::Result<()> {
        Err(windows::Win32::Foundation::E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }

    fn GetProperty(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Foundation::IPropertyValue> {
        use windows::Foundation::{IPropertyValue, PropertyValue};
        if index == 0 {
            PropertyValue::CreateSingle(self.saturation)?.cast::<IPropertyValue>()
        } else {
            Err(windows::Win32::Foundation::E_INVALIDARG.into())
        }
    }

    fn GetSource(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Graphics::Effects::IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows::Win32::Foundation::E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }
}

#[windows::core::implement(
    windows::Graphics::Effects::IGraphicsEffect,
    windows::Graphics::Effects::IGraphicsEffectSource,
    windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop
)]
struct CompBlurEffect {
    name: std::sync::Mutex<windows::core::HSTRING>,
    sigma: f32,
    source: windows::Graphics::Effects::IGraphicsEffectSource,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for CompBlurEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for CompBlurEffect_Impl {
    fn Name(&self) -> windows_core::Result<windows_core::HSTRING> {
        Ok(self.name.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn SetName(&self, name: &windows_core::HSTRING) -> windows_core::Result<()> {
        if let Ok(mut g) = self.name.lock() {
            *g = name.clone();
        }
        Ok(())
    }
}

impl windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop_Impl
    for CompBlurEffect_Impl
{
    fn GetEffectId(&self) -> windows_core::Result<windows_core::GUID> {
        Ok(windows::Win32::Graphics::Direct2D::CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &windows_core::PCWSTR,
        _index: *mut u32,
        _mapping: *mut windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows_core::Result<()> {
        Err(windows::Win32::Foundation::E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> windows_core::Result<u32> {
        Ok(3)
    }

    fn GetProperty(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Foundation::IPropertyValue> {
        use windows::Foundation::{IPropertyValue, PropertyValue};
        let insp = match index {
            0 => PropertyValue::CreateSingle(self.sigma)?,
            1 => PropertyValue::CreateUInt32(1)?,
            2 => PropertyValue::CreateUInt32(1)?,
            _ => return Err(windows::Win32::Foundation::E_INVALIDARG.into()),
        };
        insp.cast::<IPropertyValue>()
    }

    fn GetSource(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Graphics::Effects::IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows::Win32::Foundation::E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }
}

struct WinrtCompositorSession {
    // Child brush declared BEFORE compositor so child drops first even on fallback drop.
    host_brush: Option<windows::UI::Composition::CompositionBrush>,
    compositor: Option<windows::UI::Composition::Compositor>,
    retired: std::cell::Cell<bool>,
}

impl WinrtCompositorSession {
    fn new(
        compositor: windows::UI::Composition::Compositor,
        host_brush: windows::UI::Composition::CompositionBrush,
    ) -> Self {
        Self {
            host_brush: Some(host_brush),
            compositor: Some(compositor),
            retired: std::cell::Cell::new(false),
        }
    }

    #[inline]
    fn compositor(&self) -> Option<&windows::UI::Composition::Compositor> {
        self.compositor.as_ref()
    }

    #[inline]
    fn host_brush(&self) -> Option<&windows::UI::Composition::CompositionBrush> {
        self.host_brush.as_ref()
    }

    #[inline]
    fn is_retired(&self) -> bool {
        self.retired.get()
    }

    fn close_and_clear(&mut self) {
        if let Some(brush) = self.host_brush.take() {
            let _ = brush.Close();
            drop(brush);
        }
        if let Some(comp) = self.compositor.take() {
            let _ = comp.Close();
            drop(comp);
        }
    }
}

impl Drop for WinrtCompositorSession {
    fn drop(&mut self) {
        self.close_and_clear();
    }
}

const RETIRED_WINRT_COMPOSITOR_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);

thread_local! {
    static DQ_GUARD: std::cell::RefCell<Option<windows::System::DispatcherQueueController>> =
        const { std::cell::RefCell::new(None) };
    static SHARED_WINRT_COMP: std::cell::RefCell<Option<std::rc::Rc<WinrtCompositorSession>>> =
        const { std::cell::RefCell::new(None) };
    static RETIRED_WINRT_COMPS: std::cell::RefCell<Vec<(std::rc::Rc<WinrtCompositorSession>, std::time::Instant)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn ensure_thread_dispatcher_queue() {
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE,
        DQTYPE_THREAD_CURRENT,
    };
    DQ_GUARD.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if g.is_none() {
                let opts = DispatcherQueueOptions {
                    dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                };
                if let Ok(ctrl) = unsafe { CreateDispatcherQueueController(opts) } {
                    *g = Some(ctrl);
                }
            }
        }
    });
}

fn acquire_shared_winrt_composition() -> Result<(std::rc::Rc<WinrtCompositorSession>, bool), String> {
    use windows::UI::Composition::{CompositionBrush, Compositor};
    ensure_thread_dispatcher_queue();
    if let Some(session) = SHARED_WINRT_COMP.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|s| !s.is_retired()).cloned())
    }) {
        return Ok((session, true));
    }
    let compositor = Compositor::new().map_err(|e| format!("Compositor::new: {e}"))?;
    let host_brush: CompositionBrush = compositor
        .CreateHostBackdropBrush()
        .map_err(|e| format!("CreateHostBackdropBrush: {e}"))?
        .cast()
        .map_err(|e| format!("cast HostBackdropBrush: {e}"))?;
    let session = std::rc::Rc::new(WinrtCompositorSession::new(compositor, host_brush));
    SHARED_WINRT_COMP.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some(std::rc::Rc::clone(&session));
        }
    });
    Ok((session, false))
}

/// Retires the cached thread-local WinRT `Compositor` session so newly created backdrop hosts
/// build a fresh compositor after DWM restarts or DXGI device resets, while keeping the retired
/// `Compositor` alive until sibling hosts detach and top-level message dispatch drains it safely.
pub fn reset_shared_winrt_compositor() {
    let taken = SHARED_WINRT_COMP.with(|cell| {
        cell.try_borrow_mut().ok().and_then(|mut g| g.take())
    });
    if let Some(session) = taken {
        session.retired.set(true);
        RETIRED_WINRT_COMPS.with(|cell| {
            if let Ok(mut queue) = cell.try_borrow_mut() {
                queue.push((session, std::time::Instant::now()));
            }
        });
    }
}

/// Closes and releases retired WinRT `Compositor` sessions whose child hosts have all dropped
/// and whose grace window has elapsed (or immediately when `force` is true).
/// Must be called outside any `WndProc` / DirectComposition callback so `dcomp.dll` never hits
/// re-entrant `FinalRelease session critsec` (`0xc0000602`).
pub fn drain_retired_winrt_compositors(force: bool) -> usize {
    let to_close = RETIRED_WINRT_COMPS.with(|cell| {
        let Ok(mut queue) = cell.try_borrow_mut() else {
            return Vec::new();
        };
        let mut ready = Vec::new();
        let mut idx = 0usize;
        while idx < queue.len() {
            let unreferenced = std::rc::Rc::strong_count(&queue[idx].0) == 1;
            let expired = force || queue[idx].1.elapsed() >= RETIRED_WINRT_COMPOSITOR_GRACE;
            if unreferenced && expired {
                ready.push(queue.swap_remove(idx).0);
            } else {
                idx += 1;
            }
        }
        ready
    });
    let drained = to_close.len();
    for session in to_close {
        if let Ok(mut owned) = std::rc::Rc::try_unwrap(session) {
            owned.close_and_clear();
        }
    }
    drained
}

#[cfg(test)]
pub(super) fn retired_winrt_compositor_count() -> usize {
    RETIRED_WINRT_COMPS.with(|cell| cell.try_borrow().map(|q| q.len()).unwrap_or(0))
}

pub(super) fn shutdown_shared_winrt_compositor() {
    reset_shared_winrt_compositor();
    let _ = drain_retired_winrt_compositors(true);
    DQ_GUARD.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
}

fn effect_factory_load_ok(f: &windows::UI::Composition::CompositionEffectFactory) -> bool {
    use windows::UI::Composition::CompositionEffectFactoryLoadStatus;
    f.LoadStatus()
        .map(|st| {
            st == CompositionEffectFactoryLoadStatus::Success
                || st == CompositionEffectFactoryLoadStatus::Pending
        })
        .unwrap_or(false)
}

fn build_backdrop_brush(
    compositor: &windows::UI::Composition::Compositor,
    host_brush: &windows::UI::Composition::CompositionBrush,
    sigma: f32,
    saturation: f32,
) -> Result<BuiltBackdropBrush, String> {
    use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
    use windows::UI::Composition::{
        CompositionBrush, CompositionEffectFactory, CompositionEffectSourceParameter,
    };

    let eff_sat = saturation.clamp(0.5, 1.5);
    if sigma < 0.05 {
        if (eff_sat - 1.0).abs() > 0.01 {
            let sat_only = (|| -> Result<(CompositionBrush, CompositionEffectFactory), String> {
                let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
                    .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
                let src_iface: IGraphicsEffectSource = src_param
                    .cast()
                    .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
                let sat_obj = CompSaturationEffect {
                    name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockVibrancy")),
                    saturation: eff_sat,
                    source: src_iface,
                };
                let sat_iface: IGraphicsEffect = sat_obj.into();
                let sat_factory = compositor
                    .CreateEffectFactory(&sat_iface)
                    .map_err(|e| format!("CreateEffectFactory(VibrancyOnly): {e}"))?;
                if !effect_factory_load_ok(&sat_factory) {
                    let _ = sat_factory.Close();
                    return Err("CreateEffectFactory(VibrancyOnly) load status failed".into());
                }
                let effect_brush = match sat_factory.CreateBrush() {
                    Ok(eb) => eb,
                    Err(e) => {
                        let _ = sat_factory.Close();
                        return Err(format!("CreateBrush(VibrancyOnly): {e}"));
                    }
                };
                if let Err(e) = effect_brush.SetSourceParameter(&windows_core::HSTRING::from("Source"), host_brush) {
                    let _ = effect_brush.Close();
                    let _ = sat_factory.Close();
                    return Err(format!("SetSourceParameter(VibrancyOnly): {e}"));
                }
                let brush = match effect_brush.cast::<CompositionBrush>() {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = effect_brush.Close();
                        let _ = sat_factory.Close();
                        return Err(format!("cast effect CompositionBrush: {e}"));
                    }
                };
                Ok((brush, sat_factory))
            })();
            return match sat_only {
                Ok((b, f)) => Ok(BuiltBackdropBrush {
                    brush: b.clone(),
                    owned_brush: Some(b),
                    owned_factory: Some(f),
                    active_sat: eff_sat,
                }),
                Err(_) => Ok(BuiltBackdropBrush {
                    brush: host_brush.clone(),
                    owned_brush: None,
                    owned_factory: None,
                    active_sat: 1.0,
                }),
            };
        }
        return Ok(BuiltBackdropBrush {
            brush: host_brush.clone(),
            owned_brush: None,
            owned_factory: None,
            active_sat: 1.0,
        });
    }

    let build_blur_only_factory = || -> Result<CompositionEffectFactory, String> {
        let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
            .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
        let src_iface: IGraphicsEffectSource = src_param
            .cast()
            .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
        let blur_obj = CompBlurEffect {
            name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockBlur")),
            sigma,
            source: src_iface,
        };
        let effect_iface: IGraphicsEffect = blur_obj.into();
        let factory = compositor
            .CreateEffectFactory(&effect_iface)
            .map_err(|e| format!("CreateEffectFactory: {e}"))?;
        if !effect_factory_load_ok(&factory) {
            let _ = factory.Close();
            return Err("CreateEffectFactory(Blur) load status failed".into());
        }
        Ok(factory)
    };
    let (factory, act_s) = if (eff_sat - 1.0).abs() > 0.01 {
        let chained = (|| -> Result<CompositionEffectFactory, String> {
            let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
                .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
            let src_iface: IGraphicsEffectSource = src_param
                .cast()
                .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
            let blur_obj = CompBlurEffect {
                name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockBlur")),
                sigma,
                source: src_iface,
            };
            let blur_src: IGraphicsEffectSource = blur_obj.into();
            let sat_obj = CompSaturationEffect {
                name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockVibrancy")),
                saturation: eff_sat,
                source: blur_src,
            };
            let sat_iface: IGraphicsEffect = sat_obj.into();
            let f = compositor
                .CreateEffectFactory(&sat_iface)
                .map_err(|e| format!("CreateEffectFactory(Vibrancy): {e}"))?;
            if !effect_factory_load_ok(&f) {
                let _ = f.Close();
                return Err("CreateEffectFactory(Vibrancy) load status failed".into());
            }
            Ok(f)
        })();
        match chained {
            Ok(f) => (f, eff_sat),
            Err(_) => (build_blur_only_factory()?, 1.0),
        }
    } else {
        (build_blur_only_factory()?, 1.0)
    };
    let effect_brush = match factory.CreateBrush() {
        Ok(eb) => eb,
        Err(e) => {
            let _ = factory.Close();
            return Err(format!("CreateBrush: {e}"));
        }
    };
    if let Err(e) = effect_brush.SetSourceParameter(&windows_core::HSTRING::from("Source"), host_brush) {
        let _ = effect_brush.Close();
        let _ = factory.Close();
        return Err(format!("SetSourceParameter: {e}"));
    }
    let b: CompositionBrush = match effect_brush.cast() {
        Ok(b) => b,
        Err(e) => {
            let _ = effect_brush.Close();
            let _ = factory.Close();
            return Err(format!("cast effect CompositionBrush: {e}"));
        }
    };
    Ok(BuiltBackdropBrush {
        brush: b.clone(),
        owned_brush: Some(b),
        owned_factory: Some(factory),
        active_sat: act_s,
    })
}

impl RoundedBackdropHost {
    pub fn new(hwnd: HWND, w_px: f32, h_px: f32, radius_px: f32, sigma: f32) -> Option<Self> {
        Self::new_with_options(hwnd, w_px, h_px, radius_px, sigma, 1.0, 1.0)
    }

    pub fn new_with_vibrancy(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
    ) -> Option<Self> {
        Self::new_with_options(hwnd, w_px, h_px, radius_px, sigma, saturation, 1.0)
    }

    pub fn new_with_options(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Option<Self> {
        match Self::new_checked_with_options(hwnd, w_px, h_px, radius_px, sigma, saturation, opacity) {
            Ok(host) => Some(host),
            Err(err) => {
                eprintln!("[Batten] RoundedBackdropHost init failed: {err}");
                None
            }
        }
    }

    pub fn new_checked(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
    ) -> Result<Self, String> {
        Self::new_checked_with_options(hwnd, w_px, h_px, radius_px, sigma, 1.0, 1.0)
    }

    pub fn new_checked_with_vibrancy(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
    ) -> Result<Self, String> {
        Self::new_checked_with_options(hwnd, w_px, h_px, radius_px, sigma, saturation, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_on_shared_compositor(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
        use_round_clip: bool,
    ) -> Result<Self, String> {
        use windows::Foundation::Numerics::Vector2;
        use windows::UI::Composition::CompositionClip;
        use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;

        let try_attach = |session: &std::rc::Rc<WinrtCompositorSession>| -> Result<Self, String> {
            let compositor = session
                .compositor()
                .ok_or_else(|| "WinRT Compositor session already closed".to_string())?;
            let host_brush = session
                .host_brush()
                .ok_or_else(|| "WinRT HostBackdropBrush already closed".to_string())?;
            let interop: ICompositorDesktopInterop = compositor
                .cast()
                .map_err(|e| format!("cast ICompositorDesktopInterop: {e}"))?;
            let target = unsafe {
                interop
                    .CreateDesktopWindowTarget(hwnd, false)
                    .map_err(|e| format!("CreateDesktopWindowTarget: {e}"))?
            };
            let built = build_backdrop_brush(compositor, host_brush, sigma, saturation)?;

            let visual = compositor
                .CreateSpriteVisual()
                .map_err(|e| format!("CreateSpriteVisual: {e}"))?;
            let sz = Vector2 {
                X: w_px.max(1.0),
                Y: h_px.max(1.0),
            };
            let eff_op = opacity.clamp(0.0, 1.0);
            visual
                .SetBrush(&built.brush)
                .map_err(|e| format!("SetBrush: {e}"))?;
            visual
                .SetOpacity(eff_op)
                .map_err(|e| format!("SetOpacity: {e}"))?;
            visual.SetSize(sz).map_err(|e| format!("SetSize: {e}"))?;

            let (round_clip, round_geom) = if use_round_clip {
                let geom = compositor
                    .CreateRoundedRectangleGeometry()
                    .map_err(|e| format!("CreateRoundedRectangleGeometry: {e}"))?;
                geom.SetSize(sz)
                    .map_err(|e| format!("round_geom SetSize: {e}"))?;
                let rr = radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5);
                geom.SetCornerRadius(Vector2 { X: rr, Y: rr })
                    .map_err(|e| format!("SetCornerRadius: {e}"))?;
                let clip_obj = compositor
                    .CreateGeometricClipWithGeometry(&geom)
                    .map_err(|e| format!("CreateGeometricClipWithGeometry: {e}"))?;
                let clip_iface: CompositionClip = clip_obj
                    .cast()
                    .map_err(|e| format!("cast CompositionClip: {e}"))?;
                visual.SetClip(&clip_iface).map_err(|e| format!("SetClip: {e}"))?;
                (Some(clip_obj), Some(geom))
            } else {
                (None, None)
            };

            let root_visual: windows::UI::Composition::Visual = visual
                .cast()
                .map_err(|e| format!("cast Visual: {e}"))?;
            target
                .SetRoot(&root_visual)
                .map_err(|e| format!("target.SetRoot: {e}"))?;

            let rr = if round_geom.is_some() {
                radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5)
            } else {
                0.0
            };
            let host = Self {
                hwnd,
                _target: Some(target),
                visual: Some(visual),
                round_clip,
                round_geom,
                owned_brush: built.owned_brush,
                owned_factory: built.owned_factory,
                session: std::rc::Rc::clone(session),
                w_px: sz.X,
                h_px: sz.Y,
                radius_px: rr,
                sigma,
                saturation: built.active_sat,
                opacity: eff_op,
            };
            host.commit_sync();
            Ok(host)
        };

        let (session, reused) = acquire_shared_winrt_composition()?;
        match try_attach(&session) {
            Ok(host) => Ok(host),
            Err(first_err) if reused => {
                reset_shared_winrt_compositor();
                let (fresh_session, _) = acquire_shared_winrt_composition()
                    .map_err(|_| first_err.clone())?;
                try_attach(&fresh_session)
            }
            Err(err) => Err(err),
        }
    }

    pub fn new_checked_with_options(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<Self, String> {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
            DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        };
        use windows::Win32::Graphics::Gdi::SetWindowRgn;

        let caps = crate::native::os_capabilities();
        if !caps.supports_winrt_host_backdrop {
            return Err("HostBackdropBrush unsupported on this Windows build".into());
        }
        unsafe {
            if caps.supports_dwm_system_backdrop {
                let none_sb = DWMSBT_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &none_sb as *const _ as *const _,
                    std::mem::size_of_val(&none_sb) as u32,
                );
            }
            if caps.supports_dwm_round_corners {
                let corner = DWMWCP_DONOTROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner as *const _ as *const _,
                    std::mem::size_of_val(&corner) as u32,
                );
            }
            let host_bd = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &host_bd as *const _ as *const _,
                std::mem::size_of_val(&host_bd) as u32,
            );
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
            let _ = SetWindowRgn(hwnd, None, true);
        }

        Self::build_on_shared_compositor(
            hwnd,
            w_px,
            h_px,
            radius_px,
            sigma,
            saturation,
            opacity,
            true,
        )
    }

    /// Creates a WinRT `HostBackdropBrush` host on a DWM-rounded popup HWND (`DWMWCP_ROUND` + `DWMSBT_NONE`),
    /// sharing the thread-wide WinRT `Compositor` while `DCompSurface::new_popup` owns the UI layer.
    #[allow(clippy::too_many_arguments)]
    pub fn new_for_popup(
        hwnd: HWND,
        dark: bool,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<Self, String> {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{
            DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        };
        use windows::Win32::Graphics::Gdi::SetWindowRgn;
        use windows::Win32::UI::Controls::MARGINS;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        };

        let caps = crate::native::os_capabilities();
        if !caps.supports_winrt_host_backdrop || !crate::native::is_dwm_composition_enabled() {
            return Err("HostBackdropBrush unsupported or DWM composition disabled".into());
        }
        unsafe {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let dark_val = BOOL::from(dark);
            if caps.supports_immersive_dark_v20 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark_val as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
            } else if caps.supports_immersive_dark_v19 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                    &dark_val as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
            }
            if caps.supports_dwm_system_backdrop {
                let none_sb = DWMSBT_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &none_sb as *const _ as *const _,
                    std::mem::size_of_val(&none_sb) as u32,
                );
            }
            if caps.supports_dwm_round_corners {
                let corner = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner as *const _ as *const _,
                    std::mem::size_of_val(&corner) as u32,
                );
            }
            let host_bd = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &host_bd as *const _ as *const _,
                std::mem::size_of_val(&host_bd) as u32,
            );
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
            let _ = SetWindowRgn(hwnd, None, true);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        let use_round_clip = caps.supports_dwm_round_corners && radius_px > 0.5;
        Self::build_on_shared_compositor(
            hwnd,
            w_px,
            h_px,
            radius_px,
            sigma,
            saturation,
            opacity,
            use_round_clip,
        )
    }

    fn apply_geometry_changes(&mut self, w_px: f32, h_px: f32, radius_px: f32) -> windows::core::Result<bool> {
        use windows::Foundation::Numerics::Vector2;
        let sz = Vector2 {
            X: w_px.max(1.0),
            Y: h_px.max(1.0),
        };
        let rr = radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5);
        let size_changed = (self.w_px - sz.X).abs() > 0.25 || (self.h_px - sz.Y).abs() > 0.25;
        let radius_changed = (self.radius_px - rr).abs() > 0.25;
        if !size_changed && !radius_changed {
            return Ok(false);
        }
        if size_changed {
            self.w_px = sz.X;
            self.h_px = sz.Y;
            if let Some(ref visual) = self.visual {
                visual.SetSize(sz)?;
            }
        }
        if let Some(ref round_geom) = self.round_geom {
            if size_changed {
                round_geom.SetSize(sz)?;
            }
            if radius_changed {
                round_geom.SetCornerRadius(Vector2 { X: rr, Y: rr })?;
                self.radius_px = rr;
            }
        }
        Ok(true)
    }

    pub fn update(&mut self, w_px: f32, h_px: f32, radius_px: f32) -> windows::core::Result<()> {
        if self.apply_geometry_changes(w_px, h_px, radius_px)? {
            self.commit_sync();
        }
        Ok(())
    }

    pub fn set_visual_transform_anchored(
        &self,
        scale: f32,
        pivot_x_frac: f32,
        pivot_y_frac: f32,
        dx_px: f32,
        dy_px: f32,
    ) {
        use windows::Foundation::Numerics::Vector3;
        let Some(ref visual) = self.visual else {
            return;
        };
        let px = self.w_px * pivot_x_frac.clamp(0.0, 1.0);
        let py = self.h_px * pivot_y_frac.clamp(0.0, 1.0);
        let tx = px * (1.0 - scale) + dx_px;
        let ty = py * (1.0 - scale) + dy_px;
        let _ = visual.SetScale(Vector3 {
            X: scale,
            Y: scale,
            Z: 1.0,
        });
        let _ = visual.SetOffset(Vector3 {
            X: tx,
            Y: ty,
            Z: 0.0,
        });
    }

    pub fn update_effect(
        &mut self,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<(), String> {
        if self.session.is_retired() {
            return Err("WinRT Compositor session retired".into());
        }
        let mut dirty = self
            .apply_geometry_changes(w_px, h_px, radius_px)
            .map_err(|e| format!("RoundedBackdropHost::update: {e}"))?;
        let eff_op = opacity.clamp(0.0, 1.0);
        if (self.opacity - eff_op).abs() >= 0.005 {
            if let Some(ref visual) = self.visual {
                visual
                    .SetOpacity(eff_op)
                    .map_err(|e| format!("RoundedBackdropHost::SetOpacity: {e}"))?;
            }
            self.opacity = eff_op;
            dirty = true;
        }
        let eff_sat = saturation.clamp(0.5, 1.5);
        if (self.sigma - sigma).abs() >= 0.25
            || ((self.sigma >= 0.05) != (sigma >= 0.05))
            || (self.saturation - eff_sat).abs() >= 0.02
        {
            let compositor = self
                .session
                .compositor()
                .ok_or_else(|| "WinRT Compositor closed".to_string())?;
            let host_brush = self
                .session
                .host_brush()
                .ok_or_else(|| "WinRT HostBackdropBrush closed".to_string())?;
            let built = build_backdrop_brush(compositor, host_brush, sigma, eff_sat)?;
            if let Some(ref visual) = self.visual {
                visual
                    .SetBrush(&built.brush)
                    .map_err(|e| format!("RoundedBackdropHost::SetBrush: {e}"))?;
            }
            let prev_brush = self.owned_brush.take();
            let prev_factory = self.owned_factory.take();
            if let Some(b) = prev_brush {
                let _ = b.Close();
            }
            if let Some(f) = prev_factory {
                let _ = f.Close();
            }
            self.owned_brush = built.owned_brush;
            self.owned_factory = built.owned_factory;
            self.sigma = sigma;
            self.saturation = built.active_sat;
            dirty = true;
        }
        if dirty {
            self.commit_sync();
        }
        Ok(())
    }

    pub fn commit_sync(&self) {
        let Some(compositor) = self.session.compositor() else {
            return;
        };
        if let Ok(dev2) = compositor.cast::<IDCompositionDevice2>() {
            unsafe {
                let _ = dev2.Commit();
            }
        } else if let Ok(dev) = compositor.cast::<IDCompositionDevice>() {
            unsafe {
                let _ = dev.Commit();
            }
        } else {
            let _ = compositor.RequestCommitAsync();
        }
    }

    pub fn sigma(&self) -> f32 {
        self.sigma
    }

    pub fn saturation(&self) -> f32 {
        self.saturation
    }

    #[cfg(test)]
    pub(super) fn compositor_ptr(&self) -> usize {
        self.session
            .compositor()
            .map_or(0, |c| windows::core::Interface::as_raw(c) as usize)
    }

    #[cfg(test)]
    pub(super) fn host_brush_ptr(&self) -> usize {
        self.session
            .host_brush()
            .map_or(0, |b| windows::core::Interface::as_raw(b) as usize)
    }
}

impl Drop for RoundedBackdropHost {
    fn drop(&mut self) {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        if let Some(target) = self._target.take() {
            let _ = target.SetRoot(None);
            let _ = target.Close();
            drop(target);
        }
        if let Some(visual) = self.visual.take() {
            let _ = visual.SetClip(None);
            let _ = visual.SetBrush(None);
            let _ = visual.Close();
            drop(visual);
        }
        if let Some(clip) = self.round_clip.take() {
            let _ = clip.Close();
            drop(clip);
        }
        if let Some(geom) = self.round_geom.take() {
            let _ = geom.Close();
            drop(geom);
        }
        if let Some(brush) = self.owned_brush.take() {
            let _ = brush.Close();
            drop(brush);
        }
        if let Some(factory) = self.owned_factory.take() {
            let _ = factory.Close();
            drop(factory);
        }
        let hwnd_alive = unsafe { IsWindow(self.hwnd).as_bool() };
        if hwnd_alive && crate::native::is_dwm_composition_enabled() {
            self.commit_sync();
        }
        unsafe {
            if hwnd_alive {
                let off = BOOL::from(false);
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &off as *const _ as *const _,
                    std::mem::size_of_val(&off) as u32,
                );
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PopupMaterialSig {
    dark: bool,
    material: BackdropMaterial,
    round: bool,
    blur_q: u16,
    opacity_q: u16,
    highlight_q: u16,
    liquid_specular: bool,
    w_px: i32,
    h_px: i32,
    scale_q: i32,
}

/// Manages WinRT HostBackdropBrush material synchronization for rounded flyouts and popups,
/// falling back cleanly to `apply_window_material` for Mica/MicaAlt/Solid or unsupported OS builds.
#[derive(Default)]
pub struct PopupBackdrop {
    host: Option<RoundedBackdropHost>,
    last_sig: Option<PopupMaterialSig>,
    needs_sync_flush: bool,
}

impl PopupBackdrop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidate(&mut self) {
        self.host = None;
        self.last_sig = None;
        self.needs_sync_flush = false;
    }

    pub fn sync(
        &mut self,
        hwnd: HWND,
        cfg: &Config,
        w_px: i32,
        h_px: i32,
        dpi_scale: f32,
        round: bool,
    ) {
        self.sync_with_dark(hwnd, cfg, cfg.is_dark(), w_px, h_px, dpi_scale, round);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_with_dark(
        &mut self,
        hwnd: HWND,
        cfg: &Config,
        dark: bool,
        w_px: i32,
        h_px: i32,
        dpi_scale: f32,
        round: bool,
    ) {
        self.sync_from_params(
            hwnd,
            dark,
            cfg.effective_flyout_material(),
            cfg.effective_flyout_glass_blur(),
            cfg.effective_flyout_glass_opacity(),
            cfg.dock_highlight_strength,
            cfg.liquid_specular,
            dpi_scale,
            w_px,
            h_px,
            round,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_from_params(
        &mut self,
        hwnd: HWND,
        dark: bool,
        material: BackdropMaterial,
        glass_blur: f32,
        glass_opacity: f32,
        highlight_strength: f32,
        liquid_specular: bool,
        dpi_scale: f32,
        w_px: i32,
        h_px: i32,
        round: bool,
    ) {
        let w_clamped = w_px.max(1);
        let h_clamped = h_px.max(1);
        let sig = PopupMaterialSig {
            dark,
            material,
            round,
            blur_q: (glass_blur.clamp(0.0, 1.0) * 1000.0).round() as u16,
            opacity_q: (glass_opacity.clamp(0.0, 1.0) * 1000.0).round() as u16,
            highlight_q: (highlight_strength.clamp(0.0, 1.0) * 1000.0).round() as u16,
            liquid_specular,
            w_px: w_clamped,
            h_px: h_clamped,
            scale_q: (dpi_scale.max(0.5) * 100.0).round() as i32,
        };
        if self.last_sig == Some(sig) {
            return;
        }
        let prev_dark = self.last_sig.map(|s| s.dark);
        let prev_fallback_sig = self.last_sig.map(|s| (s.dark, s.material, s.round));

        let caps = crate::native::os_capabilities();
        let want_winrt = matches!(material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic)
            && round
            && caps.supports_winrt_host_backdrop
            && crate::native::is_dwm_composition_enabled();

        if want_winrt {
            let sigma = compute_popup_glass_blur_sigma(material, glass_blur, dpi_scale);
            let sat = compute_popup_glass_vibrancy_saturation(
                material,
                highlight_strength,
                liquid_specular,
                dark,
            );
            let op = compute_popup_glass_backdrop_opacity(material, glass_blur);
            let radius_px = if round { 8.0 * dpi_scale.max(1.0) } else { 0.0 };

            let mut winrt_ok = false;
            if let Some(ref mut h) = self.host {
                if prev_dark != Some(dark) {
                    apply_popup_immersive_dark_mode(hwnd, dark, caps);
                }
                if h.update_effect(w_clamped as f32, h_clamped as f32, radius_px, sigma, sat, op)
                    .is_ok()
                {
                    winrt_ok = true;
                    self.needs_sync_flush = true;
                } else {
                    self.host = None;
                }
            }
            if !winrt_ok {
                match RoundedBackdropHost::new_for_popup(
                    hwnd,
                    dark,
                    w_clamped as f32,
                    h_clamped as f32,
                    radius_px,
                    sigma,
                    sat,
                    op,
                ) {
                    Ok(h) => {
                        self.host = Some(h);
                        winrt_ok = true;
                        self.needs_sync_flush = true;
                    }
                    Err(_) => {
                        self.host = None;
                    }
                }
            }
            if !winrt_ok {
                crate::native::apply_window_material(hwnd, dark, material, round);
            }
        } else {
            let was_winrt = self.host.take().is_some();
            if was_winrt || prev_fallback_sig != Some((dark, material, round)) {
                crate::native::apply_window_material(hwnd, dark, material, round);
            }
        }

        self.last_sig = Some(sig);
    }

    pub fn set_visual_transform_anchored(
        &self,
        scale: f32,
        pivot_x_frac: f32,
        pivot_y_frac: f32,
        dx_px: f32,
        dy_px: f32,
    ) {
        if let Some(ref h) = self.host {
            h.set_visual_transform_anchored(scale, pivot_x_frac, pivot_y_frac, dx_px, dy_px);
        }
    }

    pub fn is_winrt_active(&self) -> bool {
        self.host.is_some()
    }

    pub fn commit_sync(&self) {
        if let Some(ref h) = self.host {
            h.commit_sync();
        }
    }

    pub fn take_needs_sync_flush(&mut self) -> bool {
        std::mem::take(&mut self.needs_sync_flush)
    }
}

struct MultiCardSlot {
    visual: windows::UI::Composition::SpriteVisual,
    clip: windows::UI::Composition::CompositionGeometricClip,
    geom: windows::UI::Composition::CompositionRoundedRectangleGeometry,
    last_rect: (i32, i32, i32, i32, i32, i32),
}

/// Multi-card WinRT `HostBackdropBrush` host for fixed-canvas popup surfaces.
/// Each visible card gets its own rounded-clip `SpriteVisual` so DWM live blur tracks
/// spring-animated card bounds and stacking without resizing the swap chain or HWND.
pub struct MultiCardWinrtBackdrop {
    hwnd: HWND,
    target: Option<windows::UI::Composition::Desktop::DesktopWindowTarget>,
    root: Option<windows::UI::Composition::ContainerVisual>,
    slots: Vec<MultiCardSlot>,
    owned_brush: Option<windows::UI::Composition::CompositionBrush>,
    owned_factory: Option<windows::UI::Composition::CompositionEffectFactory>,
    // Declared LAST so every child WinRT object drops before the shared Compositor session.
    session: std::rc::Rc<WinrtCompositorSession>,
    sigma: f32,
    saturation: f32,
    last_dark: bool,
    enabled: bool,
}

impl MultiCardWinrtBackdrop {
    pub fn new(
        hwnd: HWND,
        dark: bool,
        sigma: f32,
        saturation: f32,
    ) -> Result<Self, String> {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{
            DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_DONOTROUND,
        };
        use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
        use windows::Win32::UI::Controls::MARGINS;

        let caps = crate::native::os_capabilities();
        if !caps.supports_winrt_host_backdrop || !crate::native::is_dwm_composition_enabled() {
            return Err("HostBackdropBrush unsupported or DWM composition disabled".into());
        }
        unsafe {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            apply_popup_immersive_dark_mode(hwnd, dark, &caps);
            if caps.supports_dwm_system_backdrop {
                let none_sb = DWMSBT_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &none_sb as *const _ as *const _,
                    std::mem::size_of_val(&none_sb) as u32,
                );
            }
            if caps.supports_dwm_round_corners {
                let corner = DWMWCP_DONOTROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner as *const _ as *const _,
                    std::mem::size_of_val(&corner) as u32,
                );
            }
            let host_bd = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &host_bd as *const _ as *const _,
                std::mem::size_of_val(&host_bd) as u32,
            );
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
        }

        let try_attach = |session: &std::rc::Rc<WinrtCompositorSession>| -> Result<Self, String> {
            let compositor = session
                .compositor()
                .ok_or_else(|| "WinRT Compositor session already closed".to_string())?;
            let host_brush = session
                .host_brush()
                .ok_or_else(|| "WinRT HostBackdropBrush already closed".to_string())?;
            let interop: ICompositorDesktopInterop = compositor
                .cast()
                .map_err(|e| format!("cast ICompositorDesktopInterop: {e}"))?;
            let target = unsafe {
                interop
                    .CreateDesktopWindowTarget(hwnd, false)
                    .map_err(|e| format!("CreateDesktopWindowTarget: {e}"))?
            };
            let built = build_backdrop_brush(compositor, host_brush, sigma, saturation)?;
            let root = compositor
                .CreateContainerVisual()
                .map_err(|e| format!("CreateContainerVisual: {e}"))?;
            let root_vis: windows::UI::Composition::Visual = root
                .cast()
                .map_err(|e| format!("cast Visual: {e}"))?;
            target
                .SetRoot(&root_vis)
                .map_err(|e| format!("target.SetRoot: {e}"))?;
            let host = Self {
                hwnd,
                target: Some(target),
                root: Some(root),
                slots: Vec::with_capacity(5),
                owned_brush: built.owned_brush,
                owned_factory: built.owned_factory,
                session: std::rc::Rc::clone(session),
                sigma,
                saturation: built.active_sat,
                last_dark: dark,
                enabled: true,
            };
            host.commit_sync();
            Ok(host)
        };

        let (session, reused) = acquire_shared_winrt_composition()?;
        match try_attach(&session) {
            Ok(host) => Ok(host),
            Err(first_err) if reused => {
                reset_shared_winrt_compositor();
                let (fresh_session, _) = acquire_shared_winrt_composition()
                    .map_err(|_| first_err.clone())?;
                try_attach(&fresh_session)
            }
            Err(err) => Err(err),
        }
    }

    pub fn is_retired(&self) -> bool {
        self.session.is_retired()
    }

    pub fn sync_cards(
        &mut self,
        enabled: bool,
        dark: bool,
        cards: &[(f32, f32, f32, f32, f32, f32)],
        sigma: f32,
        saturation: f32,
    ) -> Result<(), String> {
        use windows::Foundation::Numerics::{Vector2, Vector3};
        use windows::UI::Composition::CompositionClip;

        if self.session.is_retired() {
            return Err("WinRT Compositor session retired".into());
        }
        let compositor = self
            .session
            .compositor()
            .ok_or_else(|| "WinRT Compositor closed".to_string())?;
        let host_brush = self
            .session
            .host_brush()
            .ok_or_else(|| "WinRT HostBackdropBrush closed".to_string())?;

        let mut dirty = false;
        if self.last_dark != dark {
            let caps = crate::native::os_capabilities();
            apply_popup_immersive_dark_mode(self.hwnd, dark, &caps);
            self.last_dark = dark;
        }
        let eff_sat = saturation.clamp(0.5, 1.5);
        if (self.sigma - sigma).abs() >= 0.25
            || ((self.sigma >= 0.05) != (sigma >= 0.05))
            || (self.saturation - eff_sat).abs() >= 0.02
        {
            let built = build_backdrop_brush(compositor, host_brush, sigma, eff_sat)?;
            for slot in &self.slots {
                let _ = slot.visual.SetBrush(&built.brush);
            }
            if let Some(b) = self.owned_brush.take() {
                let _ = b.Close();
            }
            if let Some(f) = self.owned_factory.take() {
                let _ = f.Close();
            }
            self.owned_brush = built.owned_brush;
            self.owned_factory = built.owned_factory;
            self.sigma = sigma;
            self.saturation = built.active_sat;
            dirty = true;
        }

        let active_cards = if enabled { cards.len().min(5) } else { 0 };
        if enabled != self.enabled {
            self.enabled = enabled;
            dirty = true;
        }

        if let Some(root) = &self.root {
            let children = root
                .Children()
                .map_err(|e| format!("ContainerVisual::Children: {e}"))?;
            let brush_ref = self.owned_brush.as_ref().unwrap_or(host_brush);
            while self.slots.len() < active_cards {
                let visual = compositor
                    .CreateSpriteVisual()
                    .map_err(|e| format!("CreateSpriteVisual: {e}"))?;
                let geom = compositor
                    .CreateRoundedRectangleGeometry()
                    .map_err(|e| format!("CreateRoundedRectangleGeometry: {e}"))?;
                let clip = compositor
                    .CreateGeometricClipWithGeometry(&geom)
                    .map_err(|e| format!("CreateGeometricClipWithGeometry: {e}"))?;
                let clip_iface: CompositionClip = clip
                    .cast()
                    .map_err(|e| format!("cast CompositionClip: {e}"))?;
                visual.SetClip(&clip_iface).map_err(|e| format!("SetClip: {e}"))?;
                visual.SetBrush(brush_ref).map_err(|e| format!("SetBrush: {e}"))?;
                let vis_iface: windows::UI::Composition::Visual = visual
                    .cast()
                    .map_err(|e| format!("cast Visual: {e}"))?;
                children
                    .InsertAtTop(&vis_iface)
                    .map_err(|e| format!("InsertAtTop: {e}"))?;
                self.slots.push(MultiCardSlot {
                    visual,
                    clip,
                    geom,
                    last_rect: (i32::MIN, i32::MIN, -1, -1, -1, -1),
                });
                dirty = true;
            }

            for (idx, slot) in self.slots.iter_mut().enumerate() {
                if idx >= active_cards {
                    if slot.last_rect.5 != 0 {
                        let _ = slot.visual.SetOpacity(0.0);
                        slot.last_rect = (0, 0, 0, 0, 0, 0);
                        dirty = true;
                    }
                    continue;
                }
                let (x, y, w, h, r, op) = cards[idx];
                let cw = w.max(1.0);
                let ch = h.max(1.0);
                let cr = r.max(0.0).min(cw * 0.5).min(ch * 0.5);
                let cop = op.clamp(0.0, 1.0);
                let key = (
                    (x * 2.0).round() as i32,
                    (y * 2.0).round() as i32,
                    (cw * 2.0).round() as i32,
                    (ch * 2.0).round() as i32,
                    (cr * 2.0).round() as i32,
                    (cop * 1000.0).round() as i32,
                );
                if slot.last_rect != key {
                    let _ = slot.visual.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 });
                    let _ = slot.visual.SetSize(Vector2 { X: cw, Y: ch });
                    let _ = slot.visual.SetOpacity(cop);
                    let _ = slot.geom.SetSize(Vector2 { X: cw, Y: ch });
                    let _ = slot.geom.SetCornerRadius(Vector2 { X: cr, Y: cr });
                    slot.last_rect = key;
                    dirty = true;
                }
            }
        }

        if dirty {
            self.commit_sync();
        }
        Ok(())
    }

    pub fn commit_sync(&self) {
        let Some(compositor) = self.session.compositor() else {
            return;
        };
        if let Ok(dev2) = compositor.cast::<IDCompositionDevice2>() {
            unsafe {
                let _ = dev2.Commit();
            }
        } else {
            let _ = compositor.RequestCommitAsync();
        }
    }
}

impl Drop for MultiCardWinrtBackdrop {
    fn drop(&mut self) {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;

        if let Some(root) = &self.root {
            if let Ok(children) = root.Children() {
                let _ = children.RemoveAll();
            }
        }
        for slot in self.slots.drain(..) {
            let _ = slot.visual.SetClip(None);
            let _ = slot.visual.SetBrush(None);
            let _ = slot.visual.Close();
            let _ = slot.clip.Close();
            let _ = slot.geom.Close();
        }
        if let Some(target) = self.target.take() {
            let _ = target.SetRoot(None);
            let _ = target.Close();
        }
        if let Some(root) = self.root.take() {
            let _ = root.Close();
        }
        if let Some(b) = self.owned_brush.take() {
            let _ = b.Close();
        }
        if let Some(f) = self.owned_factory.take() {
            let _ = f.Close();
        }
        let hwnd_alive = unsafe { IsWindow(self.hwnd).as_bool() };
        if hwnd_alive && crate::native::is_dwm_composition_enabled() {
            self.commit_sync();
        }
        unsafe {
            if hwnd_alive {
                let off = BOOL::from(false);
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &off as *const _ as *const _,
                    std::mem::size_of_val(&off) as u32,
                );
            }
        }
    }
}

fn apply_popup_immersive_dark_mode(
    hwnd: HWND,
    dark: bool,
    caps: &crate::native::compat::OsCapabilities,
) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let dark_val = BOOL::from(dark);
    unsafe {
        if caps.supports_immersive_dark_v20 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        } else if caps.supports_immersive_dark_v19 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }
}
