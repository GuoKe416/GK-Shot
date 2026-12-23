# Windows MP4 metadata fixture

`windows-paused.mp4.gz` comes from GK-Shot's isolated `GK-Capture-Validation`
window recording on Windows. Every `mdat` payload was replaced by zero bytes,
leaving only the original MP4 box structure/sample tables before gzip compression.
It contains no screen, audio, or camera pixels/samples and is not meant to decode.

The take included a pause/resume. The video sample duration is
3.3676666666666666 seconds (the one-second pause is excluded). This guards the
read-only metadata path used to seed the editor without waiting for a browser
video element, including fragmented Windows MP4 output.
