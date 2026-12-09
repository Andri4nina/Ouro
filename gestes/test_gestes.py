"""Tests de la classification des gestes, sur des mains synthétiques."""

import math
import os
import sys
import types

sys.modules.setdefault("cv2", types.ModuleType("cv2"))
sys.modules.setdefault("mediapipe", types.ModuleType("mediapipe"))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from ouro_gestes import classify  # noqa: E402


def hand(index, middle, ring, pinky, thumb):
    """Main verticale, poignet en bas ; chaque doigt tendu ou replié."""
    pts = [(0.5, 0.9)] + [(0.5, 0.9)] * 20
    bases = {5: 0.42, 9: 0.5, 13: 0.58, 17: 0.66}
    for mcp, up in zip((5, 9, 13, 17), (index, middle, ring, pinky)):
        x = bases[mcp]
        pts[mcp] = (x, 0.65)
        pts[mcp + 1] = (x, 0.55)          # pip
        pts[mcp + 2] = (x, 0.45 if up else 0.62)
        pts[mcp + 3] = (x, 0.38 if up else 0.68)  # tip
    pts[9] = (0.5, 0.65)
    pts[1] = (0.40, 0.82)
    pts[2] = (0.34, 0.76)
    pts[3] = (0.30, 0.70) if thumb else (0.42, 0.72)
    pts[4] = (0.24, 0.64) if thumb else (0.47, 0.70)
    return pts


def test_index_alone_goes_forward():
    assert classify(hand(True, False, False, False, False), "Right") == "next"
    assert classify(hand(True, False, False, False, True), "Left") == "next"


def test_open_left_hand_goes_back():
    assert classify(hand(True, True, True, True, True), "Left") == "previous"


def test_open_right_hand_and_fist_do_nothing():
    assert classify(hand(True, True, True, True, True), "Right") is None
    assert classify(hand(False, False, False, False, False), "Left") is None
    assert classify(hand(True, True, False, False, False), "Left") is None


if __name__ == "__main__":
    for name, f in list(globals().items()):
        if name.startswith("test_"):
            f()
            print("ok", name)
