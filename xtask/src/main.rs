//! Checks and builds of Helios. `cargo xtask check` looks at what the compiler does not: who may use whom, who may use
//! unsafe code, who may go online, and which licences came in.
#![forbid(unsafe_code)]
#[cfg(test)]
mod release;

use helios_core::Json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// Lowest first. A crate may use only those before it. The two system crates stand side by side.
const LAYERS: &[&[&str]] = &[
    &["helios-core", "helios-voiceprint"],
    &["helios-actions"],
    &["helios-platform"],
    &["helios-mcp"],
    &["helios-mac", "helios-windows"],
    &["helios-models"],
    &["helios-engine"],
    &["helios-fast"],
    &["helios-agent"],
    &["helios-voice"],
    &["helios-screens"],
    &["helios-ui"],
    &["helios", "helios-guard", "helios-download", "helios-search", "helios-connect", "helios-controller", "helios-lab"],
];
/// What Helios is built for. Crates that only other systems need never get into it.
const SYSTEMS: &[&str] = &["aarch64-apple-darwin", "x86_64-pc-windows-msvc"];
/// Stand-ins for tests, the app Helios is tried out on, and this program.
const TOOLS: &[&str] = &["helios-test", "helios-fixture", "xtask"];
/// The practice app is not part of Helios. It needs the real controls of the system, and those are reached only this way.
const MAY_USE_UNSAFE: &[&str] = &["helios-mac", "helios-windows", "helios-fixture"];
const MAY_GO_ONLINE: &[&str] = &["helios-download", "helios-search", "helios-connect"];
/// Holds only what a build step generated. That needs unsafe code, so nothing may be written there by hand.
const GENERATED: &str = "helios-screens";
/// Crates that open network connections.
const NETWORK: &[&str] =
    &["attohttpc", "curl", "h2", "hyper", "isahc", "minreq", "native-tls", "openssl", "quinn", "reqwest", "rustls", "surf", "tokio", "tungstenite", "ureq"];
const NETWORK_WORDS: &[&str] = &[
    "TcpStream",
    "TcpListener",
    "UdpSocket",
    "to_socket_addrs",
    "ToSocketAddrs",
    "NSURLSession",
    "NSURLConnection",
    "dataWithContentsOfURL",
    "NWConnection",
    "WinHttp",
    "WinInet",
    "WSASocket",
];
/// Another program could go online in Helios' place. Only the system crates start programs, and those lock them in; the guard
/// starts what it is given.
const MAY_START_PROGRAMS: &[&str] = &["helios-mac", "helios-windows", "helios-guard", "xtask"];
const LICENCES: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "CDLA-Permissive-2.0", // only for data: the list of root certificates
    "GPL-3.0-only",
    "ISC",
    "MIT",
    "MIT-0",
    "MPL-2.0",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
];

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("check") => report(check(Path::new("."))),
        _ => {
            eprintln!("cargo xtask check     who uses whom, unsafe code, network, licences");
            ExitCode::from(64)
        }
    }
}

fn report(problems: Vec<String>) -> ExitCode {
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!("The crates keep the rules.");
    }
    ExitCode::from(u8::from(!problems.is_empty()))
}

#[derive(Default)]
struct Package {
    name: String,
    folder: PathBuf,
    licence: String,
    ours: bool,
    /// Names used in the finished program, without those only tests or build scripts use.
    uses: BTreeSet<String>,
}

fn check(root: &Path) -> Vec<String> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(SYSTEMS.iter().flat_map(|system| ["--filter-platform", system]))
        .current_dir(root)
        .output()
        .expect("cargo runs");
    if !output.status.success() {
        return vec![format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr))];
    }
    let packages = read(&Json::parse(&output.stdout).expect("cargo writes JSON"));
    let mut problems = rules(&packages);
    let workspace = fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    if !forbids_unsafe(&workspace) {
        problems.push("the workspace does not forbid unsafe code".into());
    }
    if turns_on_debug_in_release(&workspace) {
        problems.push("a profile of the workspace switches debug assertions".into());
    }
    for package in packages.values().filter(|p| p.ours) {
        problems.extend(sources(&package.name, &package.folder));
    }
    problems
}

fn list<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    if let Some(Json::List(items)) = json.get(key) { items } else { &[] }
}

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_default()
}

