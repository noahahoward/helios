//! Which models are on this computer. Helios has a folder of its own and also finds what other programs keep in the shared
//! cache of Hugging Face. It never deletes or changes anything there.
use crate::{Entry, ModelFile, Role};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub weights: PathBuf,
    pub vision: Option<PathBuf>,
    /// Nothing needs it, so a model is complete without it.
    pub drafter: Option<PathBuf>,
    /// All files are Helios' own, so it may delete them.
    pub is_ours: bool,
}

#[derive(Debug, Clone)]
pub struct Library {
    pub own: PathBuf,
    pub shared: Option<PathBuf>,
}

impl Library {
    /// The usual places on this computer.
    pub fn usual() -> Self {
        let variable = |name| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let shared = variable("HF_HUB_CACHE")
            .or_else(|| variable("HF_HOME").map(|home| home.join("hub")))
            .or_else(|| std::env::home_dir().map(|home| home.join(".cache/huggingface/hub")));
        Self { own: helios_core::paths::models(), shared }
    }

    /// Where Helios puts this file. While it is incomplete, its name ends in `.part`.
    pub fn place(&self, file: &ModelFile) -> PathBuf {
        self.own.join(&file.repo).join(&file.revision).join(&file.path)
    }

    pub fn part(&self, file: &ModelFile) -> PathBuf {
        let mut name = self.place(file).into_os_string();
        name.push(".part");
        name.into()
    }

    fn find(&self, file: &ModelFile) -> Option<(PathBuf, bool)> {
        let is_whole = |path: &Path| path.metadata().is_ok_and(|facts| facts.is_file() && facts.len() == file.bytes);
        let own = self.place(file);
        if is_whole(&own) {
            return Some((own, true));
        }
        // The cache stores each file under its checksum, and the program that fetched it has compared the two. So the name says
        // whether it is the same file, also in another version of the page.
        let model = self.shared.as_ref()?.join(format!("models--{}", file.repo.replace('/', "--")));
        let is_same = |path: &PathBuf| is_whole(path) && path.canonicalize().is_ok_and(|real| real.file_name() == Some(file.sha256.as_ref()));
        let versions = model.join("snapshots").read_dir().ok()?.flatten();
        let found = versions.map(|version| version.path().join(&file.path)).find(is_same);
        found.map(|path| (path, false))
    }

    /// None if something is missing that the model does not work without.
    pub fn installed(&self, entry: &Entry) -> Option<Installed> {
        let mut installed = Installed { weights: PathBuf::new(), vision: None, drafter: None, is_ours: true };
        for file in &entry.files {
            let Some((path, is_ours)) = self.find(file) else {
                if file.role == Role::Drafter {
                    continue;
                }
                return None;
            };
            installed.is_ours &= is_ours;
            match file.role {
                // Of several parts the engine gets the first, and finds the others beside it.
                Role::Weights if installed.weights.as_os_str().is_empty() => installed.weights = path,
                Role::Weights if installed.weights.parent() != path.parent() => return None,
                Role::Weights => {}
                Role::Vision => installed.vision = Some(path),
                Role::Drafter => installed.drafter = Some(path),
            }
        }
        Some(installed)
    }

