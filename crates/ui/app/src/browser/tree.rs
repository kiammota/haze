// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Build and filter the browser tree from project, plugin and disk data.

use std::path::{Path, PathBuf};

use crate::app::State;
use crate::icons::Icon;

use super::list_dir;
use super::row_model::*;

/// Whether `row` matches the search text `q`, spec §5 (using shared fuzzy search + Haze kits matcher).
pub fn matches(s: &State, row: &Row, q: &str) -> bool {
    let pq = crate::fuzzy::PreparedQuery::new(q);
    matches_prepared(s, row, &pq, q)
}

fn matches_prepared(s: &State, row: &Row, pq: &crate::fuzzy::PreparedQuery, raw_q: &str) -> bool {
    if pq.is_empty() {
        return false;
    }
    if !(opt(s, OPT_FOLDERS) || row.open.is_none()) {
        return false;
    }
    // In disk folders, search only matches audio files (skip sidecars like .asd, images, html, txt, etc.).
    if row.path.is_some() && row.open.is_none() && !matches!(row.item, Item::Sample(_)) {
        return false;
    }
    let kit_match = row
        .key
        .strip_prefix(&format!("0:{HAZE_KITS}/"))
        .and_then(|key| key.rsplit_once('/'))
        .is_some_and(|(_, id)| session::haze_kits::matches(id, raw_q));
    kit_match || crate::fuzzy::match_query(pq, &row.label, "").is_some()
}

/// A node is open when the user opened it, or always while searching (search covers the whole tree).
fn is_open(s: &State, key: &str) -> bool {
    !s.browser_search.is_empty() || s.browser_open.contains(key)
}

fn rows_fingerprint(s: &State) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut h = DefaultHasher::new();
    s.browser_tab.hash(&mut h);
    s.browser_search.hash(&mut h);
    s.browser_folders.hash(&mut h);
    s.browser_favs.len().hash(&mut h);
    for fav in &s.browser_favs {
        fav.path.hash(&mut h);
        fav.label.hash(&mut h);
    }
    // Order-independent XOR hashes for HashSet / HashMap fields.
    s.browser_open.len().hash(&mut h);
    let mut open_xor = 0u64;
    for k in &s.browser_open {
        let mut kh = DefaultHasher::new();
        k.hash(&mut kh);
        open_xor ^= kh.finish();
    }
    open_xor.hash(&mut h);

    s.browser_opts.len().hash(&mut h);
    let mut opts_xor = 0u64;
    for k in &s.browser_opts {
        let mut kh = DefaultHasher::new();
        k.hash(&mut kh);
        opts_xor ^= kh.finish();
    }
    opts_xor.hash(&mut h);

    s.browser_names.len().hash(&mut h);
    let mut names_xor = 0u64;
    for (k, v) in &s.browser_names {
        let mut kh = DefaultHasher::new();
        k.hash(&mut kh);
        v.hash(&mut kh);
        names_xor ^= kh.finish();
    }
    names_xor.hash(&mut h);

    s.browser_dirs.borrow().len().hash(&mut h);
    s.browser_index.entry_count().hash(&mut h);
    s.browser_index.building().hash(&mut h);
    s.plugdb.lists.gens.len().hash(&mut h);
    s.plugdb.lists.fx.len().hash(&mut h);
    s.session.history.changes().hash(&mut h);
    s.session.history.steps.len().hash(&mut h);
    s.session.history.at().hash(&mut h);
    s.session.project.channels.len().hash(&mut h);
    s.session.project.patterns.len().hash(&mut h);
    s.session.project.mixer.len().hash(&mut h);
    s.session.path.hash(&mut h);
    h.finish()
}

/// Cached visible rows of the active tab (`Rc<Vec<Row>>`).
/// Avoids rebuilding the tree and re-running fuzzy search on every scroll tick or repaint.
pub fn rows_cached(s: &State) -> std::rc::Rc<Vec<Row>> {
    let fp = rows_fingerprint(s);
    if let Some((cached_fp, rows)) = s.browser_rows_cache.borrow().as_ref()
        && *cached_fp == fp
    {
        return rows.clone();
    }
    let built = std::rc::Rc::new(rows(s));
    *s.browser_rows_cache.borrow_mut() = Some((fp, built.clone()));
    built
}

