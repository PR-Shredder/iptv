//! Herkent de taal die aanbieders in namen zetten, zoals "Dune (TR)", "|DE| Filme" of "NL: Nieuws".

/// Code, Dutch name, and the spellings providers use for it.
const LANGUAGES: &[(&str, &str, &[&str])] = &[
    ("MULTI", "Meertalig", &["MULTI", "MULTISUB", "MULTISUBS", "MULTILANG"]),
    ("NL", "Nederlands", &["NL", "NLD", "DUTCH", "NEDERLANDS", "NEDERLAND", "NETHERLANDS"]),
    ("BE", "België", &["BE", "BEL", "BELGIUM", "BELGIE"]),
    ("DE", "Duits", &["DE", "GER", "DEU", "GERMAN", "GERMANY", "DEUTSCH", "DEUTSCHLAND"]),
    ("TR", "Turks", &["TR", "TUR", "TURK", "TURKISH", "TURKEY", "TURKIYE", "TÜRK", "TÜRKIYE", "TÜRKİYE"]),
    ("EN", "Engels", &["EN", "ENG", "UK", "GB", "US", "USA", "ENGLISH"]),
    ("FR", "Frans", &["FR", "FRA", "FRE", "VF", "VOSTFR", "FRENCH", "FRANCE"]),
    ("ES", "Spaans", &["ES", "ESP", "SPA", "LAT", "LATINO", "SPANISH", "SPAIN"]),
    ("IT", "Italiaans", &["IT", "ITA", "ITALIAN", "ITALY"]),
    ("PT", "Portugees", &["PT", "POR", "BR", "PORTUGUESE", "PORTUGAL", "BRAZIL"]),
    ("PL", "Pools", &["PL", "POL", "POLISH", "POLAND"]),
    ("AR", "Arabisch", &["AR", "ARA", "ARAB", "ARABIC"]),
    ("RU", "Russisch", &["RU", "RUS", "RUSSIAN", "RUSSIA"]),
    ("UA", "Oekraïens", &["UA", "UKR", "UKRAINE"]),
    ("RO", "Roemeens", &["RO", "ROM", "ROU", "ROMANIA"]),
    ("BG", "Bulgaars", &["BG", "BUL", "BULGARIA"]),
    ("GR", "Grieks", &["GR", "GRE", "GREEK", "GREECE"]),
    ("AL", "Albanees", &["AL", "ALB", "ALBANIA"]),
    ("EXYU", "Ex-Joegoslavië", &["EXYU", "YU", "HR", "RS", "SRB", "CRO", "BIH", "SRP"]),
    ("HU", "Hongaars", &["HU", "HUN", "HUNGARY"]),
    ("CZ", "Tsjechisch", &["CZ", "CZE", "SK", "CZECH"]),
    ("SE", "Zweeds", &["SE", "SWE", "SV", "SWEDEN", "SWEDISH"]),
    ("NO", "Noors", &["NO", "NOR", "NORWAY"]),
    ("DK", "Deens", &["DK", "DAN", "DEN", "DENMARK", "DANISH"]),
    ("FI", "Fins", &["FI", "FIN", "FINLAND"]),
    ("IN", "Indiaas", &["IN", "IND", "HINDI", "INDIA"]),
    ("IR", "Perzisch", &["IR", "FA", "PERSIAN", "IRAN"]),
    ("KU", "Koerdisch", &["KU", "KURD", "KURDISH"]),
    ("IL", "Hebreeuws", &["IL", "HEB", "HEBREW"]),
    ("JP", "Japans", &["JP", "JPN", "JAPANESE"]),
    ("KR", "Koreaans", &["KR", "KOR", "KOREAN"]),
    ("CN", "Chinees", &["CN", "CHN", "CHINESE"]),
];

/// The code of the language, or "" when neither text names one. The item's own name wins over its category.
pub fn detect(name: &str, group: &str) -> &'static str {
    tagged(name).or_else(|| tagged(group)).or_else(|| leading_word(group)).unwrap_or_default()
}

pub fn label(code: &str) -> String {
    LANGUAGES.iter().find(|l| l.0 == code).map_or(code.to_owned(), |l| format!("{} ({code})", l.1))
}

/// Only capitals count: "(It)" and "(No)" are words, "(IT)" and "(NO)" are tags.
fn code(word: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.2.contains(&word)).map(|l| l.0)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

fn tagged(text: &str) -> Option<&'static str> {
    // "(TR)", "[NL SUB]" and "|DE|"; the last one counts, as providers add theirs at the end.
    let mut found = None;
    for (open, close) in [('(', ')'), ('[', ']'), ('|', '|')] {
        let mut rest = text;
        while let Some((_, after)) = rest.split_once(open) {
            let Some((inside, next)) = after.split_once(close) else { break };
            if words(inside).count() <= 3 {
                found = words(inside).next().and_then(code).or(found);
            }
            rest = next;
        }
    }
    // "TR: Name", "TR | Name", "TR - Name" and the bars some providers use.
    found.or_else(|| {
        let text = text.trim_start();
        let end = text.find(|c: char| !c.is_alphanumeric())?;
        let (word, rest) = text.split_at(end);
        let rest = rest.trim_start();
        (rest.starts_with([':', '|', '┃', '▎', '★', '➤', '•', '/']) || rest.starts_with("- ")).then(|| code(word)).flatten()
    })
}

/// "TR FILMLER". Not for codes that are also ordinary words ("IN CINEMAS").
fn leading_word(group: &str) -> Option<&'static str> {
    words(group).next().filter(|w| !matches!(*w, "IN" | "NO" | "IT" | "US" | "FIN" | "DEN" | "DAN")).and_then(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_language_from_names() {
        for (name, group, expected) in [
            ("The Mentalist (MULTI)", "Series", "MULTI"),
            ("Dune (2021) (TR)", "", "TR"),
            ("Dune (DE) (2021)", "", "DE"),
            ("Dune [NL SUB]", "", "NL"),
            ("|DE| Tatort", "", "DE"),
            ("NL: Nieuws", "TR FILMLER", "NL"),
            ("UK - News HD", "", "EN"),
            ("Dune", "TR FILMLER", "TR"),
            ("Dune", "|FR| FILMS", "FR"),
            ("It (2017)", "IN CINEMAS", ""),
            ("Dune (HD)", "4K Films", ""),
            ("Dune (", "", ""),
            ("TR", "", ""),
        ] {
            assert_eq!(detect(name, group), expected, "{name} / {group}");
        }
        assert_eq!(label("TR"), "Turks (TR)");
    }
}
