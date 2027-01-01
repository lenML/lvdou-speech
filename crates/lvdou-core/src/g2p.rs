//! Mandarin grapheme-to-phoneme models.
//!
//! Supports the compact LVP1 pronunciation table and the legacy compressed
//! ZG2U model, including contextual polyphone rules and tone sandhi.

use std::fmt;
use std::fs;
use std::path::Path;

use crate::g2p_pinyin_table::{N_PY, PINYIN_TABLE};

const MAX_CANDS: usize = 3;
const CDF_TOT: i64 = 16_384;
const CJK_LO: u32 = 0x4E00;
const CJK_HI: u32 = 0x9FFF;

/// Errors returned while loading or running the G2P model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum G2pError {
    /// The model bytes are missing required structure or are truncated.
    InvalidModel(&'static str),
    /// The input contains no convertible syllable.
    EmptyOutput,
}

impl fmt::Display for G2pError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidModel(reason) => write!(f, "invalid G2P model: {reason}"),
            Self::EmptyOutput => write!(f, "input contains no pronounceable syllables"),
        }
    }
}

impl std::error::Error for G2pError {}

/// A loaded grapheme-to-phoneme model.
#[derive(Debug, Clone)]
pub struct G2pModel {
    cps: Vec<u32>,
    ov2_keys: Vec<u32>,
    ov3_keys: Vec<u32>,
    ov3_vals: Vec<u8>,
    k_nc: Vec<u8>,
    k_off: Vec<u32>,
    k_py: Vec<u16>,
    k_tone: Vec<u8>,
    lvp1: Option<Lvp1Table>,
}

#[derive(Debug, Clone)]
struct Lvp1Table {
    cps: Vec<u32>,
    syllables: Vec<u16>,
    defaults: Vec<u16>,
    rules: Vec<Lvp1Rule>,
}

#[derive(Debug, Clone, Copy)]
struct Lvp1Rule {
    key: u64,
    value: u16,
}

impl G2pModel {
    /// Load a model from raw bytes.
    pub fn from_bytes(data: &[u8]) -> Result<Self, G2pError> {
        if data.starts_with(b"LVP1") {
            return Self::from_lvp1(data);
        }
        if data.len() < 24 || &data[..4] != b"ZG2U" {
            return Err(G2pError::InvalidModel("missing supported G2P header"));
        }

        let mut at = 4usize;
        let n_k = read_u16(data, &mut at)? as usize;
        let n_ov2 = read_u16(data, &mut at)? as usize;
        let n_ov3 = read_u16(data, &mut at)? as usize;
        let n_gr = read_u16(data, &mut at)? as usize;
        let k_cp = *data
            .get(at)
            .ok_or(G2pError::InvalidModel("truncated header"))? as usize;
        at += 1;
        let k_ov2 = *data
            .get(at)
            .ok_or(G2pError::InvalidModel("truncated header"))? as usize;
        at += 1;
        let k_ov3 = *data
            .get(at)
            .ok_or(G2pError::InvalidModel("truncated header"))? as usize;
        at += 1;

        let nc_q = take(data, &mut at, MAX_CANDS)?;
        let t_q = take(data, &mut at, 5)?;
        let py_nib_len = N_PY.div_ceil(2);
        let py_q = take(data, &mut at, py_nib_len)?;
        let gr_p = take(data, &mut at, n_gr)?;

        let mut br = BitReader::new(gr_p);
        let cps = br.read_golomb_rice(n_k, k_cp, 0x4E00)?;
        let ov2_keys = br.read_golomb_rice(n_ov2, k_ov2, 0)?;
        let ov3_keys = br.read_golomb_rice(n_ov3, k_ov3, 0)?;
        let mut ov3_vals = Vec::with_capacity(n_ov3);
        for _ in 0..n_ov3 {
            ov3_vals.push(br.read_bits(2)? as u8);
        }

        let nc_cdf = build_u8_cdf(nc_q);
        let t_cdf = build_u8_cdf(t_q);
        let py_cdf = build_nibble_cdf(py_q);

        let mut ad = ArithDecoder::new(&data[at..]);
        let mut k_nc = Vec::with_capacity(n_k);
        let mut k_off = Vec::with_capacity(n_k);
        let mut n_ent = 0usize;
        for _ in 0..n_k {
            k_off.push(n_ent as u32);
            let nc = ad.decode(&nc_cdf, MAX_CANDS)? as u8 + 1;
            k_nc.push(nc);
            n_ent += nc as usize;
        }

        let mut k_py = Vec::with_capacity(n_ent);
        for _ in 0..n_ent {
            k_py.push(ad.decode(&py_cdf, N_PY)? as u16);
        }
        let mut k_tone = Vec::with_capacity(n_ent);
        for _ in 0..n_ent {
            k_tone.push(ad.decode(&t_cdf, 5)? as u8 + 1);
        }

        Ok(Self {
            cps,
            ov2_keys,
            ov3_keys,
            ov3_vals,
            k_nc,
            k_off,
            k_py,
            k_tone,
            lvp1: None,
        })
    }

