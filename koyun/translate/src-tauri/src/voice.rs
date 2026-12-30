//! 麦克风录音。只放在内存里，停止或取消后就丢弃。
use koyun_core::audio::{peak, Resampler, MAX_SECONDS};
use koyun_speech::Session;
use std::{path::PathBuf, sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex}};
use tokio::sync::oneshot;

pub struct Recording {
    stop: mpsc::Sender<()>,
    data: Arc<Mutex<Vec<f32>>>,
    pub channels: u16,
    pub rate: u32,
    /// 本机识别时才有：边录边认的结果。
    local: Option<Local>,
}

pub struct Local {
    text: oneshot::Receiver<Result<String, String>>,
    cancelled: Arc<AtomicBool>,
}
impl Local {
    pub async fn text(&mut self) -> Result<String, String> {
        (&mut self.text).await.unwrap_or_else(|_| Err("本机语音识别意外中断".into()))
    }
}
impl Drop for Local {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct LocalModel {
    pub dir: PathBuf,
    pub hotwords: Vec<String>,
}

/// 录完之后要做的事。
pub enum Finished {
    Wav(Vec<u8>),
    /// 丢弃即取消识别。
    Text(Local),
}

/// 录音立刻开始；模型在这个线程里载入，期间的声音在通道里排队，不会丢开头。
fn recognize(model: LocalModel, (channels, rate): (u16, u32), audio: mpsc::Receiver<Vec<f32>>, on_partial: impl Fn(String) + Send + 'static) -> Local {
    let cancelled = Arc::new(AtomicBool::new(false));
    let (done, text) = oneshot::channel();
    let stop = cancelled.clone();
    std::thread::spawn(move || {
        let run = || -> Result<String, String> {
            let mut session = Session::open(&model.dir, &model.hotwords, |t| if !stop.load(Ordering::Relaxed) { on_partial(t.to_owned()) })?;
            let mut to_16k = Resampler::new(channels, rate);
            for chunk in audio {
                if stop.load(Ordering::Relaxed) {
                    return Ok(String::new());
                }
                session.accept(&to_16k.push(&chunk))?;
            }
            if stop.load(Ordering::Relaxed) { Ok(String::new()) } else { session.finish() }
        };
        let _ = done.send(run());
    });
    Local { text, cancelled }
}

impl Recording {
    /// `on_level` 约每 50 毫秒收到一次 0 到 1 的音量；`on_full` 在到达时长上限时调用。
    #[cfg(windows)]
    pub fn start(model: Option<LocalModel>, on_level: impl Fn(f32) + Send + 'static, on_full: impl Fn() + Send + 'static, on_partial: impl Fn(String) + Send + 'static) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let (stop, stopped) = mpsc::channel::<()>();
        let (ready_tx, ready) = mpsc::channel();
        let data = Arc::new(Mutex::new(Vec::new()));
        let sink = data.clone();
        let (tap, audio) = mpsc::channel::<Vec<f32>>();
        let tap = model.is_some().then_some(tap);
        // cpal 的流不能跨线程，录音期间由这个线程持有。
        std::thread::spawn(move || {
            let opened = (|| {
                let device = cpal::default_host().default_input_device().ok_or("没有找到麦克风")?;
                let config = device.default_input_config().map_err(|_| "麦克风不可用，请检查 Windows 的麦克风权限")?;
                let (channels, rate) = (config.channels(), config.sample_rate().0);
                let limit = rate as usize * channels as usize * MAX_SECONDS;
                let (mut level, mut count, mut full) = (0f32, 0usize, false);
                let mut push = move |s: &mut dyn Iterator<Item = f32>| {
                    let mut d = sink.lock().unwrap();
                    let at = d.len();
                    let room = limit - at;
                    d.extend(s.take(room));
                    level = level.max(peak(&d[at..]));
                    if let Some(tap) = &tap {
                        let _ = tap.send(d[at..].to_vec());
                    }
                    count += d.len() - at;
                    if count > rate as usize * channels as usize / 20 {
                        on_level(level.min(1.0));
                        (level, count) = (0.0, 0);
                    }
                    if d.len() >= limit && !full {
                        full = true;
                        on_full();
                    }
                };
                let err = |_| {};
                let c = config.config();
                let stream = match config.sample_format() {
                    cpal::SampleFormat::F32 => device.build_input_stream(&c, move |b: &[f32], _: &_| push(&mut b.iter().copied()), err, None),
                    cpal::SampleFormat::I16 => device.build_input_stream(&c, move |b: &[i16], _: &_| push(&mut b.iter().map(|v| *v as f32 / 32768.0)), err, None),
                    cpal::SampleFormat::U16 => device.build_input_stream(&c, move |b: &[u16], _: &_| push(&mut b.iter().map(|v| (*v as f32 - 32768.0) / 32768.0)), err, None),
                    cpal::SampleFormat::I32 => device.build_input_stream(&c, move |b: &[i32], _: &_| push(&mut b.iter().map(|v| *v as f32 / 2147483648.0)), err, None),
                    _ => return Err("不支持这个麦克风的采样格式"),
                }
                .map_err(|_| "打不开麦克风，请检查 Windows 的麦克风权限")?;
                stream.play().map_err(|_| "麦克风启动失败")?;
                Ok((stream, channels, rate))
            })();
            match opened {
                Ok((stream, channels, rate)) => {
                    let _ = ready_tx.send(Ok((channels, rate)));
                    let _ = stopped.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_owned()));
                }
            }
        });
        let (channels, rate) = ready.recv().map_err(|_| "麦克风启动失败".to_owned())??;
        let local = model.map(|m| recognize(m, (channels, rate), audio, on_partial));
        Ok(Self { stop, data, channels, rate, local })
    }

    #[cfg(not(windows))]
    pub fn start(_: Option<LocalModel>, _: impl Fn(f32) + Send + 'static, _: impl Fn() + Send + 'static, _: impl Fn(String) + Send + 'static) -> Result<Self, String> {
        let _ = (peak(&[]), MAX_SECONDS, recognize::<fn(String)>);
        Err("只支持 Windows".into())
    }

    pub fn finish(mut self) -> Result<Finished, String> {
        let _ = self.stop.send(());
        let d = std::mem::take(&mut *self.data.lock().unwrap());
        if d.len() < self.rate as usize * self.channels as usize * 3 / 10 {
            return Err("录音太短，没有听清".into());
        }
        if peak(&d) < 0.004 {
            return Err("没有录到声音，请检查麦克风是否静音".into());
        }
        Ok(match self.local.take() {
            Some(local) => Finished::Text(local),
            None => Finished::Wav(koyun_core::audio::to_wav(&d, self.channels, self.rate)),
        })
    }
}