/// The visible rows of the active tab, top to bottom (filtered while searching, spec §5).
pub fn rows(s: &State) -> Vec<Row> {
    let all = tree(s);
    if s.browser_search.is_empty() {
        return all;
    }
    let q = s.browser_search.to_lowercase();
    let pq = crate::fuzzy::PreparedQuery::new(&s.browser_search);
    let hit: Vec<bool> = all
        .iter()
        .map(|r| matches_prepared(s, r, &pq, &q))
        .collect();
    // "Expand folders" (§4): what a found folder holds is listed under it; `inside[i]` = the depth of the found folder
    // row i is in.
    let mut inside: Vec<Option<u8>> = vec![None; all.len()];
    if opt(s, OPT_EXPAND) {
        let mut under: Option<u8> = None;
        for (i, r) in all.iter().enumerate() {
            if under.is_some_and(|d| r.depth <= d) {
                under = None;
            }
            if under.is_some() {
                inside[i] = under;
            } else if hit[i] && r.open.is_some() {
                under = Some(r.depth);
            }
        }
    }
    if !opt(s, OPT_PARENTS) {
        return all
            .into_iter()
            .zip(hit.into_iter().zip(inside))
            .filter(|(_, (h, n))| *h || n.is_some())
            .map(|(mut r, (_, n))| {
                r.depth = n.map_or(0, |d| r.depth - d);
                r
            })
            .collect();
    }
    // Keep matches, what found folders hold, and their ancestors.
    let mut keep: Vec<bool> = hit
        .iter()
        .zip(&inside)
        .map(|(h, n)| *h || n.is_some())
        .collect();
    let mut stack: Vec<usize> = Vec::new();
    for (i, r) in all.iter().enumerate() {
        while stack.last().is_some_and(|&p| all[p].depth >= r.depth) {
            stack.pop();
        }
        if hit[i] && inside[i].is_none() {
            for &p in &stack {
                keep[p] = true;
            }
        }
        stack.push(i);
    }
    all.into_iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(r, _)| r)
        .collect()
}

fn tree(s: &State) -> Vec<Row> {
    let mut out = Vec::new();
    let tab = s.browser_tab;
    let mut roots: Vec<Result<usize, usize>> = match tab {
        0 => (0..ROOTS.len()).map(Ok).collect(),
        1 => vec![Ok(0)],
        2 => vec![Ok(1)],
        _ => {
            fav_rows(s, &mut out);
            return out;
        }
    };
    if tab == 0 {
        // Dropped folders follow the roots, in alphabetical order of their labels (spec §6).
        let name = |r: &Result<usize, usize>| match *r {
            Ok(i) => ROOTS[i].0.to_lowercase(),
            Err(f) => root_label(s, &s.browser_folders[f]).to_lowercase(),
        };
        let fixed = roots.len();
        for f in 0..s.browser_folders.len() {
            let me = root_label(s, &s.browser_folders[f]).to_lowercase();
            let at = (fixed..roots.len())
                .find(|&j| name(&roots[j]) > me)
                .unwrap_or(roots.len());
            roots.insert(at, Err(f));
        }
    }
    for r in roots {
        let r = match r {
            Ok(r) => r,
            Err(f) => {
                let path = &s.browser_folders[f];
                let key = disk_key(path);
                let label = root_label(s, path);
                let open = s.browser_open.contains(&key) || search_opens(s, path, &label);
                let icon = if open { Icon::FolderOpen } else { Icon::Folder };
                out.push(Row {
                    key: key.clone(),
                    depth: 0,
                    label,
                    icon,
                    cat: FOLDER,
                    open: Some(open),
                    bright: true,
                    item: Item::None,
                    path: Some(path.clone()),
                });
                if open {
                    disk_rows(s, path, &key, 1, &mut out);
                }
                continue;
            }
        };
        let (label, icon, cat) = ROOTS[r];
        let key = format!("{tab}:{label}");
        let open = is_open(s, &key);
        out.push(Row {
            key: key.clone(),
            depth: 0,
            label: label.into(),
            icon,
            cat,
            open: Some(open),
            bright: open,
            item: Item::None,
            path: None,
        });
        if !open {
            continue;
        }
        match r {
            0 => project_rows(s, &key, cat, &mut out),
            1 => plugin_rows(s, &key, cat, &mut out),
            2 => preset_rows(s, &key, cat, &mut out),
            3 => {
                if let Some(dir) = crate::channel_states::root().filter(|d| d.is_dir()) {
                    disk_rows(s, &dir, &key, 1, &mut out);
                }
            }
            4 => {
                if let Some(dir) = crate::save_form::default_root().filter(|d| d.is_dir()) {
                    disk_rows(s, &dir, &key, 1, &mut out);
                }
            }
            5 => kit_rows(s, &key, &mut out),
            _ => unreachable!(),
        }
    }
    out
}

