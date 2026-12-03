use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
use windows::Win32::System::Com::StructuredStorage::StgOpenStorage;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistStream,
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, STATFLAG_NONAME,
    STATSTG, STGM_READ, STGM_SHARE_DENY_WRITE, STGM_SHARE_EXCLUSIVE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, FOLDERID_Recent, IApplicationActivationManager, IShellItem,
    IShellLinkW, SHCreateItemFromParsingName, SHCreateMemStream, SHGetKnownFolderPath,
    SHLoadIndirectString, ShellLink, AO_NONE, KF_FLAG_DEFAULT, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_NORMALDISPLAY, SLGP_RAWPATH,
};

use crate::i18n::{strings, Lang};
use crate::native::{shell_open_deelevated, to_wide};
use crate::taskbar::{expand_env_vars, TaskbarEntry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListLaunch {
    pub program: String,
    pub args: String,
    pub working_dir: String,
    pub target: String,
    pub is_folder: bool,
    pub aumid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListItem {
    pub title: String,
    pub icon_path: String,
    pub icon_index: i32,
    pub fallback_icon_path: String,
    pub launch: JumpListLaunch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListSection {
    pub title: String,
    pub items: Vec<JumpListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestListEntry {
    pub entry_id: u64,
    pub path: String,
    pub pin_pos: i32,
    pub last_access: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedShellLink {
    pub target: String,
    pub working_dir: String,
    pub args: String,
    pub name: String,
    pub pkey_title: String,
    pub icon_location: String,
    pub icon_env: String,
    pub icon_index: i32,
    pub is_separator: bool,
    pub aumid: Option<String>,
}

#[derive(Debug, Clone)]
pub enum CustomCategoryKind {
    Custom(String),
    Known(u32),
    Tasks,
}

#[derive(Debug, Clone)]
pub struct ParsedCustomCategory {
    pub kind: CustomCategoryKind,
    pub items: Vec<JumpListItem>,
}

/// Reflected CRC-64 table for Windows Jump List AppID filenames
/// (polynomial `0x92C6_4265_D321_39A4`, init `0xFFFF_FFFF_FFFF_FFFF`).
fn crc64_table() -> &'static [u64; 256] {
    static TABLE: OnceLock<[u64; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        const POLY: u64 = 0x92C6_4265_D321_39A4;
        let mut t = [0u64; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u64;
            for _ in 0..8 {
                c = if (c & 1) != 0 { (c >> 1) ^ POLY } else { c >> 1 };
            }
            *slot = c;
        }
        t
    })
}

pub fn jumplist_appid_hash(app_id: &str) -> String {
    let table = crc64_table();
    let mut crc = 0xFFFF_FFFF_FFFF_FFFFu64;
    for unit in app_id.to_uppercase().encode_utf16() {
        for b in unit.to_le_bytes() {
            crc = table[((crc ^ u64::from(b)) & 0xFF) as usize] ^ (crc >> 8);
        }
    }
    format!("{crc:016x}")
}

pub fn is_remote_path(path: &str) -> bool {
    let p = path.trim();
    if p.starts_with(r"\\?\UNC\") || p.starts_with(r"\\.\UNC\") {
        return true;
    }
    if p.starts_with(r"\\")
        && !p.starts_with(r"\\?\")
        && !p.starts_with(r"\\.\")
    {
        return true;
    }
    let bytes = p.as_bytes();
    let offset = if p.starts_with(r"\\?\") || p.starts_with(r"\\.\") {
        4
    } else {
        0
    };
    if bytes.len() >= offset + 3
        && bytes[offset].is_ascii_alphabetic()
        && bytes[offset + 1] == b':'
        && (bytes[offset + 2] == b'\\' || bytes[offset + 2] == b'/')
    {
        let root = format!("{}:\\", (bytes[offset] as char).to_ascii_uppercase());
        let w = to_wide(&root);
        let dt = unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(PCWSTR(w.as_ptr())) };
        const DRIVE_NO_ROOT_DIR: u32 = 1;
        const DRIVE_REMOTE: u32 = 4;
        return dt == DRIVE_REMOTE || dt == DRIVE_NO_ROOT_DIR;
    }
    false
}

pub fn normalize_exe_for_jumplist_hash(exe_path: &str) -> Vec<String> {
    let norm = exe_path.trim().replace('/', "\\");
    if norm.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let kf_vars: [(&str, &str); 8] = [
        ("ProgramFiles(x86)", "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"),
        ("ProgramFiles", "{6D809377-6AF0-444B-8957-A3773F02200E}"),
        ("SystemRoot", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}"),
        ("LOCALAPPDATA", "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}"),
        ("APPDATA", "{3EB685DB-65F9-4CF6-A03A-E3EF65729F3D}"),
        // Placeholders for derived subpaths below
        ("", ""),
        ("", ""),
        ("", ""),
    ];
    let mut pairs: Vec<(String, &'static str)> = Vec::new();
    if let Ok(sr) = std::env::var("SystemRoot") {
        let sr_clean = sr.trim_end_matches('\\');
        pairs.push((format!("{sr_clean}\\SysWOW64"), "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}"));
        pairs.push((format!("{sr_clean}\\System32"), "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"));
    }
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        let la_clean = la.trim_end_matches('\\');
        pairs.push((format!("{la_clean}\\Programs"), "{5CD7AEE2-2219-4A67-B85D-6C9CE15660CB}"));
    }
    for (env_name, guid) in kf_vars {
        if env_name.is_empty() {
            continue;
        }
        if let Ok(val) = std::env::var(env_name) {
            let clean = val.trim_end_matches('\\').to_string();
            if !clean.is_empty() {
                pairs.push((clean, guid));
            }
        }
    }
    // Longest directory prefix wins first so System32/Programs match before SystemRoot/LocalAppData.
    pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    let norm_lower = norm.to_ascii_lowercase();
    for (prefix, guid) in pairs {
        let pl = prefix.to_ascii_lowercase();
        if norm_lower.starts_with(&pl) {
            let rest = &norm[prefix.len()..];
            if rest.is_empty() || rest.starts_with('\\') {
                let candidate = format!("{guid}{rest}");
                if !out.iter().any(|s: &String| s.eq_ignore_ascii_case(&candidate)) {
                    out.push(candidate);
                }
            }
        }
    }
    if !out.iter().any(|s| s.eq_ignore_ascii_case(&norm)) {
        out.push(norm);
    }
    out
}

pub fn resolve_indirect_string(s: &str) -> String {
    let trimmed = s.trim();
    if !trimmed.starts_with('@') {
        return trimmed.to_string();
    }
    unsafe {
        let wide = to_wide(trimmed);
        let mut out = [0u16; 1024];
        if SHLoadIndirectString(PCWSTR(wide.as_ptr()), &mut out, None).is_ok() {
            let len = out.iter().position(|&c| c == 0).unwrap_or(out.len());
            let decoded = String::from_utf16_lossy(&out[..len]).trim().to_string();
            if !decoded.is_empty() {
                return decoded;
            }
        }
    }
    trimmed.to_string()
}

fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(data: &[u8], off: usize) -> Option<i32> {
    let slice = data.get(off..off + 4)?;
    Some(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64_le(data: &[u8], off: usize) -> Option<u64> {
    let slice = data.get(off..off + 8)?;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

fn decode_utf16_bytes(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn decode_mbcs_fallback(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

const PKEY_TITLE_FMTID: [u8; 16] = [
    0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9,
];
const PKEY_APPMODEL_FMTID: [u8; 16] = [
    0x55, 0x28, 0x4C, 0x9F, 0x79, 0x9F, 0x39, 0x4B, 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3,
];

pub fn parse_shell_link_bytes(data: &[u8]) -> Option<ParsedShellLink> {
    if data.len() < 0x4C {
        return None;
    }
    if read_u32_le(data, 0)? != 0x4C {
        return None;
    }
    let flags = read_u32_le(data, 20)?;
    let icon_index = read_i32_le(data, 56)?;
    let mut at = 0x4Cusize;

    if (flags & 0x01) != 0 {
        let id_len = read_u16_le(data, at)? as usize;
        at = at.checked_add(2 + id_len)?;
        if at > data.len() {
            return None;
        }
    }

    let mut target = String::new();
    if (flags & 0x02) != 0 {
        let li_len = read_u32_le(data, at)? as usize;
        if li_len >= 0x1C && at.saturating_add(li_len) <= data.len() {
            let li = &data[at..at + li_len];
            let li_hdr = read_u32_le(li, 4).unwrap_or(0);
            let li_flags = read_u32_le(li, 8).unwrap_or(0);
            let local_off = read_u32_le(li, 16).unwrap_or(0) as usize;
            if (li_flags & 1) != 0 {
                if li_hdr >= 0x24 {
                    if let Some(lo_u) = read_u32_le(li, 0x1C) {
                        let lo_u = lo_u as usize;
                        if lo_u > 0 && lo_u < li.len() {
                            target = decode_utf16_bytes(&li[lo_u..]);
                        }
                    }
                }
                if target.is_empty() && local_off > 0 && local_off < li.len() {
                    target = decode_mbcs_fallback(&li[local_off..]);
                }
            }
        }
        at = at.checked_add(li_len)?;
        if at > data.len() {
            return None;
        }
    }

    let unicode = (flags & 0x80) != 0;
    let read_lnk_str = |cursor: &mut usize| -> Option<String> {
        let cnt = read_u16_le(data, *cursor)? as usize;
        *cursor += 2;
        if unicode {
            let byte_len = cnt.checked_mul(2)?;
            let slice = data.get(*cursor..*cursor + byte_len)?;
            *cursor += byte_len;
            Some(decode_utf16_bytes(slice))
        } else {
            let slice = data.get(*cursor..*cursor + cnt)?;
            *cursor += cnt;
            Some(decode_mbcs_fallback(slice))
        }
    };

    let name = if (flags & 0x04) != 0 {
        read_lnk_str(&mut at).unwrap_or_default()
    } else {
        String::new()
    };
    let _rel = if (flags & 0x08) != 0 {
        read_lnk_str(&mut at).unwrap_or_default()
    } else {
        String::new()
    };
    let working_dir = if (flags & 0x10) != 0 {
        read_lnk_str(&mut at).unwrap_or_default()
    } else {
        String::new()
    };
    let args = if (flags & 0x20) != 0 {
        read_lnk_str(&mut at).unwrap_or_default()
    } else {
        String::new()
    };
    let icon_location = if (flags & 0x40) != 0 {
        read_lnk_str(&mut at).unwrap_or_default()
    } else {
        String::new()
    };

    let mut env_target = String::new();
    let mut icon_env = String::new();
    let mut pkey_title = String::new();
    let mut is_separator = false;
    let mut aumid: Option<String> = None;

    while at + 4 <= data.len() {
        let Some(bsz) = read_u32_le(data, at) else {
            break;
        };
        let bsz = bsz as usize;
        if bsz < 8 || at + bsz > data.len() {
            break;
        }
        let sig = read_u32_le(data, at + 4).unwrap_or(0);
        let block = &data[at..at + bsz];
        match sig {
            0xA000_0001 if block.len() >= 788 => {
                let s = decode_utf16_bytes(&block[268..788]);
                if !s.is_empty() {
                    env_target = s;
                }
            }
            0xA000_0007 if block.len() >= 788 => {
                let s = decode_utf16_bytes(&block[268..788]);
                if !s.is_empty() {
                    icon_env = s;
                }
            }
            0xA000_0009 => {
                let mut p = 8usize;
                while p + 4 <= block.len() {
                    let Some(ssz) = read_u32_le(block, p) else {
                        break;
                    };
                    let ssz = ssz as usize;
                    if ssz < 28 || p + ssz > block.len() {
                        break;
                    }
                    if &block[p + 4..p + 8] == b"1SPS" {
                        let fmtid = &block[p + 8..p + 24];
                        let mut q = p + 24;
                        while q + 13 <= p + ssz {
                            let Some(vsz) = read_u32_le(block, q) else {
                                break;
                            };
                            let vsz = vsz as usize;
                            if vsz < 13 || q + vsz > p + ssz {
                                break;
                            }
                            let pid = read_u32_le(block, q + 4).unwrap_or(0);
                            let vt = read_u16_le(block, q + 9).unwrap_or(0);
                            if vt == 31 && q + 17 <= q + vsz {
                                let slen = read_u32_le(block, q + 13).unwrap_or(0) as usize;
                                let max_bytes = (q + vsz).saturating_sub(q + 17);
                                let str_bytes = slen.saturating_mul(2).min(max_bytes);
                                let val = decode_utf16_bytes(&block[q + 17..q + 17 + str_bytes]);
                                if fmtid == PKEY_TITLE_FMTID && pid == 2 && !val.is_empty() {
                                    pkey_title = val;
                                } else if fmtid == PKEY_APPMODEL_FMTID && pid == 5 && !val.is_empty() {
                                    aumid = Some(val);
                                }
                            } else if vt == 11
                                && fmtid == PKEY_APPMODEL_FMTID
                                && pid == 6
                                && q + 15 <= q + vsz
                            {
                                let b = read_u16_le(block, q + 13).unwrap_or(0);
                                is_separator = b != 0;
                            }
                            q += vsz;
                        }
                    }
                    p += ssz;
                }
            }
            _ => {}
        }
        at += bsz;
    }

    if target.is_empty() && !env_target.is_empty() {
        target = env_target;
    }

    Some(ParsedShellLink {
        target,
        working_dir,
        args,
        name,
        pkey_title,
        icon_location,
        icon_env,
        icon_index,
        is_separator,
        aumid,
    })
}

fn read_wide_buf(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

unsafe fn enrich_shell_link_via_com(data: &[u8], parsed: &mut ParsedShellLink) {
    let Some(stream) = SHCreateMemStream(Some(data)) else {
        return;
    };
    let Ok(persist) = CoCreateInstance::<_, IPersistStream>(&ShellLink, None, CLSCTX_INPROC_SERVER)
    else {
        return;
    };
    if persist.Load(&stream).is_err() {
        return;
    }
    let Ok(link) = persist.cast::<IShellLinkW>() else {
        return;
    };
    if parsed.target.is_empty() {
        let mut pbuf = [0u16; 520];
        let mut fd = Default::default();
        if link.GetPath(&mut pbuf, &mut fd, SLGP_RAWPATH.0 as u32).is_ok() {
            let s = read_wide_buf(&pbuf);
            if !s.is_empty() {
                parsed.target = s;
            }
        }
    }
    if parsed.args.is_empty() {
        let mut abuf = [0u16; 1024];
        if link.GetArguments(&mut abuf).is_ok() {
            let s = read_wide_buf(&abuf);
            if !s.is_empty() {
                parsed.args = s;
            }
        }
    }
    if parsed.working_dir.is_empty() {
        let mut wbuf = [0u16; 520];
        if link.GetWorkingDirectory(&mut wbuf).is_ok() {
            let s = read_wide_buf(&wbuf);
            if !s.is_empty() {
                parsed.working_dir = s;
            }
        }
    }
    if parsed.icon_location.is_empty() {
        let mut ibuf = [0u16; 520];
        let mut idx = 0i32;
        if link.GetIconLocation(&mut ibuf, &mut idx).is_ok() {
            let s = read_wide_buf(&ibuf);
            if !s.is_empty() {
                parsed.icon_location = s;
                parsed.icon_index = idx;
            }
        }
    }
}

fn find_pattern(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() || haystack.len() - from < needle.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|rel| from + rel)
}

fn base_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .trim()
        .to_string()
}

fn shell_link_to_jump_item(
    parsed: ParsedShellLink,
    app_exe_fallback: &str,
    use_indirect: bool,
) -> Option<JumpListItem> {
    if parsed.is_separator {
        return None;
    }
    let raw_title = if !parsed.pkey_title.is_empty() {
        parsed.pkey_title.clone()
    } else if !parsed.name.is_empty() {
        parsed.name.clone()
    } else if !parsed.target.is_empty() {
        base_name_of(&parsed.target)
    } else {
        String::new()
    };
    let title = if use_indirect {
        resolve_indirect_string(&raw_title)
    } else {
        raw_title
    };
    let title = title.trim().to_string();
    if title.is_empty() {
        return None;
    }
    if parsed.target.is_empty() && parsed.aumid.is_none() {
        return None;
    }
    let target = expand_env_vars(&parsed.target);
    let working_dir = expand_env_vars(&parsed.working_dir);
    let icon_src = if !parsed.icon_location.is_empty() {
        parsed.icon_location
    } else {
        parsed.icon_env
    };
    let icon_path = if !icon_src.is_empty() {
        expand_env_vars(&icon_src)
    } else {
        String::new()
    };
    let fallback_icon_path = if !target.is_empty() {
        target.clone()
    } else {
        app_exe_fallback.to_string()
    };
    Some(JumpListItem {
        title,
        icon_path,
        icon_index: parsed.icon_index,
        fallback_icon_path,
        launch: JumpListLaunch {
            program: target.clone(),
            args: parsed.args,
            working_dir,
            target,
            is_folder: false,
            aumid: parsed.aumid,
        },
    })
}

pub fn parse_custom_destinations_bytes(
    raw: &[u8],
    app_exe_fallback: &str,
    use_com_and_indirect: bool,
) -> Vec<ParsedCustomCategory> {
    const FOOTER: [u8; 4] = [0xAB, 0xFB, 0xBF, 0xBA];
    const LNK_HEAD: [u8; 20] = [
        0x4C, 0x00, 0x00, 0x00, 0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x46,
    ];
    let mut out = Vec::new();
    if raw.len() < 20 {
        return out;
    }
    let mut chunk_start = 0usize;
    while chunk_start < raw.len() {
        let Some(footer) = find_pattern(raw, chunk_start, &FOOTER) else {
            break;
        };
        let cat_at = if chunk_start == 0 { 12 } else { 0 };
        if chunk_start + cat_at + 4 > footer {
            chunk_start = footer + 4;
            continue;
        }
        let cat_type = read_u32_le(raw, chunk_start + cat_at).unwrap_or(0);
        let cursor = chunk_start + cat_at + 4;
        let kind = match cat_type {
            0 => {
                let title_raw = if let Some(nch) = read_u16_le(raw, cursor) {
                    let byte_len = (nch as usize).saturating_mul(2);
                    if cursor + 2 + byte_len <= footer {
                        decode_utf16_bytes(&raw[cursor + 2..cursor + 2 + byte_len])
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                let title = if use_com_and_indirect {
                    resolve_indirect_string(&title_raw)
                } else {
                    title_raw
                };
                CustomCategoryKind::Custom(title)
            }
            1 => CustomCategoryKind::Known(read_u32_le(raw, cursor).unwrap_or(0)),
            _ => CustomCategoryKind::Tasks,
        };

        let mut items = Vec::new();
        let mut at = chunk_start + cat_at;
        while let Some(start) = find_pattern(raw, at, &LNK_HEAD) {
            if start >= footer {
                break;
            }
            let next = find_pattern(raw, start + 4, &LNK_HEAD);
            let mut end = match next {
                Some(nx) if nx <= footer => nx,
                _ => footer,
            };
            if let Some(nx) = next {
                if nx <= footer && end >= start + 16 {
                    end -= 16;
                }
            }
            if end > start {
                let slice = &raw[start..end];
                if let Some(mut parsed) = parse_shell_link_bytes(slice) {
                    if use_com_and_indirect && parsed.target.is_empty() && !parsed.is_separator {
                        unsafe { enrich_shell_link_via_com(slice, &mut parsed) };
                    }
                    if let Some(item) =
                        shell_link_to_jump_item(parsed, app_exe_fallback, use_com_and_indirect)
                    {
                        items.push(item);
                    }
                }
            }
            at = start + 4;
        }
        out.push(ParsedCustomCategory { kind, items });
        chunk_start = footer + 4;
    }
    out
}

pub fn parse_dest_list_bytes(raw: &[u8]) -> Vec<DestListEntry> {
    let mut entries = Vec::new();
    if raw.len() < 32 {
        return entries;
    }
    let version = read_u32_le(raw, 0).unwrap_or(0);
    let mut at = 32usize;
    if version >= 2 {
        while at + 130 <= raw.len() {
            let entry_id = read_u64_le(raw, at + 88).unwrap_or(0);
            let last_access = read_u64_le(raw, at + 100).unwrap_or(0);
            let pin_pos = read_i32_le(raw, at + 108).unwrap_or(-1);
            let nch = read_u16_le(raw, at + 128).unwrap_or(0) as usize;
            if nch == 0 {
                break;
            }
            let Some(str_bytes) = nch.checked_mul(2) else {
                break;
            };
            let Some(after) = at.checked_add(130 + str_bytes) else {
                break;
            };
            if after + 4 > raw.len() {
                break;
            }
            let path = decode_utf16_bytes(&raw[at + 130..after]);
            let extra_len = read_u32_le(raw, after).unwrap_or(0) as usize;
            let Some(next_at) = after.checked_add(4).and_then(|v| v.checked_add(extra_len)) else {
                break;
            };
            if next_at > raw.len() {
                break;
            }
            if !path.is_empty() {
                entries.push(DestListEntry {
                    entry_id,
                    path,
                    pin_pos,
                    last_access,
                });
            }
            at = next_at;
        }
    } else {
        while at + 114 <= raw.len() {
            let entry_id = read_u64_le(raw, at + 88).unwrap_or(0);
            let last_access = read_u64_le(raw, at + 100).unwrap_or(0);
            let pin_pos = read_i32_le(raw, at + 108).unwrap_or(-1);
            let nch = read_u16_le(raw, at + 112).unwrap_or(0) as usize;
            if nch == 0 {
                break;
            }
            let Some(str_bytes) = nch.checked_mul(2) else {
                break;
            };
            let Some(next_at) = at.checked_add(114 + str_bytes) else {
                break;
            };
            if next_at > raw.len() {
                break;
            }
            let path = decode_utf16_bytes(&raw[at + 114..next_at]);
            if !path.is_empty() {
                entries.push(DestListEntry {
                    entry_id,
                    path,
                    pin_pos,
                    last_access,
                });
            }
            at = next_at;
        }
    }
    entries
}

fn recent_folder() -> Option<PathBuf> {
    unsafe {
        if let Ok(pw) = SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None) {
            let s = pw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pw.0 as *const _));
            if !s.trim().is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Microsoft").join("Windows").join("Recent"))
}

fn read_ole_stream(
    storage: &windows::Win32::System::Com::StructuredStorage::IStorage,
    name: &str,
) -> Option<Vec<u8>> {
    unsafe {
        let w = to_wide(name);
        let stream = storage
            .OpenStream(PCWSTR(w.as_ptr()), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0)
            .ok()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        const MAX_STREAM_BYTES: u64 = 4 * 1024 * 1024;
        if stat.cbSize == 0 || stat.cbSize > MAX_STREAM_BYTES {
            return None;
        }
        let total = stat.cbSize as usize;
        let mut buf = vec![0u8; total];
        let mut filled = 0usize;
        while filled < total {
            let mut got = 0u32;
            let hr = stream.Read(
                buf[filled..].as_mut_ptr() as *mut _,
                (total - filled) as u32,
                Some(&mut got),
            );
            if hr.is_err() || got == 0 {
                break;
            }
            filled += got as usize;
        }
        buf.truncate(filled);
        Some(buf)
    }
}

fn resolve_shell_display_and_parsing(parsing: &str) -> (String, String) {
    unsafe {
        let wide = to_wide(parsing);
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
        else {
            return (String::new(), parsing.to_string());
        };
        let mut disp = String::new();
        if let Ok(pw) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
            disp = pw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pw.0 as *const _));
        }
        let mut abs = String::new();
        if let Ok(pw) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
            abs = pw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pw.0 as *const _));
        }
        (
            disp.trim().to_string(),
            if abs.trim().is_empty() {
                parsing.to_string()
            } else {
                abs.trim().to_string()
            },
        )
    }
}

fn is_url_target(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("shell:")
}

fn local_path_exists_and_is_dir(path: &str) -> (bool, bool) {
    if path.starts_with("::") || is_url_target(path) {
        return (true, path.starts_with("::"));
    }
    if is_remote_path(path) {
        return (true, false);
    }
    let w = to_wide(path);
    let attrs = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        return (false, false);
    }
    const FILE_ATTR_DIR: u32 = 0x10;
    (true, (attrs & FILE_ATTR_DIR) != 0)
}

fn build_dest_entry_item(
    entry: &DestListEntry,
    storage: &windows::Win32::System::Com::StructuredStorage::IStorage,
    app_exe: &str,
    force_program_open: bool,
) -> Option<JumpListItem> {
    let (title_from_shell, resolved_path) = if entry.path.starts_with("knownfolder:")
        || entry.path.starts_with("::")
    {
        resolve_shell_display_and_parsing(&entry.path)
    } else {
        (String::new(), entry.path.clone())
    };
    let (exists, is_folder) = local_path_exists_and_is_dir(&resolved_path);
    if !exists {
        return None;
    }

    let mut icon_path = String::new();
    let mut icon_index = 0i32;
    let stream_name = format!("{:x}", entry.entry_id);
    if let Some(lnk_bytes) = read_ole_stream(storage, &stream_name) {
        if let Some(parsed) = parse_shell_link_bytes(&lnk_bytes) {
            let raw_ic = if !parsed.icon_location.is_empty() {
                parsed.icon_location
            } else {
                parsed.icon_env
            };
            if !raw_ic.is_empty() {
                icon_path = expand_env_vars(&raw_ic);
                icon_index = parsed.icon_index;
            }
        }
    }

    let title = if !title_from_shell.is_empty() {
        title_from_shell
    } else {
        base_name_of(&resolved_path)
    };
    if title.is_empty() {
        return None;
    }

    let use_app_prog = force_program_open
        && !is_folder
        && !resolved_path.starts_with("::")
        && !is_url_target(&resolved_path)
        && !app_exe.is_empty();
    let (program, args) = if use_app_prog {
        (app_exe.to_string(), format!("\"{resolved_path}\""))
    } else {
        (String::new(), String::new())
    };
    let fallback_icon_path = if !resolved_path.is_empty() {
        resolved_path.clone()
    } else {
        app_exe.to_string()
    };
    Some(JumpListItem {
        title,
        icon_path,
        icon_index,
        fallback_icon_path,
        launch: JumpListLaunch {
            program,
            args,
            working_dir: String::new(),
            target: resolved_path,
            is_folder,
            aumid: None,
        },
    })
}

fn load_automatic_destinations(
    auto_path: &Path,
    app_exe: &str,
) -> (Vec<JumpListItem>, Vec<JumpListItem>) {
    let Ok(storage) = (unsafe {
        let w = to_wide(&auto_path.to_string_lossy());
        StgOpenStorage(
            PCWSTR(w.as_ptr()),
            None,
            STGM_READ | STGM_SHARE_DENY_WRITE,
            None,
            0,
        )
    }) else {
        return (Vec::new(), Vec::new());
    };
    let Some(dl_bytes) = read_ole_stream(&storage, "DestList") else {
        return (Vec::new(), Vec::new());
    };
    let entries = parse_dest_list_bytes(&dl_bytes);
    let mut pinned_raw: Vec<&DestListEntry> = entries.iter().filter(|e| e.pin_pos >= 0).collect();
    pinned_raw.sort_by_key(|e| e.pin_pos);
    let mut recent_raw: Vec<&DestListEntry> = entries.iter().filter(|e| e.pin_pos < 0).collect();
    recent_raw.sort_by(|a, b| b.last_access.cmp(&a.last_access));

    let mut pinned = Vec::new();
    for e in pinned_raw {
        if pinned.len() >= 8 {
            break;
        }
        if let Some(item) = build_dest_entry_item(e, &storage, app_exe, false) {
            pinned.push(item);
        }
    }
    let mut recent = Vec::new();
    for e in recent_raw {
        if recent.len() >= 6 {
            break;
        }
        if let Some(item) = build_dest_entry_item(e, &storage, app_exe, true) {
            recent.push(item);
        }
    }
    (pinned, recent)
}

fn is_generic_shell_host(exe_lower: &str) -> bool {
    let base = Path::new(exe_lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(exe_lower);
    matches!(
        base,
        "explorer.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "rundll32.exe"
            | "conhost.exe"
            | "wscript.exe"
            | "cscript.exe"
    )
}

struct ExeHashCache {
    built_at: Instant,
    map: HashMap<String, Option<String>>,
}

static EXE_HASH_CACHE: Mutex<Option<ExeHashCache>> = Mutex::new(None);
const EXE_HASH_CACHE_TTL: Duration = Duration::from_secs(60);

fn normalize_exe_lookup(exe_path: &str) -> String {
    expand_env_vars(exe_path.trim()).replace('/', "\\").to_ascii_lowercase()
}

fn read_exe_hash_index(exe_lower: &str) -> (Option<String>, bool) {
    let index = EXE_HASH_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(cache) = index.as_ref() {
        (cache.map.get(exe_lower).cloned().flatten(), cache.built_at.elapsed() < EXE_HASH_CACHE_TTL)
    } else {
        (None, false)
    }
}

fn warm_exe_scan_index(recent_dir: &Path) {
    if read_exe_hash_index("").1 {
        return;
    }
    // Build outside the index lock so UI readers can still use the previous version.
    let mut map: HashMap<String, Option<String>> = HashMap::new();
    if let Ok(dir_entries) = std::fs::read_dir(recent_dir.join("CustomDestinations")) {
        for ent in dir_entries.flatten() {
            let path = ent.path();
            if !path.extension().and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("customDestinations-ms"))
            {
                continue;
            }
            let Some(hash) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            for category in parse_custom_destinations_bytes(&bytes, "", false) {
                for item in category.items {
                    let prog = item.launch.program.replace('/', "\\").to_ascii_lowercase();
                    if prog.is_empty() || is_generic_shell_host(&prog) {
                        continue;
                    }
                    let slot = map.entry(prog).or_insert_with(|| Some(hash.to_owned()));
                    if slot.as_deref() != Some(hash) {
                        *slot = None;
                    }
                }
            }
        }
    }
    let old_index = EXE_HASH_CACHE.lock().unwrap_or_else(|err| err.into_inner())
        .replace(ExeHashCache { built_at: Instant::now(), map });
    drop(old_index);
}

fn find_custom_hash_by_exe_scan(
    recent_dir: &Path, exe_path: &str, allow_blocking_scan: bool,
) -> (Option<String>, bool) {
    let exe_lower = normalize_exe_lookup(exe_path);
    if exe_lower.is_empty() || is_generic_shell_host(&exe_lower) {
        return (None, true);
    }
    let cached = read_exe_hash_index(&exe_lower);
    if cached.1 {
        return cached;
    }
    if allow_blocking_scan {
        warm_exe_scan_index(recent_dir);
        read_exe_hash_index(&exe_lower)
    } else {
        jumplist_worker().enqueue(JumpListJob::WarmExeScanIndex);
        cached
    }
}

fn extract_entry_exe_path(entry: &TaskbarEntry) -> String {
    if let Some(w) = entry.windows.iter().find(|w| !w.exe_path.is_empty()) {
        return w.exe_path.clone();
    }
    if let Some(p) = &entry.pinned {
        if !p.target_exe.is_empty() {
            return p.target_exe.clone();
        }
    }
    if !entry.icon_source.is_empty() && !entry.icon_source.starts_with("appsfolder:") {
        let lower = entry.icon_source.to_ascii_lowercase();
        if lower.ends_with(".exe") {
            return entry.icon_source.clone();
        }
    }
    String::new()
}

fn push_unique_candidate(out: &mut Vec<String>, s: &str) {
    let t = s.trim();
    if t.is_empty() {
        return;
    }
    if !out.iter().any(|existing| existing.eq_ignore_ascii_case(t)) {
        out.push(t.to_string());
    }
}

fn collect_candidate_appids(entry: &TaskbarEntry, exe_path: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    for w in &entry.windows {
        if let Some(ref aumid) = w.app_user_model_id {
            push_unique_candidate(&mut candidates, aumid);
        }
    }
    if let Some(ref p) = entry.pinned {
        if let Some(ref aumid) = p.app_user_model_id {
            push_unique_candidate(&mut candidates, aumid);
        }
    }
    if let Some(aumid) = entry.icon_source.strip_prefix("appsfolder:") {
        push_unique_candidate(&mut candidates, aumid);
    }

    let exe_stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_explorer = exe_stem == "explorer"
        || entry.key.eq_ignore_ascii_case("explorer.exe")
        || candidates
            .iter()
            .any(|c| c.eq_ignore_ascii_case("Microsoft.Windows.Explorer"));
    if is_explorer {
        push_unique_candidate(&mut candidates, "Microsoft.Windows.Explorer");
    }

    let existing_copy = candidates.clone();
    for c in &existing_copy {
        for root in ["Chrome", "MSEdge", "Brave", "Vivaldi", "Opera"] {
            if c.get(..root.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
                && c.as_bytes().get(root.len()) == Some(&b'.')
            {
                push_unique_candidate(&mut candidates, root);
            }
        }
    }
    for (stem, root) in [
        ("chrome", "Chrome"),
        ("msedge", "MSEdge"),
        ("brave", "Brave"),
        ("vivaldi", "Vivaldi"),
        ("opera", "Opera"),
        ("windowsterminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
        ("code", "Microsoft.VisualStudioCode"),
        ("notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
    ] {
        if exe_stem == stem {
            push_unique_candidate(&mut candidates, root);
        }
    }
    if !exe_stem.is_empty() {
        let elec = format!("electron.app.{exe_stem}");
        push_unique_candidate(&mut candidates, &elec);
    }
    let clean_name: String = entry
        .label
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if !clean_name.is_empty() {
        let elec_name = format!("electron.app.{clean_name}");
        push_unique_candidate(&mut candidates, &elec_name);
    }

    for norm_exe in normalize_exe_for_jumplist_hash(exe_path) {
        push_unique_candidate(&mut candidates, &norm_exe);
    }
    candidates
}

const JUMPLIST_CACHE_TTL: Duration = Duration::from_secs(30);
const JUMPLIST_CACHE_CAP: usize = 64;
const JUMPLIST_QUEUE_CAP: usize = 16;

#[derive(Clone)]
struct JumpListLookupSpec {
    cache_key: String,
    exe_path: String,
    candidates: Vec<String>,
    lang: Lang,
}

impl JumpListLookupSpec {
    fn new(entry: &TaskbarEntry, lang: Lang) -> Self {
        let exe_path = extract_entry_exe_path(entry);
        let candidates = collect_candidate_appids(entry, &exe_path);
        let mut key_parts = vec![lang.code().to_owned(), normalize_exe_lookup(&exe_path)];
        key_parts.extend(candidates.iter().map(|candidate| candidate.to_ascii_lowercase()));
        Self { cache_key: key_parts.join("|"), exe_path, candidates, lang }
    }
}

struct CachedJumpListEntry {
    sections: Vec<JumpListSection>,
    loaded_at: Instant,
    last_used: Instant,
}

static JUMPLIST_CACHE: OnceLock<Mutex<HashMap<String, CachedJumpListEntry>>> = OnceLock::new();
static JUMPLIST_CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

fn jumplist_cache() -> &'static Mutex<HashMap<String, CachedJumpListEntry>> {
    JUMPLIST_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lookup_cached_sections<T>(
    key: &str, ttl: Duration, read: impl FnOnce(&CachedJumpListEntry) -> T,
) -> Option<T> {
    let mut cache = jumplist_cache().lock().unwrap_or_else(|err| err.into_inner());
    let entry = cache.get_mut(key)?;
    let now = Instant::now();
    if now.duration_since(entry.loaded_at) >= ttl {
        return None;
    }
    entry.last_used = now;
    Some(read(entry))
}

fn cache_sections(key: &str, sections: Vec<JumpListSection>, generation: u64) -> bool {
    let mut cache = jumplist_cache().lock().unwrap_or_else(|err| err.into_inner());
    if JUMPLIST_CACHE_GENERATION.load(Ordering::Acquire) != generation {
        return false;
    }
    if cache.len() >= JUMPLIST_CACHE_CAP && !cache.contains_key(key) {
        if let Some(oldest) = cache.iter().min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
    }
    let now = Instant::now();
    cache.insert(key.to_owned(), CachedJumpListEntry { sections, loaded_at: now, last_used: now });
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct JumpListNotification {
    hwnd: isize,
    msg: u32,
}

impl JumpListNotification {
    fn post(self) {
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as *mut _), self.msg, WPARAM(0), LPARAM(0));
        }
    }
}

enum JumpListJob {
    PrewarmEntry { spec: JumpListLookupSpec, notifications: Vec<JumpListNotification> },
    WarmExeScanIndex,
}

#[derive(Default)]
struct WorkerQueue {
    jobs: VecDeque<JumpListJob>,
    active: Option<(String, Vec<JumpListNotification>)>,
    started: bool,
}

#[derive(Default)]
struct JumpListWorker {
    queue: Mutex<WorkerQueue>,
    wake: Condvar,
}

fn jumplist_worker() -> &'static JumpListWorker {
    static WORKER: OnceLock<JumpListWorker> = OnceLock::new();
    WORKER.get_or_init(JumpListWorker::default)
}

fn merge_jumplist_notifications(
    into: &mut Vec<JumpListNotification>, notifications: &[JumpListNotification],
) {
    for &notification in notifications {
        if !into.contains(&notification) {
            into.push(notification);
        }
    }
}

impl JumpListWorker {
    fn enqueue(&'static self, job: JumpListJob) {
        let Ok(mut queue) = self.queue.lock() else { return; };
        match &job {
            JumpListJob::PrewarmEntry { spec, notifications } => {
                if let Some((key, active)) = &mut queue.active {
                    if key.as_str() == spec.cache_key.as_str() {
                        merge_jumplist_notifications(active, notifications);
                        return;
                    }
                }
                for queued in &mut queue.jobs {
                    if let JumpListJob::PrewarmEntry { spec: pending, notifications: waiters } = queued {
                        if pending.cache_key == spec.cache_key {
                            merge_jumplist_notifications(waiters, notifications);
                            return;
                        }
                    }
                }
            }
            JumpListJob::WarmExeScanIndex => {
                if queue.jobs.iter().any(|job| matches!(job, JumpListJob::WarmExeScanIndex)) {
                    return;
                }
            }
        }

        if queue.jobs.len() >= JUMPLIST_QUEUE_CAP {
            let Some(index) = queue.jobs.iter()
                .position(|job| matches!(job, JumpListJob::PrewarmEntry { .. })) else { return; };
            queue.jobs.remove(index);
        }
        if !queue.started {
            let spawned = std::thread::Builder::new().name("batten-jumplist-worker".into())
                .spawn(move || self.run());
            if spawned.is_err() {
                return;
            }
            queue.started = true;
        }
        queue.jobs.push_back(job);
        self.wake.notify_one();
    }

    fn next_job(&self) -> Option<JumpListJob> {
        let queue = self.queue.lock().ok()?;
        let mut queue = self.wake.wait_while(queue, |queue| queue.jobs.is_empty()).ok()?;
        let mut job = queue.jobs.pop_front()?;
        if let JumpListJob::PrewarmEntry { spec, notifications } = &mut job {
            queue.active = Some((spec.cache_key.clone(), std::mem::take(notifications)));
        }
        Some(job)
    }

    fn run(&self) {
        let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        while let Some(job) = self.next_job() {
            match job {
                JumpListJob::PrewarmEntry { spec, .. } => {
                    loop {
                        let generation = JUMPLIST_CACHE_GENERATION.load(Ordering::Acquire);
                        let (sections, _) = load_jumplist_sections_from_spec(&spec, true);
                        if cache_sections(&spec.cache_key, sections, generation) {
                            break;
                        }
                    }
                    let active = self.queue.lock().ok().and_then(|mut queue| queue.active.take());
                    if let Some((_, notifications)) = active {
                        for notification in notifications {
                            notification.post();
                        }
                    }
                }
                JumpListJob::WarmExeScanIndex => {
                    if let Some(recent_dir) = recent_folder() {
                        warm_exe_scan_index(&recent_dir);
                    }
                }
            }
        }
        if com_hr.is_ok() {
            unsafe { CoUninitialize(); }
        }
    }
}

/// Looks up fresh sections in memory without reading destination files.
#[allow(dead_code)] // Wave 2 lookup API.
pub fn get_cached_jumplist_sections(entry: &TaskbarEntry, lang: Lang) -> Option<Vec<JumpListSection>> {
    let spec = JumpListLookupSpec::new(entry, lang);
    lookup_cached_sections(&spec.cache_key, JUMPLIST_CACHE_TTL, |entry| entry.sections.clone())
}

pub fn prewarm_jumplist_async(entry: &TaskbarEntry, lang: Lang) {
    prewarm_jumplist_with_notify_async(entry, lang, HWND::default(), 0);
}

/// Posts the supplied message when sections are ready, including on a fresh cache hit.
pub fn prewarm_jumplist_with_notify_async(
    entry: &TaskbarEntry, lang: Lang, notify_hwnd: HWND, notify_msg: u32,
) {
    let spec = JumpListLookupSpec::new(entry, lang);
    let notification = (!notify_hwnd.0.is_null() && notify_msg != 0).then_some(JumpListNotification {
        hwnd: notify_hwnd.0 as isize,
        msg: notify_msg,
    });
    if lookup_cached_sections(&spec.cache_key, JUMPLIST_CACHE_TTL / 2, |_| ()).is_some() {
        if let Some(notification) = notification {
            notification.post();
        }
        return;
    }
    jumplist_worker().enqueue(JumpListJob::PrewarmEntry {
        spec,
        notifications: notification.into_iter().collect(),
    });
}

#[allow(dead_code)] // Explicit invalidation API.
pub fn invalidate_jumplist_cache() {
    let mut cache = jumplist_cache().lock().unwrap_or_else(|err| err.into_inner());
    JUMPLIST_CACHE_GENERATION.fetch_add(1, Ordering::Release);
    cache.clear();
}

pub fn load_jumplist_sections(entry: &TaskbarEntry, lang: Lang) -> Vec<JumpListSection> {
    let spec = JumpListLookupSpec::new(entry, lang);
    if let Some(sections) = lookup_cached_sections(&spec.cache_key, JUMPLIST_CACHE_TTL, |entry| entry.sections.clone()) {
        return sections;
    }
    let generation = JUMPLIST_CACHE_GENERATION.load(Ordering::Acquire);
    let (sections, complete) = load_jumplist_sections_from_spec(&spec, false);
    if complete {
        cache_sections(&spec.cache_key, sections.clone(), generation);
    } else {
        prewarm_jumplist_async(entry, lang);
    }
    sections
}

fn load_jumplist_sections_from_spec(
    spec: &JumpListLookupSpec, allow_blocking_exe_scan: bool,
) -> (Vec<JumpListSection>, bool) {
    let Some(recent_dir) = recent_folder() else {
        return (Vec::new(), false);
    };
    let s = strings(spec.lang);
    let exe_path = &spec.exe_path;

    let cd_dir = recent_dir.join("CustomDestinations");
    let ad_dir = recent_dir.join("AutomaticDestinations");

    let mut chosen_cd: Option<PathBuf> = None;
    let mut chosen_ad: Option<PathBuf> = None;
    let mut seen_hashes = HashSet::new();

    for cand in &spec.candidates {
        let hash = jumplist_appid_hash(cand);
        if !seen_hashes.insert(hash.clone()) {
            continue;
        }
        let cd_path = cd_dir.join(format!("{hash}.customDestinations-ms"));
        let ad_path = ad_dir.join(format!("{hash}.automaticDestinations-ms"));
        let cd_ok = cd_path.exists();
        let ad_ok = ad_path.exists();
        if chosen_cd.is_none() && cd_ok {
            chosen_cd = Some(cd_path);
        }
        if chosen_ad.is_none() && ad_ok {
            chosen_ad = Some(ad_path);
        }
        if chosen_cd.is_some() && chosen_ad.is_some() {
            break;
        }
        // Once the highest-priority AppID hits at least one file, prefer keeping the same AppID's pair
        // unless this is a profile AUMID without custom tasks whose root hash may provide tasks below.
    }

    let mut complete = true;
    if chosen_cd.is_none() && chosen_ad.is_none() {
        let (hash, index_ready) = find_custom_hash_by_exe_scan(&recent_dir, exe_path, allow_blocking_exe_scan);
        complete = index_ready;
        if let Some(hash) = hash {
            let cd_path = cd_dir.join(format!("{hash}.customDestinations-ms"));
            let ad_path = ad_dir.join(format!("{hash}.automaticDestinations-ms"));
            if cd_path.exists() {
                chosen_cd = Some(cd_path);
            }
            if ad_path.exists() {
                chosen_ad = Some(ad_path);
            }
        }
    }

    let (auto_pinned, auto_recent) = if let Some(ad_path) = chosen_ad {
        load_automatic_destinations(&ad_path, exe_path)
    } else {
        (Vec::new(), Vec::new())
    };

    let custom_cats = if let Some(cd_path) = chosen_cd {
        if let Ok(bytes) = std::fs::read(&cd_path) {
            parse_custom_destinations_bytes(&bytes, exe_path, true)
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let mut sections: Vec<JumpListSection> = Vec::new();
    let mut total_items = 0usize;
    const MAX_TOTAL_ITEMS: usize = 16;

    let mut push_section = |title: String, mut items: Vec<JumpListItem>, max_in_sec: usize| {
        if items.is_empty() || total_items >= MAX_TOTAL_ITEMS {
            return;
        }
        let allow = max_in_sec.min(MAX_TOTAL_ITEMS - total_items);
        if allow == 0 {
            return;
        }
        items.truncate(allow);
        total_items += items.len();
        sections.push(JumpListSection { title, items });
    };

    if !auto_pinned.is_empty() {
        push_section(s.ctx_jump_pinned.to_string(), auto_pinned, 8);
    }

    let mut named_cats = Vec::new();
    let mut known_cats = Vec::new();
    let mut task_cats = Vec::new();
    let has_custom = !custom_cats.is_empty();
    for cat in custom_cats {
        match cat.kind {
            CustomCategoryKind::Custom(_) => named_cats.push(cat),
            CustomCategoryKind::Known(_) => known_cats.push(cat),
            CustomCategoryKind::Tasks => task_cats.push(cat),
        }
    }

    for cat in named_cats {
        let CustomCategoryKind::Custom(title) = cat.kind else {
            continue;
        };
        push_section(title, cat.items, 6);
    }

    for cat in known_cats {
        let CustomCategoryKind::Known(known_id) = cat.kind else {
            continue;
        };
        let (title, items) = match known_id {
            1 => (
                s.ctx_jump_frequent.to_string(),
                if cat.items.is_empty() {
                    auto_recent.clone()
                } else {
                    cat.items
                },
            ),
            2 => (
                s.ctx_jump_recent.to_string(),
                if cat.items.is_empty() {
                    auto_recent.clone()
                } else {
                    cat.items
                },
            ),
            _ => continue,
        };
        push_section(title, items, 6);
    }

    if !has_custom && !auto_recent.is_empty() {
        push_section(s.ctx_jump_recent.to_string(), auto_recent, 6);
    }

    for cat in task_cats {
        push_section(s.ctx_jump_tasks.to_string(), cat.items, 8);
    }

    (sections, complete)
}

pub fn launch_jumplist_item(item: &JumpListLaunch) {
    if !item.program.is_empty() {
        let prog = expand_env_vars(&item.program);
        let args = if item.args.trim().is_empty() {
            None
        } else {
            Some(item.args.as_str())
        };
        let _ = shell_open_deelevated(&prog, args);
    } else if item.is_folder && !item.target.is_empty() {
        if item.target.starts_with("::") || item.target.starts_with("shell:") {
            let _ = shell_open_deelevated("explorer.exe", Some(&item.target));
        } else {
            let _ = shell_open_deelevated(&item.target, None);
        }
    } else if !item.target.is_empty() {
        let target = expand_env_vars(&item.target);
        let _ = shell_open_deelevated(&target, None);
    } else if let Some(ref aumid) = item.aumid {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
            );
            if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
                &ApplicationActivationManager,
                None,
                CLSCTX_LOCAL_SERVER,
            ) {
                let aw = to_wide(aumid);
                let args_w = (!item.args.trim().is_empty()).then(|| to_wide(&item.args));
                let args_ptr = args_w
                    .as_ref()
                    .map(|v| PCWSTR(v.as_ptr()))
                    .unwrap_or_else(PCWSTR::null);
                let _ = mgr.ActivateApplication(PCWSTR(aw.as_ptr()), args_ptr, AO_NONE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup_entry(app_id: &str, exe: &str) -> TaskbarEntry {
        TaskbarEntry {
            key: "jumplist-cache-test".to_owned(),
            label: "Cache Test".to_owned(),
            pinned: Some(crate::taskbar::PinnedApp {
                id: "jumplist-cache-test".to_owned(),
                name: "Cache Test".to_owned(),
                lnk_path: PathBuf::new(),
                target_exe: exe.to_owned(),
                app_user_model_id: Some(app_id.to_owned()),
            }),
            windows: Vec::new(),
            icon_source: String::new(),
            icon_hwnd: 0,
            any_active: false,
            any_flashing: false,
        }
    }

    #[test]
    fn lookup_key_uses_case_insensitive_app_identity_and_language() {
        let entry = lookup_entry("Example.Cache", r"C:\JumpCacheTest\App.exe");
        let same = lookup_entry("example.cache", "c:/jumpcachetest/app.exe");
        let other = lookup_entry("Example.Other", r"C:\JumpCacheTest\App.exe");
        let english = JumpListLookupSpec::new(&entry, Lang::EnUs).cache_key;
        assert_eq!(english, JumpListLookupSpec::new(&same, Lang::EnUs).cache_key);
        assert_ne!(english, JumpListLookupSpec::new(&other, Lang::EnUs).cache_key);
        assert_ne!(english, JumpListLookupSpec::new(&entry, Lang::ZhCn).cache_key);
    }

    #[test]
    fn section_cache_hits_expires_and_invalidates_in_memory() {
        let entry = lookup_entry("Example.CacheApi", r"C:\JumpCacheTest\CacheApi.exe");
        let spec = JumpListLookupSpec::new(&entry, Lang::EnUs);
        let sections = vec![JumpListSection { title: "test".to_owned(), items: Vec::new() }];
        invalidate_jumplist_cache();
        assert_eq!(get_cached_jumplist_sections(&entry, Lang::EnUs), None);
        let generation = JUMPLIST_CACHE_GENERATION.load(Ordering::Acquire);
        assert!(cache_sections(&spec.cache_key, sections.clone(), generation));
        assert_eq!(get_cached_jumplist_sections(&entry, Lang::EnUs), Some(sections.clone()));
        assert_eq!(get_cached_jumplist_sections(&entry, Lang::ZhCn), None);

        assert_eq!(lookup_cached_sections(&spec.cache_key, Duration::ZERO, |_| ()), None);
        invalidate_jumplist_cache();
        assert!(!cache_sections(&spec.cache_key, sections, generation));
        assert_eq!(get_cached_jumplist_sections(&entry, Lang::EnUs), None);
    }

    fn build_test_shell_link(
        target: &str,
        args: &str,
        icon_loc: &str,
        icon_idx: i32,
        pkey_title: &str,
        is_separator: bool,
    ) -> Vec<u8> {
        let mut lnk = vec![0u8; 0x4C];
        lnk[0..4].copy_from_slice(&0x4Cu32.to_le_bytes());
        lnk[4..20].copy_from_slice(&[
            0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x46,
        ]);
        let mut flags = 0x80u32; // IsUnicode
        if !args.is_empty() {
            flags |= 0x20;
        }
        if !icon_loc.is_empty() {
            flags |= 0x40;
        }
        lnk[20..24].copy_from_slice(&flags.to_le_bytes());
        lnk[56..60].copy_from_slice(&icon_idx.to_le_bytes());

        let push_str = |buf: &mut Vec<u8>, s: &str| {
            let units: Vec<u16> = s.encode_utf16().collect();
            buf.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                buf.extend_from_slice(&u.to_le_bytes());
            }
        };
        if !args.is_empty() {
            push_str(&mut lnk, args);
        }
        if !icon_loc.is_empty() {
            push_str(&mut lnk, icon_loc);
        }

        if !target.is_empty() {
            let mut env_blk = vec![0u8; 788];
            env_blk[0..4].copy_from_slice(&788u32.to_le_bytes());
            env_blk[4..8].copy_from_slice(&0xA000_0001u32.to_le_bytes());
            let mut off = 268;
            for u in target.encode_utf16() {
                env_blk[off..off + 2].copy_from_slice(&u.to_le_bytes());
                off += 2;
            }
            lnk.extend_from_slice(&env_blk);
        }

        // PropertyStoreDataBlock (0xA0000009)
        let mut props_block = Vec::new();
        props_block.extend_from_slice(&0u32.to_le_bytes());
        props_block.extend_from_slice(&0xA000_0009u32.to_le_bytes());

        if !pkey_title.is_empty() {
            let mut st = Vec::new();
            st.extend_from_slice(&0u32.to_le_bytes());
            st.extend_from_slice(b"1SPS");
            st.extend_from_slice(&PKEY_TITLE_FMTID);
            let units: Vec<u16> = pkey_title.encode_utf16().chain(std::iter::once(0)).collect();
            let vsz = (17 + units.len() * 2) as u32;
            st.extend_from_slice(&vsz.to_le_bytes());
            st.extend_from_slice(&2u32.to_le_bytes());
            st.push(0);
            st.extend_from_slice(&31u16.to_le_bytes());
            st.extend_from_slice(&0u16.to_le_bytes());
            st.extend_from_slice(&(units.len() as u32).to_le_bytes());
            for u in units {
                st.extend_from_slice(&u.to_le_bytes());
            }
            let st_len = st.len() as u32;
            st[0..4].copy_from_slice(&st_len.to_le_bytes());
            props_block.extend_from_slice(&st);
        }

        if is_separator {
            let mut st = Vec::new();
            st.extend_from_slice(&0u32.to_le_bytes());
            st.extend_from_slice(b"1SPS");
            st.extend_from_slice(&PKEY_APPMODEL_FMTID);
            st.extend_from_slice(&15u32.to_le_bytes());
            st.extend_from_slice(&6u32.to_le_bytes());
            st.push(0);
            st.extend_from_slice(&11u16.to_le_bytes());
            st.extend_from_slice(&0u16.to_le_bytes());
            st.extend_from_slice(&0xFFFFu16.to_le_bytes());
            let st_len = st.len() as u32;
            st[0..4].copy_from_slice(&st_len.to_le_bytes());
            props_block.extend_from_slice(&st);
        }

        props_block.extend_from_slice(&0u32.to_le_bytes());
        let blk_len = props_block.len() as u32;
        props_block[0..4].copy_from_slice(&blk_len.to_le_bytes());
        lnk.extend_from_slice(&props_block);
        lnk
    }

    #[test]
    fn jumplist_crc64_matches_known_windows_app_ids() {
        assert_eq!(jumplist_appid_hash("Chrome"), "5d696d521de238c3");
        assert_eq!(
            jumplist_appid_hash("Microsoft.Windows.Explorer"),
            "f01b4d95cf55d32a"
        );
        assert_eq!(
            jumplist_appid_hash("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            "16f2f0042ddbe0e8"
        );
        assert_eq!(jumplist_appid_hash("MSEdge"), "ccba5a5986c77e43");
    }

    #[test]
    fn parse_shell_link_extracts_pkey_title_args_icon_index_and_separator() {
        let bytes = build_test_shell_link(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "--incognito",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            7,
            "打开新的无痕式窗口(I)",
            false,
        );
        let parsed = parse_shell_link_bytes(&bytes).expect("parse lnk");
        assert_eq!(parsed.args, "--incognito");
        assert_eq!(parsed.icon_index, 7);
        assert_eq!(parsed.pkey_title, "打开新的无痕式窗口(I)");
        assert!(!parsed.is_separator);

        let sep_bytes = build_test_shell_link("", "", "", 0, "", true);
        let sep = parse_shell_link_bytes(&sep_bytes).expect("parse separator lnk");
        assert!(sep.is_separator);
    }

    #[test]
    fn parse_custom_destinations_parses_tasks_and_custom_categories() {
        const CLSID: [u8; 16] = [
            0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x46,
        ];
        let lnk1 = build_test_shell_link(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            0,
            "打开新的窗口(N)",
            false,
        );
        let lnk2 = build_test_shell_link(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "--incognito",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            7,
            "打开新的无痕式窗口(I)",
            false,
        );
        let sep = build_test_shell_link("", "", "", 0, "", true);
        let lnk_recent = build_test_shell_link(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "https://example.com",
            "",
            0,
            "Example Tab",
            false,
        );

        let mut raw = Vec::new();
        raw.extend_from_slice(&2u32.to_le_bytes()); // version
        raw.extend_from_slice(&2u32.to_le_bytes()); // category count
        raw.extend_from_slice(&0u32.to_le_bytes()); // reserved

        // Category 1: Tasks (type 2)
        raw.extend_from_slice(&2u32.to_le_bytes());
        raw.extend_from_slice(&3u32.to_le_bytes());
        raw.extend_from_slice(&CLSID);
        raw.extend_from_slice(&lnk1);
        raw.extend_from_slice(&CLSID);
        raw.extend_from_slice(&sep);
        raw.extend_from_slice(&CLSID);
        raw.extend_from_slice(&lnk2);
        raw.extend_from_slice(&0xBABF_FBABu32.to_le_bytes());

        // Category 2: Custom (type 0)
        raw.extend_from_slice(&0u32.to_le_bytes());
        let cat_title: Vec<u16> = "最近关闭的标签页".encode_utf16().collect();
        raw.extend_from_slice(&(cat_title.len() as u16).to_le_bytes());
        for u in cat_title {
            raw.extend_from_slice(&u.to_le_bytes());
        }
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&CLSID);
        raw.extend_from_slice(&lnk_recent);
        raw.extend_from_slice(&0xBABF_FBABu32.to_le_bytes());

        let cats = parse_custom_destinations_bytes(&raw, "", false);
        assert_eq!(cats.len(), 2);
        assert!(matches!(cats[0].kind, CustomCategoryKind::Tasks));
        assert_eq!(cats[0].items.len(), 2);
        assert_eq!(cats[0].items[0].title, "打开新的窗口(N)");
        assert_eq!(cats[0].items[0].icon_index, 0);
        assert_eq!(cats[0].items[1].title, "打开新的无痕式窗口(I)");
        assert_eq!(cats[0].items[1].icon_index, 7);
        assert_eq!(cats[0].items[1].launch.args, "--incognito");
        assert!(matches!(cats[1].kind, CustomCategoryKind::Custom(ref t) if t == "最近关闭的标签页"));
        assert_eq!(cats[1].items.len(), 1);
        assert_eq!(cats[1].items[0].title, "Example Tab");
    }

    #[test]
    fn parse_dest_list_v6_keeps_slot_zero_pinned_and_separates_unpinned() {
        let mut raw = vec![0u8; 32];
        raw[0..4].copy_from_slice(&6u32.to_le_bytes());
        raw[4..8].copy_from_slice(&2u32.to_le_bytes());
        raw[8..12].copy_from_slice(&1u32.to_le_bytes());

        let push_entry = |buf: &mut Vec<u8>, id: u64, ts: u64, pin: i32, path: &str, extra: u32| {
            let start = buf.len();
            buf.resize(start + 130, 0);
            buf[start + 88..start + 96].copy_from_slice(&id.to_le_bytes());
            buf[start + 100..start + 108].copy_from_slice(&ts.to_le_bytes());
            buf[start + 108..start + 112].copy_from_slice(&pin.to_le_bytes());
            let units: Vec<u16> = path.encode_utf16().collect();
            buf[start + 128..start + 130].copy_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                buf.extend_from_slice(&u.to_le_bytes());
            }
            buf.extend_from_slice(&extra.to_le_bytes());
            if extra > 0 {
                buf.resize(buf.len() + extra as usize, 0xAA);
            }
        };

        push_entry(&mut raw, 0x10, 1000, 0, r"C:\PinnedZero", 8);
        push_entry(&mut raw, 0x11, 2000, -1, r"C:\RecentFile.txt", 0);

        let entries = parse_dest_list_bytes(&raw);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].entry_id, 0x10);
        assert_eq!(entries[0].pin_pos, 0);
        assert_eq!(entries[0].path, r"C:\PinnedZero");
        assert_eq!(entries[1].entry_id, 0x11);
        assert_eq!(entries[1].pin_pos, -1);
        assert_eq!(entries[1].path, r"C:\RecentFile.txt");
    }

    #[test]
    fn expand_env_vars_and_remote_path_checks_work() {
        let key = "BATTEN_TEST_ENV_PATH";
        std::env::set_var(key, r"D:\TestFolder");
        assert_eq!(
            expand_env_vars(r"%BATTEN_TEST_ENV_PATH%\app.exe"),
            r"D:\TestFolder\app.exe"
        );
        std::env::remove_var(key);
        assert_eq!(
            expand_env_vars(r"%BATTEN_MISSING_VAR_XYZ%\x"),
            r"%BATTEN_MISSING_VAR_XYZ%\x"
        );
        assert!(is_remote_path(r"\\server\share\file.txt"));
        assert!(is_remote_path(r"\\?\UNC\server\share"));
        assert!(!is_remote_path(r"C:\Windows\System32"));
    }
}
