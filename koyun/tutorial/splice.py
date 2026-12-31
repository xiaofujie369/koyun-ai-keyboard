#!/usr/bin/env python3
"""把 Windows 录屏接进教程：splice.py <旧工作目录> <windows.mjs 的输出目录> <新工作目录>。之后照常运行 build.py。"""
import json, pathlib, shutil, subprocess, sys
A, B, W = map(pathlib.Path, sys.argv[1:4]); (W / "wav").mkdir(parents=True, exist_ok=True); (W / "img").mkdir(exist_ok=True)
load = lambda d: json.load(open(d / "marks.json")); length = lambda f: float(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(f)]))
a, b = load(A), load(B); at = {m["key"]: m["at"] for m in a}; after = lambda k: next((m["at"] for m in a if m["at"] > at[k]), length(A / "raw.mkv"))
# windows.mkv 从 ffmpeg 开录算起，marks 从 t0 算起，两者差的就是录像比最后一刻多出来的长度。
lead = float(sys.argv[4]) if len(sys.argv) > 4 else 1.5
FAST = 2  # 打字那一段放快，旁白早就说完了
w = {m["key"]: m["at"] for m in b}; B0 = B / "windows.mkv"
parts = [(A / "raw.mkv", 0, at["open"], 1), (B0, lead, lead + w["type"], 1), (B0, lead + w["type"], lead + w["fill"], FAST), (B0, lead + w["fill"], length(B0), 1),
         (A / "raw.mkv", at["reply"], after("reply"), 1), (A / "raw.mkv", at["end"], length(A / "raw.mkv"), 1)]
f = "".join(f"[{i}:v]trim={s:.3f}:{e:.3f},setpts=(PTS-STARTPTS)/{k},fps=25,scale=1280:720,setsar=1,format=yuv420p[v{i}];" for i, (_, s, e, k) in enumerate(parts)) + "".join(f"[v{i}]" for i in range(len(parts))) + f"concat=n={len(parts)}:v=1[v]"
subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *sum((["-i", str(p)] for p, *_ in parts), []), "-filter_complex", f, "-map", "[v]", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "14", str(W / "raw.mkv")], check=True)
begin = [0]
for _, s, e, k in parts: begin.append(begin[-1] + (e - s) / k)
new = {"open": begin[1], "type": begin[2], "fill": begin[3], "plain": begin[3] + w["plain"] - w["fill"], "reply": begin[4], "end": begin[5]}
marks = [m for m in a if m["at"] < at["open"]] + [{"key": k, "at": v} for k, v in new.items()]
json.dump(marks, open(W / "marks.json", "w"))
for d in (A, B):
    for p in [*(d / "wav").glob("*.wav"), *(d / "img").glob("*.png")]: shutil.copy(p, W / p.parent.name / p.name)
for p in B.glob("1*.png"): shutil.copy(p, W / "img" / p.name)
