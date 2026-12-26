use super::*;

#[derive(Hash, PartialEq, Eq)]
pub(super) struct ImeIdentityKey {
    pub(super) profile_type: u32,
    pub(super) lang_id: u16,
    pub(super) clsid: GUID,
    pub(super) guid_profile: GUID,
    pub(super) hkl: isize,
}

pub(super) fn profile_identity_key(p: &ImeProfileInfo) -> ImeIdentityKey {
    if p.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR {
        ImeIdentityKey {
            profile_type: p.dw_profile_type,
            lang_id: p.lang_id,
            clsid: p.clsid,
            guid_profile: p.guid_profile,
            hkl: 0,
        }
    } else {
        ImeIdentityKey {
            profile_type: p.dw_profile_type,
            lang_id: p.lang_id,
            clsid: GUID::zeroed(),
            guid_profile: GUID::zeroed(),
            hkl: p.hkl,
        }
    }
}

pub(super) fn fallback_ime_desc(lang_id: u16, is_tip: bool) -> String {
    if !is_tip {
        match lang_id & 0x03FF {
            0x04 => "中文(美式键盘)".to_string(),
            0x09 => "English (US Keyboard)".to_string(),
            _ => format!("Keyboard (0x{lang_id:04X})"),
        }
    } else if (lang_id & 0x03FF) == 0x04 {
        "中文输入法".to_string()
    } else {
        format!("Input Method (0x{lang_id:04X})")
    }
}

pub(super) fn read_hkcu_tip_enable_override(lang_id: u16, clsid: &GUID, profile: &GUID) -> Option<bool> {
    let clsid_s = guid_to_braced_str(clsid);
    let prof_s = guid_to_braced_str(profile);
    let sub = format!(
        "Software\\Microsoft\\CTF\\TIP\\{clsid_s}\\LanguageProfile\\0x{lang_id:08X}\\{prof_s}"
    );
    let sub_w = to_wide(&sub);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let val_w = to_wide("Enable");
        let mut en: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let mut ty = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut en as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok.then_some(en != 0)
    }
}

pub fn ime_profile_order_key(prof: &ImeProfileInfo) -> String {
    if prof.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR && prof.clsid != GUID::zeroed() {
        format!(
            "tip:{:04X}:{}{}",
            prof.lang_id,
            guid_to_braced_str(&prof.clsid),
            guid_to_braced_str(&prof.guid_profile)
        )
    } else {
        let klid = ((prof.hkl as usize) & 0xFFFF_FFFF) as u32;
        let klid = if klid != 0 { klid } else { prof.lang_id as u32 };
        format!("kbd:{:04X}:{:08X}", prof.lang_id, klid)
    }
}

