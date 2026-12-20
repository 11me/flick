use std::cmp::Reverse;
use std::ops::Range;

pub struct Name {
    pub text: String,
    order: String,
    letters: Vec<Letter>,
}

struct Letter {
    folded: char,
    boundary: bool,
    range: Range<usize>,
}

impl Name {
    pub fn new(text: String) -> Self {
        let mut previous = ' ';
        let mut offset = 0;
        let letters = text
            .chars()
            .map(|ch| {
                let end = offset + ch.len_utf16();
                let letter = Letter {
                    folded: fold(ch),
                    boundary: !previous.is_alphanumeric()
                        || (previous.is_lowercase() && ch.is_uppercase()),
                    range: offset..end,
                };
                offset = end;
                previous = ch;
                letter
            })
            .collect();
        Self {
            order: text.to_lowercase(),
            text,
            letters,
        }
    }

    pub fn order(&self) -> &str {
        &self.order
    }
}

fn fold(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

pub struct Match {
    pub score: i64,
    pub ranges: Vec<Range<usize>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Step {
    score: i64,
    previous: usize,
}

pub fn query_letters(query: &str) -> Vec<char> {
    query
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(fold)
        .collect()
}

pub fn is_unique_prefix<'a>(query: &str, mut matches: impl Iterator<Item = &'a Name>) -> bool {
    let Some(name) = matches.next() else {
        return false;
    };
    if matches.next().is_some() || query.trim().is_empty() {
        return false;
    }
    let mut letters = name.text.chars();
    query.chars().all(|ch| {
        letters
            .next()
            .is_some_and(|letter| letter.to_lowercase().eq(ch.to_lowercase()))
    })
}

pub fn fuzzy(name: &Name, query: &[char]) -> Option<Match> {
    if query.is_empty() {
        return Some(Match {
            score: 0,
            ranges: Vec::new(),
        });
    }
    let len = name.letters.len();
    if query.len() > len {
        return None;
    }

    // The best nonadjacent predecessor can be found in one pass per query letter.
    let mut rows: Vec<Vec<Option<Step>>> = Vec::new();
    for needle in query {
        let previous_row = rows.last();
        let mut row = vec![None; len];
        let mut best_gap: Option<Step> = None;
        for (pos, letter) in name.letters.iter().enumerate() {
            if let (Some(previous), Some(from)) = (previous_row, pos.checked_sub(2))
                && let Some(step) = previous[from]
            {
                best_gap = best_gap.max(Some(Step {
                    score: step.score + from as i64,
                    previous: from,
                }));
            }
            if letter.folded != *needle {
                continue;
            }
            let boundary = if letter.boundary { 18 } else { 0 };
            row[pos] = match previous_row {
                None => Some(Step {
                    score: boundary + if pos == 0 { 30 } else { -(pos as i64) },
                    previous: 0,
                }),
                Some(previous) => {
                    let adjacent = pos.checked_sub(1).and_then(|from| {
                        previous[from].map(|step| Step {
                            score: step.score + 24,
                            previous: from,
                        })
                    });
                    let gap = best_gap.map(|step| Step {
                        score: step.score - pos as i64,
                        ..step
                    });
                    adjacent.max(gap).map(|step| Step {
                        score: step.score + boundary,
                        ..step
                    })
                }
            };
        }
        if row.iter().all(Option::is_none) {
            return None;
        }
        rows.push(row);
    }

    let (mut pos, score) = rows
        .last()?
        .iter()
        .enumerate()
        .filter_map(|(pos, step)| Some((pos, step.as_ref()?.score)))
        .max_by_key(|(pos, score)| (*score, Reverse(*pos)))?;
    let mut ranges = Vec::with_capacity(query.len());
    for row in rows.iter().rev() {
        ranges.push(name.letters[pos].range.clone());
        pos = row[pos]?.previous;
    }
    ranges.reverse();
    let exact = if len == query.len() { 100 } else { 0 };
    Some(Match {
        score: score + exact - len as i64,
        ranges,
    })
}

#[derive(Clone, Copy, Default)]
pub struct Usage {
    pub launches: u32,
    pub last_launch: u64,
}

impl Usage {
    pub fn weight(self, now: u64) -> u32 {
        if self.launches == 0 {
            return 0;
        }
        let hours = now.saturating_sub(self.last_launch) / 3600;
        let recency = 72_u64.saturating_sub(hours / 4);
        self.launches.min(40) * 2 + recency as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(name: &str, query: &str) -> Option<Match> {
        fuzzy(&Name::new(name.into()), &query_letters(query))
    }

    #[test]
    fn prioritizes_exact_prefix_and_word_boundaries() {
        assert!(matches("Mail", "MAIL").unwrap().score > matches("Mailer", "mail").unwrap().score);
        assert!(matches("Terminal", "ter").unwrap().score > matches("iTerm", "ter").unwrap().score);
        assert!(
            matches("Google Chrome", "gc").unwrap().score
                > matches("Gyroscope", "gc").unwrap().score
        );
        assert!(matches("Finder", "fx").is_none());
    }

    #[test]
    fn finds_the_best_alignment_and_utf16_offsets() {
        assert_eq!(
            matches("Score Core", "core").unwrap().ranges,
            vec![6..7, 7..8, 8..9, 9..10]
        );
        assert_eq!(
            matches("🧰 Éditeur", "é D").unwrap().ranges,
            vec![3..4, 4..5]
        );
    }

    #[test]
    fn instant_requires_a_literal_prefix_of_the_only_fuzzy_match() {
        let apps =
            ["Terminal", "iTerm", "Éditeur", "Google Chrome"].map(|name| Name::new(name.into()));
        let instant = |query| {
            let letters = query_letters(query);
            is_unique_prefix(
                query,
                apps.iter().filter(|name| fuzzy(name, &letters).is_some()),
            )
        };

        for query in ["TERMI", "terminal", "éD", "Google C"] {
            assert!(instant(query), "{query:?}");
        }
        for query in [
            "",
            " ",
            "query",
            "ter",
            "ermina",
            "trmnl",
            " Google",
            "GoogleC",
            "Google  C",
        ] {
            assert!(!instant(query), "{query:?}");
        }
        assert!(!is_unique_prefix("", apps[..1].iter()));
        assert!(!is_unique_prefix(" ", apps[..1].iter()));
    }

    #[test]
    fn balances_recency_and_frequency() {
        let now = 60 * 24 * 3600;
        let recent = Usage {
            launches: 1,
            last_launch: now,
        };
        let frequent = Usage {
            launches: 50,
            last_launch: 1,
        };
        let stale = Usage {
            launches: 2,
            last_launch: 1,
        };
        assert!(frequent.weight(now) > recent.weight(now));
        assert!(recent.weight(now) > stale.weight(now));
        assert_eq!(Usage::default().weight(now), 0);
    }
}
