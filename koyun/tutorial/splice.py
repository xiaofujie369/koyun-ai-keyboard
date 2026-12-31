#!/usr/bin/env python3
"""把 Windows 录屏接进教程：splice.py <旧工作目录> <windows.mjs 的输出目录> <新工作目录>。之后照常运行 build.py。"""
import json, pathlib, shutil, subprocess, sys
A, B, W = map(pathlib.Path, sys.argv[1:4]); (W / "wav").mkdir(parents=True, exist_ok=True); (W / "img").mkdir(exist_ok=True)
load = lambda d: json.load(open(d / "marks.json")); length = lambda f: float(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(f)]))
a, b = load(A), load(B); at = {m["key"]: m["at"] for m in a}; after = lambda k: next((m["at"] for m in a if m["at"] > at[k]), length(A / "raw.mkv"))
# windows.mkv 从 ffmpeg 开录算起，marks 从 t0 算起，两者差的就是录像比最后一刻多出来的长度。
lead = float(sys.argv[4]) if len(sys.argv) > 4 else 1.5
parts = [(A / "raw.mkv", 0, at["open"]), (B / "windows.mkv", lead, length(B / "windows.mkv")), (A / "raw.mkv", at["reply"], after("reply")), (A / "raw.mkv", at["end"], length(A / "raw.mkv"))]
f = "".join(f"[{i}:v]trim={s:.3f}:{e:.3f},setpts=PTS-STARTPTS,fps=25,scale=1280:720,setsar=1,format=yuv420p[v{i}];" for i, (_, s, e) in enumerate(parts)) + "".join(f"[v{i}]" for i in range(len(parts))) + f"concat=n={len(parts)}:v=1[v]"
subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *sum((["-i", str(p)] for p, *_ in parts), []), "-filter_complex", f, "-map", "[v]", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "14", str(W / "raw.mkv")], check=True)
t1 = at["open"]; t2 = t1 + parts[1][2] - lead; t3 = t2 + parts[2][2] - parts[2][1]
marks = [m for m in a if m["at"] < at["open"]] + [{"key": m["key"], "at": m["at"] + t1} for m in b] + [{"key": "reply", "at": t2}, {"key": "end", "at": t3}]
json.dump(marks, open(W / "marks.json", "w"))
for d in (A, B):
    for p in [*(d / "wav").glob("*.wav"), *(d / "img").glob("*.png")]: shutil.copy(p, W / p.parent.name / p.name)
for p in B.glob("1*.png"): shutil.copy(p, W / "img" / p.name)