pub(super) fn read_user_profile_tip_ranks() -> (HashSet<u16>, HashMap<ImeIdentityKey, u32>) {
    let mut langs = HashSet::new();
    let mut ranks = HashMap::new();
    unsafe {
        let cnt = GetKeyboardLayoutList(None);
        if cnt > 0 {
            let mut hkls = vec![HKL::default(); cnt as usize];
            let got = GetKeyboardLayoutList(Some(&mut hkls));
            for hkl in hkls.into_iter().take(got.max(0) as usize) {
                let lid = (hkl.0 as usize & 0xFFFF) as u16;
                if lid != 0 {
                    langs.insert(lid);
                }
            }
        }
        let root_w = to_wide("Control Panel\\International\\User Profile");
        let mut hroot = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(root_w.as_ptr()), 0, KEY_READ, &mut hroot).is_ok() {
            let mut lang_order_map: HashMap<String, u32> = HashMap::new();
            let langs_val_w = to_wide("Languages");
            let mut multi_buf = [0u16; 1024];
            let mut multi_sz = (multi_buf.len() * 2) as u32;
            let mut multi_ty = REG_MULTI_SZ;
            if RegQueryValueExW(
                hroot,
                PCWSTR(langs_val_w.as_ptr()),
                None,
                Some(&mut multi_ty),
                Some(multi_buf.as_mut_ptr() as *mut u8),
                Some(&mut multi_sz),
            )
            .is_ok()
                && multi_ty == REG_MULTI_SZ
            {
                let wchar_len = ((multi_sz as usize) / 2).min(multi_buf.len());
                let mut lidx = 0u32;
                for tag_slice in multi_buf[..wchar_len].split(|&c| c == 0) {
                    if tag_slice.is_empty() {
                        continue;
                    }
                    let tag = String::from_utf16_lossy(tag_slice).trim().to_ascii_lowercase();
                    if !tag.is_empty() {
                        lang_order_map.entry(tag).or_insert_with(|| {
                            let cur = lidx;
                            lidx = lidx.saturating_add(1);
                            cur
                        });
                    }
                }
            }

            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 128];
                let mut name_len = name_buf.len() as u32;
                let r = RegEnumKeyExW(
                    hroot,
                    idx,
                    windows::core::PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    windows::core::PWSTR::null(),
                    None,
                    None,
                );
                if r != windows::Win32::Foundation::ERROR_SUCCESS {
                    break;
                }
                idx += 1;
                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let lang_idx = lang_order_map
                    .get(&sub_name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0xFFFE);
                let sub_w = to_wide(&sub_name);
                let mut hsub = Default::default();
                if RegOpenKeyExW(hroot, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hsub).is_ok() {
                    let mut v_idx = 0u32;
                    loop {
                        let mut v_buf = [0u16; 256];
                        let mut v_len = v_buf.len() as u32;
                        let mut rank_dw: u32 = 0;
                        let mut rsz = std::mem::size_of::<u32>() as u32;
                        let mut rty = REG_DWORD;
                        let vr = RegEnumValueW(
                            hsub,
                            v_idx,
                            windows::core::PWSTR(v_buf.as_mut_ptr()),
                            &mut v_len,
                            None,
                            Some(&mut rty.0),
                            Some(&mut rank_dw as *mut u32 as *mut u8),
                            Some(&mut rsz),
                        );
                        if vr != windows::Win32::Foundation::ERROR_SUCCESS {
                            break;
                        }
                        v_idx += 1;
                        let combined_rank = ((lang_idx.min(0xFFFE)) << 16) | (rank_dw.min(0xFFFF));
                        let vname = String::from_utf16_lossy(&v_buf[..v_len as usize]);
                        if let Some((hex_id, rest)) = vname.split_once(':') {
                            if hex_id.len() == 4 {
                                if let Ok(lid) = u16::from_str_radix(hex_id, 16) {
                                    langs.insert(lid);
                                    if rest.len() >= 76 && rest.starts_with('{') {
                                        if let (Some(c), Some(p)) = (
                                            parse_braced_guid(&rest[..38]),
                                            parse_braced_guid(&rest[38..76]),
                                        ) {
                                            ranks.insert(
                                                ImeIdentityKey {
                                                    profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                                                    lang_id: lid,
                                                    clsid: c,
                                                    guid_profile: p,
                                                    hkl: 0,
                                                },
                                                combined_rank,
                                            );
                                        }
                                    } else if rest.len() == 8 {
                                        if let Ok(klid) = u32::from_str_radix(rest, 16) {
                                            ranks.insert(
                                                ImeIdentityKey {
                                                    profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                                                    lang_id: lid,
                                                    clsid: GUID::zeroed(),
                                                    guid_profile: GUID::zeroed(),
                                                    hkl: (((klid & 0xFFFF) << 16) | (lid as u32))
                                                        as isize,
                                                },
                                                combined_rank,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let _ = RegCloseKey(hsub);
                }
            }
            let _ = RegCloseKey(hroot);
        }
    }
    (langs, ranks)
}

pub(super) fn enum_reg_subkeys(root: windows::Win32::System::Registry::HKEY, sub: &str) -> Vec<String> {
    let mut out = Vec::new();
    let sub_w = to_wide(sub);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return out;
        }
        let mut idx = 0u32;
        loop {
            let mut buf = [0u16; 128];
            let mut len = buf.len() as u32;
            let r = RegEnumKeyExW(
                hkey,
                idx,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if r != windows::Win32::Foundation::ERROR_SUCCESS {
                break;
            }
            idx += 1;
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(hkey);
    }
    out
}

pub fn sort_and_dedup_ime_profiles(
    items: Vec<(ImeProfileInfo, Option<u32>)>,
) -> Vec<ImeProfileInfo> {
    let mut best: HashMap<ImeIdentityKey, (ImeProfileInfo, Option<u32>)> = HashMap::new();
    for (p, rank) in items {
        let k = profile_identity_key(&p);
        match best.get_mut(&k) {
            Some((existing, ex_rank)) => {
                existing.is_active |= p.is_active;
                existing.enabled |= p.enabled;
                existing.is_default |= p.is_default;
                if existing.icon_file.is_empty() && !p.icon_file.is_empty() {
                    existing.icon_file = p.icon_file;
                    existing.icon_index = p.icon_index;
                }
                if existing.hkl == 0 && p.hkl != 0 {
                    existing.hkl = p.hkl;
                }
                if ex_rank.is_none() {
                    *ex_rank = rank;
                }
            }
            None => {
                best.insert(k, (p, rank));
            }
        }
    }
    let mut list: Vec<(ImeProfileInfo, Option<u32>)> = best.into_values().collect();
    list.sort_by(|(a, ra), (b, rb)| {
        b.enabled
            .cmp(&a.enabled)
            .then_with(|| ra.unwrap_or(u32::MAX).cmp(&rb.unwrap_or(u32::MAX)))
            .then_with(|| a.lang_id.cmp(&b.lang_id))
            .then_with(|| a.description.to_lowercase().cmp(&b.description.to_lowercase()))
            .then_with(|| ime_profile_order_key(a).cmp(&ime_profile_order_key(b)))
    });
    list.into_iter().map(|(p, _)| p).collect()
}

pub fn apply_custom_ime_order(profiles: &mut [ImeProfileInfo], custom_order: &[String]) {
    if custom_order.is_empty() || profiles.len() <= 1 {
        return;
    }
    let pos_map: HashMap<&str, usize> = custom_order
        .iter()
        .enumerate()
        .map(|(idx, key)| (key.as_str(), idx))
        .collect();
    profiles.sort_by(|a, b| {
        let ka = ime_profile_order_key(a);
        let kb = ime_profile_order_key(b);
        let pa = pos_map.get(ka.as_str()).copied().unwrap_or(usize::MAX);
        let pb = pos_map.get(kb.as_str()).copied().unwrap_or(usize::MAX);
        b.enabled.cmp(&a.enabled).then_with(|| pa.cmp(&pb))
    });
}

pub fn reorder_ime_profile_in_order(
    profiles: &[ImeProfileInfo],
    current_order: &[String],
    from_idx: usize,
    to_idx: usize,
) -> Option<Vec<String>> {
    let enabled_cnt = profiles.iter().filter(|p| p.enabled).count();
    if enabled_cnt < 2
        || from_idx >= enabled_cnt
        || to_idx >= enabled_cnt
        || from_idx == to_idx
        || !profiles.get(from_idx)?.enabled
    {
        return None;
    }
    let mut keys: Vec<String> = profiles[..enabled_cnt]
        .iter()
        .map(ime_profile_order_key)
        .collect();
    let moved = keys.remove(from_idx);
    keys.insert(to_idx, moved);
    for saved in current_order {
        if !keys.contains(saved) {
            keys.push(saved.clone());
        }
    }
    Some(keys)
}

pub fn move_ime_profile_in_order(
    profiles: &[ImeProfileInfo],
    current_order: &[String],
    target_idx: usize,
    delta: isize,
) -> Option<Vec<String>> {
    let enabled_cnt = profiles.iter().filter(|p| p.enabled).count();
    let next_idx = target_idx as isize + delta;
    if next_idx < 0 || next_idx >= enabled_cnt as isize {
        return None;
    }
    reorder_ime_profile_in_order(profiles, current_order, target_idx, next_idx as usize)
}

pub fn should_include_ime_profile(
    lang_id: u16,
    enabled: bool,
    allowed_langs: &HashSet<u16>,
) -> bool {
    if lang_id == 0 {
        return false;
    }
    if enabled {
        return true;
    }
    allowed_langs.contains(&lang_id)
}

pub fn enumerate_all_installed_ime_profiles() -> Vec<ImeProfileInfo> {
    let (user_langs, ranks) = read_user_profile_tip_ranks();
    let mut collected: Vec<(ImeProfileInfo, Option<u32>)> = Vec::new();

    unsafe {
        if let Ok(mgr) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            let mut active = TF_INPUTPROCESSORPROFILE::default();
            let has_active = mgr.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active).is_ok();
            let mut allowed_langs = user_langs.clone();
            if has_active && active.langid != 0 {
                allowed_langs.insert(active.langid);
            }
            if allowed_langs.is_empty() {
                allowed_langs.insert(0x0804);
                allowed_langs.insert(0x0409);
            }

            if let Ok(enumerator) = mgr.EnumProfiles(0) {
                let mut buf = [TF_INPUTPROCESSORPROFILE::default(); 32];
                let mut fetched = 0u32;
                while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
                    for prof in &buf[..fetched as usize] {
                        if prof.catid != GUID_TFCAT_TIP_KEYBOARD && prof.catid != GUID::zeroed() {
                            continue;
                        }
                        if prof.clsid == GUID_CORRECTION_WIDGET_CLSID {
                            continue;
                        }
                        let is_active = has_active
                            && prof.langid == active.langid
                            && prof.clsid == active.clsid
                            && prof.guidProfile == active.guidProfile;
                        let key = ImeIdentityKey {
                            profile_type: prof.dwProfileType,
                            lang_id: prof.langid,
                            clsid: if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                                prof.clsid
                            } else {
                                GUID::zeroed()
                            },
                            guid_profile: if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                                prof.guidProfile
                            } else {
                                GUID::zeroed()
                            },
                            hkl: if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                                0
                            } else {
                                prof.hkl.0 as isize
                            },
                        };
                        let rank = ranks.get(&key).copied();
                        let enabled = is_active
                            || rank.is_some()
                            || (prof.dwFlags & (TF_IPP_FLAG_ENABLED | TF_IPP_FLAG_ACTIVE)) != 0;
                        if !should_include_ime_profile(prof.langid, enabled, &allowed_langs) {
                            continue;
                        }
                        if !enabled
                            && (prof.dwFlags & TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR) != 0
                        {
                            continue;
                        }
                        let reg = if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                            read_tip_registry_info(prof.langid, &prof.clsid, &prof.guidProfile)
                        } else {
                            None
                        };
                        let desc = reg
                            .as_ref()
                            .map(|r| r.0.clone())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| {
                                fallback_ime_desc(
                                    prof.langid,
                                    prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR,
                                )
                            });
                        let (icon_file, icon_index) = reg
                            .map(|r| (r.1, r.2))
                            .unwrap_or_else(|| (String::new(), 0));
                        collected.push((
                            ImeProfileInfo {
                                description: desc,
                                icon_file,
                                icon_index,
                                dw_profile_type: prof.dwProfileType,
                                lang_id: prof.langid,
                                clsid: prof.clsid,
                                guid_profile: prof.guidProfile,
                                hkl: prof.hkl.0 as isize,
                                is_active,
                                enabled,
                                is_default: false,
                            },
                            rank,
                        ));
                    }
                    fetched = 0;
                }
            }

            // Also merge User Profile active TIP & keyboard layout entries & HKLM installed TIPs so 3rd-party IMEs
            // (e.g. Qingjian / Doubao / Metasequoia / MS Pinyin / Wubi) are never missed even if EnumProfiles omits them.
            for (k, &rank) in &ranks {
                if k.profile_type == TF_PROFILETYPE_INPUTPROCESSOR {
                    let is_active = has_active
                        && k.lang_id == active.langid
                        && k.clsid == active.clsid
                        && k.guid_profile == active.guidProfile;
                    let reg = read_tip_registry_info(k.lang_id, &k.clsid, &k.guid_profile);
                    let desc = reg
                        .as_ref()
                        .map(|r| r.0.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| fallback_ime_desc(k.lang_id, true));
                    let (icon_file, icon_index) = reg
                        .map(|r| (r.1, r.2))
                        .unwrap_or_else(|| (String::new(), 0));
                    collected.push((
                        ImeProfileInfo {
                            description: desc,
                            icon_file,
                            icon_index,
                            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                            lang_id: k.lang_id,
                            clsid: k.clsid,
                            guid_profile: k.guid_profile,
                            hkl: 0,
                            is_active,
                            enabled: true,
                            is_default: false,
                        },
                        Some(rank),
                    ));
                } else if k.profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT && k.lang_id != 0 {
                    let is_active = has_active
                        && active.dwProfileType == TF_PROFILETYPE_KEYBOARDLAYOUT
                        && active.langid == k.lang_id
                        && (active.hkl.0 as isize) == k.hkl;
                    collected.push((
                        ImeProfileInfo {
                            description: fallback_ime_desc(k.lang_id, false),
                            icon_file: String::new(),
                            icon_index: 0,
                            dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                            lang_id: k.lang_id,
                            clsid: GUID::zeroed(),
                            guid_profile: GUID::zeroed(),
                            hkl: k.hkl,
                            is_active,
                            enabled: true,
                            is_default: false,
                        },
                        Some(rank),
                    ));
                }
            }

            let target_langs: Vec<u16> = allowed_langs.into_iter().filter(|&lid| lid != 0).collect();
            for clsid_str in enum_reg_subkeys(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\CTF\\TIP") {
                let Some(clsid) = parse_braced_guid(&clsid_str) else {
                    continue;
                };
                if clsid == GUID_CORRECTION_WIDGET_CLSID {
                    continue;
                }
                for &lid in &target_langs {
                    let lp_path = format!(
                        "SOFTWARE\\Microsoft\\CTF\\TIP\\{clsid_str}\\LanguageProfile\\0x{lid:08X}"
                    );
                    for prof_str in enum_reg_subkeys(HKEY_LOCAL_MACHINE, &lp_path) {
                        let Some(guid_profile) = parse_braced_guid(&prof_str) else {
                            continue;
                        };
                        let Some((desc, icon_file, icon_index)) =
                            read_tip_registry_info(lid, &clsid, &guid_profile)
                        else {
                            continue;
                        };
                        if desc.trim().is_empty() {
                            continue;
                        }
                        let key = ImeIdentityKey {
                            profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                            lang_id: lid,
                            clsid,
                            guid_profile,
                            hkl: 0,
                        };
                        let rank = ranks.get(&key).copied();
                        let is_active = has_active
                            && lid == active.langid
                            && clsid == active.clsid
                            && guid_profile == active.guidProfile;
                        let cu_en = read_hkcu_tip_enable_override(lid, &clsid, &guid_profile);
                        let enabled = is_active || rank.is_some() || cu_en == Some(true);
                        collected.push((
                            ImeProfileInfo {
                                description: desc,
                                icon_file,
                                icon_index,
                                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                                lang_id: lid,
                                clsid,
                                guid_profile,
                                hkl: 0,
                                is_active,
                                enabled,
                                is_default: false,
                            },
                            rank,
                        ));
                    }
                }
            }
        }
    }

    // Keep standard English (US Keyboard) visible as a disabled item after disabling so the user can
    // re-enable it from Settings without pulling unrelated 0x0409 layouts (Dvorak/Colemak) into the list.
    let has_en_us = collected.iter().any(|(p, _)| {
        p.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT
            && p.lang_id == 0x0409
            && ((p.hkl as usize) & 0xFFFF_FFFF) == 0x0409_0409
    });
    if !has_en_us {
        collected.push((
            ImeProfileInfo {
                description: fallback_ime_desc(0x0409, false),
                icon_file: String::new(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                lang_id: 0x0409,
                clsid: GUID::zeroed(),
                guid_profile: GUID::zeroed(),
                hkl: 0x0409_0409,
                is_active: false,
                enabled: false,
                is_default: false,
            },
            None,
        ));
    }

    let mut sorted = sort_and_dedup_ime_profiles(collected);
    let snap_opt = load_last_input_switch_snapshot()
        .filter(InputSwitchSnapshot::is_meaningful)
        .or_else(|| {
            if IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) == 0 {
                InputSwitchClient::new(false)
                    .and_then(|sw| sw.get_current_profile())
                    .filter(InputSwitchSnapshot::is_meaningful)
            } else {
                None
            }
        });
    if let Some(snap) = snap_opt {
        apply_input_switch_active_profile(&mut sorted, &snap);
    }
    if let Some(default_tip) = get_default_ime_override() {
        for p in &mut sorted {
            p.is_default = tip_profile_matches_override(p, &default_tip);
        }
    }
    sorted
}

