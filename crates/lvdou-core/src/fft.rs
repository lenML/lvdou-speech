//! Fixed-size radix-2 FFT used by the DSP vocoder.

use std::f64::consts::PI;

pub const FFT_SIZE: usize = 1024;
pub const BIN_COUNT: usize = FFT_SIZE / 2 + 1;

pub struct Fft {
    cosines: [f32; FFT_SIZE / 2],
    sines: [f32; FFT_SIZE / 2],
    bit_reverse: [u16; FFT_SIZE],
}

impl Default for Fft {
    fn default() -> Self {
        Self::new()
    }
}

impl Fft {
    pub fn new() -> Self {
        let mut cosines = [0.0f32; FFT_SIZE / 2];
        let mut sines = [0.0f32; FFT_SIZE / 2];
        for index in 0..FFT_SIZE / 2 {
            let angle = 2.0 * PI * index as f64 / FFT_SIZE as f64;
            cosines[index] = angle.cos() as f32;
            sines[index] = -angle.sin() as f32;
        }
        let mut bit_reverse = [0u16; FFT_SIZE];
        for (index, slot) in bit_reverse.iter_mut().enumerate() {
            let mut reversed = 0usize;
            for bit in 0..10 {
                reversed |= ((index >> bit) & 1) << (9 - bit);
            }
            *slot = reversed as u16;
        }
        Self {
            cosines,
            sines,
            bit_reverse,
        }
    }

    pub fn forward(&self, real: &mut [f32], imaginary: &mut [f32]) {
        debug_assert_eq!(real.len(), FFT_SIZE);
        debug_assert_eq!(imaginary.len(), FFT_SIZE);
        for (index, &reversed) in self.bit_reverse.iter().enumerate() {
            let reversed = reversed as usize;
            if reversed > index {
                real.swap(index, reversed);
                imaginary.swap(index, reversed);
            }
        }
        let mut length = 1usize;
        let mut stride = FFT_SIZE / 2;
        while length < FFT_SIZE {
            for start in (0..FFT_SIZE).step_by(2 * length) {
                for offset in 0..length {
                    let twiddle_real = self.cosines[offset * stride];
                    let twiddle_imag = self.sines[offset * stride];
                    let left = start + offset;
                    let right = left + length;
                    let xr = real[right] * twiddle_real - imaginary[right] * twiddle_imag;
                    let xi = real[right] * twiddle_imag + imaginary[right] * twiddle_real;
                    real[right] = real[left] - xr;
                    imaginary[right] = imaginary[left] - xi;
                    real[left] += xr;
                    imaginary[left] += xi;
                }
            }
            length <<= 1;
            stride >>= 1;
        }
    }
}