    fn from_lvp1(data: &[u8]) -> Result<Self, G2pError> {
        if data.len() < 16 {
            return Err(G2pError::InvalidModel("truncated LVP1 header"));
        }
        if data[4] != 1 {
            return Err(G2pError::InvalidModel("unsupported LVP1 version"));
        }
        let mut header = 6usize;
        let n_syllables = read_u16(data, &mut header)? as usize;
        let n_chars = read_u16(data, &mut header)? as usize;
        let n_polyphones = read_u16(data, &mut header)? as usize;
        let n_rules = read_u16(data, &mut header)? as usize;
        let value_bits = read_u16(data, &mut header)? as usize;
        if n_syllables == 0 || n_chars == 0 || !(1..=16).contains(&value_bits) {
            return Err(G2pError::InvalidModel("invalid LVP1 counts"));
        }
        let encoded_count = n_syllables
            .checked_mul(5)
            .ok_or(G2pError::InvalidModel("LVP1 count overflow"))?;

        let mut at = 16usize;
        let mut syllables = Vec::with_capacity(n_syllables);
        for _ in 0..n_syllables {
            let len = *data
                .get(at)
                .ok_or(G2pError::InvalidModel("truncated LVP1 syllables"))?
                as usize;
            at += 1;
            let raw = take(data, &mut at, len)?;
            let name = std::str::from_utf8(raw)
                .map_err(|_| G2pError::InvalidModel("invalid LVP1 syllable text"))?;
            let index = PINYIN_TABLE
                .binary_search(&name)
                .map_err(|_| G2pError::InvalidModel("unknown LVP1 syllable"))?;
            syllables.push(index as u16);
        }

        let bitmap_len = (CJK_HI - CJK_LO + 1).div_ceil(8) as usize;
        let bitmap = take(data, &mut at, bitmap_len)?;
        let mut cps = Vec::with_capacity(n_chars);
        for cp in CJK_LO..=CJK_HI {
            let bit = (cp - CJK_LO) as usize;
            if bitmap[bit >> 3] & (1 << (7 - (bit & 7))) != 0 {
                cps.push(cp);
            }
        }
        if cps.len() != n_chars {
            return Err(G2pError::InvalidModel("LVP1 character count mismatch"));
        }

        let default_bytes = (n_chars * value_bits).div_ceil(8);
        let mut defaults_bits = CompactBitReader::new(take(data, &mut at, default_bytes)?);
        let mut defaults = Vec::with_capacity(n_chars);
        for _ in 0..n_chars {
            let value = defaults_bits.read(value_bits)? as usize;
            if value >= encoded_count {
                return Err(G2pError::InvalidModel("invalid LVP1 default reading"));
            }
            defaults.push(value as u16);
        }

        let mut rules_bits = CompactBitReader::new(&data[at..]);
        let mut rules = Vec::with_capacity(n_rules);
        let mut previous_rank = 0usize;
        for _ in 0..n_polyphones {
            previous_rank = previous_rank
                .checked_add(rules_bits.read(13)? as usize)
                .ok_or(G2pError::InvalidModel("LVP1 rule rank overflow"))?;
            if previous_rank >= n_chars {
                return Err(G2pError::InvalidModel("invalid LVP1 rule rank"));
            }
            let count = rules_bits.read(12)? as usize;
            for _ in 0..count {
                let neighbor = rules_bits.read(16)?;
                if neighbor >> 1 >= CJK_HI - CJK_LO + 1 {
                    return Err(G2pError::InvalidModel("invalid LVP1 neighbor"));
                }
                let value = rules_bits.read(value_bits)? as usize;
                if value >= encoded_count {
                    return Err(G2pError::InvalidModel("invalid LVP1 rule reading"));
                }
                let key = ((previous_rank as u64) << 17) | neighbor as u64;
                rules.push(Lvp1Rule {
                    key,
                    value: value as u16,
                });
            }
        }
        if rules.len() != n_rules {
            return Err(G2pError::InvalidModel("LVP1 rule count mismatch"));
        }
        rules.sort_unstable_by_key(|rule| rule.key);
        if rules.windows(2).any(|pair| pair[0].key == pair[1].key) {
            return Err(G2pError::InvalidModel("duplicate LVP1 rule"));
        }

        Ok(Self {
            cps: Vec::new(),
            ov2_keys: Vec::new(),
            ov3_keys: Vec::new(),
            ov3_vals: Vec::new(),
            k_nc: Vec::new(),
            k_off: Vec::new(),
            k_py: Vec::new(),
            k_tone: Vec::new(),
            lvp1: Some(Lvp1Table {
                cps,
                syllables,
                defaults,
                rules,
            }),
        })
    }