pub fn enumerate_all_installed_ime_profiles_ordered(custom_order: &[String]) -> Vec<ImeProfileInfo> {
    let mut list = enumerate_all_installed_ime_profiles();
    apply_custom_ime_order(&mut list, custom_order);
    list
}

pub fn enumerate_enabled_ime_profiles_ordered(custom_order: &[String]) -> Vec<ImeProfileInfo> {
    enumerate_all_installed_ime_profiles_ordered(custom_order)
        .into_iter()
        .filter(|p| p.enabled)
        .collect()
}

pub fn is_ime_hidden_in_win_space(prof: &ImeProfileInfo, hidden_keys: &[String]) -> bool {
    if hidden_keys.is_empty() {
        return false;
    }
    let key = ime_profile_order_key(prof);
    hidden_keys.iter().any(|k| k.trim().eq_ignore_ascii_case(&key))
}

pub fn set_ime_hidden_in_win_space(
    hidden_keys: &mut Vec<String>,
    prof: &ImeProfileInfo,
    hidden: bool,
) -> bool {
    let key = ime_profile_order_key(prof);
    let had = hidden_keys.iter().any(|k| k.trim().eq_ignore_ascii_case(&key));
    if hidden {
        if had {
            return false;
        }
        hidden_keys.push(key);
        true
    } else if had {
        hidden_keys.retain(|k| !k.trim().eq_ignore_ascii_case(&key));
        true
    } else {
        false
    }
}

