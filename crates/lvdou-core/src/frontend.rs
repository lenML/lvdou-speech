//! Pinyin frontend matching the reference LVD2 inference implementation.

use crate::{Error, Result};

pub const VOCAB: usize = 67;
pub const N_BREAKS: usize = 6;
pub const N_TONES: usize = 6;

pub const ID_BOS: usize = 1;
pub const ID_EOS: usize = 2;
pub const ID_PAU: usize = 5;
pub const ID_Q: usize = 6;
pub const ID_EX: usize = 7;

pub const SYMBOLS: [&str; VOCAB] = [
    "<pad>", "<bos>", "<eos>", "<sp>", "<unk>", "_", "?", "!", "b", "p", "m", "f", "d", "t", "n",
    "l", "g", "k", "h", "j", "q", "x", "zh", "ch", "sh", "r", "z", "c", "s", "a", "o", "e", "i",
    "u", "v", "er", "ix", "iy", "ai", "ei", "ao", "ou", "ia", "ie", "ua", "uo", "ve", "iao", "iou",
    "uai", "uei", "an", "en", "in", "vn", "ian", "uan", "van", "uen", "ang", "eng", "ing", "ong",
    "iang", "uang", "iong", "ueng",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub id: u8,
    pub tone: u8,
    pub break_level: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub tokens: Vec<Token>,
    pub ids: Vec<usize>,
    pub tones: Vec<usize>,
    pub breaks: Vec<usize>,
}

fn symbol_id(symbol: &str) -> Option<usize> {
    SYMBOLS.iter().position(|candidate| *candidate == symbol)
}

fn zero_initial(syllable: &str) -> Option<&'static str> {
    Some(match syllable {
        "yi" => "i",
        "yin" => "in",
        "ying" => "ing",
        "ya" => "ia",
        "yo" => "uo",
        "ye" => "ie",
        "yai" => "ai",
        "yao" => "iao",
        "you" => "iou",
        "yan" => "ian",
        "yang" => "iang",
        "yong" => "iong",
        "wu" => "u",
        "wa" => "ua",
        "wo" => "uo",
        "wai" => "uai",
        "wei" => "uei",
        "wan" => "uan",
        "wen" => "uen",
        "wang" => "uang",
        "weng" => "ueng",
        "yu" => "v",
        "yue" => "ve",
        "yuan" => "van",
        "yun" => "vn",
        "ng" => "eng",
        "hng" => "eng",
        "m" => "en",
        "n" => "en",
        "hm" => "en",
        _ => return None,
    })
}

fn normalize_final(final_: &str) -> Option<&'static str> {
    Some(match final_ {
        "iu" => "iou",
        "ui" => "uei",
        "un" => "uen",
        "ue" => "ve",
        "io" => "uo",
        "ng" => "eng",
        "m" => "en",
        "n" => "en",
        _ => return None,
    })
}

fn split_syllable(raw: &str) -> Option<(Option<usize>, usize)> {
    let syllable = raw
        .to_ascii_lowercase()
        .replace('ü', "v")
        .replace("u:", "v");
    if syllable.is_empty() {
        return None;
    }
    if let Some(final_) = zero_initial(&syllable) {
        return symbol_id(final_).map(|id| (None, id));
    }

    let mut initial = None;
    let mut final_ = syllable.as_str();
    for candidate in ["zh", "ch", "sh"] {
        if syllable.starts_with(candidate) && syllable.len() > candidate.len() {
            initial = symbol_id(candidate);
            final_ = &syllable[candidate.len()..];
            break;
        }
    }
    if initial.is_none() {
        for candidate in [
            "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x", "r", "z", "c",
            "s",
        ] {
            if syllable.starts_with(candidate) && syllable.len() > candidate.len() {
                initial = symbol_id(candidate);
                final_ = &syllable[candidate.len()..];
                break;
            }
        }
    }

    let initial_name = initial.map(|id| SYMBOLS[id]);
    let mut final_owned = final_.to_string();
    if matches!(initial_name, Some("j" | "q" | "x")) && final_owned.starts_with('u') {
        final_owned = match final_owned.as_str() {
            "u" => "v".to_string(),
            "ue" => "ve".to_string(),
            "uan" => "van".to_string(),
            "un" => "vn".to_string(),
            _ => final_owned,
        };
    }
    if final_owned == "i" && matches!(initial_name, Some("z" | "c" | "s")) {
        final_owned = "ix".to_string();
    } else if final_owned == "i" && matches!(initial_name, Some("zh" | "ch" | "sh" | "r")) {
        final_owned = "iy".to_string();
    } else if let Some(normalized) = normalize_final(&final_owned) {
        final_owned = normalized.to_string();
    }
    symbol_id(&final_owned).map(|final_id| (initial, final_id))
}

