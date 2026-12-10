//! The artists a song's credit names. A credit such as "Sān-Z, HOYO-MiX & Reol" or "Calvin Harris feat. Dua Lipa" is
//! several artists; each counts on its own (Library -> Artists, Go to artist). The demo backend splits credits the same
//! way (`ui/src/lib/featured.ts`, `creditedArtists`), and both run the cases in `ui/src/lib/credits.cases.json`.
//!
//! Marks (`,` `&` `・` `、`) split anywhere. Words (`and`, `x`, `with`, `feat`, `ft`, the last two with or without a
//! dot) and `/` split only standing alone between spaces, so "Featherstone", "Maxx", "Andy" and "AC/DC" stay whole. A part with no letter
//! or digit (a stray dash) is no artist. A part that only says "and company" ("Co.", "Friends") after `&` or `and` is
//! the end of the name before it ("Wren & Co.").

/// The marks that split a credit wherever they are.
const MARKS: [char; 4] = [',', '&', '・', '、'];

/// A word that joins two artists when it stands alone (compared without case).
fn joins(word: &str) -> bool {
    let w = word.to_lowercase();
    matches!(
        w.as_str(),
        "and" | "x" | "with" | "feat" | "feat." | "ft" | "ft." | "/"
    )
}

/// What follows `&` or `and` to end a name rather than to name another artist ("Wren & Co.").
fn ends_a_name(part: &str) -> bool {
    matches!(
        part.to_lowercase().as_str(),
        "co" | "co." | "company" | "friends"
    )
}

/// The artists `credit` names, as it writes them, in its order (a name named twice is kept twice).
#[must_use]
pub fn credited_artists(credit: &str) -> Vec<String> {
    // Each part with the mark or word before it (none for the first).
    let mut parts: Vec<(Option<String>, String)> = Vec::new();
    let mut before: Option<String> = None;
    let mut words: Vec<&str> = Vec::new();
    let mut cut = |next: String, words: &mut Vec<&str>| {
        parts.push((before.replace(next), words.join(" ")));
        words.clear();
    };
    for piece in credit.split_inclusive(|c| MARKS.contains(&c)) {
        let (text, mark) = match piece.chars().last() {
            Some(m) if MARKS.contains(&m) => (&piece[..piece.len() - m.len_utf8()], Some(m)),
            _ => (piece, None),
        };
        for word in text.split_whitespace() {
            if joins(word) {
                cut(word.to_lowercase(), &mut words);
            } else {
                words.push(word);
            }
        }
        if let Some(m) = mark {
            cut(m.to_string(), &mut words);
        }
    }
    cut(String::new(), &mut words);

    let mut out: Vec<String> = Vec::new();
    for (before, name) in parts {
        if !name.chars().any(char::is_alphanumeric) {
            continue;
        }
        match (before.as_deref(), out.last_mut()) {
            (Some(j @ ("&" | "and")), Some(last)) if ends_a_name(&name) => {
                *last = format!("{last} {j} {name}");
            }
            _ => out.push(name),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::credited_artists;

    #[test]
    fn shared_cases_with_the_demo_backend() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../../../ui/src/lib/credits.cases.json")).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() > 5);
        for c in cases {
            let credit = c[0].as_str().unwrap();
            let want: Vec<String> = c[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(credited_artists(credit), want, "{credit}");
        }
    }
}