pub fn filter_win_space_ime_profiles(
    enabled_profiles: Vec<ImeProfileInfo>,
    hidden_keys: &[String],
) -> Vec<ImeProfileInfo> {
    if hidden_keys.is_empty() || enabled_profiles.len() <= 1 {
        return enabled_profiles;
    }
    let filtered: Vec<ImeProfileInfo> = enabled_profiles
        .iter()
        .filter(|p| !is_ime_hidden_in_win_space(p, hidden_keys))
        .cloned()
        .collect();
    if filtered.is_empty() {
        enabled_profiles
    } else {
        filtered
    }
}

pub fn enumerate_win_space_ime_profiles_ordered(
    custom_order: &[String],
    hidden_keys: &[String],
) -> Vec<ImeProfileInfo> {
    filter_win_space_ime_profiles(enumerate_enabled_ime_profiles_ordered(custom_order), hidden_keys)
}

pub fn enumerate_enabled_ime_profiles() -> Vec<ImeProfileInfo> {
    enumerate_all_installed_ime_profiles()
        .into_iter()
        .filter(|p| p.enabled)
        .collect()
}

pub fn enumerate_ime_profiles() -> Vec<ImeProfileInfo> {
    enumerate_enabled_ime_profiles()
}

pub fn enumerate_ime_profiles_filtered(include_disabled: bool) -> Vec<ImeProfileInfo> {
    if include_disabled {
        enumerate_all_installed_ime_profiles()
    } else {
        enumerate_enabled_ime_profiles()
    }
}