/// By cargo's identifier, because two versions of one crate may be there.
fn read(metadata: &Json) -> BTreeMap<String, Package> {
    let ours: BTreeSet<_> = list(metadata, "workspace_members").iter().filter_map(Json::as_str).collect();
    let mut packages: BTreeMap<_, _> = list(metadata, "packages")
        .iter()
        .map(|json| {
            let folder = Path::new(text(json, "manifest_path")).parent().unwrap_or(Path::new("")).into();
            let package = Package {
                name: text(json, "name").into(),
                folder,
                licence: text(json, "license").into(),
                ours: ours.contains(text(json, "id")),
                ..Package::default()
            };
            (text(json, "id").to_string(), package)
        })
        .collect();
    for node in metadata.get("resolve").map(|r| list(r, "nodes")).unwrap_or_default() {
        let uses = list(node, "deps")
            .iter()
            .filter(|dep| list(dep, "dep_kinds").iter().any(|kind| kind.get("kind") == Some(&Json::Null)))
            .map(|dep| text(dep, "pkg").to_string());
        if let Some(package) = packages.get_mut(text(node, "id")) {
            package.uses = uses.collect();
        }
    }
    packages
}

fn layer(name: &str) -> Option<usize> {
    LAYERS.iter().position(|layer| layer.contains(&name))
}

fn rules(packages: &BTreeMap<String, Package>) -> Vec<String> {
    let mut problems = vec![];
    for package in packages.values() {
        let name = package.name.as_str();
        if !package.ours {
            if !licence_is_fine(&package.licence) {
                problems.push(format!("{name} has the licence \"{}\", which nobody has looked at", package.licence));
            }
            continue;
        }
        if TOOLS.contains(&name) {
            continue;
        }
        let Some(mine) = layer(name) else {
            problems.push(format!("{name} has no place in the order of the crates (xtask, LAYERS)"));
            continue;
        };
        for used in package.uses.iter().filter_map(|id| packages.get(id)).filter(|p| p.ours) {
            if layer(&used.name).is_none_or(|theirs| theirs >= mine) {
                problems.push(format!("{name} uses {}, which does not stand below it", used.name));
            }
        }
        if !MAY_GO_ONLINE.contains(&name) {
            for used in everything_under(package, packages).into_iter().filter(|used| NETWORK.contains(&used.as_str())) {
                problems.push(format!("{name} could go online through {used}"));
            }
        }
    }
    problems
}

fn everything_under(package: &Package, packages: &BTreeMap<String, Package>) -> BTreeSet<String> {
    let (mut seen, mut next) = (BTreeSet::new(), package.uses.iter().collect::<Vec<_>>());
    while let Some(id) = next.pop() {
        if seen.insert(id)
            && let Some(package) = packages.get(id)
        {
            next.extend(&package.uses);
        }
    }
    seen.into_iter().filter_map(|id| packages.get(id)).map(|p| p.name.clone()).collect()
}

/// "A OR B" needs one good licence, "A AND B" needs both.
fn licence_is_fine(licence: &str) -> bool {
    let plain = licence.replace(['(', ')'], "").replace('/', " OR ");
    !plain.is_empty() && plain.split(" AND ").all(|part| part.split(" OR ").any(|one| LICENCES.contains(&one.trim())))
}

/// Everything written for a crate: also its build step, its tests and further programs.
fn files(folder: &Path) -> Vec<PathBuf> {
    let (mut found, mut folders) = (vec![], vec![folder.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                found.push(path);
            }
        }
    }
    found
}