    /// Load a model from a `.zg2u` or `.bin` file.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, G2pError> {
        let bytes = fs::read(path).map_err(|_| G2pError::InvalidModel("cannot read model file"))?;
        Self::from_bytes(&bytes)
    }

    /// Convert Chinese text into space-separated numbered pinyin.
    ///
    /// Punctuation is emitted as `_`, `?`, or `!` after the preceding
    /// syllable. An input without any pronounceable syllable is an error.
    pub fn convert(&self, text: &str) -> Result<String, G2pError> {
        let normalized: Vec<u32> = text
            .chars()
            .map(|ch| {
                let cp = ch as u32;
                if (0xFF10..=0xFF19).contains(&cp) {
                    cp - 0xFF10 + '0' as u32
                } else if (0xFF21..=0xFF3A).contains(&cp) {
                    cp - 0xFF21 + 'A' as u32
                } else if (0xFF41..=0xFF5A).contains(&cp) {
                    cp - 0xFF41 + 'a' as u32
                } else {
                    cp
                }
            })
            .collect();

        let mut syllables: Vec<Syllable> = Vec::new();
        let mut i = 0usize;
        while i < normalized.len() {
            let c = normalized[i];
            if is_pause_punctuation(c) {
                if let Some(last) = syllables.last_mut() {
                    if last.sep == 0 {
                        last.sep = 1;
                    }
                }
                i += 1;
                continue;
            }
            if c == '?' as u32 || c == 0xFF1F {
                if let Some(last) = syllables.last_mut() {
                    last.sep = 2;
                }
                i += 1;
                continue;
            }
            if c == '!' as u32 || c == 0xFF01 {
                if let Some(last) = syllables.last_mut() {
                    last.sep = 3;
                }
                i += 1;
                continue;
            }
            if matches!(c, 0x20 | 0x09 | 0x0A | 0x0D | 0x3000) {
                i += 1;
                continue;
            }

            if is_digit(c) {
                let start = i;
                let mut value = 0u64;
                while i < normalized.len() && is_digit(normalized[i]) {
                    value = value
                        .saturating_mul(10)
                        .saturating_add((normalized[i] - '0' as u32) as u64);
                    i += 1;
                }
                let has_dot = i + 1 < normalized.len()
                    && normalized[i] == '.' as u32
                    && is_digit(normalized[i + 1]);
                let is_year =
                    i - start == 4 && !has_dot && i < normalized.len() && normalized[i] == 0x5E74;
                if is_year {
                    for &digit in &normalized[start..i] {
                        emit_digit(digit - '0' as u32, &mut syllables);
                    }
                } else {
                    let mut pct_pos = i;
                    if has_dot {
                        pct_pos = i + 1;
                        while pct_pos < normalized.len() && is_digit(normalized[pct_pos]) {
                            pct_pos += 1;
                        }
                    }
                    let is_pct = pct_pos < normalized.len() && normalized[pct_pos] == '%' as u32;
                    if is_pct {
                        syllables.push(Syllable::new("bai", 3, 0));
                        syllables.push(Syllable::new("fen", 1, 0));
                        syllables.push(Syllable::new("zhi", 1, 0));
                    }
                    if i - start <= 12 {
                        emit_int_mandarin(value, &mut syllables);
                    } else {
                        for &digit in &normalized[start..i] {
                            emit_digit(digit - '0' as u32, &mut syllables);
                        }
                    }
                    if has_dot {
                        syllables.push(Syllable::new("dian", 3, 0));
                        let mut k = i + 1;
                        while k < normalized.len() && is_digit(normalized[k]) {
                            emit_digit(normalized[k] - '0' as u32, &mut syllables);
                            k += 1;
                        }
                        i = k;
                    }
                    if is_pct {
                        i = pct_pos + 1;
                    }
                }
                continue;
            }

            if is_alpha(c) {
                if ascii_match_ci(&normalized, i, "KB") {
                    syllables.push(Syllable::new("kei", 1, 0));
                    syllables.push(Syllable::new("bi", 4, 0));
                    i += 2;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "MB") {
                    syllables.push(Syllable::new("zhao", 4, 0));
                    i += 2;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "GB") {
                    syllables.push(Syllable::new("ji", 4, 0));
                    i += 2;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "WASM") {
                    syllables.push(Syllable::new("wa", 3, 0));
                    syllables.push(Syllable::new("sai", 4, 0));
                    syllables.push(Syllable::new("mu", 5, 0));
                    i += 4;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "TTS") {
                    emit_ascii_letter('T', &mut syllables);
                    emit_ascii_letter('T', &mut syllables);
                    emit_ascii_letter('S', &mut syllables);
                    i += 3;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "AI") {
                    emit_ascii_letter('A', &mut syllables);
                    emit_ascii_letter('I', &mut syllables);
                    i += 2;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "B") {
                    syllables.push(Syllable::new("zi", 4, 0));
                    syllables.push(Syllable::new("jie", 2, 0));
                    i += 1;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "HZ") {
                    syllables.push(Syllable::new("he", 4, 0));
                    syllables.push(Syllable::new("zi", 1, 0));
                    i += 2;
                    continue;
                }
                if ascii_match_ci(&normalized, i, "ZHIMA") {
                    syllables.push(Syllable::new("zhi", 1, 0));
                    syllables.push(Syllable::new("ma", 5, 0));
                    i += 5;
                    continue;
                }
                let mut j = i;
                while j < normalized.len() && is_alpha(normalized[j]) && j - i < 8 {
                    emit_ascii_letter(char::from_u32(normalized[j]).unwrap_or('A'), &mut syllables);
                    j += 1;
                }
                while j < normalized.len() && is_alpha(normalized[j]) {
                    j += 1;
                }
                i = j;
                continue;
            }

            if is_hanzi(c) {
                if let Some((name, tone)) = self.lookup_hanzi(&normalized, i) {
                    syllables.push(Syllable::from_hanzi(name, tone, c));
                }
                i += 1;
                continue;
            }

            i += 1;
        }

        if syllables.is_empty() {
            return Err(G2pError::EmptyOutput);
        }

        apply_tone_sandhi(&mut syllables);
        let mut out = String::new();
        for (index, syllable) in syllables.iter().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            out.push_str(syllable.py);
            out.push(char::from(b'0' + syllable.tone));
            match syllable.sep {
                1 => out.push_str(" _"),
                2 => out.push_str(" ?"),
                3 => out.push_str(" !"),
                _ => {}
            }
        }
        Ok(out)
    }

    fn lookup_hanzi(&self, input: &[u32], index: usize) -> Option<(&'static str, u8)> {
        let cp = *input.get(index)?;
        if let Some(table) = &self.lvp1 {
            let rank = table.cps.binary_search(&cp).ok()?;
            let find = |neighbor: u32, direction: u64| {
                if table.cps.binary_search(&neighbor).is_err() {
                    return None;
                }
                let key = ((rank as u64) << 17) | (((neighbor - CJK_LO) as u64) << 1) | direction;
                table
                    .rules
                    .binary_search_by_key(&key, |rule| rule.key)
                    .ok()
                    .map(|position| table.rules[position].value)
            };
            let value = input
                .get(index + 1)
                .and_then(|&neighbor| find(neighbor, 1))
                .or_else(|| {
                    index
                        .checked_sub(1)
                        .and_then(|previous| input.get(previous))
                        .and_then(|&neighbor| find(neighbor, 0))
                })
                .unwrap_or(table.defaults[rank]);
            let syllable = *table.syllables.get((value / 5) as usize)? as usize;
            let name = *PINYIN_TABLE.get(syllable)?;
            return Some((name, (value % 5 + 1) as u8));
        }

        let ki = self.cps.binary_search(&cp).ok()?;
        let nc = self.k_nc.get(ki).copied()? as usize;
        let mut chosen = 0usize;
        if nc > 1 {
            let cp_p = if index > 0 && is_hanzi(input[index - 1]) {
                input[index - 1]
            } else {
                0
            };
            let cp_n = if index + 1 < input.len() && is_hanzi(input[index + 1]) {
                input[index + 1]
            } else {
                0
            };
            let hashes = [
                ctx_hash16(3, cp_p, cp, cp_n),
                ctx_hash16(2, 0, cp, cp_n),
                ctx_hash16(1, cp_p, cp, 0),
            ];
            if nc == 2 {
                for hash in hashes {
                    if self.ov2_keys.binary_search(&hash).is_ok() {
                        chosen = 1;
                        break;
                    }
                }
            } else {
                for hash in hashes {
                    if let Ok(position) = self.ov3_keys.binary_search(&hash) {
                        if let Some(&value) = self.ov3_vals.get(position) {
                            if (value as usize) < nc {
                                chosen = value as usize;
                                break;
                            }
                        }
                    }
                }
            }
        }
        let entry = *self.k_off.get(ki)? as usize + chosen;
        let py = *self.k_py.get(entry)? as usize;
        let tone = *self.k_tone.get(entry)?;
        PINYIN_TABLE.get(py).map(|name| (*name, tone))
    }
}

