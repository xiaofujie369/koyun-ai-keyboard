//! 录音转成识别接口要的 16 kHz 单声道 16 位 WAV。
pub const RATE: u32 = 16_000;
pub const MAX_SECONDS: usize = 120;

pub fn to_wav(interleaved: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let ch = channels.max(1) as usize;
    let mono: Vec<f32> = interleaved.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect();
    let step = rate as f64 / RATE as f64;
    let n = (mono.len() as f64 / step) as usize;
    let mut pcm = Vec::with_capacity(44 + n * 2);
    let data = (n * 2) as u32;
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
    for i in 0..n {
        // 降采样时取区间平均，兼作简单的抗混叠；升采样时退化为取最近点。
        let a = (i as f64 * step) as usize;
        let b = (((i + 1) as f64 * step) as usize).clamp(a + 1, mono.len().max(a + 1));
        let slice = &mono[a.min(mono.len())..b.min(mono.len())];
        let v = if slice.is_empty() { 0.0 } else { slice.iter().sum::<f32>() / slice.len() as f32 };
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
    fn empty_and_low_rate_do_not_panic() {
        assert_eq!(to_wav(&[], 1, 44_100).len(), 44);
        assert_eq!(to_wav(&[0.1; 8_000], 1, 8_000).len(), 44 + 32_000);
    }
}
