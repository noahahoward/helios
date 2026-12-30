//! Calculates, because models are bad at it: numbers with + - * / ^, brackets, percent, and "18% of 2450".

pub fn calculate(text: &str) -> Option<String> {
    let text = text.to_lowercase().replace("percent", "%").replace('×', "*").replace(['÷', ':'], "/").replace('−', "-");
    if text.len() > 300 {
        return None;
    }
    let mut sum = Sum { rest: text.chars().filter(|c| !c.is_whitespace()).collect(), at: 0, depth: 0 };
    let value = sum.adds()?;
    (sum.at == sum.rest.len() && value.is_finite()).then(|| written(value))
}

/// Without the tail that comes from counting in halves: 0.1 + 0.2 is 0.3.
fn written(value: f64) -> String {
    let digits = if value.abs() >= 1e12 { 0 } else { 10 - value.abs().max(1.0).log10() as usize };
    let text = format!("{value:.digits$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.into() }
}

struct Sum {
    rest: Vec<char>,
    at: usize,
    depth: u32,
}

impl Sum {
    fn next(&self) -> Option<char> {
        self.rest.get(self.at).copied()
    }
    fn take(&mut self, wanted: char) -> bool {
        let is_there = self.next() == Some(wanted);
        self.at += usize::from(is_there);
        is_there
    }
    fn takes_of(&mut self) -> bool {
        let is_there = self.rest[self.at..].starts_with(&['o', 'f']);
        self.at += if is_there { 2 } else { 0 };
        is_there
    }

    fn adds(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 40 {
            return None;
        }
        let mut value = self.times()?;
        loop {
            let sign = if self.take('+') {
                1.0
            } else if self.take('-') {
                -1.0
            } else {
                break;
            };
            let start = self.at;
            let next = self.times()?;
            // 200 + 10% means 220, as on every pocket calculator.
            let is_percent = self.rest[start..self.at].last() == Some(&'%') && self.rest[start..self.at - 1].iter().all(|c| c.is_ascii_digit() || *c == '.');
            value += sign * if is_percent { value * next } else { next };
        }
        self.depth -= 1;
        Some(value)
    }

    fn times(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.take('*') || self.takes_of() {
                value *= self.power()?;
            } else if self.take('/') {
                value /= self.power()?;
            } else {
                return Some(value);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        if self.take('-') {
            return Some(-self.power()?);
        }
        let mut value = self.number()?;
        while self.take('%') {
            value /= 100.0;
        }
        if self.take('^') { Some(value.powf(self.power()?)) } else { Some(value) }
    }

    fn number(&mut self) -> Option<f64> {
        if self.take('(') {
            let value = self.adds()?;
            return self.take(')').then_some(value);
        }
        let start = self.at;
        while self.next().is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',') {
            self.at += 1;
        }
        let text: String = self.rest[start..self.at].iter().collect();
        // 2,450 has a comma between thousands. 2,5 could mean two things, so it is no number here.
        let mut groups = text.split('.').next()?.split(',');
        let first = groups.next()?;
        let is_grouped = groups.all(|group| group.len() == 3) && first.len() <= if text.contains(',') { 3 } else { 300 };
        let has_late_comma = text.split_once('.').is_some_and(|(_, after)| after.contains(','));
        if text.is_empty() || !is_grouped || has_late_comma { None } else { text.replace(',', "").parse().ok() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates() {
        for (text, value) in [
            ("17 + 26", "43"),
            ("18% of 2,450", "441"),
            ("18 percent of 2450", "441"),
            ("2450 * 0.18", "441"),
            ("0.1+0.2", "0.3"),
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("2^10", "1024"),
            ("-3^2", "-9"),
            ("10/4", "2.5"),
            ("200 + 10%", "220"),
            ("200 - 10%", "180"),
            ("1/3", "0.3333333333"),
            ("7 × 6 ÷ 2", "21"),
            ("5-5", "0"),
            ("1,234,567.5*2", "2469135"),
        ] {
            assert_eq!(calculate(text).as_deref(), Some(value), "{text}");
        }
    }

    /// Better no answer than a wrong one.
    #[test]
    fn refuses_what_it_does_not_understand() {
        for text in ["", "2+", "2,5*2", "two", "1/0", "(1", "1)", "2 2x", "1..2", "9^9^9^9", &"(".repeat(200), &"1+".repeat(400)] {
            assert_eq!(calculate(text), None, "{text}");
        }
    }
}