/// The bundled index supplies names and paths without decoding the samples.
fn kit_rows(s: &State, root_key: &str, out: &mut Vec<Row>) {
    let Some(root) = session::haze_kits::root() else {
        return;
    };
    let query = s.browser_search.to_lowercase();
    let expand_root = opt(s, OPT_EXPAND) && HAZE_KITS.to_lowercase().contains(&query);
    for category in session::haze_kits::BROWSE_CATEGORIES {
        let key = format!("{root_key}/{category}");
        let open = is_open(s, &key);
        out.push(Row {
            key: key.clone(),
            depth: 1,
            label: category.into(),
            icon: if open { Icon::FolderOpen } else { Icon::Folder },
            cat: FOLDER,
            open: Some(open),
            bright: open,
            item: Item::None,
            path: root.join(category).is_dir().then(|| root.join(category)),
        });
        if !open {
            continue;
        }
        let expand_category = opt(s, OPT_EXPAND) && category.to_lowercase().contains(&query);
        for sample in session::haze_kits::samples()
            .iter()
            .filter(|p| p.browse_category() == category)
        {
            if !query.is_empty()
                && !expand_root
                && !expand_category
                && !session::haze_kits::matches(&sample.id, &query)
            {
                continue;
            }
            let path = root.join(&sample.path);
            out.push(Row {
                key: format!("{key}/{}", sample.id),
                depth: 2,
                label: sample.display_filename(),
                icon: Icon::Wave,
                cat: FILE,
                open: None,
                bright: false,
                item: Item::Sample(path.to_string_lossy().into_owned()),
                path: Some(path),
            });
        }
    }
}

fn section(s: &State, parent: &str, label: &str, icon: Icon, cat: u8, out: &mut Vec<Row>) -> bool {
    let key = format!("{parent}/{label}");
    let open = is_open(s, &key);
    out.push(Row {
        key,
        depth: 1,
        label: label.into(),
        icon,
        cat,
        open: Some(open),
        bright: open,
        item: Item::None,
        path: None,
    });
    open
}

fn leaf(
    out: &mut Vec<Row>,
    parent: &str,
    label: String,
    icon: Icon,
    cat: u8,
    bright: bool,
    item: Item,
) {
    out.push(Row {
        key: format!("{parent}/{label}"),
        depth: 2,
        label,
        icon,
        cat,
        open: None,
        bright,
        item,
        path: None,
    });
}

/// Tree key of a dropped folder root (All tab).
pub fn disk_key(path: &Path) -> String {
    format!("0:@{}", path.display())
}

/// A dropped folder's label: its name (the whole path for a drive root).
pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A dropped folder root's label: its Browser name (File ▸ Browser extra search folders, `crate::search_folders`),
/// else the folder's name.
pub fn root_label(s: &State, path: &Path) -> String {
    s.browser_names
        .get(path)
        .filter(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| folder_name(path))
}

/// Icon for a file by extension (spec §6 table).
fn file_icon(name: &str) -> Icon {
    if crate::browser_index::is_audio_file(name) {
        return Icon::FileAudio;
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mid" | "midi" => Icon::PianoRoll,
        "flp" | "lemon" => Icon::FileProject,
        "txt" | "url" | "pdf" | "nfo" | "rtf" | "htm" | "html" | "md" => Icon::FileText,
        "fxp" | "fxb" | "fst" | "vstpreset" | "nmsv" | "spf" | "h2p" | "clap-preset"
        | "ospreset" | "oschannel" => Icon::FilePreset,
        "zip" | "rar" | "7z" => Icon::FileZip,
        _ => Icon::FileBlank,
    }
}

/// What a file row stands for (spec §6): an audio file a sample, a preset file a preset, anything else a file.
fn file_item(name: &str, path: &str) -> Item {
    if crate::browser_index::is_audio_file(name) {
        Item::Sample(path.into())
    } else if crate::presets::is_preset_file(Path::new(path))
        || crate::presets::is_factory(Path::new(path))
        || crate::channel_states::is_state_file(Path::new(path))
    {
        Item::Preset(path.into())
    } else {
        Item::File(path.into())
    }
}

