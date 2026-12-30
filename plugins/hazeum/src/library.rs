// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Non-realtime preset catalog and transactional user library. Exchange files are HZUM containers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::hzum::{self, Container, Preset, PresetKey, Resource};

const MAGIC: &[u8; 5] = b"HZLB\x01";
const MAX_STORE: u64 = 512 * 1024 * 1024;
const MAX_BANKS: usize = 1000;
const MAX_FAVORITES: usize = 100_000;

type StoredBanks = BTreeMap<String, Arc<Container>>;
type Favorites = BTreeSet<PresetKey>;
type StoredLibrary = (StoredBanks, Favorites);

fn factory_bank() -> Arc<Container> {
    static FACTORY: OnceLock<Arc<Container>> = OnceLock::new();
    FACTORY
        .get_or_init(|| Arc::new(crate::presets::factory_bank()))
        .clone()
}

/// Copy metadata without copying unselected presets or their potentially large resources.
fn empty_bank(source: &Container) -> Container {
    Container {
        id: source.id.clone(),
        version: source.version,
        version_extra: source.version_extra.clone(),
        meta: source.meta.clone(),
        categories: source.categories.clone(),
        presets: Vec::new(),
        resources: BTreeMap::new(),
        extra: source.extra.clone(),
        unknown: source.unknown.clone(),
        integrity_extra: source.integrity_extra.clone(),
    }
}

fn migrate_bank(bank: Container) -> Result<Container, String> {
    if bank.version.minor != 0 {
        return Ok(bank);
    }
    // Migrate only the accepted subset in memory. The source file remains untouched.
    let bytes = hzum::encode(&bank).map_err(|e| e.to_string())?;
    hzum::migrate(&bytes).map_err(|e| e.to_string())
}

/// A row keeps its source bank alive so resources can be shared without copying them.
#[derive(Clone, Debug)]
pub struct LibraryEntry {
    key: PresetKey,
    bank: Arc<Container>,
    index: usize,
    category: String,
    search: String,
}

impl LibraryEntry {
    pub fn key(&self) -> &PresetKey {
        &self.key
    }
    pub fn preset(&self) -> &Preset {
        &self.bank.presets[self.index]
    }
    pub fn name(&self) -> &str {
        &self.preset().meta.name
    }
    pub fn category(&self) -> &str {
        &self.category
    }
    pub fn tags(&self) -> &[String] {
        &self.preset().meta.tags
    }
    pub fn resources(&self) -> &BTreeMap<String, Resource> {
        &self.bank.resources
    }

    pub(crate) fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.search.contains(word))
    }
}

fn category_path(id: Option<&str>, categories: &BTreeMap<&str, &hzum::Category>) -> String {
    let mut parts = Vec::new();
    let mut id = id;
    // Bound display depth even for unusually deep or cyclic category trees.
    for _ in 0..32 {
        let Some(category) = id.and_then(|id| categories.get(id)) else {
            break;
        };
        parts.push(category.name.as_str());
        id = category.parent.as_deref();
    }
    parts.reverse();
    parts.join(" / ")
}

fn category_names(bank: &Container) -> BTreeSet<String> {
    let categories = bank.categories.iter().map(|c| (c.id.as_str(), c)).collect();
    bank.categories
        .iter()
        .map(|category| category_path(Some(&category.id), &categories))
        .collect()
}

fn rows(bank: Arc<Container>) -> Vec<LibraryEntry> {
    let categories: BTreeMap<_, _> = bank.categories.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut entries: Vec<_> = bank
        .presets
        .iter()
        .enumerate()
        .map(|(index, preset)| {
            let path = category_path(preset.category_id.as_deref(), &categories);
            let category = if !path.is_empty() {
                path
            } else if !preset.meta.category_path.is_empty() {
                preset.meta.category_path.join(" / ")
            } else {
                "Uncategorized".into()
            };
            LibraryEntry {
                key: PresetKey {
                    container_id: bank.id.clone(),
                    preset_id: preset.id.clone(),
                },
                bank: bank.clone(),
                index,
                search: format!(
                    "{} {} {} {} {}",
                    preset.meta.name,
                    category,
                    preset.meta.author,
                    preset.meta.description,
                    preset.meta.tags.join(" ")
                )
                .to_lowercase(),
                category,
            }
        })
        .collect();
    entries.sort_by_cached_key(|e| {
        (
            e.category.to_lowercase(),
            e.name().to_lowercase(),
            e.key.clone(),
        )
    });
    entries
}

