use super::*;

pub struct RenderEngine {
    pub d3d_device: ID3D11Device,
    pub dxgi_device: IDXGIDevice,
    pub dxgi_factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dcomp_device: IDCompositionDevice,
    pub dwrite_factory: IDWriteFactory,
    pub fonts: FontBank,
    pub is_warp: bool,
}

impl RenderEngine {
    pub fn new() -> windows::core::Result<Self> {
        Self::new_inner(true)
    }

    pub fn new_hardware_only() -> windows::core::Result<Self> {
        Self::new_inner(false)
    }

    fn new_inner(allow_warp: bool) -> windows::core::Result<Self> {
        unsafe {
            let mut d3d_dev: Option<ID3D11Device> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            let res = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_dev),
                None,
                None,
            );
            let mut is_warp = false;
            if let Err(hw_err) = res {
                if !allow_warp {
                    return Err(hw_err);
                }
                is_warp = true;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_dev),
                    None,
                    None,
                )?;
            }
            let d3d_device = d3d_dev.ok_or_else(|| {
                windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
            })?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = FontBank::new(&dwrite_factory)?;

            Ok(Self {
                d3d_device,
                dxgi_device,
                dxgi_factory,
                d2d_factory,
                d2d_device,
                dcomp_device,
                dwrite_factory,
                fonts,
                is_warp,
            })
        }
    }

    pub fn is_device_lost(&self) -> bool {
        unsafe {
            self.dxgi_device
                .cast::<ID3D11Device>()
                .map(|d| d.GetDeviceRemovedReason().is_err())
                .unwrap_or(true)
        }
    }

    pub fn measure_text_width(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, fmt, max_w, max_h) {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace;
                }
            }
        }
        0.0
    }

    pub fn measure_text_height(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, fmt, max_w, max_h) {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.height;
                }
            }
        }
        0.0
    }

    pub fn measure_text_layout_bounds(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> Option<(f32, f32, IDWriteTextLayout)> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, max_w.max(16.0), max_h.max(16.0))
                .ok()?;
            let mut metrics = Default::default();
            layout.GetMetrics(&mut metrics).ok()?;
            Some((
                metrics.widthIncludingTrailingWhitespace.min(max_w.max(16.0)),
                metrics.height.min(max_h.max(16.0)),
                layout,
            ))
        }
    }
}

#[inline]
pub fn draw_text_layout(
    dc: &ID2D1DeviceContext,
    layout: &IDWriteTextLayout,
    x: f32,
    y: f32,
    color: Rgba,
) {
    if let Some(b) = brush(dc, color) {
        unsafe {
            dc.DrawTextLayout(
                D2D_POINT_2F { x, y },
                layout,
                &b,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }
}

#[inline]
pub(super) fn with_utf16_stack<R>(text: &str, f: impl FnOnce(&[u16]) -> R) -> R {
    let mut stack = [0u16; 128];
    let mut len = 0usize;
    for unit in text.encode_utf16() {
        if len < stack.len() {
            stack[len] = unit;
            len += 1;
        } else {
            let wide: Vec<u16> = text.encode_utf16().collect();
            return f(&wide);
        }
    }
    f(&stack[..len])
}

fn create_acrylic_noise_brush(dc: &ID2D1DeviceContext) -> Option<ID2D1BitmapBrush1> {
    const N: u32 = 64;
    let mut px = [0u8; (N * N * 4) as usize];
    let mut seed: u32 = 0x6C8E_9CF5;
    for chunk in px.chunks_exact_mut(4) {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let lum = (seed & 0xFF) as u8;
        let alpha = ((seed >> 8) % 15) as u8;
        let v = ((lum as u16 * alpha as u16) / 255) as u8;
        chunk[0] = v;
        chunk[1] = v;
        chunk[2] = v;
        chunk[3] = alpha;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        let bmp = ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: N, height: N },
            Some(px.as_ptr() as *const _),
            N * 4,
            &props,
        )
        .ok()?;
        let bprops = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
        };
        dc.CreateBitmapBrush(&bmp, Some(&bprops), None).ok()
    }
}

