//! Orders so short and plain that no model is needed to understand them: "scroll down", "next tab", "zoom in", "again". Only if the whole sentence is
//! such an order, with polite words around it: "scroll down to the part about the climate" is for a model. Only words are read here; `answers` carries out
//! what is meant, by the same hand and rules as everything else.
use crate::tools;

/// What such an order does to the app in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Deed {
    ScrollDown,
    ScrollUp,
    Top,
    Bottom,
    /// Slow steps until somebody says stop, takes the mouse, or the end is there.
    KeepDown,
    KeepUp,
    NextTab,
    PreviousTab,
    NewTab,
    CloseTab,
    ReopenTab,
    Back,
    Forward,
    Reload,
    ZoomIn,
    ZoomOut,
    NormalSize,
}

/// A deed, and whether only a little of it is wanted.
pub(crate) type Done = (Deed, bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Do(Done),
    /// "Keep scrolling" says no way: it is the way of the order before.
    KeepOn,
    Again,
    More,
    Less,
    OtherWay,
}

impl Deed {
    /// Tabs and pages are things of a browser. Elsewhere the same words mean something else.
    pub fn needs_browser(self) -> bool {
        matches!(self, Self::NextTab | Self::PreviousTab | Self::NewTab | Self::CloseTab | Self::ReopenTab | Self::Back | Self::Forward | Self::Reload)
    }
}

/// The orders as they are said, without what is only polite. Nothing is matched in part: one word more, and it is about something else.
const PHRASES: [(Deed, &str); 17] = [
    (Deed::ScrollDown, "scroll down|page down"),
    (Deed::ScrollUp, "scroll up|page up"),
    (Deed::Top, "go to the top|scroll to the top|go to the top of the page|scroll to the top of the page"),
    (Deed::Bottom, "go to the bottom|scroll to the bottom|go to the bottom of the page|scroll to the bottom of the page"),
    (Deed::KeepDown, "keep scrolling down"),
    (Deed::KeepUp, "keep scrolling up"),
    (Deed::NextTab, "next tab|go to the next tab|switch to the next tab"),
    (Deed::PreviousTab, "previous tab|go to the previous tab|switch to the previous tab"),
    (Deed::NewTab, "new tab|open a new tab|open a tab"),
    (Deed::CloseTab, "close tab|close this tab|close the tab"),
    (Deed::ReopenTab, "reopen the tab i closed|reopen the closed tab|reopen closed tab|reopen the last tab|reopen that tab"),
    (Deed::Back, "go back|go back a page|go back one page"),
    (Deed::Forward, "go forward|go forward a page|go forward one page"),
    (Deed::Reload, "reload|reload the page|reload this page|refresh|refresh the page|refresh this page"),
    (Deed::ZoomIn, "zoom in|make the text bigger|make the text larger|make the font bigger"),
    (Deed::ZoomOut, "zoom out|make the text smaller|make the font smaller"),
    (Deed::NormalSize, "normal size|back to normal size|actual size|reset zoom|reset the zoom|zoom back to normal"),
];

pub(crate) fn order(sentence: &str) -> Option<Order> {
    let words = plain(sentence);
    let is_one_of = |list: &str| list.split('|').any(|phrase| phrase == words);
    if is_one_of("again|once more|do that again|do it again|one more time") {
        return Some(Order::Again);
    }
    if is_one_of("a bit more|a little more|a little bit more") {
        return Some(Order::More);
    }
    if is_one_of("a bit less|a little less|a little bit less") {
        return Some(Order::Less);
    }
    if is_one_of("the other way|the other way round|the other way around") {
        return Some(Order::OtherWay);
    }
    let words = [" again", " once more"].iter().find_map(|end| words.strip_suffix(end)).unwrap_or(&words);
    if words == "keep scrolling" {
        return Some(Order::KeepOn);
    }
    let less = [" a little bit", " a bit", " a little"].iter().find_map(|end| words.strip_suffix(end));
    let (words, is_bit) = less.map_or((words, false), |less| (less, true));
    let (deed, _) = PHRASES.iter().find(|(_, phrases)| phrases.split('|').any(|phrase| phrase == words))?;
    // Only scrolling and zooming come in amounts.
    let has_amount = matches!(deed, Deed::ScrollDown | Deed::ScrollUp | Deed::ZoomIn | Deed::ZoomOut);
    (!is_bit || has_amount).then_some(Order::Do((*deed, is_bit)))
}