#[derive(Debug, Clone)]
struct Syllable {
    py: &'static str,
    tone: u8,
    sep: u8,
    yi: bool,
    bu: bool,
}

impl Syllable {
    fn new(py: &'static str, tone: u8, sep: u8) -> Self {
        Self {
            py,
            tone,
            sep,
            yi: false,
            bu: false,
        }
    }

    fn from_hanzi(py: &'static str, tone: u8, cp: u32) -> Self {
        Self {
            py,
            tone,
            sep: 0,
            yi: cp == '一' as u32,
            bu: cp == '不' as u32,
        }
    }
}

fn apply_tone_sandhi(syllables: &mut [Syllable]) {
    for k in 0..syllables.len() {
        if syllables[k].sep != 0 || k + 1 >= syllables.len() {
            continue;
        }
        let py = syllables[k].py;
        let next_tone = syllables[k + 1].tone;
        if syllables[k].yi && syllables[k].tone == 1 {
            if k > 0 && syllables[k - 1].py == "di" {
                continue;
            }
            if k + 2 < syllables.len()
                && syllables[k + 1].py == "er"
                && syllables[k + 2].py == "san"
            {
                continue;
            }
            if k > 0 && syllables[k - 1].py == syllables[k + 1].py {
                syllables[k].tone = 5;
            } else if next_tone == 4 {
                syllables[k].tone = 2;
            } else if (1..=3).contains(&next_tone) {
                syllables[k].tone = 4;
            }
        } else if syllables[k].bu && syllables[k].tone == 4 {
            if k > 0 && syllables[k - 1].py == syllables[k + 1].py {
                syllables[k].tone = 5;
            } else if next_tone == 4 {
                syllables[k].tone = 2;
            }
        } else if py == "zhi" && syllables[k + 1].py == "ma" {
            syllables[k + 1].tone = 5;
        }
    }

    let mut k = 0usize;
    while k < syllables.len() {
        let mut j = k;
        while j < syllables.len() && syllables[j].tone == 3 {
            if syllables[j].sep != 0 {
                j += 1;
                break;
            }
            j += 1;
        }
        if j - k >= 2 {
            for item in &mut syllables[k..j - 1] {
                item.tone = 2;
            }
        }
        k = if j == k { k + 1 } else { j };
    }
}