pub struct DCompSurface {
    pub hwnd: HWND,
    pub width: i32,
    pub height: i32,
    pub swap_chain: IDXGISwapChain1,
    pub dc: ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    pub acrylic_noise_brush: Option<ID2D1BitmapBrush1>,
    pub dcomp_target: Option<IDCompositionTarget>,
    pub visual: IDCompositionVisual,
    pub target_bmp: Option<ID2D1Bitmap1>,
    pub needs_recover_redraw: bool,
    pub device_generation: u64,
    pub is_warp: bool,
    pub in_draw: std::cell::Cell<bool>,
    topmost_over_children: bool,
    buffer_count: u32,
    d2d_factory: ID2D1Factory1,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
}

unsafe fn create_composition_swap_chain(
    factory: &IDXGIFactory2,
    device: &IDXGIDevice,
    width: u32,
    height: u32,
    buffer_count: u32,
) -> windows::core::Result<IDXGISwapChain1> {
    let mut desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width.max(1),
        Height: height.max(1),
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: buffer_count.clamp(2, 3),
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        Flags: 0,
    };
    if let Ok(sc) = factory.CreateSwapChainForComposition(device, &desc, None) {
        return Ok(sc);
    }
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    factory.CreateSwapChainForComposition(device, &desc, None)
}