pub fn enumerate_ime_profiles_filtered_ordered(
    include_disabled: bool,
    custom_order: &[String],
) -> Vec<ImeProfileInfo> {
    if include_disabled {
        enumerate_all_installed_ime_profiles_ordered(custom_order)
    } else {
        enumerate_enabled_ime_profiles_ordered(custom_order)
    }
}

pub fn set_ime_profile_enabled(prof: &ImeProfileInfo, enable: bool) -> bool {
    if prof.lang_id == 0 {
        return false;
    }
    let mut remaining: Vec<ImeProfileInfo> = Vec::new();
    if !enable {
        let cur_enabled = enumerate_enabled_ime_profiles();
        let target_k = profile_identity_key(prof);
        remaining = cur_enabled
            .iter()
            .filter(|p| profile_identity_key(p) != target_k)
            .cloned()
            .collect();
        if remaining.is_empty() {
            return false;
        }
        let target_active = prof.is_active
            || cur_enabled
                .iter()
                .any(|p| p.is_active && profile_identity_key(p) == target_k);
        if target_active {
            let _ = activate_ime_profile(&remaining[0]);
        }
    }

    let ilot_ok = format_tip_profile_string(prof)
        .map(|s| call_install_layout_or_tip(&s, if enable { 0 } else { ILOT_UNINSTALL }))
        .unwrap_or(false);

    let mut com_ok = false;
    if prof.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR && prof.clsid != GUID::zeroed() {
        unsafe {
            if let Ok(mgr) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            ) {
                if let Ok(profiles) = mgr.cast::<ITfInputProcessorProfiles>() {
                    com_ok = profiles
                        .EnableLanguageProfile(
                            &prof.clsid,
                            prof.lang_id,
                            &prof.guid_profile,
                            BOOL::from(enable),
                        )
                        .is_ok();
                }
            }
        }
    }

    let mut kbd_ok = false;
    if prof.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT {
        if enable {
            if !ilot_ok {
                let klid_w = to_wide(&hkl_to_klid(prof.hkl, prof.lang_id));
                unsafe {
                    kbd_ok = LoadKeyboardLayoutW(
                        PCWSTR(klid_w.as_ptr()),
                        ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0),
                    )
                    .is_ok();
                }
            }
        } else {
            let other_uses_same_lang = remaining.iter().any(|p| p.lang_id == prof.lang_id);
            if !other_uses_same_lang && prof.hkl != 0 {
                unsafe {
                    let target_hkl = HKL(prof.hkl as *mut _);
                    let loaded_cnt = GetKeyboardLayoutList(None);
                    let mut still_loaded = !ilot_ok;
                    if !still_loaded && loaded_cnt > 0 {
                        let mut hkls = vec![HKL::default(); loaded_cnt as usize];
                        let n = GetKeyboardLayoutList(Some(&mut hkls)) as usize;
                        still_loaded = hkls[..n].iter().any(|h| h.0 == target_hkl.0);
                    }
                    if still_loaded {
                        let unloaded = UnloadKeyboardLayout(target_hkl).is_ok();
                        if !ilot_ok {
                            kbd_ok = unloaded;
                        }
                    }
                }
            }
        }
    }

    let ok = ilot_ok || com_ok || kbd_ok;
    if ok && !enable {
        if let Some(ov) = get_default_ime_override() {
            if tip_profile_matches_override(prof, &ov) {
                let _ = clear_default_ime_override();
            }
        }
    }
    ok
}