fn emit_digit(digit: u32, out: &mut Vec<Syllable>) {
    const DIGIT_PY: [&str; 10] = [
        "ling", "yi", "er", "san", "si", "wu", "liu", "qi", "ba", "jiu",
    ];
    const DIGIT_T: [u8; 10] = [2, 1, 4, 1, 4, 3, 4, 1, 1, 3];
    if let Some(index) = DIGIT_PY.get(digit as usize) {
        let mut syllable = Syllable::new(index, DIGIT_T[digit as usize], 0);
        syllable.yi = digit == 1;
        out.push(syllable);
    }
}

fn emit_int_mandarin(mut n: u64, out: &mut Vec<Syllable>) {
    if n == 0 {
        emit_digit(0, out);
        return;
    }
    let num_start = out.len();
    fn emit_four(v: &mut u64, lead_zero: bool, num_start: usize, out: &mut Vec<Syllable>) {
        let seg_start = out.len();
        let mut need_zero = lead_zero;
        let units = [1000u64, 100, 10, 1];
        let upy = ["qian", "bai", "shi", ""];
        let ut = [1u8, 3, 2, 0];
        for i in 0..4 {
            let q = *v / units[i];
            *v %= units[i];
            if q > 0 {
                if need_zero {
                    emit_digit(0, out);
                    need_zero = false;
                }
                if !(i == 2 && q == 1 && !lead_zero && out.len() == num_start) {
                    emit_digit(q as u32, out);
                }
                if ut[i] != 0 {
                    out.push(Syllable::new(upy[i], ut[i], 0));
                }
            } else {
                need_zero = out.len() > seg_start;
            }
        }
    }

    if n >= 100_000_000 {
        let mut high = n / 100_000_000;
        emit_four(&mut high, false, num_start, out);
        out.push(Syllable::new("yi", 4, 0));
        n %= 100_000_000;
        if n > 0 && n < 10_000_000 {
            emit_digit(0, out);
        }
    }
    if n >= 10_000 {
        let mut high = n / 10_000;
        emit_four(&mut high, false, num_start, out);
        out.push(Syllable::new("wan", 4, 0));
        n %= 10_000;
        if n > 0 && n < 1000 {
            emit_digit(0, out);
        }
    }
    if n > 0 {
        if (10..=19).contains(&n) && out.len() == num_start {
            out.push(Syllable::new("shi", 2, 0));
            if n > 10 {
                emit_digit((n - 10) as u32, out);
            }
        } else {
            let mut low = n;
            emit_four(&mut low, false, num_start, out);
        }
    }
}