impl DCompSurface {
    pub fn new(engine: &RenderEngine, hwnd: HWND, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, 3)
    }

    pub fn new_popup(engine: &RenderEngine, hwnd: HWND, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, 2)
    }

    pub fn new_popup_buffered(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        buffer_count: u32,
    ) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, buffer_count)
    }

    pub fn new_with_z(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        topmost_over_children: bool,
    ) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, topmost_over_children, 2)
    }

    fn new_with_opts(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        topmost_over_children: bool,
        buffer_count: u32,
    ) -> windows::core::Result<Self> {
        let w = width.max(1) as u32;
        let h = height.max(1) as u32;
        let buffer_count = buffer_count.clamp(2, 3);
        unsafe {
            if let Ok(dev1) = engine.dxgi_device.cast::<IDXGIDevice1>() {
                let _ = dev1.SetMaximumFrameLatency(1);
            }
            let swap_chain = create_composition_swap_chain(
                &engine.dxgi_factory,
                &engine.dxgi_device,
                w,
                h,
                buffer_count,
            )?;
            let dc = engine.d2d_device.CreateDeviceContext(Default::default())?;
            let brush = dc.CreateSolidColorBrush(&Rgba::new(255, 255, 255, 1.0).to_d2d(), None)?;
            let acrylic_noise_brush = create_acrylic_noise_brush(&dc);
            let visual = engine.dcomp_device.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            let dcomp_target = engine.dcomp_device.CreateTargetForHwnd(hwnd, topmost_over_children)?;
            dcomp_target.SetRoot(&visual)?;
            engine.dcomp_device.Commit()?;

            let mut surf = Self {
                hwnd,
                width: w as i32,
                height: h as i32,
                swap_chain,
                dc,
                brush,
                acrylic_noise_brush,
                dcomp_target: Some(dcomp_target),
                visual,
                target_bmp: None,
                needs_recover_redraw: false,
                device_generation: 0,
                is_warp: engine.is_warp,
                in_draw: std::cell::Cell::new(false),
                topmost_over_children,
                buffer_count,
                d2d_factory: engine.d2d_factory.clone(),
                dxgi_device: engine.dxgi_device.clone(),
                dxgi_factory: engine.dxgi_factory.clone(),
                dcomp_device: engine.dcomp_device.clone(),
            };
            surf.bind_backbuffer()?;
            Ok(surf)
        }
    }

    pub fn recover(&mut self) -> windows::core::Result<()> {
        self.recover_for_hr(None)
    }

    pub fn recover_for_hr(&mut self, cause: Option<windows::core::HRESULT>) -> windows::core::Result<()> {
        let cause_raw = cause.map(|h| h.0).unwrap_or(0);
        let _diag = crate::native::crash_diag::enter_diag_op(
            crate::native::crash_diag::DiagOp::DCompRecover,
            cause_raw as u32 as u64,
        );
        let res = self.recover_for_hr_inner(cause);
        crate::native::crash_diag::record_dcomp_recover_event(cause_raw, res.is_ok(), self.is_warp);
        res
    }

    fn recover_for_hr_inner(&mut self, cause: Option<windows::core::HRESULT>) -> windows::core::Result<()> {
        clear_active_dc_brush(&self.dc);
        clear_dc_render_caches(&self.dc);
        unsafe {
            if self.in_draw.replace(false) {
                let _ = self.dc.EndDraw(None, None);
            }
            self.dc.SetTarget(None);
            self.target_bmp = None;

            let device_lost = cause.map(is_device_lost_hr).unwrap_or(false)
                || self
                    .dxgi_device
                    .cast::<ID3D11Device>()
                    .map(|d| d.GetDeviceRemovedReason().is_err())
                    .unwrap_or(true);

            let swap_res = if device_lost {
                Err(windows::core::Error::from_hresult(
                    cause.unwrap_or(windows::core::HRESULT(-2005270523)),
                ))
            } else {
                create_composition_swap_chain(
                    &self.dxgi_factory,
                    &self.dxgi_device,
                    self.width.max(1) as u32,
                    self.height.max(1) as u32,
                    self.buffer_count,
                )
            };

            match swap_res {
                Ok(swap_chain) => {
                    self.swap_chain = swap_chain;
                    self.visual.SetContent(&self.swap_chain)?;
                    if self.dcomp_target.is_none() {
                        self.dcomp_target = Some(
                            self.dcomp_device
                                .CreateTargetForHwnd(self.hwnd, self.topmost_over_children)?,
                        );
                    }
                    if let Some(ref tgt) = self.dcomp_target {
                        tgt.SetRoot(&self.visual)?;
                    }
                    self.bind_backbuffer()?;
                    self.dcomp_device.Commit()?;
                }
                Err(_) => {
                    // Underlying DXGI/D3D device was removed/reset (driver reset or TDR): rebuild per-surface devices
                    let mut d3d_dev: Option<ID3D11Device> = None;
                    let levels = [D3D_FEATURE_LEVEL_11_0];
                    let mut next_is_warp = false;
                    if D3D11CreateDevice(
                        None,
                        D3D_DRIVER_TYPE_HARDWARE,
                        None,
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut d3d_dev),
                        None,
                        None,
                    )
                    .is_err()
                    {
                        next_is_warp = true;
                        D3D11CreateDevice(
                            None,
                            D3D_DRIVER_TYPE_WARP,
                            None,
                            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            Some(&levels),
                            D3D11_SDK_VERSION,
                            Some(&mut d3d_dev),
                            None,
                            None,
                        )?;
                    }
                    let d3d_device = d3d_dev.ok_or_else(|| {
                windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
            })?;
                    let dxgi_device: IDXGIDevice = d3d_device.cast()?;
                    let adapter = dxgi_device.GetAdapter()?;
                    let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;
                    let d2d_device = self.d2d_factory.CreateDevice(&dxgi_device)?;
                    let dc = d2d_device.CreateDeviceContext(Default::default())?;
                    let brush = dc.CreateSolidColorBrush(&Rgba::new(255, 255, 255, 1.0).to_d2d(), None)?;
                    let acrylic_noise_brush = create_acrylic_noise_brush(&dc);
                    let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
                    let swap_chain = create_composition_swap_chain(
                        &dxgi_factory,
                        &dxgi_device,
                        self.width.max(1) as u32,
                        self.height.max(1) as u32,
                        self.buffer_count,
                    )?;
                    let visual = dcomp_device.CreateVisual()?;
                    visual.SetContent(&swap_chain)?;
                    // Release old same-HWND same-layer DirectComposition target before binding the new device target
                    let old_device_lost = self.is_device_lost();
                    if let Some(old_tgt) = self.dcomp_target.take() {
                        let _ = old_tgt.SetRoot(None);
                        drop(old_tgt);
                    }
                    let _ = self.visual.SetContent(None);
                    if !old_device_lost {
                        let _ = self.dcomp_device.Commit();
                    }
                    let dcomp_target = dcomp_device.CreateTargetForHwnd(self.hwnd, self.topmost_over_children)?;
                    dcomp_target.SetRoot(&visual)?;
                    dcomp_device.Commit()?;

                    self.dxgi_device = dxgi_device;
                    self.dxgi_factory = dxgi_factory;
                    self.dc = dc;
                    self.brush = brush;
                    self.acrylic_noise_brush = acrylic_noise_brush;
                    self.dcomp_device = dcomp_device;
                    self.visual = visual;
                    self.dcomp_target = Some(dcomp_target);
                    self.swap_chain = swap_chain;
                    self.device_generation = self.device_generation.wrapping_add(1);
                    self.is_warp = next_is_warp;
                    self.bind_backbuffer()?;
                }
            }
            self.needs_recover_redraw = true;
            Ok(())
        }
    }

    #[inline]
    pub fn ctx(&self) -> DrawCtx<'_> {
        DrawCtx {
            dc: &self.dc,
            brush: &self.brush,
        }
    }

    #[inline]
    pub fn fast_fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    #[inline]
    pub fn fast_stroke_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, stroke: f32, color: Rgba) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawRoundedRectangle(&rr, &self.brush, stroke, None);
        }
    }

    #[inline]
    pub fn fast_fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        let rc = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRectangle(&rc, &self.brush);
        }
    }

    #[inline]
    pub fn fast_draw_glass(&self, x: f32, y: f32, w: f32, h: f32, r: f32, tint: Rgba, pal: &ThemePalette, material: BackdropMaterial) {
        draw_bar_material_surface(
            &self.dc,
            x,
            y,
            w,
            h,
            r,
            tint,
            pal,
            material,
            None,
            None,
            self.acrylic_noise_brush.as_ref(),
        );
    }

    #[inline]
    pub fn draw_bar_material(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    ) {
        self.draw_bar_material_ex(x, y, w, h, r, tint, pal, material, mica_wp, mica_crop_in_mon, None);
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw_bar_material_ex(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        docked_edge: Option<crate::config::BarEdge>,
    ) {
        draw_bar_material_surface_ex(
            &self.dc,
            x,
            y,
            w,
            h,
            r,
            tint,
            pal,
            material,
            mica_wp,
            mica_crop_in_mon,
            self.acrylic_noise_brush.as_ref(),
            docked_edge,
        );
    }

    #[inline]
    pub fn fast_draw_text(&self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        if text.is_empty() {
            return;
        }
        let rc = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        with_utf16_stack(text, |wide| unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawText(
                wide,
                fmt,
                &rc,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        });
    }

    pub fn fast_draw_chevron(&self, cx: f32, cy: f32, size: f32, stroke_w: f32, angle_deg: f32, color: Rgba) {
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            draw_chevron_with_brush(&self.dc, &self.brush, cx, cy, size, stroke_w, angle_deg);
        }
    }

    pub fn fast_draw_tooltip(
        &self,
        engine: &RenderEngine,
        text: &str,
        anchor_cx: f32,
        anchor_y: f32,
        point_down: bool,
        min_x: f32,
        max_x: f32,
        pal: &ThemePalette,
    ) -> D2D_RECT_F {
        draw_tooltip_bubble(engine, &self.dc, text, anchor_cx, anchor_y, point_down, min_x, max_x, pal)
    }

    fn bind_backbuffer(&mut self) -> windows::core::Result<()> {
        unsafe {
            self.dc.SetTarget(None);
            self.target_bmp = None;
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.dc.SetTarget(&bmp);
            self.target_bmp = Some(bmp);
            Ok(())
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) -> windows::core::Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height {
            return Ok(());
        }
        clear_active_dc_brush(&self.dc);
        unsafe {
            if self.in_draw.replace(false) {
                let _ = self.dc.EndDraw(None, None);
            }
            self.dc.SetTarget(None);
            self.target_bmp = None;
            if self.swap_chain
                .ResizeBuffers(self.buffer_count, w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))
                .is_err()
            {
                self.width = w;
                self.height = h;
                return self.recover();
            }
            self.width = w;
            self.height = h;
            self.needs_recover_redraw = true;
            self.bind_backbuffer()
        }
    }

    /// Ensures the swapchain backs at least `min_width x min_height` without shrinking,
    /// avoiding DXGI `ResizeBuffers` reallocations during width/height animations.
    pub fn ensure_capacity(&mut self, min_width: i32, min_height: i32) -> windows::core::Result<()> {
        let w = min_width.max(1);
        let h = min_height.max(1);
        if self.width >= w && self.height >= h {
            return Ok(());
        }
        self.resize(self.width.max(w), self.height.max(h))
    }

    /// Shrinks dormant hidden popup swap-chains down to 1×1 to release GPU/shared memory while hidden.
    pub fn shrink_for_hide(&mut self) {
        if self.width > 1 || self.height > 1 {
            let _ = self.resize(1, 1);
        }
    }

    pub fn begin_draw(&self, dpi_scale: f32) {
        set_active_dc_brush(&self.dc, &self.brush);
        unsafe {
            if self.in_draw.replace(true) {
                let _ = self.dc.EndDraw(None, None);
            }
            let dpi = 96.0 * dpi_scale.max(1.0);
            self.dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);
            self.dc.SetDpi(dpi, dpi);
            self.dc.SetTransform(&Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: 0.0,
                M32: 0.0,
            });
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn set_visual_transform(&self, scale: f32, dx_px: f32, dy_px: f32, opacity: f32) {
        self.set_visual_transform_anchored(scale, 0.5, 0.5, dx_px, dy_px);
        let _ = opacity;
    }

    pub fn set_visual_transform_anchored(
        &self,
        scale: f32,
        pivot_x_frac: f32,
        pivot_y_frac: f32,
        dx_px: f32,
        dy_px: f32,
    ) {
        unsafe {
            let px = self.width as f32 * pivot_x_frac.clamp(0.0, 1.0);
            let py = self.height as f32 * pivot_y_frac.clamp(0.0, 1.0);
            let tx = px * (1.0 - scale) + dx_px;
            let ty = py * (1.0 - scale) + dy_px;
            let mat = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: tx,
                M32: ty,
            };
            let _ = self.visual.SetTransform2(&mat);
        }
    }

    pub fn commit_transform(&self) -> windows::core::Result<()> {
        unsafe {
            self.dcomp_device.Commit()?;
            Ok(())
        }
    }

    pub fn end_and_present(&mut self) -> windows::core::Result<()> {
        clear_active_dc_brush(&self.dc);
        unsafe {
            self.in_draw.set(false);
            if let Err(e) = self.dc.EndDraw(None, None) {
                self.recover_for_hr(Some(e.code()))?;
                return Ok(());
            }
            let hr = self.swap_chain.Present(0, DXGI_PRESENT(0));
            if hr.is_err() {
                self.recover_for_hr(Some(hr))?;
                return Ok(());
            }
            if let Err(e) = self.dcomp_device.Commit() {
                self.recover_for_hr(Some(e.code()))?;
                return Ok(());
            }
            self.needs_recover_redraw = false;
            Ok(())
        }
    }

    /// Presents the rendered frame and returns `true` only if presentation succeeded cleanly
    /// without needing a device-lost recovery redraw.
    pub fn present_clean(&mut self) -> bool {
        let res = self.end_and_present();
        let ok = res.is_ok() && !self.needs_recover_redraw;
        ok
    }

    pub fn is_device_lost(&self) -> bool {
        unsafe {
            self.dxgi_device
                .cast::<ID3D11Device>()
                .map(|d| d.GetDeviceRemovedReason().is_err())
                .unwrap_or(true)
        }
    }

    pub fn trim_gpu_memory(&self) {
        unsafe {
            if let Ok(dev3) = self.dxgi_device.cast::<IDXGIDevice3>() {
                dev3.Trim();
            }
        }
    }

    /// Idempotently detaches DirectComposition targets and D2D surface references BEFORE
    /// `DestroyWindow(self.hwnd)` runs, avoiding dead-device commits on lost adapters.
    pub fn detach_for_destroy(&mut self) {
        clear_active_dc_brush(&self.dc);
        clear_dc_render_caches(&self.dc);
        let lost = self.is_device_lost();
        unsafe {
            if self.in_draw.replace(false) {
                let _ = self.dc.EndDraw(None, None);
            }
            self.dc.SetTarget(None);
            self.target_bmp = None;
            let had_target = if let Some(old_tgt) = self.dcomp_target.take() {
                let _ = old_tgt.SetRoot(None);
                drop(old_tgt);
                true
            } else {
                false
            };
            let _ = self.visual.SetContent(None);
            if had_target && !lost {
                let _ = self.dcomp_device.Commit();
            }
        }
    }
}