/// While searching, whether disk folder `path` (shown as `label`) shows open: it holds a match the index knows of
/// (spec §11), or it matches itself with "Expand folders" on (§4).
fn search_opens(s: &State, path: &Path, label: &str) -> bool {
    if s.browser_search.is_empty() {
        return false;
    }
    let q = s.browser_search.to_lowercase();
    let folders = opt(s, OPT_FOLDERS);
    (opt(s, OPT_EXPAND) && folders && label.to_lowercase().contains(&q))
        || (opt(s, OPT_INDEX)
            && s.browser_index
                .match_dirs(&q, folders)
                .is_some_and(|d| d.contains(path)))
}

/// Rows of an opened disk folder: its subfolders (recursing into opened ones), then its files.
fn disk_rows(s: &State, dir: &Path, key: &str, depth: u8, out: &mut Vec<Row>) {
    for e in list_dir(s, dir).iter() {
        let k = format!("{key}/{}", e.name);
        if e.dir {
            let open = s.browser_open.contains(&k) || search_opens(s, &e.path, &e.name);
            let icon = if open { Icon::FolderOpen } else { Icon::Folder };
            out.push(Row {
                key: k.clone(),
                depth,
                label: e.name.clone(),
                icon,
                cat: FOLDER,
                open: Some(open),
                bright: open,
                item: Item::None,
                path: Some(e.path.clone()),
            });
            if open {
                disk_rows(s, &e.path, &k, depth.saturating_add(1), out);
            }
        } else {
            let (label, item) = (
                crate::browser_index::disk_label(&e.name, &e.path, false),
                file_item(&e.name, &e.path.to_string_lossy()),
            );
            out.push(Row {
                key: k,
                depth,
                label,
                icon: file_icon(&e.name),
                cat: FILE,
                open: None,
                bright: false,
                item,
                path: Some(e.path.clone()),
            });
        }
    }
}

