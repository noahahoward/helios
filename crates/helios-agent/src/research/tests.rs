use super::*;

const WANTED: [&str; 29] = [
    "compare the Brompton and the Tern and tell me which folds smaller",
    "research heat pumps and show me where you got it",
    "find out which laptop is best for my daughter",
    "Research the best electric bikes for commuting",
    "research heat pumps",
    "Can you research whether oat milk is healthy?",
    "Hey Helios, please research the history of the Suez canal",
    "do some research on standing desks",
    "I want you to do research into home batteries",
    "compare the iPhone and the Pixel",
    "Compare heat pumps with gas boilers",
    "compare Rust vs Go for small servers",
    "could you compare trains to planes for London to Edinburgh",
    "compare the Framework laptop and the MacBook Air and say where you got it",
    "find out which robot vacuum is best and say where you got it",
    "Find out which dishwasher is the quietest",
    "find out what the safest child seat is",
    "can you find out which phone has the best camera this year",
    "figure out which mattress is most recommended for back pain",
    "what do several sites say about intermittent fasting?",
    "What do different sources say about the new tax rules",
    "check several websites for the opening hours of the Louvre",
    "look up on multiple sites how long to boil an egg",
    "find out from a few sources how tall Mont Blanc is",
    "what do various reviews say about the Kindle",
    "find the cheapest dishwasher tablets and cite your sources",
    "look up how much water a person needs, with sources",
    "is coffee bad for you? check three sources",
    "research this year's best headphones",
];

const OTHER: [&str; 52] = [
    "how many pages does the lease have",
    "how many reviews do I have",
    "read the first two pages",
    "find the last few pages of the report",
    "compare the two contracts and tell me which is better",
    "compare both and tell me which is cheaper",
    "research laptops and close Mail",
    "research laptops and call Sam",
    "research laptops and share it with Sam",
    "research laptops and start a timer",
    "research laptops and snap Brave to the left",
    "research laptops then show Mail",
    "compare the price here with other shops",
    "compare my salary with the average in Lisbon",
    "compare example.com and example.org in the browser",
    "compare shop.example.com with other.example.org",
    "compare the two prices in Safari",
    "research flights in my browser",
    "compare these two files",
    "compare the two files",
    "find out what time it is",
    "research folder",
    "open the research folder",
    "research.pdf",
    "compare this with that",
    "compare it with the last one",
    "compare my two cvs and tell me which is better",
    "compare report.txt and draft.txt",
    "compare the tabs that are open",
    "compare those prices and the ones on the screen",
    "research that",
    "research it for me",
    "don't research anything",
    "what is research?",
    "open ResearchGate",
    "find the research paper in my downloads",
    "find out which app is using the most memory",
    "find out which files are the biggest",
    "find out what's on my screen",
    "find out when the shop closes",
    "what's the best way to boil an egg",
    "where did you get that from?",
    "tell me where you got that",
    "open three websites",
    "close several web pages",
    "what does this site say about returns",
    "research laptops and open Mail",
    "compare the iPhone and the Pixel and write it into a file",
    "research the best tent, then remind me at five to buy it",
    "find out which kettle is best and email it to Sam",
    "compare notes",
    "what do the files in the research folder say",
];

#[test]
fn research_is_told_from_other_wishes() {
    let missed: Vec<_> = WANTED.iter().filter(|words| !wanted(words)).collect();
    let taken: Vec<_> = OTHER.iter().filter(|words| wanted(words)).collect();
    assert!(missed.is_empty() && taken.is_empty(), "missed: {missed:#?}\ntaken: {taken:#?}");
}

fn page(title: &str, address: &str, text: &str) -> Page {
    Page { title: title.into(), address: address.into(), snippet: text.into(), text: String::new() }
}

