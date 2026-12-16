//! Intents with their required parts, and audiences (data-model.md §3). The English words
//! for them are in `en/intents.json`.

use serde::{Deserialize, Serialize};

use super::profile::Profile;

/// Accepts `out_of_office` and `out-of-office`.
fn parse<T: Copy>(
    s: &str,
    what: &str,
    all: &[T],
    name: fn(T) -> &'static str,
) -> Result<T, String> {
    let wanted = s.trim().to_ascii_lowercase().replace('-', "_");
    all.iter()
        .copied()
        .find(|v| name(*v) == wanted)
        .ok_or_else(|| {
            let known: Vec<_> = all.iter().map(|v| name(*v).replace('_', "-")).collect();
            format!("unknown {what} '{s}' (expected {})", known.join(", "))
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Email,
    Request,
    Introduction,
    Announcement,
    Apology,
    Reply,
    OutOfOffice,
    Report,
}

impl Intent {
    pub const ALL: [Intent; 8] = [
        Intent::Email,
        Intent::Request,
        Intent::Introduction,
        Intent::Announcement,
        Intent::Apology,
        Intent::Reply,
        Intent::OutOfOffice,
        Intent::Report,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Intent::Email => "email",
            Intent::Request => "request",
            Intent::Introduction => "introduction",
            Intent::Announcement => "announcement",
            Intent::Apology => "apology",
            Intent::Reply => "reply",
            Intent::OutOfOffice => "out_of_office",
            Intent::Report => "report",
        }
    }

    /// Names of the parts a text of this kind needs.
    pub fn parts(self) -> &'static [&'static str] {
        match self {
            Intent::Email => &["action"],
            Intent::Request => &["what", "who", "by_when", "thanks"],
            Intent::Introduction => &["who_writes", "who_introduced", "why", "next_step"],
            Intent::Announcement => &["what", "when", "where", "contact"],
            Intent::Apology => &["what_happened", "apology", "fix"],
            Intent::Reply => &["answer", "next_step"],
            Intent::OutOfOffice => &["reason", "return_date", "contact"],
            Intent::Report => &["goal", "evidence", "next_steps"],
        }
    }

    pub fn profile(self) -> Profile {
        match self {
            Intent::Report => Profile::Document,
            _ => Profile::Email,
        }
    }
}

impl std::str::FromStr for Intent {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        parse(s, "intent", &Intent::ALL, Intent::as_str)
    }
}

/// Who reads the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    CoWorker,
    Manager,
    External,
    #[default]
    General,
}

impl Audience {
    pub const ALL: [Audience; 4] = [
        Audience::CoWorker,
        Audience::Manager,
        Audience::External,
        Audience::General,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Audience::CoWorker => "co_worker",
            Audience::Manager => "manager",
            Audience::External => "external",
            Audience::General => "general",
        }
    }
}

impl std::str::FromStr for Audience {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        parse(s, "audience", &Audience::ALL, Audience::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_with_hyphens_and_underscores() {
        for i in Intent::ALL {
            assert_eq!(i.as_str().parse(), Ok(i));
            assert_eq!(i.as_str().replace('_', "-").parse(), Ok(i));
            assert!(!i.parts().is_empty());
            assert_eq!(serde_json::to_value(i).unwrap(), i.as_str());
        }
        for a in Audience::ALL {
            assert_eq!(a.as_str().replace('_', "-").parse(), Ok(a));
            assert_eq!(serde_json::to_value(a).unwrap(), a.as_str());
        }
        assert!(
            "memo"
                .parse::<Intent>()
                .unwrap_err()
                .contains("out-of-office")
        );
        assert_eq!(Intent::Report.profile(), Profile::Document);
        assert_eq!(Intent::Reply.profile(), Profile::Email);
    }
}