fn sources(name: &str, folder: &Path) -> Vec<String> {
    let mut problems = vec![];
    if name == GENERATED {
        let main = fs::read_to_string(folder.join("src/lib.rs")).unwrap_or_default();
        let code: Vec<_> = main.lines().filter(|line| !line.starts_with("//")).collect();
        let files = fs::read_dir(folder.join("src")).into_iter().flatten().count();
        if code != ["#![allow(clippy::all)]", "slint::include_modules!();"] || files != 1 {
            problems.push(format!("{name} holds code written by hand"));
        }
    } else if !MAY_USE_UNSAFE.contains(&name) {
        // The lints of the workspace forbid it in every file cargo builds, and nothing in a file can allow it again.
        let settings = fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
        if !settings.lines().collect::<Vec<_>>().windows(2).any(|lines| lines == ["[lints]", "workspace = true"]) {
            problems.push(format!("{name} does not take over the lints that forbid unsafe code"));
        }
    }
    for file in files(folder) {
        let text = fs::read_to_string(&file).unwrap_or_default();
        problems.extend(replay_rules(name, &file, &text));
        // The tests of the cages open a door on this computer, to prove that nobody in a cage gets through it.
        let tests_cages = MAY_USE_UNSAFE.contains(&name) && file.ends_with("tests/cages.rs");
        if name != "xtask" && !MAY_GO_ONLINE.contains(&name) && !tests_cages {
            for word in NETWORK_WORDS.iter().filter(|word| text.contains(**word)) {
                problems.push(format!("{} uses {word}", file.display()));
            }
        }
        // `update.sh` and `uninstall.sh` out of the app itself, after the user has said yes. They end this Helios, so nothing here can
        // hold them.
        let is_updater = name == "helios-ui"
            && (file.ends_with("src/update.rs") || file.ends_with("src/app/leave.rs"))
            && text.matches("Command::new(").count() == 1
            && text.contains("Command::new(\"/bin/bash\")");
        // The trial starts a browser of its own. It is in no finished build, and that is looked at here.
        let is_trial = name == "helios"
            && file.ends_with("src/trial.rs")
            && fs::read_to_string(folder.join("src/main.rs"))
                .is_ok_and(|main| main.contains("#[cfg(all(target_os = \"macos\", debug_assertions))]\nmod trial;"));
        if !MAY_START_PROGRAMS.contains(&name) && !is_updater && !is_trial && (text.contains("process::Command") || text.contains("Command::new(")) {
            problems.push(format!("{} starts other programs", file.display()));
        }
    }
    problems
}

/// Kept answers of a model are for trials. They must not be in a finished build: there, nothing that lies in a folder may speak for the model.
fn replay_rules(name: &str, file: &Path, text: &str) -> Vec<String> {
    let is_engine = |end: &str| name == "helios-engine" && file.ends_with(end);
    let mut problems = vec![];
    if is_engine("src/lib.rs") && text.contains("mod replay;") && !text.contains("#[cfg(all(unix, debug_assertions))]\npub mod replay;") {
        problems.push(format!("{} builds the kept answers into a finished build", file.display()));
    }
    if name != "xtask" && !is_engine("src/replay.rs") && text.contains("HELIOS_REPLAY") {
        problems.push(format!("{} listens to HELIOS_REPLAY itself", file.display()));
    }
    problems
}

/// No profile may switch on what only debug builds have.
fn turns_on_debug_in_release(workspace: &str) -> bool {
    workspace.lines().any(|line| line.trim_start().starts_with("debug-assertions"))
}