/// A validated bank awaiting an explicit selection. Loading never changes the library.
#[derive(Clone, Debug)]
pub struct ImportPreview {
    bank: Arc<Container>,
    entries: Vec<LibraryEntry>,
    issues: Vec<hzum::ValidationIssue>,
}

impl ImportPreview {
    pub fn read(path: &Path) -> Result<Self, String> {
        let decoded = hzum::read(path).map_err(|e| format!("{e:?}"))?;
        if decoded
            .issues
            .iter()
            .any(|issue| issue.code == "container_hash")
        {
            return Err("HZUM container integrity check failed. The file was not imported.".into());
        }
        // The decoder has already excluded rejected items and their dependent resources.
        // The preview makes this explicit before the user selects any surviving presets.
        let mut issues = decoded.issues;
        let bank = Container {
            id: decoded.id,
            version: decoded.version,
            version_extra: decoded.version_extra,
            meta: decoded.meta,
            categories: decoded.categories,
            presets: decoded.presets,
            resources: decoded.resources,
            extra: decoded.extra,
            unknown: decoded.unknown,
            integrity_extra: decoded.integrity_extra,
        };
        let old_version = bank.version.minor;
        let bank = migrate_bank(bank)?;
        if old_version != bank.version.minor {
            issues.push(hzum::ValidationIssue::warning(
                "schema_version",
                "migrated",
                "Legacy HZUM was migrated in memory",
            ));
        }
        Ok(Self::from_valid_bank(bank, issues))
    }

    pub fn from_container(bank: Container) -> Result<Self, String> {
        let bytes = hzum::encode(&bank).map_err(|e| format!("{e:?}"))?;
        let bank = hzum::decode(&bytes)
            .and_then(|v| v.into_container())
            .map_err(|e| format!("{e:?}"))?;
        Ok(Self::from_valid_bank(migrate_bank(bank)?, Vec::new()))
    }

    fn from_valid_bank(bank: Container, issues: Vec<hzum::ValidationIssue>) -> Self {
        let bank = Arc::new(bank);
        Self {
            entries: rows(bank.clone()),
            bank,
            issues,
        }
    }

    pub fn entries(&self) -> &[LibraryEntry] {
        &self.entries
    }