fn project_rows(s: &State, root: &str, cat: u8, out: &mut Vec<Row>) {
    let p = &s.session.project;
    for &(name, icon) in PROJECT {
        if name == INITIALIZED_CONTROLS && p.init_controls.is_empty() {
            continue;
        }
        if name == PROJECT_DATA {
            if let Some(dir) = crate::data_folder_ui::folder(s) {
                data_folder_rows(s, root, &dir, cat, out);
            }
            continue;
        }
        if !section(s, root, name, icon, cat, out) {
            continue;
        }
        let parent = format!("{root}/{name}");
        match name {
            // Undone steps grey, their arrow mirrored (spec: ui/settings-choices.md "Undo history: the four checks").
            "History" => {
                for (e, step) in s.session.history.entries(&s.session.settings) {
                    let icon = if s.session.history.undone(e) {
                        Icon::Redo
                    } else {
                        Icon::Undo
                    };
                    let (bright, item) = (s.session.history.current(e), Item::History(e));
                    out.push(Row {
                        key: format!("{parent}/{e}"),
                        depth: 2,
                        label: step.into(),
                        icon,
                        cat,
                        open: None,
                        bright,
                        item,
                        path: None,
                    });
                }
            }
            "Patterns" => {
                let mut pats: Vec<_> = p.patterns.iter().collect();
                pats.sort_by_key(|p| p.number);
                for pat in pats {
                    let label = pat
                        .name
                        .clone()
                        .unwrap_or_else(|| format!("Pattern {}", pat.number));
                    leaf(
                        out,
                        &parent,
                        label,
                        Icon::Note,
                        cat,
                        pat.number == s.pattern(),
                        Item::Pattern(pat.number),
                    );
                }
            }
            // Hosted plugins open into their parameters (spec: plugins/plugin-parameters.md §6).
            "Generators" => {
                for i in 0..p.channels.len() {
                    let label = channel_label(s, i).unwrap_or_default();
                    plugin_node(
                        s,
                        out,
                        &parent,
                        label,
                        Icon::Plug,
                        cat,
                        i == s.selected_channel,
                        Item::Channel(i),
                        i,
                    );
                    // A channel's container's plugins follow it, in its order (plugins/patcher §4.4).
                    for mem in
                        crate::container::members(&s.session, i as u16, crate::container::CHANNEL)
                            .unwrap_or_default()
                    {
                        let Some(key) = crate::container::member_key(&s.session, i, mem.id) else {
                            continue;
                        };
                        let label =
                            crate::container::member_label(&s.session, key).unwrap_or_default();
                        let icon = if mem.instrument {
                            Icon::Plug
                        } else {
                            Icon::Speaker
                        };
                        plugin_node(s, out, &parent, label, icon, cat, false, Item::None, key);
                    }
                }
            }
            "Effects" => {
                for m in &p.mixer {
                    for k in (0..m.slots.len()).filter(|&k| m.slots[k].is_some()) {
                        let label = crate::params::effect_label(&s.session, m.index, k as u8)
                            .unwrap_or_default();
                        plugin_node(
                            s,
                            out,
                            &parent,
                            label,
                            Icon::Speaker,
                            cat,
                            false,
                            Item::None,
                            crate::plugins::fx_key(m.index, k as u8),
                        );
                        // A container's effects follow it, in its order (Haze's design: plugins/patcher §4.2).
                        let list = crate::container::members(&s.session, m.index, k as u8)
                            .unwrap_or_default();
                        for mem in &list {
                            let Some(key) = crate::container::member_key(
                                &s.session,
                                crate::container::place_key(m.index, k as u8),
                                mem.id,
                            ) else {
                                continue;
                            };
                            let label =
                                crate::container::member_label(&s.session, key).unwrap_or_default();
                            plugin_node(
                                s,
                                out,
                                &parent,
                                label,
                                Icon::Speaker,
                                cat,
                                false,
                                Item::None,
                                key,
                            );
                        }
                    }
                }
            }
            REMOTE_CONTROL => {
                for l in crate::remote::links(&s.session.settings) {
                    leaf(
                        out,
                        &parent,
                        crate::remote_ui::label(s, &l),
                        Icon::MidiControl,
                        cat,
                        false,
                        Item::None,
                    );
                }
            }
            // "<owner> - <setting>", as the automation clip on the control is named.
            INITIALIZED_CONTROLS => {
                for c in &p.init_controls {
                    leaf(
                        out,
                        &parent,
                        crate::init_ui::name(s, c.target),
                        Icon::Slide,
                        cat,
                        false,
                        Item::None,
                    );
                }
            }
            "Samples" => {
                for c in &p.channels {
                    if let Some(path) = c.sample_path.as_ref().filter(|p| !p.is_empty()) {
                        let file = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
                        leaf(
                            out,
                            &parent,
                            file,
                            Icon::Wave,
                            cat,
                            false,
                            Item::Sample(path.clone()),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// The Project data section: the data folder `dir`, opened like a folder (its subfolders, then its files).
fn data_folder_rows(s: &State, root: &str, dir: &Path, cat: u8, out: &mut Vec<Row>) {
    let key = format!("{root}/{PROJECT_DATA}");
    let open = is_open(s, &key);
    let icon = if open { Icon::FolderOpen } else { Icon::Folder };
    out.push(Row {
        key: key.clone(),
        depth: 1,
        label: PROJECT_DATA.into(),
        icon,
        cat,
        open: Some(open),
        bright: open,
        item: Item::None,
        path: Some(dir.to_path_buf()),
    });
    if open {
        disk_rows(s, dir, &key, 2, out);
    }
}

/// A channel's row label under Generators.
pub fn channel_label(s: &State, i: usize) -> Option<String> {
    let c = s.session.project.channels.get(i)?;
    Some(
        c.name
            .clone()
            .or_else(|| crate::project_plugins::plugin_title(c))
            .unwrap_or_else(|| format!("Channel {}", i + 1)),
    )
}

/// A generator / effect row: a leaf, or a node listing its parameters when it is a hosted plugin that has some.
#[allow(clippy::too_many_arguments)]
fn plugin_node(
    s: &State,
    out: &mut Vec<Row>,
    parent: &str,
    label: String,
    icon: Icon,
    cat: u8,
    bright: bool,
    item: Item,
    key: usize,
) {
    if !s.session.params.has_params(key) {
        return leaf(out, parent, label, icon, cat, bright, item);
    }
    let k = format!("{parent}/{label}");
    let open = is_open(s, &k);
    out.push(Row {
        key: k.clone(),
        depth: 2,
        label,
        icon,
        cat,
        open: Some(open),
        bright: bright || open,
        item,
        path: None,
    });
    if open {
        for (index, e) in s.session.params.visible(key) {
            out.push(Row {
                key: format!("{k}/{index}"),
                depth: 3,
                label: e.name.clone(),
                icon: Icon::Slide,
                cat,
                open: None,
                bright: false,
                item: Item::Param(key, index),
                path: None,
            });
        }
    }
}

/// Plugin presets: a folder per plugin with presets (the user's preset folders and the factory presets' plugins, by
/// name), each listing the user's presets (sub-folders as folders), then a "Factory" folder with the factory ones.
fn preset_rows(s: &State, root: &str, cat: u8, out: &mut Vec<Row>) {
    let user_root = crate::presets::root();
    let mut plugins: Vec<String> = user_root
        .as_deref()
        .map(|r| {
            list_dir(s, r)
                .iter()
                .filter(|e| e.dir)
                .map(|e| e.name.clone())
                .collect()
        })
        .unwrap_or_default();
    for f in crate::presets::factory_plugins() {
        if !plugins.iter().any(|p| p == f) {
            plugins.push(f.to_string());
        }
    }
    plugins.sort_by_key(|p| p.to_lowercase());
    let preset = |out: &mut Vec<Row>, parent: &str, depth: u8, label: String, path: &Path| {
        let disk = (!crate::presets::is_factory(path)).then(|| path.to_path_buf());
        out.push(Row {
            key: format!("{parent}/{label}"),
            depth,
            label,
            icon: Icon::FilePreset,
            cat,
            open: None,
            bright: false,
            item: Item::Preset(path.to_string_lossy().into_owned()),
            path: disk,
        });
    };
    let folder = |out: &mut Vec<Row>, key: &str, depth: u8, label: &str| -> bool {
        let open = is_open(s, key);
        let icon = if open { Icon::FolderOpen } else { Icon::Folder };
        out.push(Row {
            key: key.to_string(),
            depth,
            label: label.into(),
            icon,
            cat: FOLDER,
            open: Some(open),
            bright: open,
            item: Item::None,
            path: None,
        });
        open
    };
    for plugin in plugins {
        let pk = format!("{root}/{plugin}");
        if !folder(out, &pk, 1, &plugin) {
            continue;
        }
        if let Some(dir) = user_root.as_ref().map(|r| r.join(&plugin)) {
            let entries = list_dir(s, &dir);
            for e in entries.iter().filter(|e| e.dir) {
                let k = format!("{pk}/{}", e.name);
                if folder(out, &k, 2, &e.name) {
                    for f in list_dir(s, &e.path)
                        .iter()
                        .filter(|f| !f.dir && crate::presets::is_preset_file(&f.path))
                    {
                        preset(out, &k, 3, crate::presets::shown_name(&f.path), &f.path);
                    }
                }
            }
            for e in entries
                .iter()
                .filter(|e| !e.dir && crate::presets::is_preset_file(&e.path))
            {
                preset(out, &pk, 2, crate::presets::shown_name(&e.path), &e.path);
            }
        }
        let fac = crate::presets::factory(&s.session.settings, &plugin);
        if fac.is_empty() {
            continue;
        }
        let fk = format!("{pk}/<factory>");
        if folder(out, &fk, 2, "Factory") {
            for p in &fac {
                preset(out, &fk, 3, p.name.clone(), &p.path);
            }
        }
    }
}

/// The plugin menus' generators and effects (spec §2, ui/plugin-menu.md §5): Generators and Effects by category, then
/// Installed with both by format.
fn plugin_rows(s: &State, root: &str, cat: u8, out: &mut Vec<Row>) {
    let lists = [
        ("Generators", Icon::Plug, &s.plugdb.lists.gens, false),
        ("Effects", Icon::Speaker, &s.plugdb.lists.fx, true),
    ];
    let folder = |out: &mut Vec<Row>, key: String, depth: u8, label: &str| -> bool {
        let open = is_open(s, &key);
        let icon = if open { Icon::FolderOpen } else { Icon::Folder };
        out.push(Row {
            key,
            depth,
            label: label.into(),
            icon,
            cat,
            open: Some(open),
            bright: open,
            item: Item::None,
            path: None,
        });
        open
    };
    let plugin = |out: &mut Vec<Row>,
                  parent: &str,
                  depth: u8,
                  e: &crate::plugin_db::Entry,
                  icon: Icon,
                  effect: bool| {
        let item = if effect {
            Item::Effect(e.index)
        } else {
            Item::Generator(e.index)
        };
        out.push(Row {
            key: format!("{parent}/{}", e.label),
            depth,
            label: e.label.clone(),
            icon,
            cat,
            open: None,
            bright: false,
            item,
            path: None,
        });
    };
    for &(name, icon, list, effect) in &lists {
        if !section(s, root, name, icon, cat, out) {
            continue;
        }
        let parent = format!("{root}/{name}");
        for c in crate::plugin_db::categories(effect) {
            let key = format!("{parent}/{c}");
            if list.iter().any(|e| e.category == c) && folder(out, key.clone(), 2, c) {
                for e in list.iter().filter(|e| e.category == c) {
                    plugin(out, &key, 3, e, icon, effect);
                }
            }
        }
        // Haze's own: the container after the categories, under its own name (owner request #8 on the name is
        // open), in both sections, as it holds instruments on a channel and effects in a slot. Dragged with Shift it
        // wraps the plugin it is dropped on (`App::drop_container_on_slot`, `App::drop_container_on_rack`).
        let label = crate::container::CONTAINER.to_string();
        out.push(Row {
            key: format!("{parent}/{label}"),
            depth: 2,
            label,
            icon,
            cat,
            open: None,
            bright: false,
            item: Item::Container,
            path: None,
        });
    }
    if !section(s, root, INSTALLED, Icon::Plug, cat, out) {
        return;
    }
    for &(name, icon, list, effect) in &lists {
        let parent = format!("{root}/{INSTALLED}/{name}");
        if !folder(out, parent.clone(), 2, name) {
            continue;
        }
        for f in [BUILT_IN, "CLAP", "VST3", "VST2", "native"] {
            let of = |e: &&crate::plugin_db::Entry| {
                if e.builtin {
                    f == BUILT_IN
                } else {
                    f == crate::plugin_db::format_label(e.format)
                }
            };
            let key = format!("{parent}/{f}");
            if list.iter().any(|e| of(&e))
                && folder(
                    out,
                    key.clone(),
                    3,
                    if f == "native" { "Native" } else { f },
                )
            {
                for e in list.iter().filter(of) {
                    plugin(out, &key, 4, e, icon, effect);
                }
            }
        }
    }
}

/// The Favorites tab (spec §10): the favorite generators, effects (the plugin manager's star) and files, flat, each
/// group alphabetical.
fn fav_rows(s: &State, out: &mut Vec<Row>) {
    let root = format!("{FAV_TAB}:");
    for (list, icon, effect) in [
        (&s.plugdb.lists.gens, Icon::Plug, false),
        (&s.plugdb.lists.fx, Icon::Speaker, true),
    ] {
        for e in list.iter().filter(|e| e.favorite) {
            let item = if effect {
                Item::Effect(e.index)
            } else {
                Item::Generator(e.index)
            };
            out.push(Row {
                key: format!("{root}plugin:{}", e.uid),
                depth: 0,
                label: e.label.clone(),
                icon,
                cat: 1,
                open: None,
                bright: false,
                item,
                path: None,
            });
        }
    }
    let mut files: Vec<&crate::browser::Fav> = s.browser_favs.iter().collect();
    files.sort_by_cached_key(|f| f.label.to_lowercase());
    for f in files {
        let p = PathBuf::from(&f.path);
        let name = p
            .file_name()
            .map_or(f.path.clone(), |n| n.to_string_lossy().into_owned());
        let factory = crate::presets::is_factory(&p);
        let icon = if factory {
            Icon::FilePreset
        } else {
            file_icon(&name)
        };
        let item = file_item(&name, &f.path);
        // A factory preset has no file; a file that is gone is still listed, without its info.
        let disk = (!factory && p.exists()).then_some(p);
        out.push(Row {
            key: format!("{root}{}", f.path),
            depth: 0,
            label: f.label.clone(),
            icon,
            cat: FILE,
            open: None,
            bright: false,
            item,
            path: disk,
        });
    }
}

/// Whether `row` is a favorite (spec §10): a plugin the plugin manager stars, or a file in the favorites.
pub fn is_favorite(s: &State, row: &Row) -> bool {
    match &row.item {
        Item::Generator(i) => s
            .plugdb
            .lists
            .gens
            .iter()
            .any(|e| e.index == *i && e.favorite),
        Item::Effect(i) => s
            .plugdb
            .lists
            .fx
            .iter()
            .any(|e| e.index == *i && e.favorite),
        Item::Sample(p) | Item::Preset(p) | Item::File(p) => {
            s.browser_favs.iter().any(|f| f.path == *p)
        }
        _ => false,
    }
}
