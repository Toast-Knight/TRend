ExploreMinal for Android (ARM64)
================================

A file explorer for the terminal, built on TRend. It runs in Termux on 64-bit ARM phones and
tablets with Android 5.0 or newer.

Run it
------
Copy this folder into Termux's home folder (files on shared storage are not allowed to run),
then:

    chmod +x exploreminal
    ./exploreminal

To start somewhere else, name the folder:

    ./exploreminal ~/storage/shared/Pictures

(~/storage appears after running termux-setup-storage once.)

What works
----------
- Browsing, thumbnails, the menus and settings, every look.
- Pictures and animations: PNG, JPEG, GIF, WebP, BMP and TIFF.
- 3D models and text files.
- "Open with" hands files to termux-open, so other apps can take them.

What does not, yet
------------------
- Video: TRend has no Android video decoder so far, so video files show as files only.
- The start-up music and the external audio player (ffplay) are left out on Android.
- Drawing on the graphics card: Termux usually cannot reach the GPU, so the Drawing
  setting shows "(no card)" and everything stays on the CPU, which is fine.

How it looks depends on the terminal app; Termux is the one it is tried with.
