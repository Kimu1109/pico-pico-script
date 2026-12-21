#!/usr/bin/env python3
"""偽の NSH（端末つき）：fake_nsh.sh と同じだが、実行中の pps に標準入力を渡し、
標準入力に Ctrl-C（0x03）が来たら実行中の pps に SIGINT を送る（NuttX の TTY_SIGINT の代わり）。

  fake_nsh_tty.py PPS_NUTTX_HOST [WORKDIR]
"""
import os
import select
import shutil
import signal
import subprocess
import sys

host = sys.argv[1]
if len(sys.argv) > 2:
    os.chdir(sys.argv[2])
# 端末は行ごとに出す。パイプでも同じにする（stdbuf がなければそのまま）
LINEBUF = ["stdbuf", "-oL"] if shutil.which("stdbuf") else []
inp = sys.stdin.fileno()
out = sys.stdout.buffer
buf = b""


def prompt():
    out.write(b"nsh> ")
    out.flush()


def run(args):
    global buf
    out.flush()
    # 端末と同じに、受け取った文字は実行中の pps の標準入力へ渡す（pps recv は本体をここから読む）。0x03 だけはシグナルにする
    # stdbuf は LD_PRELOAD を使うので、ASan のビルドは「ランタイムが先頭でない」と起動を断る。その検査だけ外す
    env = dict(os.environ)
    env["ASAN_OPTIONS"] = (env.get("ASAN_OPTIONS", "") + ":verify_asan_link_order=0").lstrip(":")
    p = subprocess.Popen(LINEBUF + [host] + args, stdin=subprocess.PIPE, stdout=out.fileno(), env=env)
    while p.poll() is None:
        r, _, _ = select.select([inp], [], [], 0.05)
        if r:
            data = os.read(inp, 4096)
            if not data:
                p.send_signal(signal.SIGKILL)
                sys.exit(0)
            if b"\x03" in data:
                p.send_signal(signal.SIGINT)
                data = data.replace(b"\x03", b"")
            try:
                p.stdin.write(data)
                p.stdin.flush()
            except (BrokenPipeError, ValueError):
                pass
    try:
        p.stdin.close()
    except BrokenPipeError:
        pass


prompt()
while True:
    while b"\n" not in buf:
        data = os.read(inp, 4096)
        if not data:
            sys.exit(0)
        buf += data
    line, buf = buf.split(b"\n", 1)
    words = line.decode().split()
    if words and words[0] == "pps":
        run(words[1:])
    elif words:
        out.write(("nsh: %s: command not found\n" % words[0]).encode())
    prompt()
