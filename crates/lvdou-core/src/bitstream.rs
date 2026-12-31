//! Adaptive arithmetic decoder used by the compact LVD2 model format.

use crate::{Error, Result};

#[derive(Debug, Clone, Copy)]
struct AdaptiveBit {
    probability: u16,
    observations: u8,
}

impl Default for AdaptiveBit {
    fn default() -> Self {
        Self {
            probability: 32768,
            observations: 0,
        }
    }
}

pub struct Decoder<'a> {
    data: &'a [u8],
    position: usize,
    range: u32,
    code: u32,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let mut decoder = Self {
            data,
            position: 0,
            range: u32::MAX,
            code: 0,
        };
        for _ in 0..4 {
            decoder.code = (decoder.code << 8) | decoder.next_byte() as u32;
        }
        decoder
    }

    fn next_byte(&mut self) -> u8 {
        if let Some(byte) = self.data.get(self.position) {
            self.position += 1;
            *byte
        } else {
            0
        }
    }

    fn raw_bit(&mut self, probability: u32) -> u32 {
        let bound = (self.range >> 16) * probability;
        let bit = if self.code < bound {
            self.range = bound;
            0
        } else {
            self.code -= bound;
            self.range -= bound;
            1
        };
        while self.range < (1 << 24) {
            self.range <<= 8;
            self.code = (self.code << 8) | self.next_byte() as u32;
        }
        bit
    }

    fn adaptive_bit(&mut self, state: &mut AdaptiveBit) -> u32 {
        let bit = self.raw_bit(state.probability as u32);
        let mut probability = state.probability as i32;
        let divisor = state.observations as i32 + 2;
        probability += if bit == 1 {
            -(probability / divisor)
        } else {
            (65536 - probability) / divisor
        };
        state.probability = probability.clamp(64, 65472) as u16;
        state.observations = state.observations.saturating_add(1).min(254);
        bit
    }

    fn integer(&mut self, coder: &mut IntegerCoder, max_abs: i32) -> Result<i32> {
        if self.adaptive_bit(&mut coder.zero) == 0 {
            return Ok(0);
        }
        let negative = self.adaptive_bit(&mut coder.sign) == 1;
        let mut magnitude = 1i32;
        if max_abs <= 15 {
            while magnitude < max_abs
                && self.adaptive_bit(&mut coder.unary[magnitude as usize]) == 1
            {
                magnitude += 1;
            }
        } else {
            let mut bits = 0usize;
            while bits < 8 && self.adaptive_bit(&mut coder.unary[bits]) == 1 {
                bits += 1;
            }
            if bits >= 31 {
                return Err(Error::ModelFormat("integer prefix is too large".into()));
            }
            for _ in 0..bits {
                magnitude = (magnitude << 1) | self.raw_bit(32768) as i32;
            }
        }
        if magnitude > max_abs {
            return Err(Error::ModelFormat(
                "decoded integer exceeds its tensor range".into(),
            ));
        }
        Ok(if negative { -magnitude } else { magnitude })
    }

    pub fn tensor(&mut self, rows: usize, columns: usize, bits: u8) -> Result<Vec<f32>> {
        if rows == 0 || columns == 0 || !(2..=16).contains(&bits) {
            return Err(Error::ModelFormat(
                "invalid tensor dimensions or precision".into(),
            ));
        }
        let count = rows
            .checked_mul(columns)
            .ok_or_else(|| Error::ModelFormat("tensor size overflow".into()))?;
        let mut output = Vec::with_capacity(count);
        let mut integer_coder = IntegerCoder::default();
        let mut step_coder = IntegerCoder::default();
        let max_abs = (1i32 << (bits - 1)) - 1;
        let mut log_step = -40i32;
        for _ in 0..rows {
            log_step += self.integer(&mut step_coder, 255)?;
            let step = (log_step as f64 * 0.125 * std::f64::consts::LN_2).exp() as f32;
            for _ in 0..columns {
                let value = self.integer(&mut integer_coder, max_abs)?;
                output.push(step * value as f32);
            }
        }
        Ok(output)
    }
}

#[derive(Default)]
struct IntegerCoder {
    zero: AdaptiveBit,
    sign: AdaptiveBit,
    unary: [AdaptiveBit; 16],
}
