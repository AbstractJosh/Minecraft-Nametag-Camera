import numpy as np

from nametag import overlay_tag

frame = np.zeros((100, 100, 3), np.uint8)
tag = np.full((10, 20, 4), 255, np.uint8)  # opaque white 20x10
overlay_tag(frame, tag, cx=50, bottom_y=50, width=20, angle_deg=0)
assert frame[45, 50].tolist() == [255, 255, 255]  # inside the tag
assert frame[55, 50].tolist() == [0, 0, 0]  # below bottom_y untouched
assert frame[45, 70].tolist() == [0, 0, 0]  # beyond width untouched

half = tag.copy()
half[..., 3] = 128
f2 = np.zeros((100, 100, 3), np.uint8)
overlay_tag(f2, half, 50, 50, 20, 0)
assert 120 <= f2[45, 50, 0] <= 135  # ~50% blend

f3 = np.zeros((100, 100, 3), np.uint8)
overlay_tag(f3, tag, cx=5, bottom_y=3, width=40, angle_deg=30)  # mostly off-frame
overlay_tag(f3, tag, cx=-500, bottom_y=-500, width=40, angle_deg=0)  # fully off: no-op
overlay_tag(f3, tag, cx=50, bottom_y=50, width=0.4, angle_deg=0)  # tiny width: no crash

print("ok")
