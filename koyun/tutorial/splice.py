#!/usr/bin/env python3
"""拼教程：splice.py <网页部分> <设置部分> <windows.mjs 的输出目录> <新工作目录>。之后照常运行 build.py。"""
import json, pathlib, shutil, subprocess, sys
A, C, B, W = map(pathlib.Path, sys.argv[1:5]); (W / "wav").mkdir(parents=True, exist_ok=True); (W / "img").mkdir(exist_ok=True)
load = lambda d: json.load(open(d / "marks.json")); length = lambda f: float(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(f)]))
a, c, b = ({m["key"]: m["at"] for m in load(d)} for d in (A, C, B)); AR, CR, BR = A / "raw.mkv", C / "raw.mkv", B / "windows.mkv"
# windows.mkv 从 ffmpeg 开录算起，marks 从 t0 算起，差 lead 秒。
lead = float(sys.argv[5]) if len(sys.argv) > 5 else 1.5
FAST = 2  # 打字那一段放快，旁白早就说完了
# (录像, 开始, 结束, 倍速, 这一段里各句旁白在录像里的时间)
pick = lambda d, lo, hi, add=0: {k: v + add for k, v in d.items() if lo <= v < hi}
parts = [(AR, 0, a["add"], 1, pick(a, 0, a["add"])), (CR, c["add"], c["end"], 1, pick(c, c["add"], c["end"])),
         (BR, lead, lead + b["type"], 1, {"open": lead}), (BR, lead + b["type"], lead + b["fill"], FAST, {"type": lead + b["type"]}),
         (BR, lead + b["fill"], length(BR), 1, pick(b, b["fill"], 1e9, lead)), (CR, c["end"], length(CR), 1, {"end": c["end"]})]
f = "".join(f"[{i}:v]trim={s:.3f}:{e:.3f},setpts=(PTS-STARTPTS)/{k},fps=25,scale=1280:720,setsar=1,format=yuv420p[v{i}];" for i, (_, s, e, k, _m) in enumerate(parts)) + "".join(f"[v{i}]" for i in range(len(parts))) + f"concat=n={len(parts)}:v=1[v]"
subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *sum((["-i", str(p[0])] for p in parts), []), "-filter_complex", f, "-map", "[v]", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "14", str(W / "raw.mkv")], check=True)
marks, begin = [], 0
for _, s, e, k, m in parts: marks += [{"key": n, "at": begin + (t - s) / k} for n, t in m.items()]; begin += (e - s) / k
json.dump(marks, open(W / "marks.json", "w"))
for d in (A, C):
    for p in [*(d / "wav").glob("*.wav"), *(d / "img").glob("*.png")]: shutil.copy(p, W / p.parent.name / p.name)
for p in (W / "img").glob("1[1-9]-*.png"): p.unlink()
for p in B.glob("1*.png"): shutil.copy(p, W / "img" / p.name)