fn emit_ascii_letter(ch: char, out: &mut Vec<Syllable>) {
    type LetterMap = (char, &'static str, u8, Option<(&'static str, u8)>);
    const MAPS: [LetterMap; 26] = [
        ('A', "ei", 1, None),
        ('B', "bi", 4, None),
        ('C', "xi", 1, None),
        ('D', "di", 4, None),
        ('E', "yi", 4, None),
        ('F', "ai", 4, Some(("fu", 5))),
        ('G', "ji", 4, None),
        ('H', "ei", 1, Some(("chi", 5))),
        ('I', "ai", 4, None),
        ('J', "zhei", 4, None),
        ('K', "kei", 1, None),
        ('L', "ai", 4, Some(("er", 5))),
        ('M', "ai", 4, Some(("mu", 5))),
        ('N', "en", 1, None),
        ('O', "ou", 1, None),
        ('P', "pi", 4, None),
        ('Q', "qiu", 1, None),
        ('R', "a", 4, Some(("er", 5))),
        ('S', "ai", 4, Some(("si", 5))),
        ('T', "ti", 4, None),
        ('U', "you", 1, None),
        ('V', "wei", 4, None),
        ('W', "da", 4, Some(("bu", 5))),
        ('X', "ai", 4, Some(("ke", 5))),
        ('Y', "wai", 1, None),
        ('Z', "zei", 4, None),
    ];
    let upper = ch.to_ascii_uppercase();
    if let Some((_, py1, t1, py2)) = MAPS.iter().find(|(letter, ..)| *letter == upper) {
        out.push(Syllable::new(py1, *t1, 0));
        if let Some((py2, t2)) = py2 {
            out.push(Syllable::new(py2, *t2, 0));
        }
    }
}

fn ascii_match_ci(s: &[u32], i: usize, pat: &str) -> bool {
    let pat_bytes = pat.as_bytes();
    if i + pat_bytes.len() > s.len() {
        return false;
    }
    for (k, &want) in pat_bytes.iter().enumerate() {
        let mut c = s[i + k];
        if (b'a' as u32..=b'z' as u32).contains(&c) {
            c -= 32;
        }
        if c != want as u32 {
            return false;
        }
    }
    !(i + pat_bytes.len() < s.len() && is_alpha(s[i + pat_bytes.len()]))
}

fn is_hanzi(c: u32) -> bool {
    (0x4E00..=0x9FFF).contains(&c)
}

fn is_digit(c: u32) -> bool {
    (b'0' as u32..=b'9' as u32).contains(&c)
}

fn is_alpha(c: u32) -> bool {
    (b'A' as u32..=b'Z' as u32).contains(&c) || (b'a' as u32..=b'z' as u32).contains(&c)
}

fn is_pause_punctuation(c: u32) -> bool {
    matches!(
        c,
        0x3001 | 0xFF0C | 0x2C | 0x3002 | 0x2E | 0xFF1B | 0x3B | 0xFF1A | 0x3A
    )
}

fn ctx_hash16(tag: u64, cp_p: u32, cp_c: u32, cp_n: u32) -> u32 {
    let mut h = tag
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((cp_p as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add((cp_c as u64 + 1).wrapping_mul(0x94D0_49BB_1331_11EB))
        .wrapping_add((cp_n as u64 + 1).wrapping_mul(0x517C_C1B7_2722_0A95));
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h & 0xFFFF) as u32
}

fn read_u16(data: &[u8], at: &mut usize) -> Result<u16, G2pError> {
    let lo = *data
        .get(*at)
        .ok_or(G2pError::InvalidModel("truncated header"))? as u16;
    let hi = *data
        .get(*at + 1)
        .ok_or(G2pError::InvalidModel("truncated header"))? as u16;
    *at += 2;
    Ok(lo | (hi << 8))
}

fn take<'a>(data: &'a [u8], at: &mut usize, n: usize) -> Result<&'a [u8], G2pError> {
    let end = at
        .checked_add(n)
        .ok_or(G2pError::InvalidModel("size overflow"))?;
    let slice = data
        .get(*at..end)
        .ok_or(G2pError::InvalidModel("truncated payload"))?;
    *at = end;
    Ok(slice)
}

