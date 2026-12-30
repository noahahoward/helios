//! The models Helios recommends. `scripts/update-catalog.py` writes the file, and only models that passed the tests of
//! `docs/findings/models.md` are in it.
use crate::memory::{Fit, GB};
use helios_core::Json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Weights,
    Vision,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    pub role: Role,
    pub repo: String,
    pub revision: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

impl ModelFile {
    pub fn address(&self) -> String {
        format!("https://huggingface.co/{}/resolve/{}/{}", self.repo, self.revision, self.path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// One sentence for somebody who has never heard of it.
    pub line: String,
    pub maker: String,
    pub sees: bool,
    pub hears: bool,
    pub licence: String,
    /// GB of memory a computer should have for it.
    pub memory: u64,
    pub architecture: String,
    pub files: Vec<ModelFile>,
}

impl Entry {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }
    pub fn file(&self, role: Role) -> Option<&ModelFile> {
        self.files.iter().find(|file| file.role == role)
    }
    /// Whether this computer is large enough, however full it is right now.
    pub fn suits(&self, physical: u64) -> Fit {
        // Makers count 16 GB as 16 × 1024³, and a little of it is always taken.
        let wanted = self.memory * GB;
        if physical >= wanted { Fit::Fits } else { Fit::TooBig { short: wanted - physical } }
    }
}

pub fn all() -> Vec<Entry> {
    read(include_bytes!("../catalog.json")).expect("the catalogue is part of the program and tested")
}

fn read(bytes: &[u8]) -> Option<Vec<Entry>> {
    let Ok(Json::List(items)) = Json::parse(bytes) else { return None };
    items.iter().map(entry).collect()
}

fn entry(json: &Json) -> Option<Entry> {
    let text = |json: &Json, key: &str| json.get(key)?.as_str().map(String::from);
    let number = |json: &Json, key: &str| u64::try_from(json.get(key)?.as_int()?).ok();
    let Some(Json::List(files)) = json.get("files") else { return None };
    let file = |file: &Json| {
        Some(ModelFile {
            role: if file.get("role")?.as_str()? == "vision" { Role::Vision } else { Role::Weights },
            repo: text(file, "repo")?,
            revision: text(file, "revision")?,
            path: text(file, "path")?,
            bytes: number(file, "bytes")?,
            sha256: text(file, "sha256")?,
        })
    };
    Some(Entry {
        name: text(json, "name")?,
        line: text(json, "line")?,
        maker: text(json, "maker")?,
        sees: json.get("sees")?.as_bool()?,
        hears: json.get("hears")?.as_bool()?,
        licence: text(json, "licence")?,
        memory: number(json, "memory")?,
        architecture: text(json, "architecture")?,
        files: files.iter().map(file).collect::<Option<_>>()?,
    })
}

/// The one to suggest first: the largest that is made for this much memory with room to spare for the user's own apps.
pub fn recommended(entries: &[Entry], physical: u64) -> Option<&Entry> {
    entries
        .iter()
        .filter(|entry| entry.suits(physical) == Fit::Fits && entry.memory <= 16 && entry.sees)
        .max_by_key(|entry| (entry.memory, entry.line.contains("best start")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_complete() {
        let entries = all();
        assert!(entries.len() >= 5);
        for entry in &entries {
            assert_eq!(entry.files.iter().filter(|file| file.role == Role::Weights).count(), 1, "{}", entry.name);
            assert_eq!(entry.sees, entry.file(Role::Vision).is_some(), "{}: what it can do and what is downloaded belong together", entry.name);
            assert!(entry.line.ends_with('.') && !entry.licence.is_empty() && entry.memory * GB > entry.bytes(), "{}", entry.name);
            for file in &entry.files {
                assert!(file.sha256.len() == 64 && file.revision.len() == 40 && file.bytes > 100_000_000, "{}", file.path);
                assert!(file.path.ends_with(".gguf") && !file.path.contains(".."), "{}", file.path);
            }
        }
        let mut names: Vec<_> = entries.iter().map(|entry| &entry.name).collect();
        names.dedup();
        assert_eq!(names.len(), entries.len());
    }

    #[test]
    fn there_is_one_for_every_computer() {
        let entries = all();
        let name = |gb| recommended(&entries, gb * GB).map(|entry| entry.memory);
        assert_eq!([name(4), name(8), name(16), name(128)], [None, Some(8), Some(16), Some(16)]);
        assert!(recommended(&entries, 16 * GB).unwrap().bytes() < 8_000_000_000, "light on purpose");
    }

    #[test]
    fn a_damaged_list_is_no_list() {
        assert!(read(b"{}").is_none() && read(br#"[{"name":"x"}]"#).is_none());
    }
}
