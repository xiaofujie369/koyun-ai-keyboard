//! 用真模型识别真录音。没有模型时跳过：
//! KOYUN_ASR_MODELS=<模型根目录> KOYUN_ASR_WAVS=<16 kHz wav 目录> MSIME_SHERPA_ONNX_LIBRARY=<运行库>
use std::path::Path;

fn samples(p: &Path) -> Vec<f32> {
    let b = std::fs::read(p).unwrap();
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect()
}

#[test]
fn recognizes_recordings() {
    let (Ok(root), Ok(wavs)) = (std::env::var("KOYUN_ASR_MODELS"), std::env::var("KOYUN_ASR_WAVS")) else {
        eprintln!("没有设置 KOYUN_ASR_MODELS，跳过");
        return;
    };
    assert!(koyun_speech::available(), "识别运行库载入失败");
    let model = std::env::var("KOYUN_ASR_MODEL").unwrap_or_else(|_| koyun_speech::default_model().into());
    let dir = koyun_speech::installed(Path::new(&root), &model).expect("模型未安装");
    let mut files: Vec<_> = std::fs::read_dir(wavs).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
    files.sort();
    assert!(!files.is_empty());
    for f in files {
        let audio = samples(&f);
        let mut partials = 0;
        let begin = std::time::Instant::now();
        let mut s = koyun_speech::Session::open(&dir, &["Koyun".into()], |_| partials += 1).unwrap();
        let loaded = begin.elapsed();
        for c in audio.chunks(1600) {
            s.accept(c).unwrap();
        }
        let text = s.finish().unwrap();
        println!("{} | {:.1}s 录音 | 载入 {loaded:.1?} 合计 {:.1?} | {partials} 次中间结果 | {text}", f.file_name().unwrap().to_string_lossy(), audio.len() as f32 / 16000.0, begin.elapsed());
        assert!(!text.is_empty());
    }
}

#[test]
fn missing_model_is_an_error_not_a_crash() {
    assert!(koyun_speech::Session::open(Path::new("/nonexistent"), &[], |_| {}).is_err());
    assert!(koyun_speech::installed(Path::new("/nonexistent"), koyun_speech::default_model()).is_none());
}
