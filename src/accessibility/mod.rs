//! Keyboard focus and accessibility share the hit targets of the presented window.
mod msaa;
#[cfg(test)]
mod tests;

use crate::render::HitRect;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex, OnceLock,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_ACCESS_ACTION: u32 = WM_APP + 0x62b;

#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    Button,
    Toggle(bool),
    Text(String),
    Password,
    Slider {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
}

#[derive(Clone, Debug)]
pub struct Control {
    pub key: String,
    pub name: String,
    pub rect: HitRect,
    pub role: Role,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Focus,
    Invoke,
    SetValue(f64),
    SetText(String),
}

#[derive(Clone, Debug)]
pub struct Request {
    pub key: String,
    pub action: Action,
}

#[derive(Default)]
struct Surface {
    generation: usize,
    signature: Option<u64>,
    name: String,
    scale: f32,
    controls: Vec<Control>,
    focus: Option<String>,
    pending: HashMap<usize, Request>,
}

fn surfaces() -> &'static Mutex<HashMap<isize, Surface>> {
    static ALL: OnceLock<Mutex<HashMap<isize, Surface>>> = OnceLock::new();
    ALL.get_or_init(Default::default)
}

fn next_id() -> usize {
    static ID: AtomicUsize = AtomicUsize::new(1);
    ID.fetch_add(1, Ordering::Relaxed)
}

/// The caller's signature covers hit geometry, localized names and enabled/value states.
pub fn needs_update(hwnd: HWND, signature: u64) -> bool {
    let mut all = surfaces().lock().unwrap_or_else(|e| e.into_inner());
    let s = all.entry(hwnd.0 as isize).or_insert_with(|| Surface {
        generation: next_id(),
        ..Default::default()
    });
    s.signature.replace(signature) != Some(signature)
}