    /// All declared categories, including categories with no matching presets.
    pub fn categories(&self) -> BTreeSet<String> {
        let mut names = category_names(&self.bank);
        names.extend(self.entries.iter().map(|entry| entry.category.clone()));
        names
    }
    pub fn issues(&self) -> &[hzum::ValidationIssue] {
        &self.issues
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BankScope {
    #[default]
    All,
    Factory,
    User,
}

const USER_BANK_ID: &str = "c7f4d180-5d90-4a8e-9b1c-000000000001";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictPolicy {
    #[default]
    Reject,
    KeepExisting,
    Replace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstallResult {
    pub installed: usize,
    pub skipped: usize,
    pub replaced: usize,
}

/// Factory content is immutable. User banks and favorites are saved together in one atomic transaction.
#[derive(Clone)]
pub struct Library {
    factory: Arc<Container>,
    banks: StoredBanks,
    favorites: Favorites,
    entries: BTreeMap<PresetKey, Arc<LibraryEntry>>,
    order: Vec<PresetKey>,
    path: Option<PathBuf>,
    allow_memory: bool,
    warning: Option<String>,
}

impl Default for Library {
    fn default() -> Self {
        let path = paths::user_file("Presets/Hazeum/library.hzlib");
        let mut library = Self::empty(path, false);
        if library.path.is_none() {
            library.warning = Some("The user settings folder is unavailable".into());
        } else if let Err(error) = library.reload() {
            library.warning = Some(error);
        }
        library
    }
}

impl Library {
    fn empty(path: Option<PathBuf>, allow_memory: bool) -> Self {
        let mut library = Self {
            factory: factory_bank(),
            banks: BTreeMap::new(),
            favorites: BTreeSet::new(),
            entries: BTreeMap::new(),
            order: Vec::new(),
            path,
            allow_memory,
            warning: None,
        };
        library.reindex();
        library
    }

    pub fn at(path: PathBuf) -> Result<Self, String> {
        let mut library = Self::empty(Some(path), false);
        library.reload()?;
        Ok(library)
    }

    pub fn memory() -> Self {
        Self::empty(None, true)
    }
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    fn reindex(&mut self) {
        self.entries.clear();
        self.order.clear();
        for bank in std::iter::once(&self.factory).chain(self.banks.values()) {
            for entry in rows(bank.clone()) {
                self.entries.insert(entry.key.clone(), Arc::new(entry));
            }
        }
        self.order.extend(self.entries.keys().cloned());
        self.order.sort_by_cached_key(|key| {
            let entry = &self.entries[key];
            (
                entry.category.to_lowercase(),
                entry.name().to_lowercase(),
                key.clone(),
            )
        });
        self.favorites.retain(|key| self.entries.contains_key(key));
    }

    fn reload(&mut self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let (banks, favorites) = read_store(path)?;
        if banks.contains_key(&self.factory.id) {
            return Err("User library conflicts with the factory bank".into());
        }
        let mut ids = BTreeSet::new();
        for bank in std::iter::once(&self.factory).chain(banks.values()) {
            for preset in &bank.presets {
                if !ids.insert(preset.id.as_str()) {
                    return Err(format!("Duplicate preset ID in library: {}", preset.id));
                }
            }
        }
        self.banks = banks;
        self.favorites = favorites;
        self.reindex();
        Ok(())
    }

    pub fn get(&self, key: &PresetKey) -> Option<&LibraryEntry> {
        self.entries.get(key).map(Arc::as_ref)
    }
    pub fn is_favorite(&self, key: &PresetKey) -> bool {
        self.favorites.contains(key)
    }

    pub fn entries(&self, query: &str, favorites_only: bool) -> Vec<&LibraryEntry> {
        let query = query.to_lowercase();
        self.order
            .iter()
            .map(|key| self.entries[key].as_ref())
            .filter(|entry| {
                (!favorites_only || self.is_favorite(entry.key())) && entry.matches(&query)
            })
            .collect()
    }

    /// Return categories from all banks, independently of the current search or favorites filter.
    pub fn categories(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for bank in std::iter::once(&self.factory).chain(self.banks.values()) {
            names.extend(category_names(bank));
        }
        names.extend(self.entries.values().map(|entry| entry.category.clone()));
        names
    }

    /// Save a favorite only after the complete library has been successfully written.
    pub fn toggle_favorite(&mut self, key: &PresetKey) -> Result<(), String> {
        self.transaction(|staged| {
            if !staged.entries.contains_key(key) {
                return Err("Preset is no longer in the library".into());
            }
            if !staged.favorites.remove(key) {
                staged.favorites.insert(key.clone());
            }
            Ok(())
        })
    }

    /// Import only selected presets, sharing their referenced resources. Conflicts are resolved by stable preset ID.
    pub fn install(
        &mut self,
        preview: ImportPreview,
        selected: &[PresetKey],
        policy: ConflictPolicy,
    ) -> Result<InstallResult, String> {
        if selected.is_empty() {
            return Ok(InstallResult::default());
        }
        if selected.len() > hzum::MAX_PRESETS {
            return Err("Too many selected presets".into());
        }
        // Validate the selected synth state before acquiring the library's write lock.
        let index: BTreeMap<_, _> = preview.entries.iter().map(|e| (e.key(), e)).collect();
        let mut seen = BTreeSet::new();
        let mut entries = Vec::new();
        for key in selected {
            if !seen.insert(key) {
                return Err("Duplicate selection".into());
            }
            let entry = index.get(key).ok_or("Selected preset was not found")?;
            entries.push(*entry);
        }
        let hashes = entries
            .iter()
            .flat_map(|e| e.preset().resources.iter().cloned())
            .collect();
        let resources = hzum::validate_selected_resources(&preview.bank.resources, &hashes)
            .map_err(|e| e.to_string())?;
        let params = crate::params::WaveParams::default();
        let registry = hzum::WaveRegistry::new(&params);
        for entry in entries {
            hzum::validate_preset_with_resources(entry.preset(), &resources, &registry)
                .map_err(|e| format!("{}: {e}", entry.name()))?;
        }
        self.transaction(move |staged| staged.install_inner(&preview, selected, policy))
    }

    fn install_inner(
        &mut self,
        preview: &ImportPreview,
        selected: &[PresetKey],
        policy: ConflictPolicy,
    ) -> Result<InstallResult, String> {
        let mut seen = BTreeSet::new();
        let mut incoming = Vec::new();
        let preview_index: BTreeMap<_, _> = preview.entries.iter().map(|e| (e.key(), e)).collect();
        for key in selected {
            if key.container_id != preview.bank.id || !seen.insert(key.preset_id.clone()) {
                return Err("Invalid or duplicate selection".into());
            }
            let entry = preview_index
                .get(key)
                .ok_or("Selected preset was not found")?;
            incoming.push(entry.preset().clone());
        }
        let existing: BTreeMap<_, _> = self
            .entries
            .values()
            .map(|e| (e.preset().id.clone(), e.clone()))
            .collect();
        let mut removals: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut additions = Vec::new();
        let mut result = InstallResult::default();
        for preset in incoming {
            if let Some(old) = existing.get(&preset.id) {
                let a = old.preset().computed_hash().map_err(|e| format!("{e:?}"))?;
                let b = preset.computed_hash().map_err(|e| format!("{e:?}"))?;
                if a == b {
                    result.skipped += 1;
                    continue;
                }
                match policy {
                    ConflictPolicy::Reject => {
                        return Err(format!("Conflicting preset ID: {}", preset.id));
                    }
                    ConflictPolicy::KeepExisting => {
                        result.skipped += 1;
                        continue;
                    }
                    ConflictPolicy::Replace if old.key.container_id == self.factory.id => {
                        return Err("Factory presets cannot be replaced".into());
                    }
                    ConflictPolicy::Replace => {}
                }
                removals
                    .entry(old.key.container_id.clone())
                    .or_default()
                    .insert(preset.id.clone());
                if self.favorites.remove(old.key()) {
                    self.favorites.insert(PresetKey {
                        container_id: preview.bank.id.clone(),
                        preset_id: preset.id.clone(),
                    });
                }
                result.replaced += 1;
            } else {
                result.installed += 1;
            }
            additions.push(preset);
        }
        if additions.is_empty() {
            return Ok(result);
        }
        for (id, removed) in removals {
            let bank = self.banks.get_mut(&id).ok_or("Missing source bank")?;
            let bank = Arc::make_mut(bank);
            bank.presets.retain(|p| !removed.contains(&p.id));
            let used: BTreeSet<_> = bank
                .presets
                .iter()
                .flat_map(|p| p.resources.iter().cloned())
                .collect();
            bank.resources.retain(|hash, _| used.contains(hash));
        }
        {
            if preview.bank.id == self.factory.id {
                return Err("Factory bank cannot be modified".into());
            }
            let bank = self
                .banks
                .entry(preview.bank.id.clone())
                .or_insert_with(|| Arc::new(empty_bank(&preview.bank)));
            let bank = Arc::make_mut(bank);
            // A bank ID must not silently change the meaning of an existing category.
            let old_categories: BTreeMap<_, _> =
                bank.categories.iter().map(|c| (c.id.as_str(), c)).collect();
            let mut new_categories = Vec::new();
            for category in &preview.bank.categories {
                if let Some(old) = old_categories.get(category.id.as_str()) {
                    if old.name != category.name || old.parent != category.parent {
                        return Err(format!("Conflicting category ID: {}", category.id));
                    }
                } else {
                    new_categories.push(category.clone());
                }
            }
            bank.categories.extend(new_categories);
            let mut inserted = BTreeSet::new();
            for preset in &additions {
                for hash in &preset.resources {
                    if !inserted.insert(hash.clone()) {
                        continue;
                    }
                    let resource = preview
                        .bank
                        .resources
                        .get(hash)
                        .ok_or("Missing preset resource")?;
                    hzum::Resource::insert_shared(
                        &mut bank.resources,
                        hash.clone(),
                        resource.clone(),
                    )
                    .map_err(|error| error.to_string())?;
                }
            }
            for preset in additions {
                bank.presets.push(preset);
            }
        }
        self.banks.retain(|_, bank| !bank.presets.is_empty());
        self.reindex();
        Ok(result)
    }

    /// Export selected entries from one source bank as a standard HZUM file.
    pub fn export(&self, path: &Path, selected: &[PresetKey]) -> Result<(), String> {
        let first = selected.first().ok_or("Select at least one preset")?;
        let bank = self.get(first).ok_or("Preset not found")?.bank.clone();
        let mut ids = BTreeSet::new();
        for key in selected {
            if key.container_id != bank.id
                || self.get(key).is_none()
                || !ids.insert(key.preset_id.clone())
            {
                return Err("Export selection must contain distinct presets from one bank".into());
            }
        }
        let mut subset = empty_bank(&bank);
        subset.presets = bank
            .presets
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect();
        let resources: BTreeSet<_> = subset
            .presets
            .iter()
            .flat_map(|p| p.resources.iter().cloned())
            .collect();
        for hash in resources {
            let resource = bank.resources.get(&hash).ok_or("Missing preset resource")?;
            subset.resources.insert(hash, resource.clone());
        }
        hzum::write_atomic(path, &subset).map_err(|e| format!("{e:?}"))
    }

    pub fn is_factory(&self, key: &PresetKey) -> bool {
        key.container_id == self.factory.id || crate::presets::is_factory_bank_id(&key.container_id)
    }

    pub fn entries_filtered(
        &self,
        query: &str,
        favorites_only: bool,
        category: Option<&str>,
        tag: Option<&str>,
        scope: BankScope,
    ) -> Vec<&LibraryEntry> {
        let query = query.to_lowercase();
        let tag_low = tag.map(str::to_lowercase);
        self.order
            .iter()
            .map(|key| self.entries[key].as_ref())
            .filter(|entry| {
                let scope_ok = match scope {
                    BankScope::All => true,
                    BankScope::Factory => self.is_factory(entry.key()),
                    BankScope::User => !self.is_factory(entry.key()),
                };
                scope_ok
                    && (!favorites_only || self.is_favorite(entry.key()))
                    && category.is_none_or(|c| entry.category() == c)
                    && tag_low
                        .as_ref()
                        .is_none_or(|t| entry.tags().iter().any(|et| et.eq_ignore_ascii_case(t)))
                    && entry.matches(&query)
            })
            .collect()
    }

    pub fn all_tags(&self) -> Vec<String> {
        let mut tags = BTreeSet::new();
        for entry in self.entries.values() {
            for tag in entry.tags() {
                if !tag.trim().is_empty() {
                    tags.insert(tag.to_lowercase());
                }
            }
        }
        tags.into_iter().collect()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Navigation uses the same individual filters as entries_filtered"
    )]
    pub fn adjacent(
        &self,
        current: Option<&PresetKey>,
        delta: isize,
        query: &str,
        favorites_only: bool,
        category: Option<&str>,
        tag: Option<&str>,
        scope: BankScope,
    ) -> Option<PresetKey> {
        let list = self.entries_filtered(query, favorites_only, category, tag, scope);
        if list.is_empty() {
            return None;
        }
        let pos = current
            .and_then(|key| list.iter().position(|e| e.key() == key))
            .unwrap_or(0);
        let next = (pos as isize + delta).rem_euclid(list.len() as isize) as usize;
        Some(list[next].key().clone())
    }

    /// Duplicate any factory or user preset into the User bank with a fresh UUID.
    pub fn duplicate_preset(&mut self, key: &PresetKey) -> Result<PresetKey, String> {
        let source = self.get(key).ok_or("Preset not found")?.clone();
        self.transaction(|staged| {
            let new_id = hzum::new_id();
            let mut copy = source.preset().clone();
            copy.id = new_id.clone();
            copy.origin = hzum::Origin {
                container_id: USER_BANK_ID.into(),
                preset_id: new_id.clone(),
                unknown: hzum::Map::new(),
            };
            copy.meta.name = format!("{} (Copy)", copy.meta.name);
            copy.category_id = None;
            copy.content_hash = copy.computed_hash().map_err(|e| e.to_string())?;
            let bank = staged.banks.entry(USER_BANK_ID.into()).or_insert_with(|| {
                Arc::new(Container::new(
                    USER_BANK_ID.into(),
                    hzum::ContainerMeta {
                        name: "User Presets".into(),
                        author: "User".into(),
                        description: "User-created and duplicated presets".into(),
                        app_version: env!("CARGO_PKG_VERSION").into(),
                        ..Default::default()
                    },
                ))
            });
            let bank = Arc::make_mut(bank);
            for hash in &copy.resources {
                if let Some(res) = source.resources().get(hash) {
                    hzum::Resource::insert_shared(&mut bank.resources, hash.clone(), res.clone())
                        .map_err(|e| e.to_string())?;
                }
            }
            bank.presets.push(copy);
            staged.reindex();
            Ok(PresetKey {
                container_id: USER_BANK_ID.into(),
                preset_id: new_id,
            })
        })
    }

    /// Rename a user preset atomically. Immutable factory presets cannot be renamed.
    pub fn rename_preset(&mut self, key: &PresetKey, new_name: String) -> Result<(), String> {
        let trimmed = new_name.trim().to_string();
        if trimmed.is_empty() {
            return Err("Preset name cannot be empty".into());
        }
        if self.is_factory(key) {
            return Err("Factory presets cannot be renamed; duplicate it first".into());
        }
        self.transaction(|staged| {
            let bank = staged
                .banks
                .get_mut(&key.container_id)
                .ok_or("User bank not found")?;
            let bank = Arc::make_mut(bank);
            let preset = bank
                .presets
                .iter_mut()
                .find(|p| p.id == key.preset_id)
                .ok_or("Preset not found")?;
            preset.meta.name = trimmed;
            preset.revision = preset.revision.saturating_add(1);
            preset.content_hash = preset.computed_hash().map_err(|e| e.to_string())?;
            staged.reindex();
            Ok(())
        })
    }

    /// Delete a user preset atomically and prune unreferenced resources.
    pub fn delete_preset(&mut self, key: &PresetKey) -> Result<(), String> {
        if self.is_factory(key) {
            return Err("Factory presets cannot be deleted".into());
        }
        self.transaction(|staged| {
            let bank = staged
                .banks
                .get_mut(&key.container_id)
                .ok_or("User bank not found")?;
            let bank = Arc::make_mut(bank);
            let before = bank.presets.len();
            bank.presets.retain(|p| p.id != key.preset_id);
            if bank.presets.len() == before {
                return Err("Preset not found".into());
            }
            let used: BTreeSet<_> = bank
                .presets
                .iter()
                .flat_map(|p| p.resources.iter().cloned())
                .collect();
            bank.resources.retain(|hash, _| used.contains(hash));
            staged.banks.retain(|_, b| !b.presets.is_empty());
            staged.favorites.remove(key);
            staged.reindex();
            Ok(())
        })
    }

    /// Export an entire bank (factory or user) to a standalone `.hzum` file.
    pub fn export_bank(&self, path: &Path, bank_id: &str) -> Result<(), String> {
        let bank = if bank_id == self.factory.id {
            &self.factory
        } else {
            self.banks.get(bank_id).ok_or("Bank not found")?
        };
        hzum::write_atomic(path, bank).map_err(|e| format!("{e:?}"))
    }

    fn transaction<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.path.is_none() && !self.allow_memory {
            return Err("The user settings folder is unavailable".into());
        }
        let _lock = if let Some(path) = &self.path {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path.with_extension("lock"))
                .map_err(|e| e.to_string())?;
            file.try_lock()
                .map_err(|e| format!("Library is in use: {e}"))?;
            Some(file)
        } else {
            None
        };
        let mut staged = self.clone();
        staged.reload()?;
        let result = change(&mut staged)?;
        if let Some(path) = &staged.path {
            write_store(path, &staged.banks, &staged.favorites)?;
        }
        staged.warning = None;
        *self = staged;
        Ok(result)
    }
}

