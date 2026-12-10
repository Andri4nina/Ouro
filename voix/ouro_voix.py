"""Ouro's Microsoft neural voice (Rémy, Vivienne…), through edge-tts.

Started once by Ouro and kept running: it reads one sentence per line on
stdin, writes each as an mp3 in the folder given, and prints the file's path
(or "ERR <reason>") on stdout, one line per sentence, in the order received.
Sentences are made at the same time, so the second one is ready by the time
the first has been played.

    python -I ouro_voix.py <voice> <rate, e.g. +5%> <out_dir>
"""

import asyncio
import os
import sys
import threading
import time

import edge_tts


async def speak(text, voice, rate, path):
    await edge_tts.Communicate(text, voice, rate=rate).save(path)
    return path


async def main():
    voice, rate, out_dir = sys.argv[1], sys.argv[2], sys.argv[3]
    os.makedirs(out_dir, exist_ok=True)
    sys.stdin.reconfigure(encoding="utf-8")
    sys.stdout.reconfigure(encoding="utf-8")
    loop = asyncio.get_running_loop()
    lines = asyncio.Queue()

    def read():
        for line in sys.stdin:
            loop.call_soon_threadsafe(lines.put_nowait, line)
        loop.call_soon_threadsafe(lines.put_nowait, None)

    threading.Thread(target=read, daemon=True).start()
    jobs = asyncio.Queue()

    async def answer():
        while True:
            job = await jobs.get()
            if job is None:
                return
            try:
                print(await job, flush=True)
            except Exception as e:  # network down, service changed…
                print(f"ERR {type(e).__name__}: {e}".replace("\n", " "), flush=True)

    printer = asyncio.create_task(answer())
    count = 0
    print("ready", flush=True)
    while True:
        line = await lines.get()
        if line is None:
            break
        text = line.strip()
        if text:
            count += 1
            path = os.path.join(out_dir, f"{time.time_ns()}-{count}.mp3")
            jobs.put_nowait(asyncio.create_task(speak(text, voice, rate, path)))
    jobs.put_nowait(None)
    await printer


if __name__ == "__main__":
    asyncio.run(main())