/// Computes a deterministic signature for an accessibility control snapshot.
pub fn signature(name: &str, scale: f32, controls: &[Control]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    (scale * 100.0).round().to_bits().hash(&mut hasher);
    controls.len().hash(&mut hasher);
    for c in controls {
        c.key.hash(&mut hasher);
        c.name.hash(&mut hasher);
        c.enabled.hash(&mut hasher);
        (c.rect.x * 10.0).round().to_bits().hash(&mut hasher);
        (c.rect.y * 10.0).round().to_bits().hash(&mut hasher);
        (c.rect.w * 10.0).round().to_bits().hash(&mut hasher);
        (c.rect.h * 10.0).round().to_bits().hash(&mut hasher);
        match &c.role {
            Role::Button => 0u8.hash(&mut hasher),
            Role::Toggle(v) => {
                1u8.hash(&mut hasher);
                v.hash(&mut hasher);
            }
            Role::Text(t) => {
                2u8.hash(&mut hasher);
                t.hash(&mut hasher);
            }
            Role::Password => 3u8.hash(&mut hasher),
            Role::Slider { value, min, max, step } => {
                4u8.hash(&mut hasher);
                (value * 100.0).round().to_bits().hash(&mut hasher);
                (min * 100.0).round().to_bits().hash(&mut hasher);
                (max * 100.0).round().to_bits().hash(&mut hasher);
                (step * 100.0).round().to_bits().hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// Publishes accessibility controls only when the computed signature changed.
pub fn publish_if_changed(hwnd: HWND, name: &str, scale: f32, controls: Vec<Control>) {
    let sig = signature(name, scale, &controls);
    if needs_update(hwnd, sig) {
        publish(hwnd, name, scale, controls);
    }
}

pub fn publish(hwnd: HWND, name: &str, scale: f32, controls: Vec<Control>) {
    let mut events = Vec::new();
    {
        let mut all = surfaces().lock().unwrap_or_else(|e| e.into_inner());
        let s = all.entry(hwnd.0 as isize).or_insert_with(|| Surface {
            generation: next_id(),
            ..Default::default()
        });
        if !s
            .controls
            .iter()
            .map(|c| &c.key)
            .eq(controls.iter().map(|c| &c.key))
        {
            events.push((EVENT_OBJECT_REORDER, 0));
        } else {
            for (i, (old, new)) in s.controls.iter().zip(&controls).enumerate() {
                let child = i as i32 + 1;
                if old.name != new.name {
                    events.push((EVENT_OBJECT_NAMECHANGE, child));
                }
                if old.enabled != new.enabled || old.role != new.role {
                    let ev = if matches!(new.role, Role::Slider { .. } | Role::Text(_)) {
                        EVENT_OBJECT_VALUECHANGE
                    } else {
                        EVENT_OBJECT_STATECHANGE
                    };
                    events.push((ev, child));
                }
            }
        }
        if s.focus
            .as_ref()
            .is_some_and(|key| !controls.iter().any(|c| c.enabled && &c.key == key))
        {
            s.focus = None;
        }
        s.controls = controls;
        name.clone_into(&mut s.name);
        s.scale = scale;
    }
    for (event, child) in events {
        unsafe { NotifyWinEvent(event, hwnd, OBJID_CLIENT.0, child) };
    }
}

fn with_surface<T>(hwnd: HWND, f: impl FnOnce(&Surface) -> T) -> Option<T> {
    surfaces().lock().ok()?.get(&(hwnd.0 as isize)).map(f)
}

pub fn clear_focus(hwnd: HWND) {
    if let Some(s) = surfaces()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(&(hwnd.0 as isize))
    {
        s.focus = None;
        s.pending.clear();
    }
}

pub fn focused_key(hwnd: HWND) -> Option<String> {
    with_surface(hwnd, |s| s.focus.clone()).flatten()
}

pub fn focus_control(hwnd: HWND, key: &str) -> bool {
    let Some(g) = with_surface(hwnd, |s| s.generation) else {
        return false;
    };
    post(
        hwnd,
        g,
        Request {
            key: key.to_owned(),
            action: Action::Focus,
        },
    )
}

pub fn focus_rect(hwnd: HWND) -> Option<HitRect> {
    with_surface(hwnd, |s| {
        s.controls
            .iter()
            .find(|c| Some(&c.key) == s.focus.as_ref())
            .map(|c| c.rect)
    })
    .flatten()
}

fn post(hwnd: HWND, generation: usize, request: Request) -> bool {
    let token = next_id();
    let mut all = surfaces().lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = all
        .get_mut(&(hwnd.0 as isize))
        .filter(|s| s.generation == generation)
    else {
        return false;
    };
    if !s.controls.iter().any(|c| c.key == request.key && c.enabled) {
        return false;
    }
    s.pending.insert(token, request);
    if unsafe { PostMessageW(hwnd, WM_ACCESS_ACTION, WPARAM(token), LPARAM(0)) }.is_err() {
        s.pending.remove(&token);
        return false;
    }
    true
}

pub fn take_request(hwnd: HWND, w: WPARAM, _: LPARAM) -> Option<Request> {
    let (request, generation) = {
        let mut all = surfaces().lock().ok()?;
        let s = all.get_mut(&(hwnd.0 as isize))?;
        let r = s.pending.remove(&w.0)?;
        s.controls.iter().find(|c| c.key == r.key && c.enabled)?;
        (r, s.generation)
    };
    if request.action == Action::Focus {
        if unsafe { IsWindowVisible(hwnd).as_bool() && GetFocus() != hwnd } {
            // This call can dispatch focus and activation messages synchronously.
            let _ = unsafe { SetFocus(hwnd) };
        }
        let child = {
            let mut all = surfaces().lock().ok()?;
            let s = all
                .get_mut(&(hwnd.0 as isize))
                .filter(|s| s.generation == generation)?;
            let i = s
                .controls
                .iter()
                .position(|c| c.key == request.key && c.enabled)?;
            s.focus = Some(request.key.clone());
            i as i32 + 1
        };
        unsafe {
            NotifyWinEvent(EVENT_OBJECT_FOCUS, hwnd, OBJID_CLIENT.0, child);
        }
    }
    Some(request)
}

fn key_request(s: &Surface, vk: VIRTUAL_KEY, shift: bool) -> Option<Request> {
    let enabled: Vec<_> = s.controls.iter().filter(|c| c.enabled).collect();
    if enabled.is_empty() {
        return None;
    }
    let pending_focus = s
        .pending
        .iter()
        .filter(|(_, r)| r.action == Action::Focus)
        .max_by_key(|(token, _)| *token);
    let focus = pending_focus.map(|(_, r)| &r.key).or(s.focus.as_ref());
    let pos = enabled.iter().position(|c| Some(&c.key) == focus);
    let current = pos.map(|i| enabled[i]);
    if let Some(c) = current {
        if let Role::Slider {
            value,
            min,
            max,
            step,
        } = c.role
        {
            let value = s
                .pending
                .iter()
                .filter_map(|(token, r)| match r.action {
                    Action::SetValue(v) if r.key == c.key => Some((token, v)),
                    _ => None,
                })
                .max_by_key(|(token, _)| *token)
                .map_or(value, |(_, v)| v);
            let value = match vk {
                VK_LEFT | VK_DOWN => Some((value - step).max(min)),
                VK_RIGHT | VK_UP => Some((value + step).min(max)),
                VK_HOME => Some(min),
                VK_END => Some(max),
                _ => None,
            };
            if let Some(value) = value {
                return Some(Request {
                    key: c.key.clone(),
                    action: Action::SetValue(value),
                });
            }
        }
        if matches!(vk, VK_RETURN | VK_SPACE) && matches!(c.role, Role::Button | Role::Toggle(_)) {
            return Some(Request {
                key: c.key.clone(),
                action: Action::Invoke,
            });
        }
    }
    let back = match vk {
        VK_TAB => shift,
        VK_RIGHT | VK_DOWN => false,
        VK_LEFT | VK_UP => true,
        _ => return None,
    };
    let len = enabled.len();
    let i = match (pos, back) {
        (None, false) => 0,
        (None, true) => len - 1,
        (Some(i), false) => (i + 1) % len,
        (Some(i), true) => (i + len - 1) % len,
    };
    Some(Request {
        key: enabled[i].key.clone(),
        action: Action::Focus,
    })
}

pub fn key_down(hwnd: HWND, key: u16) -> bool {
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    // Maintain ordering when multiple WM_KEYDOWNs are already in the queue.
    let req = with_surface(hwnd, |s| {
        key_request(s, VIRTUAL_KEY(key), shift).map(|r| (s.generation, r))
    })
    .flatten();
    req.is_some_and(|(g, r)| post(hwnd, g, r))
}

pub fn window_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_GETOBJECT if l.0 as i32 == OBJID_CLIENT.0 => {
            let generation = with_surface(hwnd, |s| s.generation)?;
            Some(msaa::expose(hwnd, generation, w))
        }
        WM_NCDESTROY => {
            surfaces().lock().ok()?.remove(&(hwnd.0 as isize));
            None
        }
        WM_KILLFOCUS | WM_LBUTTONDOWN | WM_SHOWWINDOW if msg != WM_SHOWWINDOW || w.0 == 0 => {
            clear_focus(hwnd);
            None
        }
        _ => None,
    }
}
