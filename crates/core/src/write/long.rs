//! The model part for texts read in parts (specs/010-long-texts research R3–R6): texts over
//! [`SINGLE_REQUEST_CHARS`](super::analyze::SINGLE_REQUEST_CHARS) and chosen sections. The
//! intent comes from the opening, missing parts and the main message from the frame, the tone
//! from parts of whole sections, repeated sections from the most similar pairs, grammar as in
//! 008. Every answer is checked against the whole text, so places are places in it (FR-004).

use std::time::Instant;

use super::analyze::{
    Analysis, Check, Checked, Findings, Runner, Step, ToneAnswer, contractions_finding,
    grammar_batch, has_digit, intent_of, parse_rude, parts_findings, repeat_finding, tone_findings,
};
use super::intent::Intent;
use super::parts::{
    self, FRAME_END_CHARS, GROUP_CHARS, OPENING_CHARS, Piece, PlaceRead, SectionInfo,
    TONE_PART_CHARS,
};
use super::plan::{Kind, Plan};
use super::profile::Profile;
use super::prompt;
use super::rules::Raw;
use super::text::{self, BlockKind, Document, Span};
use super::{
    Category, CheckRequest, Finding, MainMessage, NotRead, NotRun, SectionRead, Tone, WriteSettings,
};
use crate::cancel::CancelFlag;
use crate::llm::{GenRequest, LlmEngine, LlmError};
use crate::structure::paragraphs;

/// What is read: the whole text, or the chosen sections or paragraphs.
pub(super) struct Region {
    /// All sections of the text.
    pub all: Vec<SectionInfo>,
    /// The ones to read.
    pub sections: Vec<SectionInfo>,
    /// What the model reads of them: whole sections, or paragraphs where headings are missing
    /// or far apart (specs/011-text-structure R8).
    pub units: Vec<SectionInfo>,
    /// Whether the text is divided by headings.
    pub headings: bool,
    pub chars: usize,
    /// Read in parts (long text or chosen sections).
    pub long: bool,
    pub chosen: bool,
}

impl Region {
    pub(super) fn of(req: &CheckRequest, settings: &WriteSettings) -> Result<Self, LlmError> {
        let text = req.text.as_str();
        let email = settings.profile_for(req.profile, req.intent, text) == Profile::Email;
        let doc = Document::parse(text, req.shape(email));
        let all = parts::sections(&doc);
        let headings = parts::has_headings(&all);
        let numbered = text::numbered(text, doc.shape.format).paragraphs();
        let chars = super::analyze::read_chars(req)?;
        if !req.paragraphs.is_empty() {
            let chosen = paragraphs::choose(&numbered, &req.paragraphs)?;
            return Ok(Self {
                units: parts::chosen_paragraphs(&doc, &all, &chosen),
                sections: Vec::new(),
                all,
                headings,
                chars,
                long: true,
                chosen: true,
            });
        }
        if req.sections.is_empty() {
            return Ok(Self {
                units: parts::reading(&doc, &all, headings, &numbered),
                sections: all.clone(),
                all,
                headings,
                chars,
                long: chars > super::analyze::SINGLE_REQUEST_CHARS,
                chosen: false,
            });
        }
        let numbers = parts::choose(&all, text, &req.sections)?;
        let sections: Vec<SectionInfo> = all
            .iter()
            .filter(|s| numbers.contains(&s.number))
            .cloned()
            .collect();
        Ok(Self {
            units: parts::reading(&doc, &sections, headings, &numbered),
            all,
            sections,
            headings,
            chars,
            long: true,
            chosen: true,
        })
    }

    fn contains(&self, at: usize) -> bool {
        self.units.iter().any(|s| s.span.contains(&at))
    }

    /// The section around `at`, and the paragraph where the text is read by paragraph.
    fn place_at(&self, at: usize) -> Option<PlaceRead> {
        let unit = self.units.iter().find(|s| s.span.contains(&at))?;
        Some((unit.number, unit.paragraph))
    }

    fn section_at(&self, at: usize) -> Option<&SectionInfo> {
        self.all.iter().find(|s| s.span.contains(&at))
    }
}

