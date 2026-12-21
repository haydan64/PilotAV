"""Optional bridge to a locally installed virtual camera driver."""
import sys
import numpy as np
import pyvirtualcam

width, height, fps = map(int,sys.argv[1:])
with pyvirtualcam.Camera(width=width, height=height, fps=fps) as camera:
    while True:
        frame = sys.stdin.buffer.read(width * height * 4)
        if len(frame) != width * height * 4:
            break
        rgba = np.frombuffer(frame, dtype=np.uint8).reshape(height, width, 4)
        camera.send(np.ascontiguousarray(rgba[:, :, :3]))
