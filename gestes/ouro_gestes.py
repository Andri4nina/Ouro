"""Ouro — gestes devant la webcam pendant un diaporama.

Imprime une ligne par geste reconnu, lue par Ouro :
  next      l'index seul, tendu (n'importe quelle main) : diapo suivante
  previous  la main GAUCHE grande ouverte, cinq doigts : diapo précédente
Un geste doit être tenu un instant, puis relâché, avant de compter de nouveau.
"""

import math
import os
import sys
import time

import cv2
import mediapipe as mp

HOLD_FRAMES = 6      # ~0,3 s tenu avant de compter
REARM_FRAMES = 6     # main baissée/changée avant de recompter le même geste
COOLDOWN_S = 0.9


def say(line):
    print(line, flush=True)


def dist(a, b):
    return math.hypot(a[0] - b[0], a[1] - b[1])


def classify(pts, hand):
    """pts: 21 (x, y) ; hand: 'Left' ou 'Right' du point de vue de l'utilisateur."""
    wrist = pts[0]

    def extended(tip, pip):
        return dist(wrist, pts[tip]) > dist(wrist, pts[pip]) * 1.15

    index = extended(8, 6)
    middle = extended(12, 10)
    ring = extended(16, 14)
    pinky = extended(20, 18)
    palm = dist(pts[0], pts[9]) or 1e-6
    thumb = dist(pts[4], pts[17]) > dist(pts[3], pts[17]) * 1.05 and dist(pts[4], pts[5]) > 0.45 * palm

    if index and not middle and not ring and not pinky:
        return "next"
    if index and middle and ring and pinky and thumb and hand == "Left":
        return "previous"
    return None


def detector():
    """Renvoie une fonction image RVB -> liste de (points, main)."""
    if hasattr(mp, "solutions") and hasattr(mp.solutions, "hands"):
        hands = mp.solutions.hands.Hands(
            max_num_hands=2, model_complexity=0,
            min_detection_confidence=0.6, min_tracking_confidence=0.5)

        def run(rgb):
            r = hands.process(rgb)
            out = []
            for lm, hd in zip(r.multi_hand_landmarks or [], r.multi_handedness or []):
                out.append(([(p.x, p.y) for p in lm.landmark], hd.classification[0].label))
            return out
        return run

    from mediapipe.tasks.python.core.base_options import BaseOptions
    from mediapipe.tasks.python import vision
    from mediapipe.tasks.python.vision.core.vision_task_running_mode import (
        VisionTaskRunningMode as RunningMode)
    model = os.path.join(os.path.dirname(os.path.abspath(__file__)), "hand_landmarker.task")
    if not os.path.exists(model):
        say("error modele hand_landmarker.task absent")
        sys.exit(1)
    lm = vision.HandLandmarker.create_from_options(vision.HandLandmarkerOptions(
        base_options=BaseOptions(model_asset_path=model),
        running_mode=RunningMode.VIDEO, num_hands=2,
        min_hand_detection_confidence=0.6, min_tracking_confidence=0.5))
    t0 = time.monotonic()

    def run(rgb):
        img = mp.Image(image_format=mp.ImageFormat.SRGB, data=rgb)
        r = lm.detect_for_video(img, int((time.monotonic() - t0) * 1000))
        return [([(p.x, p.y) for p in pts], hd[0].category_name)
                for pts, hd in zip(r.hand_landmarks, r.handedness)]
    return run


def main():
    cam = cv2.VideoCapture(0, cv2.CAP_DSHOW)
    if not cam.isOpened():
        say("error webcam introuvable ou occupee")
        return 1
    cam.set(cv2.CAP_PROP_FRAME_WIDTH, 640)
    cam.set(cv2.CAP_PROP_FRAME_HEIGHT, 480)
    detect = detector()
    say("ready")

    current, held = None, 0
    last_fired, last_time = None, 0.0
    away = 0          # images d'affilée sans le dernier geste déclenché
    rearmed = True    # le dernier geste a été relâché assez longtemps
    while True:
        ok, frame = cam.read()
        if not ok:
            time.sleep(0.05)
            continue
        # Effet miroir : la main gauche de l'utilisateur est vue comme « Left ».
        rgb = cv2.cvtColor(cv2.flip(frame, 1), cv2.COLOR_BGR2RGB)
        seen = None
        for pts, hand in detect(rgb):
            g = classify(pts, hand)
            if g:
                seen = g
                break
        if seen is not None and seen == current:
            held += 1
        else:
            current, held = seen, (1 if seen else 0)
        if seen != last_fired:
            away += 1
            if away >= REARM_FRAMES:
                rearmed = True
        else:
            away = 0
        now = time.monotonic()
        if (current and held == HOLD_FRAMES
                and (current != last_fired or rearmed)
                and now - last_time > COOLDOWN_S):
            say(current)
            last_fired, last_time, away, rearmed = current, now, 0, False


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        pass