pub fn restore_external_foreground_for_ime_switch(target_fg: Option<HWND>) -> bool {
    let Some(target) = target_fg else {
        return false;
    };
    if target.0.is_null() {
        return false;
    }
    unsafe {
        if !IsWindow(target).as_bool() || !IsWindowVisible(target).as_bool() {
            return false;
        }
        let self_pid = GetCurrentProcessId();
        let mut target_pid = 0u32;
        let _ = GetWindowThreadProcessId(target, Some(&mut target_pid));
        if target_pid == self_pid {
            return false;
        }
        let cur = GetForegroundWindow();
        let allow_restore = if cur.0.is_null() {
            true
        } else {
            let mut cur_pid = 0u32;
            let _ = GetWindowThreadProcessId(cur, Some(&mut cur_pid));
            if cur_pid != self_pid {
                false
            } else {
                let mut cls = [0u16; 96];
                let clen = GetClassNameW(cur, &mut cls).max(0) as usize;
                let cname = String::from_utf16_lossy(&cls[..clen]);
                !matches!(
                    cname.as_str(),
                    "BattenSearchEditHost"
                        | "BattenStartMenu"
                        | "BattenLauncher"
                        | "FluentBarSettingsV3"
                )
            }
        };
        if !allow_restore {
            return false;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetForegroundWindow(target);
        true
    }
}

pub(super) fn drain_sta_messages(is_stopped: &impl Fn() -> bool) {
    unsafe {
        let mut msg = MSG::default();
        while !is_stopped()
            && PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool()
        {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub(super) fn pump_sta_messages_for(duration: Duration, is_stopped: impl Fn() -> bool) {
    let deadline = Instant::now() + duration;
    unsafe {
        loop {
            drain_sta_messages(&is_stopped);
            if is_stopped() {
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wait_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .min(20) as u32;
            let _ = MsgWaitForMultipleObjectsEx(
                None,
                wait_ms.max(1),
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}

pub(super) fn activate_ime_profile_via_tsf(
    cached_prof_mgr: Option<&ITfInputProcessorProfileMgr>,
    prof: &ImeProfileInfo,
) -> bool {
    unsafe {
        let owned_prof;
        let mgr = if let Some(m) = cached_prof_mgr {
            Some(m)
        } else if let Ok(created) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            owned_prof = created;
            Some(&owned_prof)
        } else {
            None
        };
        if let Some(mgr) = mgr {
            if prof.lang_id != 0 {
                if let Ok(profiles) = mgr.cast::<ITfInputProcessorProfiles>() {
                    if profiles.GetCurrentLanguage().ok() != Some(prof.lang_id) {
                        let _ = profiles.ChangeCurrentLanguage(prof.lang_id);
                    }
                }
            }
            let base_flags = TF_IPPMF_FORSESSION
                | if !prof.enabled {
                    TF_IPPMF_ENABLEPROFILE
                } else {
                    0
                };
            let ok = mgr
                .ActivateProfile(
                    prof.dw_profile_type,
                    prof.lang_id,
                    &prof.clsid,
                    &prof.guid_profile,
                    HKL(prof.hkl as *mut _),
                    base_flags,
                )
                .is_ok()
                || mgr
                    .ActivateProfile(
                        prof.dw_profile_type,
                        prof.lang_id,
                        &prof.clsid,
                        &prof.guid_profile,
                        HKL(prof.hkl as *mut _),
                        base_flags | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE,
                    )
                    .is_ok();
            if ok {
                if prof.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT && prof.hkl != 0 {
                    let fg = GetForegroundWindow();
                    if !fg.0.is_null() {
                        let _ = PostMessageW(
                            fg,
                            WM_INPUTLANGCHANGEREQUEST,
                            WPARAM(0),
                            LPARAM(prof.hkl),
                        );
                    }
                }
                return true;
            }
        }
    }
    false
}

pub(super) fn activate_ime_profile_with_client(
    input_switch: Option<&InputSwitchClient>,
    prof_mgr: Option<&ITfInputProcessorProfileMgr>,
    prof: &ImeProfileInfo,
) -> bool {
    if let (Some(sw), Some(tip)) = (input_switch, format_tip_profile_string(prof)) {
        if sw.activate_input_profile(&tip) {
            return true;
        }
    }
    activate_ime_profile_via_tsf(prof_mgr, prof)
}

pub fn request_ime_activate_async(prof: ImeProfileInfo, restore_fg: Option<HWND>) {
    if IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) == 0 {
        let _ = activate_ime_profile_by_ref(&prof);
        return;
    }
    if let Ok(mut guard) = IME_PENDING_ACTIVATE.lock() {
        if let Some(prev) = guard.take() {
            if let Some(done) = prev.done {
                let (mtx, cv) = &*done;
                if let Ok(mut res) = mtx.lock() {
                    *res = Some(false);
                    cv.notify_all();
                }
            }
        }
        *guard = Some(PendingImeActivate {
            prof,
            restore_fg: restore_fg.map(|h| h.0 as isize).unwrap_or(0),
            done: None,
        });
    }
    signal_ime_wake_event();
}

pub fn activate_ime_profile(prof: &ImeProfileInfo) -> bool {
    let watcher_active = IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) != 0;
    let on_watcher = unsafe { GetCurrentThreadId() } == IME_WATCHER_TID.load(Ordering::Acquire);
    if watcher_active && !on_watcher {
        let pair = Arc::new((Mutex::new(None::<bool>), Condvar::new()));
        if let Ok(mut guard) = IME_PENDING_ACTIVATE.lock() {
            if let Some(prev) = guard.take() {
                if let Some(done) = prev.done {
                    let (mtx, cv) = &*done;
                    if let Ok(mut res) = mtx.lock() {
                        *res = Some(false);
                        cv.notify_all();
                    }
                }
            }
            *guard = Some(PendingImeActivate {
                prof: prof.clone(),
                restore_fg: 0,
                done: Some(Arc::clone(&pair)),
            });
        }
        signal_ime_wake_event();
        let (mtx, cv) = &*pair;
        if let Ok(guard) = mtx.lock() {
            if let Ok((res, _)) =
                cv.wait_timeout_while(guard, Duration::from_millis(400), |r| r.is_none())
            {
                if let Some(ok) = *res {
                    if !ok {
                        cycle_input_method_win_space();
                    }
                    return ok;
                }
            }
        }
        return false;
    }

    let sw = InputSwitchClient::new(false);
    let ok = activate_ime_profile_with_client(sw.as_ref(), None, prof);
    if sw.is_some() {
        pump_sta_messages_for(Duration::from_millis(20), || false);
        if let Some(snap) = sw
            .as_ref()
            .and_then(|c| c.get_current_profile())
            .filter(InputSwitchSnapshot::is_meaningful)
        {
            store_last_input_switch_snapshot(Some(snap));
        }
    }
    if !ok {
        cycle_input_method_win_space();
    }
    ok
}

#[allow(dead_code)]
pub fn toggle_chinese_english_mode() {
    toggle_chinese_english_mode_for(None);
}

pub(crate) fn compute_toggled_ime_conversion_mode(open: bool, conv: usize) -> (bool, usize) {
    let currently_zh = open && (conv & 0x0001) != 0;
    let want_zh = !currently_zh;
    let need_open = want_zh && !open;
    let next_conv = if want_zh { conv | 0x0001 } else { conv & !0x0001 };
    (need_open, next_conv)
}

pub(super) unsafe fn send_shift_tap_fallback(is_stopped: impl Fn() -> bool) {
    let mapped = MapVirtualKeyW(VK_LSHIFT.0 as u32, MAPVK_VK_TO_VSC) as u16;
    let scan = if mapped != 0 { mapped } else { 0x2A };
    let key_down = [INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LSHIFT,
                wScan: scan,
                dwFlags: KEYBD_EVENT_FLAGS(0),
                time: 0,
                dwExtraInfo: crate::native::BATTEN_INJECT_EXTRA_INFO,
            },
        },
    }];
    let key_up = [INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LSHIFT,
                wScan: scan,
                dwFlags: KEYEVENTF_KEYUP,
                time: 0,
                dwExtraInfo: crate::native::BATTEN_INJECT_EXTRA_INFO,
            },
        },
    }];
    SendInput(&key_down, std::mem::size_of::<INPUT>() as i32);
    pump_sta_messages_for(Duration::from_millis(10), &is_stopped);
    // Always emit key-up even if shutdown was requested mid-tap so LShift never stays stuck down.
    SendInput(&key_up, std::mem::size_of::<INPUT>() as i32);
}