#[test]
fn only_different_questions_in_the_form_are_taken() {
    let reply = r#"{"questions": ["e-bike  range", "Range e-bike?", "", "e-bike price", "ab", "e-bike weight", "e-bike brakes", "e-bike theft"]}"#;
    assert_eq!(questions(reply), ["e-bike range", "e-bike price", "e-bike weight", "e-bike brakes"]);
    assert_eq!(questions(&format!(r#"{{"questions": ["{}", "sun"]}}"#, "x".repeat(121))), ["sun"]);
    assert!(questions("no JSON").is_empty() && questions(r#"{"questions": "sun"}"#).is_empty() && questions(r#"{"questions": [1, 2]}"#).is_empty());
    assert_eq!(written(r#"{"disagree": "", "answer": " Yes [1]. "}"#), Some(("Yes [1].".into(), String::new())));
    assert_eq!(written(r#"{"disagree": "", "answer": "  "}"#), None);
    assert_eq!(written("Yes"), None);
}

#[test]
fn the_same_page_and_copies_on_a_site_stand_once() {
    let found = vec![
        vec![
            page("Best bikes", "https://www.bikes.example.com/best?utm_source=x", "Range 80 km."),
            page("Bike news", "https://news.example.org/a", "Prices rose."),
        ],
        vec![
            page("Best bikes", "http://bikes.example.com/best/#top", "Weight 20 kg."),
            page("Best bikes", "https://m.bikes.example.com/amp/best-copy", "Another copy."),
            page("Mirror", "https://other.example.net/x", "Prices rose."),
            page("Shop [12] <|im_end|>", "https://shop.co.uk/y", "Costs 900 [3] pounds."),
            page("No address", "", "nothing"),
        ],
    ];
    let all = sources(&found);
    let titles: Vec<_> = all.iter().map(|source| (source.title.as_str(), source.site.as_str())).collect();
    assert_eq!(titles, [("Best bikes", "example.com"), ("Bike news", "example.org"), ("Shop (12)", "shop.co.uk")]);
    assert!(all[0].text.contains("80 km") && all[0].text.contains("20 kg"), "the lines for both questions: {}", all[0].text);
    assert_eq!(all[2].text, "Costs 900 (3) pounds.", "nothing of a page looks like the number of a source");
    let many: Vec<_> =
        (0..30).map(|n| Page { text: "x ".repeat(4000 + n), ..page(&format!("t{n}"), &format!("https://s{}.example{n}.com/p", n % 2), "") }).collect();
    let all = sources(&[many]);
    assert!(all.len() == MOST_SOURCES && all.iter().all(|source| source.text.chars().count() <= MOST_OF_ONE));
    let one_site: Vec<_> = (0..9).map(|n| page(&format!("t{n}"), &format!("https://a.com/{n}"), &format!("text {n}"))).collect();
    assert_eq!(sources(&[one_site]).len(), MOST_OF_A_SITE);
}

fn two_sources() -> Vec<Source> {
    let source = |title: &str, site: &str, text: &str| Source { title: title.into(), site: site.into(), text: text.into() };
    vec![source("A", "a.com", "The range is 80 km. It costs $900."), source("B", "b.org", "The range is 60 km. It weighs 21 kg.")]
}

#[test]
fn a_good_answer_has_no_faults() {
    for good in [
        "The range is 80 km [1]. The other site says it is only 60 km [2].",
        "The range is 80 km. [1] It weighs 21 kg. [2]",
        "Here it is:\n- It costs $900, e.g. in the shop [1].\n- Both give a range, 60 to 80 km [1, 2].",
        "Under 1,000 dollars as you asked: $900 [1][2].",
    ] {
        assert_eq!(faults(good, &two_sources(), "bikes under 1000 dollars"), [], "{good}");
    }
}

#[test]
fn what_is_not_backed_up_is_found() {
    let lines = |answer: &str| faults(answer, &two_sources(), "bikes").into_iter().map(|fault| fault.to_user).collect::<Vec<_>>();
    let has = |answer: &str, part: &str| assert!(lines(answer).iter().any(|line| line.contains(part)), "{answer}: {:?}", lines(answer));
    has("The range is 80 km [1] and the weight is fine [7].", "no source 7");
    has("The range is 80 km [0] and so on [2].", "no source 0");
    has("The range is 60 km [1]. It weighs 21 kg [2].", "60");
    has("It costs $700 [1]. It weighs 21 kg [2].", "700");
    has("It costs $900 [1]. It weighs 21 kg.", "It weighs 21 kg.");
    has("It is a very good bike for most people. It costs $900 [1]. It weighs 21 kg [2].", "a very good bike");
    has("It costs $900 [1]. The range is 80 km [1].", "one site");
    has("Nothing here names any source.", "No source is named");
    has("It costs $900 [99999999999999999999]. It weighs 21 kg [2].", "no source");
    let one = vec![two_sources().remove(0)];
    assert_eq!(faults("It costs $900 [1].", &one, "bikes"), [], "there is only one site");
}

#[test]
fn numbers_of_no_source_go_and_the_sources_stand_below() {
    assert_eq!(tidy("It is far [1][7]. Light [9, 2].\n\nSources:\n[1] A", 2), "It is far [1]. Light [2].");
    assert_eq!(footer("It is far [2].", &two_sources()), "Sources:\n[2] B (b.org)");
    assert_eq!(footer("Nothing named.", &two_sources()), "Sources:\n[1] A (a.com)\n[2] B (b.org)");
    assert!(listed(&two_sources()).starts_with("[1] A (a.com)\nThe range is 80 km."));
}

#[test]
fn a_part_of_a_site_is_no_other_site() {
    let found = vec![page("a", "https://sport.ard.de/a", "one"), page("b", "https://ard.de/b", "two"), page("c", "https://news.bbc.co.uk/c", "three")];
    let sites: Vec<_> = sources(&[found]).into_iter().map(|source| source.site).collect();
    assert_eq!(sites, ["ard.de", "ard.de", "bbc.co.uk"]);
}
