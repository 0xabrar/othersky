use anyhow::{Context, Result, ensure};
use prost::Message;

#[derive(Message)]
pub struct Vocabulary {
    #[prost(message, repeated, tag = "1")]
    pieces: Vec<Piece>,
}
#[derive(Message)]
struct Piece {
    #[prost(string, tag = "1")]
    text: String,
    #[prost(float, tag = "2")]
    score: f32,
    #[prost(int32, tag = "3", default = "1")]
    kind: i32,
}

impl Vocabulary {
    fn tokens(&self, phrase: &str) -> Result<Vec<usize>> {
        ensure!(!phrase.is_empty() && phrase.len() <= 256, "Invalid phrase");
        let mut best = vec![None; phrase.len() + 1];
        best[0] = Some((0., 0, 0));
        for (pos, _) in phrase.char_indices() {
            let Some((score, _, _)) = best[pos] else {
                continue;
            };
            for (id, piece) in self.pieces.iter().enumerate() {
                if piece.kind != 1
                    || piece.text.is_empty()
                    || !phrase[pos..].starts_with(&piece.text)
                {
                    continue;
                }
                let end = pos + piece.text.len();
                let next = score + piece.score;
                if best[end].is_none_or(|(old, _, _)| old < next) {
                    best[end] = Some((next, id, pos))
                }
            }
        }
        let mut pos = phrase.len();
        let mut path = Vec::new();
        while pos > 0 {
            let (_, id, prev) = best[pos].context("Cannot spell wake phrase")?;
            path.push(id);
            pos = prev;
        }
        path.reverse();
        Ok(path)
    }
    pub fn paths(&self, phrases: &[String; 2]) -> Result<Vec<(bool, Vec<usize>)>> {
        let mut paths = vec![];
        for (index, input) in phrases.iter().enumerate() {
            let text = input
                .split_whitespace()
                // The model hears the word boundary even for the joined spelling.
                .map(|word| {
                    if word.eq_ignore_ascii_case("othersky") {
                        "▁OTHER▁SKY".to_owned()
                    } else {
                        format!("▁{}", word.to_ascii_uppercase())
                    }
                })
                .collect::<String>();
            let tokens = self.tokens(&text)?;
            ensure!(
                paths.iter().all(|(_, ids)| *ids != tokens),
                "Choose different wake phrases"
            );
            paths.push((index == 0, tokens));
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn vocabulary() -> Vocabulary {
        Vocabulary {
            pieces: ["▁", "A", "B", "▁A", "▁B"]
                .into_iter()
                .map(|text| Piece {
                    text: text.into(),
                    score: -1.,
                    kind: 1,
                })
                .collect(),
        }
    }
    #[test]
    fn prefers_likely_pieces_and_normalizes_spaces() -> Result<()> {
        assert_eq!(
            vocabulary().paths(&["  a   b ".into(), "bA".into()])?,
            [(true, vec![3, 4]), (false, vec![4, 1])]
        );
        Ok(())
    }
    #[test]
    fn joined_and_split_names_use_the_same_path() -> Result<()> {
        let vocabulary = Vocabulary {
            pieces: ["▁START", "▁STOP", "▁OTHER", "▁S", "K", "Y", "S"]
                .into_iter()
                .map(|text| Piece {
                    text: text.into(),
                    score: -1.,
                    kind: 1,
                })
                .collect(),
        };
        let paths = vocabulary.paths(&crate::DEFAULT_PHRASES.map(String::from))?;
        assert_eq!(
            paths,
            [(true, vec![0, 2, 3, 4, 5]), (false, vec![1, 2, 3, 4, 5])]
        );
        assert!(
            vocabulary
                .paths(&["start othersky".into(), "start other sky".into()])
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn never_accepts_a_fragment_or_exposes_the_phrase() {
        for input in ["", "   ", "A💡", "A secret", "B"] {
            let error = vocabulary().paths(&[input.into(), "b".into()]).unwrap_err();
            assert!(!error.to_string().contains("secret"));
        }
    }
}
