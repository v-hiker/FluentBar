use super::*;
use windows::core::{implement, Error, Interface, Result, BSTR, GUID, PCWSTR, VARIANT};
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, POINT, RECT, S_FALSE};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{
    IDispatch, IDispatch_Impl, ITypeInfo, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{
    STATE_SYSTEM_FOCUSABLE, STATE_SYSTEM_INVISIBLE, STATE_SYSTEM_UNAVAILABLE,
};

#[implement(IAccessible)]
struct Accessible {
    hwnd: isize,
    generation: usize,
}

pub(super) fn expose(hwnd: HWND, generation: usize, w: WPARAM) -> LRESULT {
    let obj: IAccessible = Accessible {
        hwnd: hwnd.0 as isize,
        generation,
    }
    .into();
    unsafe { LresultFromObject(&IAccessible::IID, w, &obj) }
}

impl Accessible_Impl {
    fn window(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }
    fn read<T>(&self, f: impl FnOnce(&Surface) -> Result<T>) -> Result<T> {
        with_surface(self.window(), |s| {
            if s.generation == self.generation {
                f(s)
            } else {
                Err(E_INVALIDARG.into())
            }
        })
        .unwrap_or_else(|| Err(E_INVALIDARG.into()))
    }
    fn child(&self, v: &VARIANT) -> Result<Control> {
        let id = i32::try_from(v)?;
        self.read(|s| child(s, id).cloned())
    }
    fn request(&self, c: Control, action: Action) -> Result<()> {
        if post(
            self.window(),
            self.generation,
            Request { key: c.key, action },
        ) {
            Ok(())
        } else {
            Err(E_INVALIDARG.into())
        }
    }
    fn bounds(&self, id: i32) -> Result<RECT> {
        let mut r = RECT::default();
        if id == 0 {
            unsafe {
                GetWindowRect(self.window(), &mut r)?;
            }
        } else {
            let (b, scale) = self.read(|s| Ok((child(s, id)?.rect, s.scale)))?;
            let mut origin = POINT::default();
            unsafe {
                ClientToScreen(self.window(), &mut origin).ok()?;
            }
            r = RECT {
                left: origin.x + (b.x * scale).round() as i32,
                top: origin.y + (b.y * scale).round() as i32,
                right: origin.x + ((b.x + b.w) * scale).round() as i32,
                bottom: origin.y + ((b.y + b.h) * scale).round() as i32,
            };
        }
        Ok(r)
    }
}

fn child(s: &Surface, id: i32) -> Result<&Control> {
    usize::try_from(id)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| s.controls.get(i))
        .ok_or(E_INVALIDARG.into())
}