fn read_store(path: &Path) -> Result<StoredLibrary, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((BTreeMap::new(), BTreeSet::new()));
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_STORE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_STORE {
        return Err("Library exceeds the size limit".into());
    }
    let mut cursor = Cursor::new(bytes.as_slice());
    let mut magic = [0; 5];
    cursor
        .read_exact(&mut magic)
        .map_err(|_| "Truncated library")?;
    if &magic != MAGIC {
        return Err("Unknown library format".into());
    }
    let count = read_u32(&mut cursor)? as usize;
    if count > MAX_BANKS {
        return Err("Too many library banks".into());
    }
    let mut banks = BTreeMap::new();
    for _ in 0..count {
        let len = read_u64(&mut cursor)?;
        let remaining = bytes.len() as u64 - cursor.position();
        if len > remaining || len > MAX_STORE {
            return Err("Invalid library bank length".into());
        }
        let start = cursor.position() as usize;
        let end = start + len as usize;
        let decoded = hzum::decode(&bytes[start..end]).map_err(|e| e.to_string())?;
        if decoded
            .issues
            .iter()
            .any(|issue| issue.code == "container_hash")
        {
            return Err("Library bank integrity check failed".into());
        }
        let bank = migrate_bank(decoded.into_container().map_err(|e| e.to_string())?)?;
        cursor.set_position(end as u64);
        if banks.insert(bank.id.clone(), Arc::new(bank)).is_some() {
            return Err("Duplicate library bank".into());
        }
    }
    let count = read_u32(&mut cursor)? as usize;
    if count > MAX_FAVORITES {
        return Err("Too many favorites".into());
    }
    let mut favorites = BTreeSet::new();
    for _ in 0..count {
        let mut ids = [0; 72];
        cursor
            .read_exact(&mut ids)
            .map_err(|_| "Truncated favorites")?;
        let container_id = std::str::from_utf8(&ids[..36])
            .map_err(|_| "Invalid favorite ID")?
            .to_owned();
        let preset_id = std::str::from_utf8(&ids[36..])
            .map_err(|_| "Invalid favorite ID")?
            .to_owned();
        if uuid::Uuid::parse_str(&container_id).is_err()
            || uuid::Uuid::parse_str(&preset_id).is_err()
        {
            return Err("Invalid favorite ID".into());
        }
        favorites.insert(PresetKey {
            container_id,
            preset_id,
        });
    }
    if cursor.position() != bytes.len() as u64 {
        return Err("Unexpected trailing library data".into());
    }
    Ok((banks, favorites))
}

