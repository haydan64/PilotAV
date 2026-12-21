"""Optional bridge to a locally installed virtual camera driver."""
import sys
import numpy as np
import pyvirtualcam

with pyvirtualcam.Camera(width=1280, height=720, fps=30) as camera:
    while True:
        frame = sys.stdin.buffer.read(1280 * 720 * 4)
        if len(frame) != 1280 * 720 * 4:
            break
        rgba = np.frombuffer(frame, dtype=np.uint8).reshape(720, 1280, 4)
        camera.send(np.ascontiguousarray(rgba[:, :, :3]))
