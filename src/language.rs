//! Herkent de taal die aanbieders in namen zetten, zoals "Dune (TR)", "|DE| Filme" of "NL: Nieuws".

/// Code, English and Dutch name, and the spellings providers use for it.
const LANGUAGES: &[(&str, &str, &str, &[&str])] = &[
    ("MULTI", "Multilingual", "Meertalig", &["MULTI", "MULTISUB", "MULTISUBS", "MULTILANG"]),
    ("NL", "Dutch", "Nederlands", &["NL", "NLD", "DUTCH", "NEDERLANDS", "NEDERLAND", "NETHERLANDS"]),
    ("BE", "Belgium", "België", &["BE", "BEL", "BELGIUM", "BELGIE"]),
    ("DE", "German", "Duits", &["DE", "GER", "DEU", "GERMAN", "GERMANY", "DEUTSCH", "DEUTSCHLAND"]),
    ("TR", "Turkish", "Turks", &["TR", "TUR", "TURK", "TURKISH", "TURKEY", "TURKIYE", "TÜRK", "TÜRKIYE", "TÜRKİYE"]),
    ("EN", "English", "Engels", &["EN", "ENG", "UK", "GB", "US", "USA", "ENGLISH"]),
    ("FR", "French", "Frans", &["FR", "FRA", "FRE", "VF", "VOSTFR", "FRENCH", "FRANCE"]),
    ("ES", "Spanish", "Spaans", &["ES", "ESP", "SPA", "LAT", "LATINO", "SPANISH", "SPAIN"]),
    ("IT", "Italian", "Italiaans", &["IT", "ITA", "ITALIAN", "ITALY"]),
    ("PT", "Portuguese", "Portugees", &["PT", "POR", "BR", "PORTUGUESE", "PORTUGAL", "BRAZIL"]),
    ("PL", "Polish", "Pools", &["PL", "POL", "POLISH", "POLAND"]),
    ("AR", "Arabic", "Arabisch", &["AR", "ARA", "ARAB", "ARABIC"]),
    ("RU", "Russian", "Russisch", &["RU", "RUS", "RUSSIAN", "RUSSIA"]),
    ("UA", "Ukrainian", "Oekraïens", &["UA", "UKR", "UKRAINE"]),
    ("RO", "Romanian", "Roemeens", &["RO", "ROM", "ROU", "ROMANIA"]),
    ("BG", "Bulgarian", "Bulgaars", &["BG", "BUL", "BULGARIA"]),
    ("GR", "Greek", "Grieks", &["GR", "GRE", "GREEK", "GREECE"]),
    ("AL", "Albanian", "Albanees", &["AL", "ALB", "ALBANIA"]),
    ("EXYU", "Ex-Yugoslavia", "Ex-Joegoslavië", &["EXYU", "YU", "HR", "RS", "SRB", "CRO", "BIH", "SRP"]),
    ("HU", "Hungarian", "Hongaars", &["HU", "HUN", "HUNGARY"]),
    ("CZ", "Czech", "Tsjechisch", &["CZ", "CZE", "SK", "CZECH"]),
    ("SE", "Swedish", "Zweeds", &["SE", "SWE", "SV", "SWEDEN", "SWEDISH"]),
    ("NO", "Norwegian", "Noors", &["NO", "NOR", "NORWAY"]),
    ("DK", "Danish", "Deens", &["DK", "DAN", "DEN", "DENMARK", "DANISH"]),
    ("FI", "Finnish", "Fins", &["FI", "FIN", "FINLAND"]),
    ("IN", "Indian", "Indiaas", &["IN", "IND", "HINDI", "INDIA"]),
    ("IR", "Persian", "Perzisch", &["IR", "FA", "PERSIAN", "IRAN"]),
    ("KU", "Kurdish", "Koerdisch", &["KU", "KURD", "KURDISH"]),
    ("IL", "Hebrew", "Hebreeuws", &["IL", "HEB", "HEBREW"]),
    ("JP", "Japanese", "Japans", &["JP", "JPN", "JAPANESE"]),
    ("KR", "Korean", "Koreaans", &["KR", "KOR", "KOREAN"]),
    ("CN", "Chinese", "Chinees", &["CN", "CHN", "CHINESE"]),
];

/// The code of the language, or "" when neither text names one. The item's own name wins over its category.
pub fn detect(name: &str, group: &str) -> &'static str {
    tagged(name).or_else(|| tagged(group)).or_else(|| leading_word(group)).unwrap_or_default()
}

pub fn label(code: &str) -> String {
    LANGUAGES.iter().find(|l| l.0 == code).map_or(code.to_owned(), |l| format!("{} ({code})", t!(l.1, l.2)))
}

/// Only capitals count: "(It)" and "(No)" are words, "(IT)" and "(NO)" are tags.
fn code(word: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.3.contains(&word)).map(|l| l.0)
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
        assert_eq!(label("TR"), "Turkish (TR)");
    }
}