fn read_u32(reader: &mut impl Read) -> Result<u32, String> {
    let mut bytes = [0; 4];
    reader
        .read_exact(&mut bytes)
        .map_err(|_| "Truncated library")?;
    Ok(u32::from_le_bytes(bytes))
}
fn read_u64(reader: &mut impl Read) -> Result<u64, String> {
    let mut bytes = [0; 8];
    reader
        .read_exact(&mut bytes)
        .map_err(|_| "Truncated library")?;
    Ok(u64::from_le_bytes(bytes))
}

fn write_store(path: &Path, banks: &StoredBanks, favorites: &Favorites) -> Result<(), String> {
    if banks.len() > MAX_BANKS || favorites.len() > MAX_FAVORITES {
        return Err("Library limit exceeded".into());
    }
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        file.write_all(MAGIC)
            .and_then(|_| file.write_all(&(banks.len() as u32).to_le_bytes()))
            .map_err(|e| e.to_string())?;
        let mut size = 9u64;
        for bank in banks.values() {
            let bytes = hzum::encode(bank).map_err(|e| format!("{e:?}"))?;
            size = size
                .checked_add(8 + bytes.len() as u64)
                .ok_or("Library size overflow")?;
            if size + 4 + 72 * favorites.len() as u64 > MAX_STORE {
                return Err("Library exceeds the size limit".into());
            }
            file.write_all(&(bytes.len() as u64).to_le_bytes())
                .and_then(|_| file.write_all(&bytes))
                .map_err(|e| e.to_string())?;
        }
        file.write_all(&(favorites.len() as u32).to_le_bytes())
            .map_err(|e| e.to_string())?;
        for key in favorites {
            if key.container_id.len() != 36 || key.preset_id.len() != 36 {
                return Err("Invalid favorite ID".into());
            }
            file.write_all(key.container_id.as_bytes())
                .and_then(|_| file.write_all(key.preset_id.as_bytes()))
                .map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&temporary, path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(parent) = path.parent() {
            // A failed directory sync cannot undo an already successful rename.
            let _ = File::open(parent).and_then(|dir| dir.sync_all());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use hzum::{ResourceKind, Value};

    #[test]
    fn resource_kind_collision_does_not_modify_the_library() {
        let mut source = crate::presets::factory_bank();
        source.id = hzum::new_id();
        source.presets.truncate(2);
        for preset in &mut source.presets {
            preset.id = hzum::new_id();
            preset.origin.container_id = source.id.clone();
            preset.origin.preset_id = preset.id.clone();
        }
        let first = source.presets[0].id.clone();
        let second = source.presets[1].id.clone();
        let (hash, resource) =
            hzum::Resource::wavetable(&crate::presets::TableShape::AnalogSaw.cached()).unwrap();
        source.resources.insert(hash.clone(), resource);
        for preset in &mut source.presets {
            let mut slots = std::collections::BTreeMap::new();
            slots.insert("A".into(), Value::String(hash.clone()));
            let mut section = std::collections::BTreeMap::new();
            section.insert("version".into(), Value::UInt(1));
            section.insert("slots".into(), Value::Map(slots));
            preset
                .sections
                .insert("wavetables".into(), Value::Map(section));
            if !preset.resources.contains(&hash) {
                preset.resources.push(hash.clone());
            }
        }

        let mut sample_bank = source.clone();
        sample_bank.resources.get_mut(&hash).unwrap().kind = ResourceKind::Sample;
        sample_bank.presets[0].sections.remove("wavetables");
        let sample_preview = ImportPreview::from_container(sample_bank).unwrap();
        let sample_key = sample_preview
            .entries()
            .iter()
            .find(|e| e.key().preset_id == first)
            .unwrap()
            .key()
            .clone();
        let wave_preview = ImportPreview::from_container(source).unwrap();
        let wave_key = wave_preview
            .entries()
            .iter()
            .find(|e| e.key().preset_id == second)
            .unwrap()
            .key()
            .clone();
        let mut library = Library::memory();
        library
            .install(
                sample_preview,
                std::slice::from_ref(&sample_key),
                ConflictPolicy::Reject,
            )
            .unwrap();
        let error = library
            .install(
                wave_preview,
                std::slice::from_ref(&wave_key),
                ConflictPolicy::Reject,
            )
            .unwrap_err();
        assert!(error.contains("resource_conflict"), "{error}");
        assert!(library.get(&sample_key).is_some());
        assert!(library.get(&wave_key).is_none());
        assert_eq!(
            library.get(&sample_key).unwrap().resources()[&hash].kind,
            ResourceKind::Sample
        );
    }
}
