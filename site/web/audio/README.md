# Sound on the website

`soundtrack.mp3` is the whole soundtrack, baked into one file by Toast Knight's site tooling:

- *Beach Awakening* from the *Safe Rooms* pack by Jeremy Leaird-Koch (jjbbllkk),
  <https://jjbbllkk.itch.io/safe-rooms>. "Beach Awakening by Jeremy Leaird-Koch is licensed under a
  CC BY-NC license." The page plays it slowed down, which counts as an adaptation under the same
  licence. The licence is non-commercial: it may not be used to sell anything.
- *Long Glitch SFX* by Arturrito Martinez, from SampleFocus,
  <https://samplefocus.com/samples/long-glitch-sfx>, under SampleFocus's Standard License. That
  licence allows using the sample in your own work but not sharing it on its own, so it appears
  here only mixed into the soundtrack, never as a separate file.

The file holds, in order: the glitch under the intro; the song fading in under it; a scatter of
short glitch hits; then one full loop of the song with glitch hits mixed in, each different.
The page plays it through a playback-rate curve (full speed, slowing to 75% as the intro ends,
then to 45% over ten seconds) and loops only the song part. Each glitch is stored sped up by the
rate it will be heard at, so it sounds at its own pitch. The loop points and the hit times are
in `SOUNDTRACK` in `site.js`.