pub(super) fn try_toggle_ime_via_imm_control(
    fallback_fg_hwnd: Option<HWND>, is_stopped: impl Fn() -> bool,
) -> bool {
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut top_hwnd = GetForegroundWindow();
        let top_is_self = if !top_hwnd.0.is_null() {
            let mut p = 0u32;
            let _ = GetWindowThreadProcessId(top_hwnd, Some(&mut p));
            p == self_pid
        } else {
            true
        };
        if top_is_self {
            if let Some(fb) = fallback_fg_hwnd {
                if !fb.0.is_null() && IsWindow(fb).as_bool() {
                    let mut p = 0u32;
                    let _ = GetWindowThreadProcessId(fb, Some(&mut p));
                    if p != self_pid {
                        top_hwnd = fb;
                        if IsWindowVisible(top_hwnd).as_bool() {
                            let _ = SetForegroundWindow(top_hwnd);
                        }
                    }
                }
            }
        }

        let top_tid = if !top_hwnd.0.is_null() {
            GetWindowThreadProcessId(top_hwnd, None)
        } else {
            0
        };
        let mut focus_hwnd = top_hwnd;
        if top_tid != 0 {
            let mut gti = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(top_tid, &mut gti).is_ok() {
                if !gti.hwndFocus.0.is_null() {
                    focus_hwnd = gti.hwndFocus;
                } else if !gti.hwndActive.0.is_null() {
                    focus_hwnd = gti.hwndActive;
                }
            }
        }

        let mut ime_wnd = if !focus_hwnd.0.is_null() {
            ImmGetDefaultIMEWnd(focus_hwnd)
        } else {
            HWND::default()
        };
        if ime_wnd.0.is_null() && !top_hwnd.0.is_null() && top_hwnd != focus_hwnd {
            ime_wnd = ImmGetDefaultIMEWnd(top_hwnd);
        }
        if ime_wnd.0.is_null() || IsHungAppWindow(ime_wnd).as_bool() {
            return false;
        }

        let mut open_val = 0usize;
        let got_open = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETOPENSTATUS),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            35,
            Some(&mut open_val),
        )
        .0 != 0;
        if !got_open {
            return false;
        }
        let mut conv_val = 0usize;
        let _ = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETCONVERSIONMODE),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            35,
            Some(&mut conv_val),
        );
        let currently_zh = open_val != 0 && (conv_val & 0x0001) != 0;
        let (need_open, next_conv) = compute_toggled_ime_conversion_mode(open_val != 0, conv_val);
        let mut ignored = 0usize;
        let mut ok_open = true;
        if is_stopped() {
            return false;
        }
        if need_open {
            ok_open = SendMessageTimeoutW(
                ime_wnd,
                WM_IME_CONTROL,
                WPARAM(IMC_SETOPENSTATUS),
                LPARAM(1),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                50,
                Some(&mut ignored),
            )
            .0 != 0;
        }
        if is_stopped() {
            return false;
        }
        let ok_conv = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_SETCONVERSIONMODE),
            LPARAM(next_conv as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            50,
            Some(&mut ignored),
        )
        .0 != 0;
        if is_stopped() || (!ok_open && !ok_conv) {
            return false;
        }

        let mut open_after = 0usize;
        let mut conv_after = 0usize;
        let got_after_open = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETOPENSTATUS),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            25,
            Some(&mut open_after),
        )
        .0 != 0;
        let got_after_conv = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETCONVERSIONMODE),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            25,
            Some(&mut conv_after),
        )
        .0 != 0;
        if got_after_open && got_after_conv {
            let after_zh = open_after != 0 && (conv_after & 0x0001) != 0;
            return after_zh != currently_zh;
        }
        false
    }
}