/// Parse a pinyin reading into model tokens. The returned token stream includes
/// `<bos>` and `<eos>` and uses the same break-level convention as the model.
pub fn parse_pinyin(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = vec![Token {
        id: ID_BOS as u8,
        tone: 0,
        break_level: 5,
    }];
    let mut start = 0usize;
    let mut end_punctuation: Option<usize> = None;
    let mut index = 0usize;

    while index < chars.len() {
        let ch = chars[index];
        if matches!(ch, '_' | '?' | '!' | ',' | '.' | ';') {
            end_punctuation = match ch {
                '?' => Some(ID_Q),
                '!' => Some(ID_EX),
                _ => None,
            };
            index += 1;
            if tokens.last().map(|token| token.id as usize) != Some(ID_BOS)
                && tokens.last().map(|token| token.id as usize) != Some(ID_PAU)
            {
                for token in &mut tokens[start..] {
                    token.break_level = 3;
                }
                tokens.push(Token {
                    id: ID_PAU as u8,
                    tone: 0,
                    break_level: 3,
                });
            }
            continue;
        }

        let mut word = String::new();
        while index < chars.len() {
            let mut current = chars[index];
            if current.is_ascii_uppercase() {
                current = current.to_ascii_lowercase();
            }
            if current == 'ü' || current == 'Ü' {
                current = 'v';
            } else if current == ':' && word.ends_with('u') {
                word.pop();
                word.push('v');
                index += 1;
                continue;
            }
            if !current.is_ascii_lowercase() {
                break;
            }
            if word.len() < 11 {
                word.push(current);
            }
            index += 1;
        }
        if word.is_empty() {
            index += 1;
            continue;
        }

        let mut tone = 5usize;
        if let Some(current) = chars.get(index) {
            if ('1'..='5').contains(current) {
                tone = current.to_digit(10).unwrap_or(5) as usize;
                index += 1;
            }
        }
        let erhua = word.len() > 2 && word.ends_with('r');
        if erhua {
            word.pop();
        }
        let Some((initial, final_)) = split_syllable(&word) else {
            continue;
        };
        end_punctuation = None;
        start = tokens.len();
        if let Some(initial) = initial {
            tokens.push(Token {
                id: initial as u8,
                tone: tone as u8,
                break_level: 5,
            });
        }
        tokens.push(Token {
            id: final_ as u8,
            tone: tone as u8,
            break_level: 5,
        });
        if erhua {
            tokens.push(Token {
                id: symbol_id("er").unwrap() as u8,
                tone: 5,
                break_level: 5,
            });
        }
    }

    if tokens.len() < 2 {
        return Vec::new();
    }
    if tokens.last().map(|token| token.id as usize) == Some(ID_PAU) {
        tokens.pop();
    }
    for token in &mut tokens[start..] {
        token.break_level = 4;
    }
    if let Some(punctuation) = end_punctuation {
        tokens.push(Token {
            id: punctuation as u8,
            tone: 0,
            break_level: 4,
        });
    }
    tokens.push(Token {
        id: ID_EOS as u8,
        tone: 0,
        break_level: 4,
    });
    tokens
}

impl Input {
    pub fn from_tokens(tokens: Vec<Token>) -> Result<Self> {
        if tokens.is_empty() {
            return Err(Error::InvalidInput(
                "pinyin contains no synthesizable syllables".into(),
            ));
        }
        let mut ids = Vec::with_capacity(tokens.len());
        let mut tones = Vec::with_capacity(tokens.len());
        let mut breaks = Vec::with_capacity(tokens.len());
        for token in &tokens {
            if token.id as usize >= VOCAB
                || token.tone as usize >= N_TONES
                || token.break_level as usize >= N_BREAKS
            {
                return Err(Error::InvalidInput(
                    "token is outside the model vocabulary".into(),
                ));
            }
            ids.push(token.id as usize);
            tones.push(token.tone as usize);
            breaks.push(token.break_level as usize);
        }
        Ok(Self {
            tokens,
            ids,
            tones,
            breaks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_pinyin_and_punctuation() {
        let tokens = parse_pinyin("ni3 hao3 _ wo3 men5 ?");
        assert_eq!(tokens.first().unwrap().id as usize, ID_BOS);
        assert_eq!(tokens.last().unwrap().id as usize, ID_EOS);
        assert!(tokens.iter().any(|token| token.id as usize == ID_PAU));
        assert!(tokens.iter().any(|token| token.id as usize == ID_Q));
        assert_eq!(tokens[1].id as usize, symbol_id("n").unwrap());
        assert_eq!(tokens[2].id as usize, symbol_id("i").unwrap());
        assert_eq!(tokens[2].tone, 3);
    }

    #[test]
    fn parses_erhua_and_tone() {
        let tokens = parse_pinyin("huar1");
        assert_eq!(tokens.len(), 5);
        assert_eq!(tokens[1].id as usize, symbol_id("h").unwrap());
        assert_eq!(tokens[2].id as usize, symbol_id("ua").unwrap());
        assert_eq!(tokens[3].id as usize, symbol_id("er").unwrap());
        assert_eq!(tokens[3].tone, 5);
    }

    #[test]
    fn marks_internal_and_final_breaks() {
        let tokens = parse_pinyin("ni3 hao3 _ ma5 ?");
        let pause = tokens
            .iter()
            .position(|token| token.id as usize == ID_PAU)
            .unwrap();
        assert_eq!(tokens[pause].break_level, 3);
        assert_eq!(tokens[pause - 1].break_level, 3);
        assert_eq!(tokens.last().unwrap().id as usize, ID_EOS);
        assert_eq!(tokens[tokens.len() - 2].id as usize, ID_Q);
        assert_eq!(tokens[tokens.len() - 2].break_level, 4);
    }

    #[test]
    fn maps_initial_dependent_finals() {
        let zhi = parse_pinyin("zhi4");
        assert_eq!(zhi[2].id as usize, symbol_id("iy").unwrap());
        let si = parse_pinyin("si4");
        assert_eq!(si[2].id as usize, symbol_id("ix").unwrap());
        let ju = parse_pinyin("ju4");
        assert_eq!(ju[2].id as usize, symbol_id("v").unwrap());
    }

    #[test]
    fn accepts_unicode_and_colon_umlaut() {
        assert_eq!(parse_pinyin("lv4"), parse_pinyin("lü4"));
        assert_eq!(parse_pinyin("lv4"), parse_pinyin("lu:4"));
    }

    #[test]
    fn empty_or_noise_has_no_syllables() {
        assert!(parse_pinyin("").is_empty());
        assert!(parse_pinyin("123 _").is_empty());
    }
}
