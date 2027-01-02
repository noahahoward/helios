//! What was read on the way to what a task wants: so that the amount on one page is still there on the next, and no number is typed that stands nowhere.
use super::*;
use crate::checks::Read;

/// So many pages are kept, so many lines of each, and so long a line. What is on the screen now is told anyway.
const PAGES: usize = 4;
const LINES: usize = 80;
const LONGEST_LINE: usize = 240;
/// Of a name that a page has chosen, where it stands among words of ours.
pub(crate) const LONGEST_NAME: usize = 60;

#[derive(Default)]
pub(super) struct Memory {
    /// The last one that was looked at at the end.
    pages: Vec<Page>,
    read: Read,
    /// What was typed in vain because of a number in it that stands nowhere.
    refused: Option<String>,
    /// The same for a text that would have gone into a field of another name than the user has said.
    misplaced: Option<String>,
    /// The user's form has fields that are still empty, and this was said.
    pub(super) has_told_empty: bool,
    /// Every address that stood somewhere: of pages, of what leads on, and in the line of a browser.
    addresses: std::collections::HashSet<String>,
}

struct Page {
    /// Its address, or the title of a window without one.
    place: String,
    title: String,
    lines: Vec<String>,
    /// Those that are there now.
    shown: Vec<String>,
}

/// Where something is that is not in front.
#[derive(Debug, PartialEq)]
pub(crate) enum Stood {
    /// On another page or in another window, by its title.
    Elsewhere(String),
    /// Here, before the list was turned over or sorted.
    Here,
}

impl Memory {
    /// A window was looked at. Nothing of a closed one gets here: it has no texts.
    pub(super) fn see(&mut self, scene: &Scene, words: &str) {
        self.read.page(words);
        for element in &scene.tree.elements {
            let value = element.value.as_deref().filter(|value| element.role == Role::Field && value.contains('.')).unwrap_or_default();
            self.addresses.extend([element.leads_to.as_str(), element.page.as_str(), value].into_iter().filter(|one| !one.is_empty()).map(bare_address));
        }
        let tells = |element: &&Element| {
            (matches!(element.role, Role::Text | Role::Heading | Role::Row) || element.in_page && matches!(element.role, Role::Button | Role::Link))
                && !element.label.trim().is_empty()
        };
        let lines = scene.tree.elements.iter().filter(tells).map(|element| clean(&element.label).chars().take(LONGEST_LINE).collect::<String>());
        let page = scene.page_in_front();
        let name = if page.is_empty() { scene.whereabouts().0 } else { page.to_string() };
        let (mut kept, others) = std::mem::take(&mut self.pages).into_iter().partition::<Vec<_>, _>(|page| page.place == name);
        let mut all = kept.pop().map(|page| page.lines).unwrap_or_default();
        let shown: Vec<String> = lines.collect();
        all.retain(|known| !shown.contains(known));
        all.extend(shown.iter().cloned());
        let from = all.len().saturating_sub(LINES);
        self.pages = others;
        // "Inbox - Google Chrome - Trial" is "Inbox" on its tab.
        let title = scene.whereabouts().0;
        let title = title.split(" - ").next().unwrap_or_default().to_string();
        self.pages.push(Page { place: name, title, lines: all.split_off(from), shown });
        let from = self.pages.len().saturating_sub(PAGES);
        self.pages.drain(..from);
    }

    /// The first address in this text that leads to one certain thing and stood nowhere, neither on a page nor in the words of the user.
    pub(super) fn unseen_address(&self, text: &str, by_user: &str) -> Option<String> {
        let said: Vec<String> = addresses_in(by_user).iter().map(|one| bare_address(one)).collect();
        addresses_in(text).into_iter().find(|address| {
            let bare = bare_address(address);
            // The first page of a site, and a search there, are nothing that has to have been seen.
            let leads_to_one =
                bare.split_once('/').is_some_and(|(_, rest)| !rest.is_empty() && !["search", "results?", "?q="].iter().any(|start| rest.starts_with(start)));
            let is_it = |known: &String| *known == bare || known.starts_with(&format!("{bare}&")) || known.starts_with(&format!("{bare}?"));
            leads_to_one && !said.iter().any(is_it) && !self.addresses.iter().any(is_it)
        })
    }

    /// The lines that stood somewhere on the way and are not in these words, which are what the model is shown now. Empty if there are none.
    pub(super) fn beside(&self, shown: &str) -> String {
        let of = |page: &Page| {
            let lines: Vec<_> = page.lines.iter().filter(|line| !shown.contains(line.as_str())).map(String::as_str).collect();
            (!lines.is_empty()).then(|| format!("\"{}\" ({}):\n{}\n", clean(&page.title), clean(&page.place), lines.join("\n")))
        };
        self.pages.iter().filter_map(of).collect()
    }

    /// The page or window on which something called this stood, if it is not among the words that are shown now.
    pub(super) fn where_stood(&self, label: &str) -> Option<Stood> {
        let label = label.trim().to_lowercase();
        let holds = |lines: &[String]| !label.is_empty() && lines.iter().any(|line| line.to_lowercase() == label);
        let (at, page) = self.pages.iter().enumerate().rev().find(|(_, page)| holds(&page.lines))?;
        match at + 1 < self.pages.len() {
            true => Some(Stood::Elsewhere(clean(&page.title).chars().take(LONGEST_NAME).collect())),
            false => (!holds(&page.shown)).then_some(Stood::Here),
        }
    }

    /// The first number of this text that stands nowhere, neither in what was read nor in what the user has said, and does not follow from two that do.
    pub(super) fn unseen(&self, text: &str, by_user: &str) -> Option<String> {
        self.read.unseen(text, by_user)
    }

    /// Whether this was tried a moment ago and sent back.
    pub(super) fn is_tried_again(&mut self, text: &str) -> bool {
        self.refused.replace(text.to_string()).is_some_and(|before| before == text)
    }

    pub(super) fn is_misplaced_again(&mut self, text: &str) -> bool {
        self.misplaced.replace(text.to_string()).is_some_and(|before| before == text)
    }

    pub(super) fn sum(&mut self, result: &str) {
        self.read.sum(result);
    }
}

/// "https://www.youtube.com/watch?v=a" and "youtube.com/watch?v=a/" are the same place.
fn bare_address(address: &str) -> String {
    let rest = address.trim().split_once("://").map_or(address.trim(), |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest).split('#').next().unwrap_or_default();
    rest.trim_end_matches('/').to_string()
}
/// What stands in a text as a whole address.
fn addresses_in(text: &str) -> Vec<String> {
    let parts = text.split(|sign: char| sign.is_whitespace() || matches!(sign, '"' | '<' | '>' | '(' | ')'));
    parts.map(|part| part.trim_end_matches(['.', ',', ';', '!'])).filter(|part| part.contains("://") || part.starts_with("www.")).map(String::from).collect()
}