struct CompactBitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> CompactBitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    fn read(&mut self, count: usize) -> Result<u32, G2pError> {
        let end = self
            .bit
            .checked_add(count)
            .ok_or(G2pError::InvalidModel("bit offset overflow"))?;
        if count > 32 || end > self.data.len() * 8 {
            return Err(G2pError::InvalidModel("truncated LVP1 payload"));
        }
        let mut value = 0u32;
        for _ in 0..count {
            let byte = self.data[self.bit >> 3];
            value = (value << 1) | ((byte >> (7 - (self.bit & 7))) & 1) as u32;
            self.bit += 1;
        }
        Ok(value)
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
    total_bits: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            bit: 0,
            total_bits: data.len() * 8,
        }
    }

    fn get_bit(&mut self) -> u32 {
        if self.bit < self.total_bits {
            let byte = self.data[self.bit >> 3];
            let value = ((byte >> (7 - (self.bit & 7))) & 1) as u32;
            self.bit += 1;
            value
        } else {
            0
        }
    }

    fn read_bits(&mut self, count: usize) -> Result<u32, G2pError> {
        let mut value = 0u32;
        for _ in 0..count {
            value = (value << 1) | self.get_bit();
        }
        Ok(value)
    }

    fn read_golomb_rice(
        &mut self,
        count: usize,
        k: usize,
        base: u32,
    ) -> Result<Vec<u32>, G2pError> {
        let mut out = Vec::with_capacity(count);
        let mut prev = base.wrapping_sub(1);
        for _ in 0..count {
            let mut q = 0u32;
            while self.get_bit() == 1 {
                q += 1;
            }
            let r = self.read_bits(k)?;
            prev = prev.wrapping_add(1).wrapping_add((q << k) | r);
            out.push(prev);
        }
        Ok(out)
    }
}

fn build_u8_cdf(q: &[u8]) -> Vec<i64> {
    let weights: Vec<f64> = q.iter().map(|&v| (v as f64) * (v as f64)).collect();
    build_cdf_from_weights(&weights)
}

fn build_nibble_cdf(q: &[u8]) -> Vec<i64> {
    let mut weights = Vec::with_capacity(N_PY);
    for i in 0..N_PY {
        let byte = q[i >> 1];
        let v = if i & 1 != 0 {
            (byte >> 4) & 0x0F
        } else {
            byte & 0x0F
        };
        let v = v.max(1);
        weights.push((v as f64).powf(2.2));
    }
    build_cdf_from_weights(&weights)
}

fn build_cdf_from_weights(weights: &[f64]) -> Vec<i64> {
    let n = weights.len();
    let total: f64 = weights.iter().sum();
    let mut freq = vec![0i64; n];
    let mut sum = 0i64;
    let mut best = 0usize;
    for (i, &weight) in weights.iter().enumerate() {
        let p = if total > 0.0 {
            weight / total
        } else {
            1.0 / n as f64
        };
        let mut count = (p * (CDF_TOT - n as i64) as f64).round() as i64;
        if count < 1 {
            count = 1;
        }
        freq[i] = count;
        sum += count;
        if count > freq[best] {
            best = i;
        }
    }
    freq[best] += CDF_TOT - sum;
    if freq[best] < 1 {
        sum = 0;
        best = 0;
        for i in 0..n {
            if freq[i] < 1 {
                freq[i] = 1;
            }
            sum += freq[i];
            if freq[i] > freq[best] {
                best = i;
            }
        }
        freq[best] += CDF_TOT - sum;
    }
    let mut cdf = vec![0i64; n + 1];
    for i in 0..n {
        cdf[i + 1] = cdf[i] + freq[i];
    }
    cdf
}

struct ArithDecoder<'a> {
    data: &'a [u8],
    bit: usize,
    total_bits: usize,
    lo: i64,
    hi: i64,
    value: i64,
}

