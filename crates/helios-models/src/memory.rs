//! Will it fit? Says so before anything is loaded, because a computer without memory stands still.
use crate::Header;

pub const GB: u64 = 1 << 30;
/// What always stays free for the user's own apps: this much, or a tenth of the memory if that is more.
const RESERVE: u64 = 4 * GB;
pub const CONTEXTS: [u64; 3] = [65_536, 32_768, 16_384];

/// Bytes, as the system counts them right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Machine {
    pub physical: u64,
    /// What programs really hold. Files the system only keeps at hand do not count.
    pub used: u64,
    /// How much of it the graphics part may use.
    pub graphics: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Fits,
    /// It works, but other apps may get slow.
    Tight,
    TooBig {
        short: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// Tokens the model can keep in mind.
    pub context: u64,
    pub bytes: u64,
    pub fit: Fit,
}

/// The longest memory for conversations that fits. If none does, the shortest, with what is missing.
pub fn plan(weights: u64, vision: u64, header: &Header, machine: Machine) -> Plan {
    let free = machine.physical.saturating_sub(machine.used).saturating_sub(RESERVE.max(machine.physical / 10));
    let ceiling = free.min(machine.graphics);
    let longest = header.number("context_length").unwrap_or(CONTEXTS[2]);
    let need = |context: u64| {
        let work = 3 * GB / 2 + weights / 25;
        weights.saturating_add(vision + vision * 3 / 20).saturating_add(header.bytes_per_token().saturating_mul(context)).saturating_add(work)
    };
    let choices = CONTEXTS.map(|context| context.min(longest));
    let fitting = choices.into_iter().find(|context| need(*context) <= ceiling / 10 * 9).map(|context| (context, Fit::Fits));
    let (context, fit) = fitting.unwrap_or_else(|| {
        let bytes = need(choices[2]);
        (choices[2], if bytes <= ceiling { Fit::Tight } else { Fit::TooBig { short: bytes - ceiling } })
    });
    Plan { context, bytes: need(context), fit }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minicpm() -> Header {
        let numbers =
            [("block_count", 40), ("full_attention_interval", 4), ("attention.head_count_kv", 2), ("attention.key_length", 256), ("context_length", 262_144)];
        Header::made("qwen35moe", &numbers, &[])
    }
    const WEIGHTS: u64 = 21_166_323_776;
    const VISION: u64 = 1_119_576_032;

    /// Measured on an M5 Max: 25.9 GB with 65,536 tokens.
    #[test]
    fn agrees_with_what_was_measured() {
        let plan = plan(WEIGHTS, VISION, &minicpm(), Machine { physical: 128 * GB, used: 20 * GB, graphics: 115 * GB });
        assert_eq!((plan.context, plan.fit), (65_536, Fit::Fits));
        assert!((plan.bytes as f64 - 25.9e9).abs() < 0.15 * 25.9e9, "{}", plan.bytes);
    }

    #[test]
    fn a_training_run_counts() {
        let machine = |used| Machine { physical: 128 * GB, used: used * GB, graphics: 115 * GB };
        assert_eq!(plan(WEIGHTS, VISION, &minicpm(), machine(60)).fit, Fit::Fits);
        let Fit::TooBig { short } = plan(WEIGHTS, VISION, &minicpm(), machine(100)).fit else { panic!("it does not fit") };
        assert!(short > 5 * GB && short < 15 * GB, "{short}");
    }

    #[test]
    fn forgets_sooner_before_it_gives_up() {
        let numbers = [("block_count", 32), ("attention.head_count_kv", 8), ("attention.key_length", 128), ("context_length", 262_144)];
        let header = Header::made("llama", &numbers, &[]);
        let contexts: Vec<_> = [64, 32, 24, 19].map(|gb| plan(8 * GB, 0, &header, Machine { physical: gb * GB, used: 0, graphics: gb * GB }).context).into();
        assert!(contexts.windows(2).all(|pair| pair[0] >= pair[1]) && contexts[0] == 65_536 && contexts[3] == 16_384, "{contexts:?}");
        let short = Header::made("llama", &[("context_length", 8192)], &[]);
        assert_eq!(plan(GB, 0, &short, Machine { physical: 64 * GB, used: 0, graphics: 64 * GB }).context, 8192, "never longer than it was made for");
    }
}
