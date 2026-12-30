#!/usr/bin/env python3
"""生成旁白：voice.py <kokoro 模型目录> <输出目录>。模型 Kokoro（Apache-2.0），本机合成。"""
import glob, json, pathlib, sys, sherpa_onnx, soundfile as sf
d, out = sys.argv[1], pathlib.Path(sys.argv[2]); out.mkdir(exist_ok=True)
K = sherpa_onnx.OfflineTtsKokoroModelConfig(model=glob.glob(d + "/model*.onnx")[0], voices=d + "/voices.bin", tokens=d + "/tokens.txt", data_dir=d + "/espeak-ng-data", lexicon=f"{d}/lexicon-us-en.txt,{d}/lexicon-zh.txt")
tts = sherpa_onnx.OfflineTts(sherpa_onnx.OfflineTtsConfig(model=sherpa_onnx.OfflineTtsModelConfig(kokoro=K, num_threads=3), rule_fsts=",".join(sorted(glob.glob(d + "/*zh.fst")))))
for key, text, *spoken in json.load(open(pathlib.Path(__file__).with_name("lines.json"), encoding="utf-8")):
    a = tts.generate((spoken or [text])[0].replace("“", "").replace("”", ""), sid=3, speed=1.0); sf.write(out / f"{key}.wav", a.samples, a.sample_rate); print(key, round(len(a.samples) / a.sample_rate, 1), flush=True)