/// The lint itself, once for all.
fn forbids_unsafe(workspace: &str) -> bool {
    let lints = workspace.split("[workspace.lints.rust]").nth(1).unwrap_or_default().split("\n[").next().unwrap_or_default();
    lints.lines().any(|line| line == "unsafe_code = \"forbid\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_answers_are_in_no_finished_build() {
        let wrong = |name: &str, file: &str, text: &str| !replay_rules(name, Path::new(file), text).is_empty();
        let gated = "#[cfg(all(unix, debug_assertions))]\npub mod replay;\n";
        assert!(!wrong("helios-engine", "crates/helios-engine/src/lib.rs", gated));
        assert!(wrong("helios-engine", "crates/helios-engine/src/lib.rs", "pub mod replay;\n"));
        assert!(wrong("helios-engine", "crates/helios-engine/src/lib.rs", "#[cfg(unix)]\npub mod replay;\n"));
        assert!(!wrong("helios-engine", "crates/helios-engine/src/replay.rs", "var_os(\"HELIOS_REPLAY\")"));
        assert!(wrong("helios-engine", "crates/helios-engine/src/keeper.rs", "var_os(\"HELIOS_REPLAY\")"));
        assert!(wrong("helios-ui", "crates/helios-ui/src/replay.rs", "var_os(\"HELIOS_REPLAY\")"));
        // Nothing may switch the checks of a debug build on in a finished one.
        assert!(turns_on_debug_in_release("[profile.release]\ndebug-assertions = true\n"));
        assert!(!turns_on_debug_in_release("[profile.release]\nlto = true\n"));
    }

    fn world(entries: &[(&str, bool, &str, &[&str])]) -> BTreeMap<String, Package> {
        let package = |(name, ours, licence, uses): &(&str, bool, &str, &[&str])| {
            (
                name.to_string(),
                Package {
                    name: name.to_string(),
                    folder: PathBuf::new(),
                    licence: licence.to_string(),
                    ours: *ours,
                    uses: uses.iter().map(|u| u.to_string()).collect(),
                },
            )
        };
        entries.iter().map(package).collect()
    }

    #[test]
    fn crates_depend_only_upwards() {
        assert!(rules(&world(&[("helios-core", true, "", &[]), ("helios-agent", true, "", &["helios-core"])])).is_empty());
        for bad in [("helios-core", "helios-agent"), ("helios-mac", "helios-windows"), ("helios-windows", "helios-mac")] {
            let found = rules(&world(&[(bad.0, true, "", &[bad.1]), (bad.1, true, "", &[])]));
            assert!(found.len() == 1 && found[0].contains("does not stand below"), "{found:?}");
        }
        assert!(rules(&world(&[("helios-surprise", true, "", &[])]))[0].contains("no place"));
    }

    /// Also when it comes in through somebody else's crate.
    #[test]
    fn app_has_no_network() {
        let through = |app| rules(&world(&[(app, true, "", &["nice"]), ("nice", false, "MIT", &["ureq"]), ("ureq", false, "MIT", &[])]));
        assert_eq!(through("helios"), ["helios could go online through ureq"]);
        assert!(through("helios-download").is_empty());
    }

    #[test]
    fn licences_are_known() {
        for (licence, fine) in [
            ("MIT OR Apache-2.0", true),
            ("MIT/Apache-2.0", true),
            ("GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0", true),
            ("(MIT OR Apache-2.0) AND Unicode-3.0", true),
            ("MIT AND Proprietary", false),
            ("AGPL-3.0", false),
            ("", false),
        ] {
            assert_eq!(licence_is_fine(licence), fine, "{licence}");
        }
    }

    /// The screens may hold unsafe code only as long as nobody writes any code there.
    #[test]
    fn generated_code_stays_generated() {
        let folder = std::env::temp_dir().join(format!("helios-xtask-{}", std::process::id()));
        let source = folder.join("src");
        fs::create_dir_all(&source).unwrap();
        let found = |text: &str| {
            fs::write(source.join("lib.rs"), text).unwrap();
            sources("helios-screens", &folder)
        };
        let good = "//! Words.\n#![allow(clippy::all)]\nslint::include_modules!();\n";
        let clean = found(good);
        let added = found(&format!("{good}pub fn more() {{}}\n"));
        fs::write(source.join("more.rs"), "").unwrap();
        let second_file = found(good);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(clean, Vec::<String>::new());
        assert!(added.len() == 1 && added[0].contains("written by hand"), "{added:?}");
        assert!(second_file.len() == 1 && second_file[0].contains("written by hand"), "{second_file:?}");
    }

    /// What one could do without thinking about the rules.
    #[test]
    fn nothing_slips_by() {
        let folder = std::env::temp_dir().join(format!("helios-xtask-rules-{}", std::process::id()));
        fs::create_dir_all(folder.join("src/bin")).unwrap();
        let found = |settings: &str, file: &str, text: &str| {
            fs::write(folder.join("Cargo.toml"), settings).unwrap();
            fs::write(folder.join(file), text).unwrap();
            let problems = sources("helios-agent", &folder);
            fs::remove_file(folder.join(file)).unwrap();
            problems.len()
        };
        let good = "[lints]\nworkspace = true\n";
        let counts = [
            found(good, "src/lib.rs", "fn fine() {}"),
            found("# [lints]\n# workspace = true\n", "src/lib.rs", "// #![forbid(unsafe_code)]"),
            found(good, "src/bin/b.rs", "x.to_socket_addrs()"),
            found(good, "build.rs", "std::process::Command::new(\"curl\")"),
        ];
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(counts, [0, 1, 1, 1]);
        assert!(forbids_unsafe("[workspace.lints.rust]\nunsafe_code = \"forbid\"\n[x]"));
        assert!(
            !forbids_unsafe("[workspace.lints.rust]\n# unsafe_code = \"forbid\"\n") && !forbids_unsafe("[workspace.lints.rust]\n[x]\nunsafe_code = \"forbid\"")
        );
    }

    #[test]
    fn helios_keeps_its_rules() {
        assert_eq!(check(Path::new("..")), Vec::<String>::new());
    }
}