pub fn toggle_chinese_english_mode_for(fallback_fg_hwnd: Option<HWND>) {
    if try_toggle_ime_via_imm_control(fallback_fg_hwnd, || false) {
        return;
    }
    // Fallback tap Left Shift (most Chinese TSF IMEs toggle Zh/En on Shift tap)
    unsafe {
        send_shift_tap_fallback(|| false);
    }
}

pub fn cycle_input_method_win_space() {
    unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_SPACE,
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_SPACE,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub struct ImeIconCache {
    pub(super) map: HashMap<(String, i32), Option<ID2D1Bitmap>>,
    pub(super) mode_bmp: Option<(u64, bool, Option<ID2D1Bitmap>)>,
}

impl ImeIconCache {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
            mode_bmp: None,
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.mode_bmp = None;
    }

    pub fn get(&mut self, dc: &ID2D1DeviceContext, file: &str, index: i32) -> Option<ID2D1Bitmap> {
        if file.is_empty() {
            return None;
        }
        let key = (file.to_string(), index);
        if let Some(hit) = self.map.get(&key) {
            return hit.clone();
        }
        let bmp = load_ime_icon_bitmap(dc, file, index);
        self.map.insert(key, bmp.clone());
        bmp
    }

    pub fn get_mode_icon(
        &mut self,
        dc: &ID2D1DeviceContext,
        icon: &ImeModeIcon,
        dark_mode: bool,
    ) -> Option<ID2D1Bitmap> {
        if let Some((cached_hash, cached_dark, cached_bmp)) = &self.mode_bmp {
            if *cached_hash == icon.hash && *cached_dark == dark_mode {
                return cached_bmp.clone();
            }
        }
        let bmp = if icon.text_color_icon {
            let mut tinted = icon.bgra.clone();
            let (tr, tg, tb) = if dark_mode { (242u8, 242u8, 242u8) } else { (28u8, 28u8, 28u8) };
            for px in tinted.chunks_exact_mut(4) {
                let a = px[3];
                if a == 0 {
                    continue;
                }
                let af = a as f32 / 255.0;
                px[0] = ((tb as f32) * af).round().clamp(0.0, a as f32) as u8;
                px[1] = ((tg as f32) * af).round().clamp(0.0, a as f32) as u8;
                px[2] = ((tr as f32) * af).round().clamp(0.0, a as f32) as u8;
            }
            bgra_to_d2d_bitmap(dc, icon.w, icon.h, &tinted, None)
        } else {
            bgra_to_d2d_bitmap(dc, icon.w, icon.h, &icon.bgra, Some(dark_mode))
        };
        self.mode_bmp = Some((icon.hash, dark_mode, bmp.clone()));
        bmp
    }
}

pub fn load_ime_icon_bitmap(dc: &ID2D1DeviceContext, icon_file: &str, icon_index: i32) -> Option<ID2D1Bitmap> {
    if icon_file.is_empty() {
        return None;
    }
    let expanded = expand_env_vars_in_path(icon_file);
    if expanded.is_empty() {
        return None;
    }
    let wide = to_wide(&expanded);
    unsafe {
        let mut h_large = HICON::default();
        let mut h_small = HICON::default();
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(&mut h_large),
            Some(&mut h_small),
            1,
        );
        if count > 0 {
            let chosen = if !h_large.0.is_null() { h_large } else { h_small };
            let res = hicon_to_d2d_bitmap(dc, chosen, false);
            if !h_large.0.is_null() {
                let _ = DestroyIcon(h_large);
            }
            if !h_small.0.is_null() {
                let _ = DestroyIcon(h_small);
            }
            if res.is_some() {
                return res;
            }
        }
    }
    extract_d2d_icon(dc, &expanded, 0)
}