impl<'a> ArithDecoder<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut decoder = Self {
            data,
            bit: 0,
            total_bits: data.len() * 8,
            lo: 0,
            hi: (1i64 << 30) - 1,
            value: 0,
        };
        for _ in 0..30 {
            let next = decoder.next_bit() as i64;
            decoder.value = (decoder.value << 1) | next;
        }
        decoder
    }

    fn next_bit(&mut self) -> u32 {
        if self.bit < self.total_bits {
            let byte = self.data[self.bit >> 3];
            let value = ((byte >> (7 - (self.bit & 7))) & 1) as u32;
            self.bit += 1;
            value
        } else {
            0
        }
    }

    fn decode(&mut self, cdf: &[i64], n: usize) -> Result<usize, G2pError> {
        const HALF: i64 = 1 << 29;
        const QTR: i64 = 1 << 28;
        let range = self.hi - self.lo + 1;
        let scaled = ((self.value - self.lo + 1) * CDF_TOT - 1) / range;
        let mut l = 0usize;
        let mut r = n - 1;
        while l < r {
            let m = (l + r + 1) >> 1;
            if cdf[m] <= scaled {
                l = m;
            } else {
                r = m - 1;
            }
        }
        self.hi = self.lo + (range * cdf[l + 1]) / CDF_TOT - 1;
        self.lo += (range * cdf[l]) / CDF_TOT;
        loop {
            if self.hi < HALF {
            } else if self.lo >= HALF {
                self.value -= HALF;
                self.lo -= HALF;
                self.hi -= HALF;
            } else if self.lo >= QTR && self.hi < 3 * QTR {
                self.value -= QTR;
                self.lo -= QTR;
                self.hi -= QTR;
            } else {
                break;
            }
            self.lo <<= 1;
            self.hi = (self.hi << 1) | 1;
            self.value = (self.value << 1) | self.next_bit() as i64;
        }
        Ok(l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/g2p.bin");

    fn model() -> G2pModel {
        if let Ok(path) = std::env::var("LVDOU_G2P_MODEL") {
            return G2pModel::from_file(path).expect("load LVDOU_G2P_MODEL");
        }
        G2pModel::from_file(MODEL).expect("load bundled G2P model")
    }

    #[test]
    fn rejects_invalid_header() {
        assert!(matches!(
            G2pModel::from_bytes(b"not a model"),
            Err(G2pError::InvalidModel(_))
        ));
    }

    #[test]
    fn rejects_empty_input() {
        let model = model();
        assert!(matches!(model.convert("   "), Err(G2pError::EmptyOutput)));
        assert!(model.convert("123").is_ok());
    }

    #[test]
    fn matches_reference_examples() {
        let model = model();
        let cases = [
            (
                "早上好，今天天气真不错。",
                "zao3 shang4 hao3 _ jin1 tian1 tian1 qi4 zhen1 bu2 cuo4 _",
            ),
            ("你好，世界！", "ni2 hao3 _ shi4 jie4 !"),
            ("今天天气怎么样？", "jin1 tian1 tian1 qi4 zen3 me5 yang4 ?"),
            (
                "银行行长在银行里行走",
                "yin2 hang2 hang2 zhang3 zai4 yin2 hang2 li3 xing2 zou3",
            ),
            (
                "2026年增长12.5%",
                "er4 ling2 er4 liu4 nian2 zeng1 zhang2 bai3 fen1 zhi1 shi2 er4 dian2 wu3",
            ),
            (
                "KB WASM TTS AI",
                "kei1 bi4 wa3 sai4 mu5 ti4 ti4 ai4 si5 ei1 ai4",
            ),
            (
                "第一，一年级，一次，一样",
                "di4 yi1 _ yi4 nian2 ji2 _ yi2 ci4 _ yi2 yang4",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(model.convert(input).unwrap(), expected, "input: {input}");
        }
    }

    #[test]
    fn handles_fullwidth_and_number_edges() {
        let model = model();
        assert_eq!(model.convert("１２３").unwrap(), "yi4 bai3 er4 shi2 san1");
        assert_eq!(model.convert("10").unwrap(), "shi2");
        assert_eq!(model.convert("11").unwrap(), "shi2 yi1");
        assert_eq!(model.convert("10000").unwrap(), "yi2 wan4");
        assert_eq!(model.convert("3.14").unwrap(), "san1 dian3 yi2 si4");
    }

    #[test]
    fn covers_pr7_characters_and_only_sandhis_yi_hanzi() {
        let model = model();
        assert_eq!(model.convert("淼焱").unwrap(), "miao3 yan4");
        assert_eq!(model.convert("衣架").unwrap(), "yi1 jia4");
        assert_eq!(model.convert("一样").unwrap(), "yi2 yang4");
    }

    #[test]
    fn still_loads_legacy_zg2u() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/g2p.zg2u");
        let model = G2pModel::from_file(path).expect("load legacy ZG2U model");
        assert_eq!(model.convert("早上好").unwrap(), "zao3 shang4 hao3");
    }
}
