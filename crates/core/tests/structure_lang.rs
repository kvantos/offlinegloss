//! 011 T003: the language of a text and of its paragraphs, by their words (FR-023, SC-012).

use offlinegloss_core::structure::{Format, Languages, Structure};
use offlinegloss_core::write::text::structure_of;

const EN: &[&str] = &[
    "The meeting starts at nine and we will talk about the new office.",
    "Our team answered all of the questions that came in last week.",
    "She wrote a short report, but nobody has read it yet.",
    "Please check whether the printer on the second floor is working again.",
    "In the first quarter the number of visitors grew by a third.",
    "We moved the servers to another building because the old one was too warm.",
    "There are two ways to solve this, and both of them take about a month.",
    "The price of the tickets has not changed since the spring.",
    "If the weather is good, they will open the garden for everyone.",
    "He forgot his keys, so his neighbour let him in through the window.",
];
const ES: &[&str] = &[
    "La reunión empieza a las nueve y hablaremos de la nueva oficina.",
    "Nuestro equipo respondió a todas las preguntas de la semana pasada.",
    "Ella escribió un informe corto, pero nadie lo ha leído todavía.",
    "En el primer trimestre el número de visitantes creció un tercio.",
    "El precio de las entradas no ha cambiado desde la primavera.",
    "Si hace buen tiempo, abrirán el jardín para todos los vecinos.",
];
const FR: &[&str] = &[
    "La réunion commence à neuf heures et nous parlerons du nouveau bureau.",
    "Notre équipe a répondu à toutes les questions de la semaine dernière.",
    "Elle a écrit un court rapport, mais personne ne l'a encore lu.",
    "Au premier trimestre, le nombre de visiteurs a augmenté d'un tiers.",
    "Le prix des billets n'a pas changé depuis le printemps.",
    "S'il fait beau, ils ouvriront le jardin pour tout le monde.",
];
const DE: &[&str] = &[
    "Die Besprechung beginnt um neun und wir reden über das neue Büro.",
    "Unser Team hat alle Fragen der letzten Woche beantwortet.",
    "Sie hat einen kurzen Bericht geschrieben, aber niemand hat ihn gelesen.",
    "Im ersten Quartal ist die Zahl der Besucher um ein Drittel gewachsen.",
    "Der Preis der Karten hat sich seit dem Frühling nicht geändert.",
    "Bei gutem Wetter öffnen sie den Garten für alle Nachbarn.",
];

fn code(text: &str) -> Option<&'static str> {
    Languages::builtin().recognise(text).map(|l| l.code)
}

#[test]
fn latin_texts_are_told_apart_by_their_words() {
    let right = EN.iter().filter(|t| code(t) == Some("en")).count()
        + [ES, FR, DE]
            .iter()
            .flat_map(|l| l.iter())
            .filter(|t| code(t).is_none())
            .count();
    let all = EN.len() + ES.len() + FR.len() + DE.len();
    assert!(right * 100 >= all * 95, "{right} of {all}");
}

#[test]
fn cyrillic_and_han() {
    assert_eq!(
        code("Совещание начнётся в девять, поговорим о новом офисе."),
        Some("ru")
    );
    assert_eq!(code("Проявитель"), Some("ru"));
    assert_eq!(
        code("Зустріч почнеться о дев'ятій, поговоримо про новий офіс і їжу."),
        None
    );
    assert_eq!(
        code("Сустрэча пачнецца ў дзевяць, пагаворым пра новы офіс."),
        None
    );
    assert_eq!(code("会议九点开始，我们会谈谈新的办公室。"), Some("zh"));
    // Product names in Latin letters do not make it another language.
    assert_eq!(code("我们用 Python 和 Linux 写了这个小工具。"), Some("zh"));
    assert_eq!(code("Установите Python и запустите скрипт."), Some("ru"));
    assert_eq!(code("12.5 — 2026"), None);
}

#[test]
fn a_few_words_follow_the_script() {
    assert_eq!(code("Printer costs"), Some("en"));
    assert_eq!(
        code("Costos de impresión"),
        Some("en"),
        "too few words to tell"
    );
}

#[test]
fn a_paragraph_without_common_words_takes_the_language_of_the_text() {
    let text = "We invited the following people to the talk, and all of them came.\n\n\
        Anna Schmidt, Peter Jones, Maria Rossi, Olga Petrova, Li Wei, Tom Hill.\n\n\
        Это предложение написано на другом языке, и его правила другие.\n\n\
        Es war an diesem Tag sehr kalt und niemand wollte lange draußen bleiben.";
    let s = Structure::of(text, Format::Markdown, Languages::builtin());
    assert_eq!(s.lang, Some("en"));
    let of: Vec<_> = s.paragraphs.iter().map(|p| p.lang).collect();
    assert_eq!(of[..3], [Some("en"), Some("en"), Some("ru")]);
}

#[test]
fn the_message_names_the_supported_languages() {
    let m = Languages::builtin().not_supported().to_string();
    assert!(m.contains("English, Russian and Chinese"), "{m}");
}

/// Code belongs to no language: a page that is mostly code is in the language around it.
#[test]
fn the_words_of_code_do_not_count() {
    let l = Languages::builtin();
    let code = "const buf = ptr.alloc(cap); dst.copy(src); assert!(buf.len());\n".repeat(30);
    let words = "This is what we have to do with it, and then the file is closed by us.";
    let text = format!("{words}\n\n```\n{code}```\n\n{words}\n");
    assert!(l.recognise(&text).is_none());
    assert_eq!(
        l.recognise_file(&text, Format::Markdown).unwrap().code,
        "en"
    );
    let found = structure_of(&text, Format::Markdown).unwrap();
    assert_eq!((found.lang.as_str(), found.paragraphs.len()), ("en", 2));
    assert_eq!(found.paragraphs[0].lang.as_deref(), Some("en"));
    assert!(l.recognise_file(&code, Format::Markdown).is_none());
}