/// The sentence in small letters, without signs and without what is only polite.
fn plain(sentence: &str) -> String {
    const BEFORE: [&str; 11] = ["please", "hey", "ok", "okay", "helios", "now", "just", "and", "can you", "could you", "would you"];
    const AFTER: [&str; 5] = ["please", "thanks", "thank you", "for me", "now"];
    let words = tools::bare(sentence).replace([',', '.', '!'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let mut rest = words.as_str();
    loop {
        let before = BEFORE.iter().find_map(|word| rest.strip_prefix(word)?.strip_prefix(' '));
        let shorter = before.or_else(|| AFTER.iter().find_map(|word| rest.strip_suffix(word)?.strip_suffix(' ')));
        let Some(shorter) = shorter else { return rest.to_string() };
        rest = shorter;
    }
}

/// What the order comes to after the one before, if there was one a moment ago in the same app. None: it says nothing here, and the sentence goes the
/// way of every other.
pub(crate) fn resolved(order: Order, last: Option<Done>) -> Option<Done> {
    use Deed::*;
    let turned = |deed| {
        Some(match deed {
            ScrollDown => ScrollUp,
            ScrollUp => ScrollDown,
            Top => Bottom,
            Bottom => Top,
            KeepDown => KeepUp,
            KeepUp => KeepDown,
            NextTab => PreviousTab,
            PreviousTab => NextTab,
            CloseTab => ReopenTab,
            ReopenTab => CloseTab,
            Back => Forward,
            Forward => Back,
            ZoomIn => ZoomOut,
            ZoomOut => ZoomIn,
            // A new tab is not closed by this: by now another one may be in front.
            NewTab | Reload | NormalSize => return None,
        })
    };
    // What a little more or less of it is.
    let amount = |deed| match deed {
        ScrollDown | KeepDown => Some((ScrollDown, true)),
        ScrollUp | KeepUp => Some((ScrollUp, true)),
        ZoomIn | ZoomOut => Some((deed, false)),
        _ => None,
    };
    match order {
        Order::Do(done) => Some(done),
        Order::KeepOn => Some((if matches!(last, Some((ScrollUp | KeepUp, _))) { KeepUp } else { KeepDown }, false)),
        Order::Again => last,
        Order::More => amount(last?.0),
        Order::Less => {
            let (deed, is_bit) = amount(last?.0)?;
            Some((turned(deed)?, is_bit))
        }
        Order::OtherWay => {
            let (deed, is_bit) = last?;
            Some((turned(deed)?, is_bit))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Deed::*, *};

    #[test]
    fn only_a_whole_sentence_is_a_short_order() {
        let does = |deed| Some(Order::Do((deed, false)));
        let bit = |deed| Some(Order::Do((deed, true)));
        for (sentence, wanted) in [
            ("scroll down", does(ScrollDown)),
            ("Scroll down.", does(ScrollDown)),
            ("scroll up", does(ScrollUp)),
            ("scroll down a bit", bit(ScrollDown)),
            ("scroll up a little", bit(ScrollUp)),
            ("page down", does(ScrollDown)),
            ("page up", does(ScrollUp)),
            ("Can you scroll down, please?", does(ScrollDown)),
            ("hey helios scroll down for me", does(ScrollDown)),
            ("Okay, now scroll down again", does(ScrollDown)),
            ("no, scroll up", does(ScrollUp)),
            ("go to the top", does(Top)),
            ("scroll to the top of the page", does(Top)),
            ("go to the bottom", does(Bottom)),
            ("scroll to the bottom", does(Bottom)),
            ("keep scrolling", Some(Order::KeepOn)),
            ("keep scrolling down", does(KeepDown)),
            ("keep scrolling up please", does(KeepUp)),
            ("next tab", does(NextTab)),
            ("go to the next tab", does(NextTab)),
            ("previous tab", does(PreviousTab)),
            ("switch to the previous tab", does(PreviousTab)),
            ("new tab", does(NewTab)),
            ("open a new tab", does(NewTab)),
            ("close this tab", does(CloseTab)),
            ("close the tab", does(CloseTab)),
            ("reopen the tab I closed", does(ReopenTab)),
            ("reopen the closed tab", does(ReopenTab)),
            ("go back", does(Back)),
            ("Go back a page, please.", does(Back)),
            ("go forward", does(Forward)),
            ("reload", does(Reload)),
            ("refresh the page", does(Reload)),
            ("zoom in", does(ZoomIn)),
            ("zoom in a bit", bit(ZoomIn)),
            ("zoom out", does(ZoomOut)),
            ("make the text bigger", does(ZoomIn)),
            ("make the text smaller", does(ZoomOut)),
            ("normal size", does(NormalSize)),
            ("back to normal size", does(NormalSize)),
            ("again", Some(Order::Again)),
            ("once more", Some(Order::Again)),
            ("do that again", Some(Order::Again)),
            ("and again, please", Some(Order::Again)),
            ("a bit more", Some(Order::More)),
            ("a bit less", Some(Order::Less)),
            ("the other way", Some(Order::OtherWay)),
            ("scroll down to the part about the climate", None),
            ("open a new tab and play Tetris", None),
            ("open a new tab in Brave", None),
            ("close all tabs except wikipedia", None),
            ("close all tabs", None),
            ("close it", None),
            ("go back to the first one", None),
            ("go back to the start page", None),
            ("zoom in on the map of Berlin", None),
            ("make it bigger", None),
            ("make the window bigger", None),
            ("again with the other file", None),
            ("stop scrolling", None),
            ("don't scroll down", None),
            ("scroll down and click the link", None),
            ("scroll down, then zoom in", None),
            ("should I scroll down", None),
            ("go to the top story", None),
            ("go to page 4", None),
            ("reload the game", None),
            ("the other way to do it", None),
            ("more", None),
            ("stop", None),
            ("please", None),
            ("", None),
        ] {
            assert_eq!(order(sentence), wanted, "{sentence}");
        }
    }

    #[test]
    fn again_and_the_other_way_lean_on_the_order_before() {
        let after = |order, last| resolved(order, Some((last, false)));
        assert_eq!(resolved(Order::Again, Some((ScrollDown, true))), Some((ScrollDown, true)));
        assert_eq!(after(Order::Again, CloseTab), Some((CloseTab, false)));
        assert_eq!(after(Order::More, ScrollDown), Some((ScrollDown, true)));
        assert_eq!(after(Order::Less, ScrollDown), Some((ScrollUp, true)));
        assert_eq!(after(Order::Less, ZoomIn), Some((ZoomOut, false)));
        assert_eq!(after(Order::More, KeepUp), Some((ScrollUp, true)));
        for (one, other) in [(ScrollDown, ScrollUp), (Top, Bottom), (KeepDown, KeepUp), (NextTab, PreviousTab), (Back, Forward), (ZoomIn, ZoomOut)] {
            assert_eq!((after(Order::OtherWay, one), after(Order::OtherWay, other)), (Some((other, false)), Some((one, false))), "{one:?}");
        }
        assert_eq!((after(Order::OtherWay, CloseTab), after(Order::OtherWay, ReopenTab)), (Some((ReopenTab, false)), Some((CloseTab, false))));
        // Nothing to turn round, and no amount of it.
        for last in [NewTab, Reload, NormalSize] {
            assert_eq!(after(Order::OtherWay, last), None, "{last:?}");
        }
        for last in [Top, Bottom, NextTab, Back, Reload, NormalSize, CloseTab] {
            assert_eq!((after(Order::More, last), after(Order::Less, last)), (None, None), "{last:?}");
        }
        for order in [Order::Again, Order::More, Order::Less, Order::OtherWay] {
            assert_eq!(resolved(order, None), None, "{order:?}");
        }
        assert_eq!(resolved(Order::KeepOn, None), Some((KeepDown, false)));
        assert_eq!(after(Order::KeepOn, ScrollUp), Some((KeepUp, false)));
        assert_eq!(after(Order::KeepOn, NextTab), Some((KeepDown, false)));
        assert_eq!(resolved(Order::Do((Back, false)), None), Some((Back, false)));
    }
}