    pub fn missing<'a>(&self, entry: &'a Entry) -> Vec<&'a ModelFile> {
        entry.files.iter().filter(|file| self.find(file).is_none()).collect()
    }

    /// What is here already of an interrupted download.
    pub fn begun(&self, entry: &Entry) -> u64 {
        let length = |path: &Path| path.metadata().map_or(0, |facts| facts.len());
        let has_part = entry.files.iter().any(|file| self.part(file).exists());
        let whole: u64 = entry.files.iter().filter(|file| self.find(file).is_some()).map(|file| file.bytes).sum();
        if has_part { whole + entry.files.iter().map(|file| length(&self.part(file)).min(file.bytes)).sum::<u64>() } else { 0 }
    }

    /// Deletes what Helios downloaded for this model, and nothing else. `others` are the models that stay, because two may
    /// share a file.
    pub fn remove(&self, entry: &Entry, others: &[Entry]) -> io::Result<()> {
        for file in &entry.files {
            if others.iter().any(|other| other.name != entry.name && other.files.contains(file) && self.installed(other).is_some()) {
                continue;
            }
            for path in [self.place(file), self.part(file)] {
                match fs::remove_file(&path) {
                    Err(problem) if problem.kind() != io::ErrorKind::NotFound => return Err(problem),
                    _ => {}
                }
            }
            // The folders around it, as long as they are empty.
            let place = self.place(file);
            for folder in place.ancestors().skip(1).take_while(|folder| *folder != self.own) {
                if fs::remove_dir(folder).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    pub struct Place(pub PathBuf);
    impl Place {
        pub fn new() -> Self {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let folder = std::env::temp_dir().join(format!("helios-models-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
        pub fn library(&self) -> Library {
            Library { own: self.0.join("own"), shared: Some(self.0.join("shared")) }
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn file(role: Role, path: &str, content: &[u8]) -> ModelFile {
        use sha2::{Digest, Sha256};
        let sha256 = Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect();
        ModelFile { role, repo: "maker/model".into(), revision: "abc".into(), path: path.into(), bytes: content.len() as u64, sha256 }
    }
    pub fn entry(name: &str, files: Vec<ModelFile>) -> Entry {
        let text = String::new;
        Entry {
            name: name.into(),
            line: text(),
            maker: text(),
            sees: true,
            hears: false,
            licence: text(),
            first: false,
            first_from: None,
            stronger: false,
            architecture: text(),
            files,
        }
    }
    pub fn put(path: &Path, content: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// The way the shared cache keeps a file: under its checksum, with links from every version.
    #[cfg(unix)]
    pub fn share(place: &Place, version: &str, file: &ModelFile, content: &[u8], sum: &str) -> PathBuf {
        let model = place.0.join("shared/models--maker--model");
        put(&model.join("blobs").join(sum), content);
        let link = model.join("snapshots").join(version).join(&file.path);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(model.join("blobs").join(sum), &link).unwrap();
        link
    }

    #[cfg(unix)]
    #[test]
    fn finds_its_own_and_what_others_have() {
        let place = Place::new();
        let library = place.library();
        let model = entry("m", vec![file(Role::Weights, "w.gguf", b"weights"), file(Role::Vision, "sub/v.gguf", b"eyes")]);
        assert!(library.installed(&model).is_none() && library.missing(&model).len() == 2);
        put(&library.place(&model.files[0]), b"weights");
        assert!(library.installed(&model).is_none() && library.missing(&model) == [&model.files[1]]);
        let eyes = &model.files[1];
        share(&place, "another-version", eyes, b"eye", &eyes.sha256);
        assert!(library.installed(&model).is_none(), "not complete");
        share(&place, "another-version", eyes, b"lies", "0123");
        assert!(library.installed(&model).is_none(), "as long, but another file");
        let shared = share(&place, "another-version", eyes, b"eyes", &eyes.sha256);
        let found = library.installed(&model).unwrap();
        assert_eq!((found.weights, found.vision, found.is_ours), (library.place(&model.files[0]), Some(shared), false));
    }

    #[test]
    fn a_model_is_complete_without_the_file_that_only_makes_it_faster() {
        let place = Place::new();
        let library = place.library();
        let model = entry("m", vec![file(Role::Weights, "w.gguf", b"weights"), file(Role::Drafter, "d.gguf", b"guess")]);
        put(&library.place(&model.files[1]), b"guess");
        assert!(library.installed(&model).is_none(), "alone it is nothing");
        put(&library.place(&model.files[0]), b"weights");
        assert_eq!(library.installed(&model).unwrap().drafter, Some(library.place(&model.files[1])));
        put(&library.place(&model.files[1]), b"gue");
        assert_eq!(library.installed(&model).unwrap().drafter, None, "half of it is never given to the engine");
        assert_eq!(library.missing(&model), [&model.files[1]], "but it can still be fetched");
    }

    /// The engine is given the first part and looks for the others beside it.
    #[test]
    fn a_model_in_parts_is_known_by_its_first_one_and_they_lie_together() {
        let place = Place::new();
        let library = place.library();
        let model = entry("m", vec![file(Role::Weights, "q/w-00001-of-00002.gguf", b"one"), file(Role::Weights, "q/w-00002-of-00002.gguf", b"two")]);
        put(&library.place(&model.files[0]), b"one");
        assert!(library.installed(&model).is_none());
        put(&library.place(&model.files[1]), b"two");
        assert_eq!(library.installed(&model).unwrap().weights, library.place(&model.files[0]));
        let apart = entry("m", vec![model.files[0].clone(), file(Role::Weights, "r/w-00002-of-00002.gguf", b"two")]);
        put(&library.place(&apart.files[1]), b"two");
        assert!(library.installed(&apart).is_none(), "nothing could load them");
    }

    #[cfg(unix)]
    #[test]
    fn deletes_only_its_own() {
        let place = Place::new();
        let library = place.library();
        let (common, alone) = (file(Role::Vision, "v.gguf", b"eyes"), file(Role::Weights, "a.gguf", b"aa"));
        let (a, b) = (entry("a", vec![alone, common.clone()]), entry("b", vec![file(Role::Weights, "b.gguf", b"b"), common.clone()]));
        for file in a.files.iter().chain(&b.files) {
            put(&library.place(file), &vec![0; file.bytes as usize]);
        }
        let shared = share(&place, "x", &a.files[0], b"aa", &a.files[0].sha256);
        let stranger = library.own.join("maker/notes.txt");
        put(&stranger, b"mine");
        library.remove(&a, &[a.clone(), b.clone()]).unwrap();
        assert!(!library.place(&a.files[0]).exists() && shared.exists() && library.installed(&b).is_some(), "the other model still needs the vision file");
        assert!(library.installed(&a).is_some(), "it is still here through the other program");
        fs::remove_file(&shared).unwrap();
        library.remove(&b, &[a.clone(), b.clone()]).unwrap();
        assert!(!library.own.join("maker/model").exists() && stranger.exists());
        library.remove(&b, &[]).unwrap();
    }
}
