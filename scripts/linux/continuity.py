"""Check actual stereo output on the private null sink from check-linux.sh."""
from array import array
import json
import math
import os
from pathlib import Path
import subprocess as sp
import sys
import time
import wave

rate = 44100
freqs = (997, 439)
root = Path(os.environ["XDG_RUNTIME_DIR"])
if (os.environ.get("AURALISMUSIC_TEST_PULSE") != "isolated"
        or os.environ.get("PULSE_SERVER") != f"unix:{root}/auralis-native"):
    raise SystemExit("Requires the isolated audio test session")
sinks = sp.check_output(["pactl", "list", "short", "sinks"], text=True).splitlines()
if not sinks or not all("module-null-sink" in s for s in sinks):
    raise SystemExit("Refusing to run on a physical output")
sp.run(["pactl", "set-default-sink", "alpha"], check=True)

profile = root / "continuity"
profile.mkdir()
(profile / "settings.json").write_text(json.dumps({"volume": 0.75, "normalize": False}))
source = profile / "signal.wav"
with wave.open(str(source), "wb") as wav:
    wav.setparams((2, 2, rate, 0, "NONE", ""))
    second = array("h", (round(8000 * math.sin(math.tau * hz * i / rate))
                         for i in range(rate) for hz in freqs))
    # Silence after the signal prevents automatic repeat from hiding gaps.
    wav.writeframes(second.tobytes() * 6 + bytes(rate * 4 * 10))

capture = profile / "stereo.raw"
with capture.open("wb") as out:
    record = sp.Popen(["parec", "-d", "alpha.monitor", "--raw", "--format=float32le",
                       "--channels=2", f"--rate={rate}", "--latency-msec=40"], stdout=out)
    try:
        player = sp.Popen([sys.argv[1], "--profile", str(profile), str(source)])
        try:
            player.wait(timeout=11)
            raise SystemExit(f"Player exited too early: {player.returncode}")
        except sp.TimeoutExpired:
            player.terminate()
            player.wait(timeout=5)
    finally:
        record.terminate()
        record.wait(timeout=5)

data = array("f", capture.read_bytes())
for channel, hz in enumerate(freqs):
    samples = data[channel::2]
    if not samples or not all(map(math.isfinite, samples)):
        raise SystemExit(f"Missing or invalid monitor samples on channel {channel}")
    start = next((i for i, x in enumerate(samples) if abs(x) > 0.02), None)
    if start is None or len(samples) < start + 6 * rate:
        raise SystemExit("Test tone did not reach the sink in time")
    # A continuous sine obeys x[n+1] + x[n-1] = 2 cos(w) x[n].
    # Test phase discontinuities too: shorter clicks escape an RMS-only test.
    k = 2 * math.cos(math.tau * hz / rate)
    signal = samples[start + rate // 10:start + 59 * rate // 10]
    peak_error = max(abs(a + c - k * b) for a, b, c in zip(signal, signal[1:], signal[2:]))
    quietest = min(max(map(abs, signal[i:i + 88])) for i in range(0, len(signal) - 87, 88))
    print(f"{hz} Hz: quietest 2 ms peak {quietest:.5f}, max residual {peak_error:.5f}")
    if quietest < 0.06 or peak_error > 0.01:
        raise SystemExit(f"Discontinuous or distorted audio on channel {channel}")
print("PASS continuous stereo playback")