impl Drop for DCompSurface {
    fn drop(&mut self) {
        self.detach_for_destroy();
    }
}

#[inline]
fn is_device_lost_hr(hr: windows::core::HRESULT) -> bool {
    matches!(
        hr.0 as u32,
        0x887A_0005 // DXGI_ERROR_DEVICE_REMOVED
            | 0x887A_0006 // DXGI_ERROR_DEVICE_HUNG
            | 0x887A_0007 // DXGI_ERROR_DEVICE_RESET
            | 0x887A_0020 // DXGI_ERROR_DRIVER_INTERNAL_ERROR
            | 0x8899_000C // D2DERR_RECREATE_TARGET
    )
}

#[derive(Clone, Copy)]
pub struct DrawCtx<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub brush: &'a ID2D1SolidColorBrush,
}

impl<'a> DrawCtx<'a> {
    #[inline]
    pub fn set_color(&self, color: Rgba) {
        unsafe {
            self.brush.SetColor(&color.to_d2d());
        }
    }

    #[inline]
    pub fn fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        if w <= 0.1 || h <= 0.1 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRoundedRectangle(&rr, self.brush);
        }
    }

    #[inline]
    pub fn stroke_round_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke: f32,
        color: Rgba,
    ) {
        if w <= 0.1 || h <= 0.1 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawRoundedRectangle(&rr, self.brush, stroke, None);
        }
    }

    #[inline]
    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        if w <= 0.1 || h <= 0.1 {
            return;
        }
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRectangle(&rc, self.brush);
        }
    }

    #[inline]
    pub fn draw_glass_surface(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
    ) {
        self.fill_round_rect(x, y, w, h, r, tint);
        let rim = if material == BackdropMaterial::LiquidGlass && pal.liquid_specular {
            pal.specular
        } else {
            pal.border
        };
        self.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (r - 0.5).max(0.0), 1.0, rim);
    }

    #[inline]
    pub fn draw_flyout_surface(
        &self,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
    ) {
        draw_flyout_surface(self.dc, w, h, tint, pal, material);
    }

    #[inline]
    pub fn draw_flyout_surface_with_noise(
        &self,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        noise_brush: Option<&ID2D1BitmapBrush1>,
    ) {
        draw_flyout_surface_ex(self.dc, w, h, tint, pal, material, noise_brush);
    }

    #[inline]
    pub fn draw_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgba,
    ) {
        if text.is_empty() || w <= 0.5 || h <= 0.5 {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawText(
                &wide,
                fmt,
                &rc,
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_fluent_slider(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fraction: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        draw_fluent_slider(self.dc, x, y, w, h, fraction, pal, state);
    }

    pub fn draw_fluent_focus_ring(&self, r: HitRect, outer_r: f32, pal: &ThemePalette) {
        draw_fluent_focus_ring(self.dc, r, outer_r, pal);
    }

    pub fn draw_fluent_toggle(
        &self,
        x: f32,
        y: f32,
        on_progress: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let w = 40.0;
        let h = 20.0;
        let p = on_progress.clamp(0.0, 1.0);
        let track_off = if state == ControlVisualState::Hover {
            pal.card_hover
        } else if state == ControlVisualState::Pressed {
            pal.card_active
        } else {
            pal.switch_off.with_alpha(0.08)
        };
        let track_on = match state {
            ControlVisualState::Hover => Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
            ControlVisualState::Pressed => Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.10),
            _ => pal.accent,
        };
        let track_col = Rgba::lerp(track_off, track_on, p);
        self.fill_round_rect(x, y, w, h, h * 0.5, track_col);
        if p < 0.85 {
            let bd = pal
                .border
                .with_alpha(((1.0 - p) * (pal.border.a * 2.6)).clamp(0.0, 0.55));
            self.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (h - 1.0) * 0.5, 1.0, bd);
        }
        let knob_h = match state {
            ControlVisualState::Hover => 14.0,
            ControlVisualState::Pressed => 13.0,
            _ => 12.0,
        };
        let knob_w = match state {
            ControlVisualState::Pressed => 16.0,
            _ => knob_h,
        };
        let pad = (h - knob_h) * 0.5;
        let kx = x + pad + (w - pad * 2.0 - knob_w) * p;
        let ky = y + pad;
        let knob_col = if p > 0.5 {
            pal.accent_text
        } else {
            pal.text_secondary
        };
        self.fill_round_rect(kx, ky, knob_w, knob_h, knob_h * 0.5, knob_col);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_indeterminate_bar(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        phase_sec: f32,
        accent: Rgba,
        track: Rgba,
    ) {
        if w <= 1.0 || h <= 0.1 {
            return;
        }
        let rad = h * 0.5;
        self.fill_round_rect(x, y, w, h, rad, track);
        for (s, e) in indeterminate_bar_segments(phase_sec) {
            if e - s > 0.01 {
                let sx = x + w * s;
                let sw = (w * (e - s)).max(h);
                self.fill_round_rect(sx, y, sw.min((x + w - sx).max(0.0)), h, rad, accent);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_spinner_ring(
        &self,
        engine: &RenderEngine,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke: f32,
        phase_sec: f32,
        color: Rgba,
    ) {
        let r = radius.max(2.0);
        self.stroke_round_rect(
            cx - r,
            cy - r,
            r * 2.0,
            r * 2.0,
            r,
            stroke,
            color.with_alpha(color.a * 0.22),
        );
        let rot_rad = phase_sec * 1.25 * std::f32::consts::TAU;
        let breath = (phase_sec * 2.6).sin() * 0.5 + 0.5;
        let sweep_deg = 85.0 + breath * 170.0;
        let sweep_rad = sweep_deg.to_radians();
        let start_rad = rot_rad;
        let end_rad = start_rad + sweep_rad;

        let p0 = D2D_POINT_2F {
            x: cx + r * start_rad.cos(),
            y: cy + r * start_rad.sin(),
        };
        let p1 = D2D_POINT_2F {
            x: cx + r * end_rad.cos(),
            y: cy + r * end_rad.sin(),
        };

        if let Ok(geo) = unsafe { engine.d2d_factory.CreatePathGeometry() } {
            let stroke_style = engine
                .d2d_factory
                .cast::<ID2D1Factory>()
                .ok()
                .and_then(|f| cached_round_cap_stroke_style(&f));
            self.set_color(color);
            unsafe {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: p1,
                        size: D2D_SIZE_F { width: r, height: r },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if sweep_deg >= 180.0 {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    self.dc.DrawGeometry(&geo, self.brush, stroke, stroke_style.as_ref());
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_win11_wifi_icon(
        &self,
        engine: &RenderEngine,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        signal_pct: u32,
        secured: bool,
        enabled: bool,
        color: Rgba,
        cutout_bg: Rgba,
    ) {
        draw_win11_wifi_icon(
            self.dc, engine, x, y, w, h, signal_pct, secured, enabled, color, cutout_bg,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rotating_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        angle_deg: f32,
        color: Rgba,
    ) {
        if angle_deg.abs() < 0.05 {
            self.draw_text(text, fmt, x, y, w, h, color);
            return;
        }
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let rad = angle_deg.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();
        let rot = Matrix3x2 {
            M11: cos,
            M12: sin,
            M21: -sin,
            M22: cos,
            M31: cx - cx * cos + cy * sin,
            M32: cy - cx * sin - cy * cos,
        };
        unsafe {
            let mut prev = Matrix3x2::default();
            self.dc.GetTransform(&mut prev);
            let combined = Matrix3x2 {
                M11: rot.M11 * prev.M11 + rot.M12 * prev.M21,
                M12: rot.M11 * prev.M12 + rot.M12 * prev.M22,
                M21: rot.M21 * prev.M11 + rot.M22 * prev.M21,
                M22: rot.M21 * prev.M12 + rot.M22 * prev.M22,
                M31: rot.M31 * prev.M11 + rot.M32 * prev.M21 + prev.M31,
                M32: rot.M31 * prev.M12 + rot.M32 * prev.M22 + prev.M32,
            };
            self.dc.SetTransform(&combined);
            self.draw_text(text, fmt, x, y, w, h, color);
            self.dc.SetTransform(&prev);
        }
    }

    pub fn draw_animated_chevron(
        &self,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        angle_deg: f32,
        color: Rgba,
    ) {
        self.set_color(color);
        draw_chevron_with_brush(self.dc, self.brush, cx, cy, size, stroke_w, angle_deg);
    }
}

