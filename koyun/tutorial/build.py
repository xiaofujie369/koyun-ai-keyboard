#!/usr/bin/env python3
"""合成教程：build.py <工作目录> <输出目录>。旁白按录制时的时间点对齐，字幕放在画面下方的独立一条，不遮内容。"""
import json, pathlib, subprocess, sys
import numpy as np, soundfile as sf
from PIL import Image
W, O = map(pathlib.Path, sys.argv[1:3]); O.mkdir(parents=True, exist_ok=True)
text = {k: t for k, t, *_ in json.load(open(pathlib.Path(__file__).with_name("lines.json"), encoding="utf-8"))}
marks = json.load(open(W / "marks.json")); run = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
length = float(run("ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(W / "raw.mkv")))
rate = 24000; track = np.zeros(int((length + 1) * rate), dtype="float32"); subs = []
ts = lambda s: f"{int(s // 3600)}:{int(s // 60 % 60):02}:{s % 60:05.2f}"
for m, nxt in zip(marks, marks[1:] + [{"at": length}]):
    a, r = sf.read(W / "wav" / f"{m['key']}.wav", dtype="float32"); assert r == rate
    i = int((m["at"] + .15) * rate); track[i:i + len(a)] += a[:len(track) - i]
    # 每行最多约 30 个字，在标点处换行
    t = text[m["key"]]
    if len(t) > 32:
        cut = min((i + 1 for i, c in enumerate(t[:-1]) if c in "，。？：、"), key=lambda i: abs(i - len(t) / 2)); t = t[:cut] + r"\N" + t[cut:]
    subs.append(f"Dialogue: 0,{ts(m['at'])},{ts(nxt['at'] - .05)},D,,0,0,0,,{t}")
sf.write(W / "voice.wav", track / max(1, abs(track).max() / .89), rate)
(W / "sub.ass").write_text("[Script Info]\nPlayResX: 1280\nPlayResY: 810\nWrapStyle: 2\n[V4+ Styles]\nFormat: Name,Fontname,Fontsize,PrimaryColour,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Bold\nStyle: D,Noto Sans CJK SC,27,&H00FFFFFF,0,0,2,20,20,10,0\n[Events]\nFormat: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text\n" + "\n".join(subs) + "\n", encoding="utf-8")
run("ffmpeg", "-y", "-loglevel", "error", "-i", str(W / "raw.mkv"), "-i", str(W / "voice.wav"), "-vf", f"pad=1280:810:0:0:0x124632,ass={W / 'sub.ass'},format=yuv420p", "-af", "loudnorm=I=-16:TP=-1.5", "-ar", "48000", "-t", f"{length:.2f}", "-c:v", "libx264", "-preset", "medium", "-crf", "23", "-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart", str(O / "guide.mp4"))
for p in (W / "img").glob("*.png"): Image.open(p).convert("RGB").save(O / f"{p.stem}.webp", quality=84, method=6)
run("ffmpeg", "-y", "-loglevel", "error", "-ss", "1", "-i", str(O / "guide.mp4"), "-frames:v", "1", str(W / "poster.png")); Image.open(W / "poster.png").convert("RGB").save(O / "poster.webp", quality=84)
print(f"{length:.0f} 秒", *(f"{p.name} {p.stat().st_size // 1000}KB" for p in sorted(O.iterdir())), sep="\n")
