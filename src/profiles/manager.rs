use super::{invalid, ExportedLayout, Layout, Library};
use crate::config::{BarEdge, BarStyle};
use crate::native::to_wide;
use std::{
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::*;

#[derive(Default)]
enum Storage {
    #[default]
    App,
    #[cfg(test)]
    Memory,
    #[cfg(test)]
    File(PathBuf),
}

#[derive(Default)]
pub(crate) struct Store {
    storage: Storage,
    library: Library,
}

impl Store {
    fn path(&self) -> Option<PathBuf> {
        match &self.storage {
            Storage::App => Some(Library::path()),
            #[cfg(test)]
            Storage::Memory => None,
            #[cfg(test)]
            Storage::File(path) => Some(path.clone()),
        }
    }

    pub fn reload(&mut self) -> io::Result<()> {
        if let Some(path) = self.path() {
            self.library = Library::load_from(&path)?;
        }
        Ok(())
    }

    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&str, &Layout)> {
        self.library.presets.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub fn get(&self, name: &str) -> Option<&Layout> {
        self.library.presets.get(name)
    }

    pub fn existing_name(&self, name: &str) -> Option<String> {
        self.library
            .presets
            .keys()
            .find(|s| s.to_lowercase() == name.to_lowercase())
            .cloned()
    }

    pub fn bound(&self, key: &str) -> Option<&str> {
        self.library.display_bindings.get(key).map(String::as_str)
    }

    fn change(&mut self, edit: impl FnOnce(&mut Library) -> io::Result<()>) -> io::Result<()> {
        self.reload()?;
        let mut candidate = self.library.clone();
        edit(&mut candidate)?;
        if let Some(path) = self.path() {
            candidate.save_to(&path)?;
        } else {
            candidate.validate()?;
        }
        self.library = candidate;
        Ok(())
    }

    pub fn add(&mut self, name: String, layout: Layout) -> io::Result<()> {
        self.change(|lib| lib.insert(name, layout))
    }

    // A confirmation applies only to the layout/version that the user inspected.
    pub fn replace_or_remove(
        &mut self,
        name: &str,
        expected: &Layout,
        value: Option<Layout>,
    ) -> io::Result<()> {
        self.change(|lib| {
            if lib.presets.get(name) != Some(expected) {
                return Err(invalid("The layout changed. Select it again."));
            }
            if let Some(layout) = value {
                lib.presets.insert(name.to_owned(), layout);
            } else {
                lib.remove(name);
            }
            Ok(())
        })
    }

    pub fn bind(
        &mut self,
        key: &str,
        expected: Option<&str>,
        name: Option<&str>,
    ) -> io::Result<()> {
        self.change(|lib| {
            if lib.display_bindings.get(key).map(String::as_str) != expected {
                return Err(invalid("The display assignment changed. Try again."));
            }
            if let Some(name) = name {
                if !lib.presets.contains_key(name) {
                    return Err(invalid("Select a layout."));
                }
                lib.display_bindings.insert(key.to_owned(), name.to_owned());
            } else {
                lib.display_bindings.remove(key);
            }
            Ok(())
        })
    }

    pub fn import(path: &Path) -> io::Result<(String, Layout)> {
        let doc = ExportedLayout::read(path)?;
        Ok((doc.name, doc.layout))
    }

    pub fn export(&mut self, name: &str, path: &Path) -> io::Result<()> {
        self.reload()?;
        self.library.export(name, path)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self {
            storage: Storage::Memory,
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub fn at(path: PathBuf) -> Self {
        Self {
            storage: Storage::File(path),
            ..Default::default()
        }
    }
}

impl Layout {
    pub(crate) fn summary(&self, zh: bool) -> String {
        let style = match self.bar_style {
            BarStyle::Windows11 => "Windows 11",
            BarStyle::FloatingDock => "Dock",
        };
        let edge = match (self.bar_edge, zh) {
            (BarEdge::Top, true) => "顶部",
            (BarEdge::Top, false) => "Top",
            (BarEdge::Bottom, true) => "底部",
            (BarEdge::Bottom, false) => "Bottom",
            (BarEdge::Left, true) => "左侧",
            (BarEdge::Left, false) => "Left",
            (BarEdge::Right, true) => "右侧",
            (BarEdge::Right, false) => "Right",
        };
        format!("{style}  ·  {edge}  ·  {} px", self.bar_height)
    }
}

pub(crate) fn choose_file(owner: HWND, save: bool, zh: bool) -> io::Result<Option<PathBuf>> {
    let mut path = vec![0u16; 32768];
    let filter = to_wide(if zh {
        "Batten 布局 (*.toml)\0*.toml\0"
    } else {
        "Batten layouts (*.toml)\0*.toml\0"
    });
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrDefExt: windows::core::w!("toml"),
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut options)
        } else {
            GetOpenFileNameW(&mut options)
        }
    };
    if !ok.as_bool() {
        let err = unsafe { CommDlgExtendedError() };
        if err.0 != 0 {
            return Err(io::Error::other(format!(
                "Windows file dialog: {:#x}",
                err.0
            )));
        }
        return Ok(None);
    }
    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    Ok(Some(std::ffi::OsString::from_wide(&path[..end]).into()))
}
