//! 录音转成识别接口要的 16 kHz 单声道 16 位 WAV。
pub const RATE: u32 = 16_000;
pub const MAX_SECONDS: usize = 120;

/// 边录边转成 16 kHz 单声道，分块送入与一次送完结果相同。
pub struct Resampler {
    channels: usize,
    step: f64,
    frame: Vec<f32>,
    mono: Vec<f32>,
    /// `mono[0]` 是第几个输入采样，`next` 是下一个要输出的采样。
    base: usize,
    next: usize,
}
impl Resampler {
    pub fn new(channels: u16, rate: u32) -> Self {
        Self { channels: channels.max(1) as usize, step: rate as f64 / RATE as f64, frame: vec![], mono: vec![], base: 0, next: 0 }
    }

    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32> {
        for v in interleaved {
            self.frame.push(*v);
            if self.frame.len() == self.channels {
                self.mono.push(self.frame.iter().sum::<f32>() / self.channels as f32);
                self.frame.clear();
            }
        }
        let mut out = vec![];
        loop {
            // 降采样时取区间平均，兼作简单的抗混叠；升采样时退化为取最近点。
            let a = (self.next as f64 * self.step) as usize;
            let end = ((self.next + 1) as f64 * self.step) as usize;
            let b = end.max(a + 1);
            if b > self.base + self.mono.len() {
                break;
            }
            let s = &self.mono[a - self.base..b - self.base];
            out.push(s.iter().sum::<f32>() / s.len() as f32);
            self.next += 1;
        }
        let used = ((self.next as f64 * self.step) as usize - self.base).min(self.mono.len());
        self.mono.drain(..used);
        self.base += used;
        out
    }
}

pub fn to_wav(interleaved: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let samples = Resampler::new(channels, rate).push(interleaved);
    let data = (samples.len() * 2) as u32;
    let mut pcm = Vec::with_capacity(44 + samples.len() * 2);
    pcm.extend(b"RIFF");
    pcm.extend((36 + data).to_le_bytes());
    pcm.extend(b"WAVEfmt ");
    pcm.extend(16u32.to_le_bytes());
    pcm.extend(1u16.to_le_bytes());
    pcm.extend(1u16.to_le_bytes());
    pcm.extend(RATE.to_le_bytes());
    pcm.extend((RATE * 2).to_le_bytes());
    pcm.extend(2u16.to_le_bytes());
    pcm.extend(16u16.to_le_bytes());
    pcm.extend(b"data");
    pcm.extend(data.to_le_bytes());
    for v in samples {
        pcm.extend(((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    pcm
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_second_of_stereo_48k_keeps_length_and_pitch() {
        let s: Vec<f32> = (0..48_000).flat_map(|i| { let v = (i as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.5; [v, v] }).collect();
        let w = to_wav(&s, 2, 48_000);
        assert_eq!(w.len(), 44 + 32_000);
        let pcm: Vec<i16> = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let crossings = pcm.windows(2).filter(|p| p[0] < 0 && p[1] >= 0).count();
        assert!((438..=441).contains(&crossings), "{crossings}");
        assert!((15_000..17_000).contains(&pcm.iter().map(|v| v.unsigned_abs()).max().unwrap()));
    }

    #[test]
    fn chunked_resampling_matches_one_shot() {
        for (ch, rate) in [(2u16, 44_100u32), (1, 48_000), (1, 16_000), (2, 8_000)] {
            let s: Vec<f32> = (0..rate as usize * ch as usize).map(|i| (i as f32 * 0.013).sin()).collect();
            let whole = Resampler::new(ch, rate).push(&s);
            let mut r = Resampler::new(ch, rate);
            let parts: Vec<f32> = s.chunks(333).flat_map(|c| r.push(c)).collect();
            assert_eq!(whole, parts);
            assert!((15_999..=16_000).contains(&whole.len()), "{rate}: {}", whole.len());
        }
    }

    #[test]
    fn empty_and_low_rate_do_not_panic() {
        assert_eq!(to_wav(&[], 1, 44_100).len(), 44);
        assert_eq!(to_wav(&[0.1; 8_000], 1, 8_000).len(), 44 + 32_000);
    }
}
