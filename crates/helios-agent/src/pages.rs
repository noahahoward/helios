//! What a long page says about something. A model can read only so much at once, so it gets the parts that speak of what is asked, each with its
//! headline, in the order of the page.
use crate::looks::words;
use std::collections::{HashMap, HashSet};

/// So many letters in all, and so many of one part.
const MOST: usize = 9000;
const MOST_OF_ONE: usize = 4500;
/// Words that stand everywhere and tell nothing.
const EMPTY: &str = "the a an of in on at to for and or is are was were be it its this that these those what which who whom whose when where why how many much do does \
                     did can could would should will me my i you your he she they we us with from by as about there here page list table article site show tell find give say says \
                     please last first second third";

struct Part<'a> {
    text: &'a str,
    /// The words of its headline.
    head: HashSet<String>,
    words: HashMap<String, usize>,
}

/// `text` has one line for each line of the page. Headlines begin with "#", and the cells of a table stand between " | ".
pub(crate) fn passages(text: &str, about: &str) -> String {
    if text.chars().count() <= MOST {
        return text.trim().into();
    }
    let parts: Vec<Part> = parts(text).into_iter().map(read).collect();
    let empty: HashSet<&str> = EMPTY.split_whitespace().collect();
    let about = about.to_lowercase();
    let wanted: HashSet<String> = words(&about).filter(|word| !empty.contains(word)).map(stem).collect();
    let rare = |word: &String| {
        let count = parts.iter().filter(|part| part.words.contains_key(word)).count();
        (parts.len() as f64 / (count as f64 + 0.5)).ln().max(0.1)
    };
    let weight: HashMap<_, _> = wanted.iter().map(|word| (word.clone(), rare(word))).collect();
    let worth = |part: &Part| -> f64 {
        let of_word = |(word, weight): (&String, &f64)| {
            weight * (f64::from(u8::from(part.head.contains(word))) * 5.0 + part.words.get(word).copied().unwrap_or(0).min(5) as f64)
        };
        weight.iter().map(of_word).sum()
    };
    let mut order: Vec<_> = (0..parts.len()).map(|at| (at, worth(&parts[at]))).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    // The beginning says what page this is.
    let mut chosen = vec![0];
    let mut room = MOST - length(&parts[0]).min(MOST_OF_ONE / 3);
    for (at, _) in order.into_iter().filter(|(at, worth)| *at > 0 && *worth > 0.0) {
        let takes = length(&parts[at]).min(MOST_OF_ONE);
        if takes <= room {
            chosen.push(at);
            room -= takes;
        }
    }
    chosen.sort_unstable();
    let most = |at: usize| if at == 0 { MOST_OF_ONE / 3 } else { MOST_OF_ONE };
    let shown = chosen.iter().map(|at| cut(parts[*at].text, most(*at))).collect::<Vec<_>>().join("\n…\n");
    let heads: Vec<_> = text.lines().filter(|line| line.starts_with('#')).map(|line| line.trim_start_matches('#').trim()).take(40).collect();
    format!("{shown}\n\nThe page is longer. Its headlines: {}. Ask again with other words for another part.", cut(&heads.join("; "), 900))
}

fn length(part: &Part) -> usize {
    part.text.chars().count()
}
fn cut(text: &str, most: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= most { text.into() } else { text.chars().take(most).collect::<String>() + " …" }
}
/// "Buildings" and "building" are the same word here.
fn stem(word: &str) -> String {
    word.strip_suffix('s').filter(|word| word.len() > 2).unwrap_or(word).into()
}

/// From one headline to the next. A part that goes on for long is taken apart, so that its end can be found as well.
fn parts(text: &str) -> Vec<&str> {
    let (mut all, mut from, mut at) = (vec![], 0, 0);
    for line in text.split_inclusive('\n') {
        if at > from && (line.starts_with('#') || at - from > MOST_OF_ONE) {
            all.push(&text[from..at]);
            from = at;
        }
        at += line.len();
    }
    all.push(&text[from..]);
    all
}
fn read(text: &str) -> Part<'_> {
    let mut count = HashMap::new();
    let small = text.to_lowercase();
    words(&small).for_each(|word| *count.entry(stem(word)).or_insert(0) += 1);
    let head = small.lines().next().filter(|line| line.starts_with('#')).map(|line| words(line).map(stem).collect()).unwrap_or_default();
    Part { text, head, words: count }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_that_is_asked_for_is_found_in_a_long_page() {
        let filler = |about: &str| format!("# {about}\n{}", format!("Something is told here of {about} and nothing else.\n").repeat(120));
        let table = "# Tallest buildings\nRank | Name | City\n1 | Burj Khalifa | Dubai\n2 | Merdeka 118 | Kuala Lumpur\n";
        let page = format!("Buildings of the world\n{}{}{table}{}", filler("History"), filler("Methods"), filler("Notes"));
        let shown = passages(&page, "what is the second tallest building in this list, and in which city is it?");
        assert!(shown.contains("2 | Merdeka 118 | Kuala Lumpur") && shown.starts_with("Buildings of the world"), "{shown}");
        assert!(shown.contains("Its headlines: History; Methods; Tallest buildings; Notes") && shown.chars().count() < MOST + 1200);
        assert_eq!(passages("short\n", "anything"), "short");
    }

    #[test]
    fn a_long_part_without_headlines_can_be_searched_to_its_end() {
        let page = "Nothing here at all.\n".repeat(2000) + "The code word is Marzipan.\n" + &"Nothing here either.\n".repeat(300);
        assert!(passages(&page, "what is the code word").contains("Marzipan"));
        let signs = "ä€𝄞 ".repeat(5000);
        passages(&signs, "ä");
    }
}
