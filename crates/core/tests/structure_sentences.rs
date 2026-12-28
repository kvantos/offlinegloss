//! 011 T006: sentences of all languages (R9).

use offlinegloss_core::structure::{Format, Languages, Structure};

fn split(text: &str) -> Vec<&str> {
    Structure::of(text, Format::Plain, Languages::builtin())
        .blocks
        .iter()
        .flat_map(|b| b.sentences.iter().map(|s| &text[s.clone()]))
        .collect()
}

#[test]
fn abbreviations_initials_and_direct_speech() {
    for (text, n) in [
        ("Это т. е. правило. Оно простое.", 2),
        ("См. рис. 22. Там всё показано.", 2),
        ("А. С. Пушкин родился в 1799 г. в Москве.", 1),
        ("Книга вышла в 1936 г. Тираж был мал.", 2),
        ("Взяли проявитель, фиксаж и т. д. Потом начали.", 2),
        ("Г. Иванов пришёл. Он сел.", 2),
        ("Масштаб 1 : 10. Линза новая.", 2),
        ("«Пора!» — сказал он. Все встали.", 2),
        ("— Пора! — сказал он. Все встали.", 2),
        ("Что это?! Непонятно… Но ладно.", 3),
        ("Цена 5 тыс. руб. за штуку.", 1),
        ("Он живёт на ул. Ленина. Дом старый.", 2),
        ("Проф. Петров и др. учёные спорили.", 1),
        ("Это было в XIX в. Тогда всё изменилось.", 2),
        ("Температура 18.5 градуса. Хорошо.", 2),
        ("Открытие (см. стр. 5) важно. Да.", 2),
        ("我喜欢茶。你呢？我也是！", 3),
        ("他说：“好。”然后走了。", 2),
        ("价格是3.5元。很便宜。", 2),
        ("我们用 Python 3.5。它很快。", 2),
        ("Dr. Smith measured it at 1 : 10. It was fine.", 2),
        ("See Fig. 22. It shows the lens.", 2),
    ] {
        assert_eq!(split(text).len(), n, "{text}: {:?}", split(text));
    }
}

#[test]
fn wrapped_lines_are_one_sentence() {
    let ru =
        "Проявитель надо приготовить заранее и держать его\nв тёмной бутылке. Он хранится долго.";
    assert_eq!(split(ru).len(), 2);
    let zh = "照相机的镜头由几片玻璃组成，光线通过它们以后\n就在底片上形成图像。底片要放在暗处。";
    assert_eq!(split(zh).len(), 2, "{:?}", split(zh));
}

#[test]
fn every_paragraph_follows_its_own_language() {
    let t = "We bought a new camera for the office last week. It works well.\n\n\
        Камера стоит 5 тыс. руб. за штуку. Она новая.\n\n照相机很好。我们喜欢它。";
    let s = split(t);
    assert_eq!(s.len(), 6, "{s:?}");
    assert_eq!(s[2], "Камера стоит 5 тыс. руб. за штуку.");
}
