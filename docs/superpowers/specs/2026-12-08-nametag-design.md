# Head-tracked nametag on a virtual camera: design

## Intent
Show a 2D image (a Minecraft-style nametag) floating above the user's head in their webcam video, live, in Discord and OBS.

## Goals
- Live webcam feed with the image placed above the head, following it as the user moves.
- The image scales with face size (smaller when further away) and tilts with head roll.
- Output appears as a camera called "OBS Virtual Camera" that Discord and OBS can select.

## Non-goals
- 3D effects (yaw/pitch perspective), multiple people, a GUI or settings app.

## Anti-goals
- Visible jitter. The tag must not shake when the head is still.
- Noticeable lag in calls.

## Constraints
- Windows 11, Python 3.14. OBS is installed, so its virtual camera driver exists.
- `opencv-python` (5.1, abi3 wheel) and `pyvirtualcam` (0.15, cp314 wheel) both install on 3.14.
- While the script runs, it owns the OBS virtual camera device. OBS's own "Start Virtual Camera" button can't be used at the same time.

## Approaches
- **A. Python script feeding the virtual camera (picked).** It works in Discord without OBS running and is one file.
- B. A browser page captured by OBS and sent out by OBS's virtual camera. This needs a visible browser window and adds lag.
- C. An existing OBS plugin. The known face-tracking plugins crop or zoom the frame and don't pin an image to the head.

## Design
- One script, `nametag.py`, in the project folder:
  - Read the webcam with OpenCV (camera index configurable).
  - Detect the face with OpenCV's built-in YuNet detector (`cv2.FaceDetectorYN`, model file downloaded once next to the script). It gives a face box and eye points, and the roll angle comes from the line between the eyes.
  - Smooth position, scale and angle over frames to remove jitter.
  - Alpha-blend `nametag.png` (transparent PNG) above the face box, rotated by the roll angle.
  - Send the frame to `pyvirtualcam`, and show a local preview window. Q quits.
  - Hide the tag when no face is found (after a short hold, so a missed frame doesn't make it flicker).
- Settings are constants at the top of the file: height above the head, scale, smoothing strength and camera index.
- One small self-check covers the overlay math (blend and placement, including a tag partly off-screen).

## Left to the builder
- The exact smoothing method and default values. These will be tuned live.
- A placeholder `nametag.png` (dark translucent box with white text) until the user supplies their own image. This is Claude's call.
