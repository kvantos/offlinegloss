//! Which model requests a check needs and how long they take (specs/010-long-texts research
//! R1, R9). The figures were measured on the reference laptop (Gemma 4 E2B, 4 threads); on
//! other machines the estimate corrects itself after every request.

use super::Category;

/// The kinds of request, with the categories that need them (research R9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The kind of text, when it is not given.
    Intent,
    /// Missing parts and the main message, the whole text in one request (008).
    Parts,
    /// The same on the opening and the ending of a long text (R3).
    Frame,
    Tone,
    /// Repeated sections, the whole report in one request (008).
    Overlap,
    /// Repeated sections, two sections at a time (R4).
    Pair,
    Grammar,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Intent => "intent",
            Kind::Parts => "parts",
            Kind::Frame => "frame",
            Kind::Tone => "tone",
            Kind::Overlap => "overlap",
            Kind::Pair => "pairs",
            Kind::Grammar => "grammar",
        }
    }

    /// Categories whose findings come from this request.
    pub fn categories(self) -> &'static [Category] {
        match self {
            Kind::Intent => &[
                Category::MissingPart,
                Category::MainMessage,
                Category::Tone,
                Category::Report,
            ],
            Kind::Parts | Kind::Frame => &[Category::MissingPart, Category::MainMessage],
            Kind::Tone => &[Category::Tone],
            Kind::Overlap | Kind::Pair => &[Category::Report],
            Kind::Grammar => &[Category::Grammar],
        }
    }

    /// Whether a check with `off` needs this request (FR-015).
    pub fn needed(self, off: &[Category]) -> bool {
        self.categories().iter().any(|c| !off.contains(c))
    }

    /// Seconds for a request over `chars` characters (R1).
    pub fn estimate_secs(self, chars: usize) -> f32 {
        let k = chars as f32 / 1000.0;
        match self {
            Kind::Intent => 20.0,
            Kind::Parts => 30.0 + 4.0 * k,
            Kind::Frame => 30.0,
            Kind::Tone => 10.0 + 4.5 * k,
            Kind::Overlap => 25.0 + 3.0 * k,
            Kind::Pair => 15.0,
            Kind::Grammar => 13.0,
        }
    }
}

/// Categories that need the model; without it they are named as not run (US2.3).
pub const MODEL_CATEGORIES: &[Category] = &[
    Category::MissingPart,
    Category::MainMessage,
    Category::Tone,
    Category::Grammar,
    Category::Report,
];

/// One planned request.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub kind: Kind,
    /// Number of the first section it reads, if the text has sections.
    pub section: Option<usize>,
    pub estimate: f32,
}

/// The requests of a check and the time they take so far.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub requests: Vec<Planned>,
    done: usize,
    real: f32,
    estimated_done: f32,
}

impl Plan {
    pub fn push(&mut self, kind: Kind, chars: usize, section: Option<usize>) {
        self.requests.push(Planned {
            kind,
            section,
            estimate: kind.estimate_secs(chars),
        });
    }

    pub fn len(&self) -> usize {
        self.requests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }

    pub fn done(&self) -> usize {
        self.done
    }

    /// The first estimate, in whole seconds.
    pub fn estimate_secs(&self) -> u32 {
        self.requests
            .iter()
            .map(|r| r.estimate)
            .sum::<f32>()
            .round() as u32
    }

    /// The kinds that will run, in their order, each once.
    pub fn kinds(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for r in &self.requests {
            if !out.contains(&r.kind.as_str()) {
                out.push(r.kind.as_str());
            }
        }
        out
    }

    /// Counts the next request as done after `secs` seconds.
    pub fn finish(&mut self, secs: f32) {
        if let Some(r) = self.requests.get(self.done) {
            self.estimated_done += r.estimate;
            self.real += secs;
            self.done += 1;
        }
    }

    /// The rest, scaled by real ÷ estimated time of the requests done.
    pub fn remaining_secs(&self) -> u32 {
        let rest: f32 = self.requests[self.done.min(self.requests.len())..]
            .iter()
            .map(|r| r.estimate)
            .sum();
        let ratio = if self.estimated_done > 0.0 {
            self.real / self.estimated_done
        } else {
            1.0
        };
        (rest * ratio).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 010 research R9: which requests a choice of checks needs.
    #[test]
    fn a_choice_of_checks_plans_only_its_requests() {
        let only = |chosen: &[Category]| -> Vec<Category> {
            Category::ALL
                .iter()
                .copied()
                .filter(|c| !chosen.contains(c))
                .collect()
        };
        let planned = |chosen: &[Category]| -> Vec<&str> {
            let off = only(chosen);
            [
                Kind::Intent,
                Kind::Frame,
                Kind::Tone,
                Kind::Pair,
                Kind::Grammar,
            ]
            .into_iter()
            .filter(|k| k.needed(&off))
            .map(Kind::as_str)
            .collect()
        };
        assert_eq!(
            planned(&[Category::Spelling, Category::Grammar]),
            ["grammar"]
        );
        assert_eq!(planned(&[Category::Tone]), ["intent", "tone"]);
        assert_eq!(planned(&[Category::MissingPart]), ["intent", "frame"]);
        assert_eq!(planned(&[Category::Report]), ["intent", "pairs"]);
        assert!(planned(&[Category::Spelling, Category::SimplerWord]).is_empty());
        assert_eq!(planned(Category::ALL).len(), 5);
    }

    #[test]
    fn requests_are_tied_to_their_categories() {
        let all_but = |keep: &[Category]| -> Vec<Category> {
            Category::ALL
                .iter()
                .copied()
                .filter(|c| !keep.contains(c))
                .collect()
        };
        let only_grammar = all_but(&[Category::Grammar, Category::Spelling]);
        let needed: Vec<Kind> = [
            Kind::Intent,
            Kind::Frame,
            Kind::Tone,
            Kind::Pair,
            Kind::Grammar,
        ]
        .into_iter()
        .filter(|k| k.needed(&only_grammar))
        .collect();
        assert_eq!(needed, [Kind::Grammar]);
        let tone = all_but(&[Category::Tone]);
        assert!(Kind::Intent.needed(&tone) && Kind::Tone.needed(&tone));
        assert!(!Kind::Frame.needed(&tone) && !Kind::Pair.needed(&tone));
        assert!(Kind::Frame.needed(&all_but(&[Category::MainMessage])));
    }

    #[test]
    fn the_estimate_learns_from_the_requests_done() {
        let mut p = Plan::default();
        p.push(Kind::Frame, 3000, Some(1));
        for _ in 0..3 {
            p.push(Kind::Tone, 2000, Some(2));
        }
        for _ in 0..10 {
            p.push(Kind::Grammar, 0, Some(3));
        }
        // 30 + 3 × 19 + 10 × 13
        assert_eq!(p.estimate_secs(), 217);
        assert_eq!(p.kinds(), ["frame", "tone", "grammar"]);
        assert_eq!(p.remaining_secs(), 217);
        // Twice as slow as estimated: the rest takes twice as long.
        p.finish(60.0);
        assert_eq!(p.done(), 1);
        assert_eq!(p.remaining_secs(), 374);
        p.finish(19.0);
        assert_eq!(p.remaining_secs(), (168.0_f32 * 79.0 / 49.0).round() as u32);
        for _ in 0..20 {
            p.finish(1.0);
        }
        assert_eq!((p.done(), p.remaining_secs()), (14, 0));
    }
}