/// The state of one long check.
struct Long<'a, 'b> {
    region: &'a Region,
    engine: &'a dyn LlmEngine,
    run: Runner<'a>,
    to: Findings<'a>,
    plan: Plan,
    findings: Vec<Finding>,
    not_read: Vec<NotRead>,
    on_step: &'b mut dyn FnMut(Step),
}

impl Long<'_, '_> {
    fn heading(&self, number: usize) -> String {
        self.region
            .all
            .iter()
            .find(|s| s.number == number)
            .map(|s| s.heading.clone())
            .unwrap_or_default()
    }

    fn not_read(&mut self, places: &[PlaceRead], check: Kind, reason: &str) {
        for &(n, paragraph) in places {
            self.not_read.push(NotRead {
                number: n,
                heading: self.heading(n),
                paragraph,
                check: check.as_str().into(),
                reason: reason.into(),
            });
        }
    }

    /// Asks one planned request. `None`: no readable answer, or it does not fit the context
    /// (`sized`: the part was sized for it, so not fitting is a bug and ends the check).
    fn ask<T>(
        &mut self,
        kind: Kind,
        check: Check,
        req: GenRequest,
        places: &[PlaceRead],
        sized: bool,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Result<Option<T>, LlmError> {
        let started = Instant::now();
        let known = self.not_read.len();
        let out = match prompt::fits(self.engine, &req) {
            Err(e @ LlmError::ContextFull { .. }) if sized => return Err(e),
            Err(_) => {
                self.not_read(places, kind, "too_long");
                Ok(None)
            }
            Ok(()) => match self.run.ask(check, req, parse) {
                // The model counts its tokens exactly; the estimate was too low.
                Err(LlmError::ContextFull { .. }) => {
                    self.not_read(places, kind, "too_long");
                    Ok(None)
                }
                r => r,
            },
        }?;
        if out.is_none() && self.not_read.len() == known {
            self.not_read(places, kind, "unreadable");
        }
        self.plan.finish(started.elapsed().as_secs_f32());
        let first = places.first();
        (self.on_step)(Step::Progress {
            done: self.plan.done(),
            requests: self.plan.len(),
            check: kind.as_str(),
            section: first.map(|p| p.0),
            paragraph: first.and_then(|p| p.1),
            remaining_secs: self.plan.remaining_secs(),
        });
        Ok(out)
    }

    /// Adds findings; those of tone and grammar get their section.
    fn add(&mut self, raw: Vec<Raw>) -> Vec<Finding> {
        let mut found = self.to.add(raw);
        for f in &mut found {
            if matches!(f.category, Category::Tone | Category::Grammar)
                && let Some(p) = f.places.first()
            {
                f.section = self
                    .region
                    .section_at(self.to.map.byte_at(p.start))
                    .map(|s| s.number);
            }
        }
        self.findings.extend(found.iter().cloned());
        found
    }
}

/// See the module documentation. `settings` are those of this run.
pub(super) fn analyze(
    engine: &dyn LlmEngine,
    req: &CheckRequest,
    settings: &WriteSettings,
    region: &Region,
    cancel: &CancelFlag,
    on_step: &mut dyn FnMut(Step),
) -> Result<Analysis, LlmError> {
    let text = req.text.as_str();
    let off = settings.off.as_slice();
    let is_off = |c: Category| off.contains(&c);
    let audience = req.audience.unwrap_or(settings.audience);
    let email = settings.profile_for(req.profile, req.intent, text) == Profile::Email;
    let doc = Document::parse(text, req.shape(email));
    let mut not_run = Vec::new();
    if region.chosen {
        for c in [Category::MissingPart, Category::MainMessage] {
            if !is_off(c) {
                not_run.push(NotRun {
                    check: c.as_str().into(),
                    reason: "whole_text".into(),
                });
            }
        }
    }

    let mut run = Runner {
        engine,
        cancel,
        answers: Vec::new(),
        skipped: Vec::new(),
    };
    // The opening says what the whole text is (R9), also when sections are chosen.
    let opening = parts::opening(&doc, &region.all, OPENING_CHARS);
    let (intent, proposed) = intent_of(&mut run, req, settings, &opening.text(text))?;
    if req.intent.is_some() || proposed {
        on_step(Step::Intent { intent, proposed });
    }
    let checked = Checked::new(text, req.shape(intent.profile() == Profile::Email));

    // Plan every request before the first one (FR-020).
    let mut plan = Plan::default();
    let frame: Option<Piece> = (!region.chosen && Kind::Frame.needed(off)).then(|| {
        let read = if region.headings {
            &region.all
        } else {
            &region.units
        };
        parts::frame(&doc, read, FRAME_END_CHARS)
    });
    if let Some(f) = &frame {
        plan.push(Kind::Frame, f.chars(text), f.sections.first().copied());
    }
    let tones = if is_off(Category::Tone) {
        Vec::new()
    } else {
        parts::tone_parts(&doc, &region.units, TONE_PART_CHARS)
    };
    for t in &tones {
        plan.push(Kind::Tone, t.chars(text), t.sections.first().copied());
    }
    let compared = parts::groups(text, &region.units, GROUP_CHARS);
    let pairs = if intent == Intent::Report && !is_off(Category::Report) {
        parts::pairs(text, &compared)
    } else {
        if !is_off(Category::Report)
            && req
                .only
                .as_ref()
                .is_some_and(|o| o.contains(&Category::Report))
        {
            not_run.push(NotRun {
                check: Category::Report.as_str().into(),
                reason: "not_report".into(),
            });
        }
        Vec::new()
    };
    for p in &pairs {
        plan.push(Kind::Pair, 0, Some(compared[p.first].number));
    }
    let sentences: Vec<Span> = if is_off(Category::Grammar) {
        Vec::new()
    } else {
        checked
            .grammar_sentences()
            .into_iter()
            .filter(|s| region.contains(s.start))
            .collect()
    };
    let batches: Vec<&[Span]> = sentences.chunks(prompt::GRAMMAR_BATCH).collect();
    for b in &batches {
        plan.push(
            Kind::Grammar,
            0,
            region.section_at(b[0].start).map(|s| s.number),
        );
    }
    on_step(Step::Plan {
        requests: plan.len(),
        parts: tones.len(),
        checks: plan.kinds(),
        estimate_secs: plan.estimate_secs(),
    });

    let mut long = Long {
        region,
        engine,
        run,
        to: Findings::new(req, off),
        plan,
        findings: Vec::new(),
        not_read: Vec::new(),
        on_step,
    };

    // Missing parts and the main message from the frame (R3).
    let mut main_message = None;
    if let Some(f) = &frame {
        let answer = long.ask(
            Kind::Frame,
            Check::Parts,
            prompt::parts(intent, &f.text(text)),
            &f.places,
            true,
            |raw| checked.parts(intent, raw),
        )?;
        match answer {
            Some(mut a) => {
                // Evidence may be anywhere: a figure outside the frame counts (R3).
                if a.missing.contains(&"evidence") && figures_outside(&checked, region, f) {
                    a.missing.retain(|p| *p != "evidence");
                }
                let (found, m) = parts_findings(intent, req.indirect, a, text, &long.to.map);
                main_message = m.map(|m| MainMessage {
                    uncertain: !region.headings,
                    ..m
                });
                let found = long.add(found);
                (long.on_step)(Step::Parts {
                    main_message: main_message.clone(),
                    findings: found,
                });
            }
            // FR-006: nothing is reported missing when it could not be decided.
            None => {
                for c in [Category::MissingPart, Category::MainMessage] {
                    if !is_off(c) {
                        not_run.push(NotRun {
                            check: c.as_str().into(),
                            reason: "unreadable".into(),
                        });
                    }
                }
            }
        }
    }

    // The harshest sentence per part of whole sections (R5), confirmed alone (F3).
    let mut tone: Option<Tone> = None;
    let mut worst: Option<&'static str> = None;
    for t in &tones {
        let answer = long.ask(
            Kind::Tone,
            Check::Tone,
            prompt::harsh(audience, &t.text(text)),
            &t.places,
            false,
            |raw| checked.harsh_in(raw, |p| t.contains(p.start)),
        )?;
        let Some(a) = answer else { continue };
        let rude = match &a.place {
            Some(p) => {
                let sentence = checked.sentence_around(p);
                long.run
                    .ask(Check::Tone, prompt::rude(sentence), parse_rude)?
                    .unwrap_or(false)
            }
            None => false,
        };
        let a = confirmed_tone(a, rude);
        let (f, verdict) = tone_findings(audience, &a);
        let mismatch = !verdict.fits;
        if mismatch && worst.is_none() {
            worst = Some(a.tone);
        }
        if tone.as_ref().is_none_or(|t| t.fits && mismatch) {
            tone = Some(verdict.clone());
        }
        let found = long.add(f.into_iter().collect());
        (long.on_step)(Step::Tone {
            tone: (mismatch).then_some(verdict),
            findings: found,
        });
    }
    if !is_off(Category::Tone) {
        let c = contractions_finding(&checked, audience, worst, |p| region.contains(p.start));
        let found = long.add(c.into_iter().collect());
        if !found.is_empty() || tone.is_some() {
            (long.on_step)(Step::Tone {
                tone: tone.clone().filter(|t| t.fits),
                findings: found,
            });
        }
    }

    // Repeated sections: the most similar pairs (R4).
    for p in &pairs {
        let (a, b) = (&compared[p.first], &compared[p.second]);
        let pair_text = format!("{}\n\n{}", a.text(text), b.text(text));
        let answer = long.ask(
            Kind::Pair,
            Check::Overlap,
            prompt::overlap(&pair_text),
            &[a, b].map(|s| (s.number, s.paragraph)),
            false,
            |raw| checked.pair(raw, a, b, p.sure()),
        )?;
        if let Some(found) = answer {
            let found = found.map(|o| repeat_finding(&o, [a, b], &long.to.places));
            let found = long.add(found.into_iter().collect());
            (long.on_step)(Step::Overlap { findings: found });
        }
    }

    // Grammar, five sentences at a time, as in 008.
    for batch in &batches {
        let place: Vec<PlaceRead> = region.place_at(batch[0].start).into_iter().collect();
        let started = Instant::now();
        let found = grammar_batch(&mut long.run, text, batch);
        let found = match found {
            Err(LlmError::AnswerCut) => None,
            r => r?,
        };
        if found.is_none() {
            long.not_read(&place, Kind::Grammar, "unreadable");
        }
        long.plan.finish(started.elapsed().as_secs_f32());
        if let Some(found) = found {
            let found = long.add(found);
            (long.on_step)(Step::Grammar { findings: found });
        }
        (long.on_step)(Step::Progress {
            done: long.plan.done(),
            requests: long.plan.len(),
            check: Kind::Grammar.as_str(),
            section: place.first().map(|p| p.0),
            paragraph: place.first().and_then(|p| p.1),
            remaining_secs: long.plan.remaining_secs(),
        });
    }

    let map = &long.to.map;
    let sections = region
        .sections
        .iter()
        .map(|s| SectionRead {
            number: s.number,
            heading: s.heading.clone(),
            start: map.char_at(s.span.start),
            end: map.char_at(s.span.end),
        })
        .collect();
    let mut not_read = long.not_read;
    not_read.dedup();
    Ok(Analysis {
        intent,
        intent_proposed: proposed,
        audience,
        main_message,
        tone,
        findings: long.findings,
        skipped: long.run.skipped,
        answers: long.run.answers,
        not_run,
        not_read,
        sections,
    })
}

/// The tone of a part: that of its harshest sentence when it is rude, else it fits.
fn confirmed_tone(a: ToneAnswer, rude: bool) -> ToneAnswer {
    let [fits, _, blaming] = prompt::HARSH_TONES;
    match (rude, a.tone == fits) {
        (false, _) => ToneAnswer {
            tone: fits,
            place: None,
            reason: None,
        },
        // Named as the harshest, called harmless, but rude on its own.
        (true, true) => ToneAnswer {
            tone: blaming,
            reason: None,
            ..a
        },
        (true, false) => a,
    }
}

/// Whether a paragraph or list sentence outside the frame has a figure (R3).
fn figures_outside(checked: &Checked, region: &Region, frame: &Piece) -> bool {
    checked
        .doc
        .sentences()
        .filter(|(b, _)| matches!(b.kind, BlockKind::Paragraph | BlockKind::ListItem))
        .map(|(_, s)| &s.span)
        .filter(|s| !frame.contains(s.start) && region.contains(s.start))
        .any(|s| has_digit(&checked.doc.text[s.clone()]))
}
