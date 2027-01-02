//! With what an engine is started. The same words as in `Lab/proof.py`, which measured them.
use std::path::Path;

/// How many words are guessed at once. Measured with Muse-Glimmer: 4 gave 63 in a second, 7 gave 83, 12 gave 60, and without guessing it was 32.
const GUESSES: u32 = 7;

pub struct Launch<'a> {
    pub weights: &'a Path,
    pub vision: Option<&'a Path>,
    /// Guesses ahead, so that the same answer comes sooner.
    pub drafter: Option<&'a Path>,
    pub socket: &'a Path,
    pub key: &'a Path,
    /// Tokens the model can keep in mind.
    pub context: u64,
    /// A second slot, for short questions while a long one runs.
    pub beside: bool,
    /// Repairs for files that would otherwise be understood wrongly, without any message.
    pub repairs: Vec<String>,
}

pub fn arguments(launch: &Launch) -> Vec<String> {
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let mut words: Vec<String> = vec!["--model".into(), path(launch.weights)];
    if let Some(vision) = launch.vision {
        words.extend(["--mmproj".into(), path(vision)]);
    }
    if let Some(drafter) = launch.drafter {
        words.extend(["--spec-type".into(), "draft-dflash2".into(), "--spec-draft-model".into(), path(drafter)]);
        words.extend(["--spec-draft-n-max".into(), GUESSES.to_string(), "--spec-draft-ngl".into(), "all".into()]);
    }
    words.extend(["--alias".into(), "main".into(), "--host".into(), path(launch.socket), "--api-key-file".into(), path(launch.key)]);
    words.extend(["--ctx-size".into(), launch.context.to_string()]);
    // With two slots the memory for conversations is one pool, so the first one can still use all of it. Without that it would
    // be cut in half. An idle slot stays where it is, so that the long conversation is not moved out and back for every short one.
    let slots = if launch.beside { "--parallel 2 --kv-unified --no-cache-idle-slots" } else { "--parallel 1 --no-kv-unified" };
    words.extend(slots.split_whitespace().map(String::from));
    let fixed = "--offline --no-ui --gpu-layers all --batch-size 2048 --ubatch-size 2048 --fit off \
                 --ctx-checkpoints 8 --checkpoint-min-step 1024 --cache-ram 2048 --no-chat-input-special --reasoning-format deepseek \
                 --reasoning-budget 0 --image-max-tokens 1600 --log-verbosity 2 --timeout 600";
    words.extend(fixed.split_whitespace().map(String::from));
    words.extend(launch.repairs.iter().cloned());
    words
}

/// MiniCPM-o's file does not say in which order it counts the places of a picture, and the engine then takes the wrong one.
pub fn repairs(header: &helios_models::Header, name: &str) -> Vec<String> {
    let name = name.to_lowercase().replace([' ', '_'], "-");
    if header.architecture() == "qwen35moe" && name.contains("minicpm-o") && !header.has("qwen35moe.rope.section_order") {
        vec!["--override-kv".into(), "qwen35moe.rope.section_order=str:zyxt".into()]
    } else {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_models::Header;

    #[test]
    fn says_everything_the_engine_needs() {
        let path = Path::new;
        let launch = Launch {
            weights: path("/m/w x.gguf"),
            vision: Some(path("/m/v.gguf")),
            drafter: Some(path("/m/d.gguf")),
            socket: path("/r/main/engine.sock"),
            key: path("/r/main.key"),
            context: 32_768,
            beside: false,
            repairs: vec![],
        };
        let words = arguments(&launch);
        let after = |word: &str| words.iter().position(|w| w == word).map(|at| words[at + 1].as_str());
        assert_eq!(
            [after("--model"), after("--mmproj"), after("--host"), after("--ctx-size")],
            [Some("/m/w x.gguf"), Some("/m/v.gguf"), Some("/r/main/engine.sock"), Some("32768")]
        );
        assert!(words.contains(&"--offline".into()) && words.contains(&"--no-chat-input-special".into()));
        assert_eq!(after("--parallel"), Some("1"));
        assert_eq!([after("--spec-type"), after("--spec-draft-model"), after("--spec-draft-n-max")], [Some("draft-dflash2"), Some("/m/d.gguf"), Some("7")]);
        let blind = arguments(&Launch { vision: None, drafter: None, beside: true, ..launch });
        assert!(!blind.contains(&"--mmproj".into()) && !blind.iter().any(|word| word.starts_with("--spec")));
        assert!(blind.windows(2).any(|pair| pair == ["--parallel", "2"]) && blind.contains(&"--kv-unified".into()));
        assert!(!blind.contains(&"--no-kv-unified".into()), "the second slot would halve the first");
    }

    #[test]
    fn repairs_only_the_file_that_needs_it() {
        let header = |texts: &[(&str, &str)]| Header::made("qwen35moe", &[], texts);
        assert_eq!(repairs(&header(&[]), "MiniCPM-o 5.5").len(), 2);
        assert!(repairs(&header(&[("qwen35moe.rope.section_order", "zyxt")]), "MiniCPM-o 5.5").is_empty(), "somebody has repaired it");
        assert!(repairs(&header(&[]), "Holo 3.1").is_empty());
    }
}