// Custom-drawn controls are MSAA simple children. Their properties belong to
// this root and use one-based child IDs in visual traversal order.
#[allow(non_snake_case)]
impl IAccessible_Impl for Accessible_Impl {
    fn accParent(&self) -> Result<IDispatch> {
        unsafe {
            let mut raw = std::ptr::null_mut();
            AccessibleObjectFromWindow(
                self.window(),
                OBJID_WINDOW.0 as u32,
                &IDispatch::IID,
                &mut raw,
            )?;
            Ok(IDispatch::from_raw(raw))
        }
    }
    fn accChildCount(&self) -> Result<i32> {
        self.read(|s| Ok(s.controls.len() as i32))
    }
    fn get_accChild(&self, _: &VARIANT) -> Result<IDispatch> {
        Err(Error::from_hresult(S_FALSE))
    }
    fn get_accName(&self, v: &VARIANT) -> Result<BSTR> {
        if i32::try_from(v)? == 0 {
            self.read(|s| Ok(BSTR::from(s.name.as_str())))
        } else {
            Ok(BSTR::from(self.child(v)?.name.as_str()))
        }
    }
    fn get_accValue(&self, v: &VARIANT) -> Result<BSTR> {
        if i32::try_from(v)? != 0 {
            match self.child(v)?.role {
                Role::Slider { value, .. } => return Ok(BSTR::from(value.to_string().as_str())),
                Role::Text(value) => return Ok(BSTR::from(value.as_str())),
                _ => {}
            }
        }
        Err(Error::from_hresult(S_FALSE))
    }
    fn get_accDescription(&self, _: &VARIANT) -> Result<BSTR> {
        Err(Error::from_hresult(S_FALSE))
    }
    fn get_accRole(&self, v: &VARIANT) -> Result<VARIANT> {
        let role = if i32::try_from(v)? == 0 {
            ROLE_SYSTEM_CLIENT
        } else {
            match self.child(v)?.role {
                Role::Button => ROLE_SYSTEM_PUSHBUTTON,
                Role::Toggle(_) => ROLE_SYSTEM_CHECKBUTTON,
                Role::Slider { .. } => ROLE_SYSTEM_SLIDER,
                Role::Text(_) | Role::Password => ROLE_SYSTEM_TEXT,
            }
        };
        Ok((role as i32).into())
    }
    fn get_accState(&self, v: &VARIANT) -> Result<VARIANT> {
        let id = i32::try_from(v)?;
        let mut state = if id == 0 {
            0
        } else {
            self.read(|s| {
                let c = child(s, id)?;
                let mut bits = if c.enabled {
                    STATE_SYSTEM_FOCUSABLE.0
                } else {
                    STATE_SYSTEM_UNAVAILABLE.0
                };
                if s.focus.as_ref() == Some(&c.key) {
                    bits |= STATE_SYSTEM_FOCUSED;
                }
                if matches!(c.role, Role::Toggle(true)) {
                    bits |= STATE_SYSTEM_CHECKED;
                }
                if matches!(c.role, Role::Password) {
                    bits |= STATE_SYSTEM_PROTECTED;
                }
                Ok(bits)
            })?
        };
        if !unsafe { IsWindowVisible(self.window()) }.as_bool() {
            state |= STATE_SYSTEM_INVISIBLE.0;
        }
        Ok((state as i32).into())
    }
    fn get_accHelp(&self, _: &VARIANT) -> Result<BSTR> {
        Err(Error::from_hresult(S_FALSE))
    }
    fn get_accHelpTopic(&self, _: *mut BSTR, _: &VARIANT) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn get_accKeyboardShortcut(&self, _: &VARIANT) -> Result<BSTR> {
        Err(Error::from_hresult(S_FALSE))
    }
    fn accFocus(&self) -> Result<VARIANT> {
        self.read(|s| {
            Ok(s.controls
                .iter()
                .position(|c| Some(&c.key) == s.focus.as_ref())
                .map(|i| VARIANT::from(i as i32 + 1))
                .unwrap_or_default())
        })
    }
    fn accSelection(&self) -> Result<VARIANT> {
        Ok(VARIANT::default())
    }
    fn get_accDefaultAction(&self, v: &VARIANT) -> Result<BSTR> {
        if i32::try_from(v)? == 0 {
            return Err(Error::from_hresult(S_FALSE));
        }
        match self.child(v)?.role {
            Role::Button => Ok("Press".into()),
            Role::Toggle(_) => Ok("Toggle".into()),
            _ => Err(Error::from_hresult(S_FALSE)),
        }
    }
    fn accSelect(&self, flags: i32, v: &VARIANT) -> Result<()> {
        if flags as u32 != SELFLAG_TAKEFOCUS {
            return Err(E_INVALIDARG.into());
        }
        self.request(self.child(v)?, Action::Focus)
    }
    fn accLocation(
        &self,
        x: *mut i32,
        y: *mut i32,
        w: *mut i32,
        h: *mut i32,
        v: &VARIANT,
    ) -> Result<()> {
        if x.is_null() || y.is_null() || w.is_null() || h.is_null() {
            return Err(E_POINTER.into());
        }
        let r = self.bounds(i32::try_from(v)?)?;
        unsafe {
            *x = r.left;
            *y = r.top;
            *w = r.right - r.left;
            *h = r.bottom - r.top;
        }
        Ok(())
    }
    fn accNavigate(&self, dir: i32, start: &VARIANT) -> Result<VARIANT> {
        let id = i32::try_from(start)?;
        let count = self.accChildCount()?;
        let next = match dir as u32 {
            NAVDIR_FIRSTCHILD if id == 0 => 1,
            NAVDIR_LASTCHILD if id == 0 => count,
            NAVDIR_NEXT | NAVDIR_RIGHT | NAVDIR_DOWN if id > 0 => id + 1,
            NAVDIR_PREVIOUS | NAVDIR_LEFT | NAVDIR_UP if id > 0 => id - 1,
            _ => 0,
        };
        if (1..=count).contains(&next) {
            Ok(next.into())
        } else {
            Err(Error::from_hresult(S_FALSE))
        }
    }
    fn accHitTest(&self, x: i32, y: i32) -> Result<VARIANT> {
        let mut p = POINT::default();
        unsafe {
            ClientToScreen(self.window(), &mut p).ok()?;
        }
        let root = self.bounds(0)?;
        if x < root.left || y < root.top || x >= root.right || y >= root.bottom {
            return Ok(VARIANT::default());
        }
        self.read(|s| {
            let i = s.controls.iter().rposition(|c| {
                c.rect
                    .contains((x - p.x) as f32 / s.scale, (y - p.y) as f32 / s.scale)
            });
            Ok(i.map_or(0, |i| i as i32 + 1).into())
        })
    }
    fn accDoDefaultAction(&self, v: &VARIANT) -> Result<()> {
        let c = self.child(v)?;
        if !matches!(c.role, Role::Button | Role::Toggle(_)) {
            return Err(E_NOTIMPL.into());
        }
        self.request(c, Action::Invoke)
    }
    fn put_accName(&self, _: &VARIANT, _: &BSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn put_accValue(&self, v: &VARIANT, val: &BSTR) -> Result<()> {
        let c = self.child(v)?;
        if matches!(c.role, Role::Text(_)) {
            return self.request(c, Action::SetText(val.to_string()));
        }
        let Role::Slider { min, max, .. } = c.role else {
            return Err(E_NOTIMPL.into());
        };
        let value: f64 = val
            .to_string()
            .parse()
            .map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        if !value.is_finite() || !(min..=max).contains(&value) {
            return Err(E_INVALIDARG.into());
        }
        self.request(c, Action::SetValue(value))
    }
}

#[allow(non_snake_case)]
impl IDispatch_Impl for Accessible_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }
    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        _: *const PCWSTR,
        _: u32,
        _: u32,
        _: *mut i32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Invoke(
        &self,
        _: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        _: *const DISPPARAMS,
        _: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
