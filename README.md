# noisy-keyboard


`noisy-keyboard` is a Linux daemon that watches your keyboard and plays
synthesized audio for each keypress — different keys, different frequencies,
different textures. 

It's ridiculous. It's unnecessary. It's incredibly annoying for everyone around you.

## Modes

| Mode | What it sounds like |
|------|---------------------|
| `drum` | 16 drum variations cycling through Solfeggio tones — each key hits different |
| `melodic` | Pure notes across two octaves, 174 Hz to 1926 Hz |
| `chime` | Soft chimes with long reverb tails |
| `silent` | Nothing. For when you need to be a person. |


## The Sound Design

The keyboard is divided into semantic territories:

**Delete** — The heaviest sound in the system. D2 sub-bass (36.71 Hz) with a
delayed sawtooth ride underneath. Delete means *undo*, which means
*consequence*, which means *weight*.

**Enter** — D major chord across two octaves: D3, F#3, A3, D4. 12-tap stereo
reverb blooms outward, panning wide. Enter means *arrival*, which means
*completion*, which means *resonance*.

**Tab** — D5 (587.33 Hz) with breathing vibrato and a drifting chorus layer.
Tab means *movement*, which means *forward progress*, which means *air*.

**Letters** — Soft chimes at Solfeggio frequencies. They ask to be heard, not
listened to.

**Question mark** — A rising-then-falling contour, climbing from 440 Hz to
1120 Hz and back down with vibrato. It sounds like the question it produces.

The whole system is tuned to the Solfeggio scale: 174, 285, 396, 417, 528,
639, 741, 852, 963 Hz.

## Building and Running

```bash
cargo build --release
./target/release/noisy-keyboard
```

Requires: Linux, access to `/dev/input/event*`, and an audio output (ALSA, PulseAudio, and PipeWire are all supported via cpal).

```bash
# Foreground — watch logs fly by, Ctrl+C to stop
./target/release/noisy-keyboard

# Daemon — runs in background
./target/release/noisy-keyboard --daemon

# Custom config
./target/release/noisy-keyboard --config /path/to/config.toml
```

The first run plays a 300ms beep at 880 Hz to verify the audio pipeline is
working. If you build successfully but hear nothing, check that your default
audio output is configured (e.g., `aplay -l` to list playback devices).

## IPC Socket

Send commands via Unix socket at
`~/.config/noisy-keyboard/noisy-keyboard.sock`:

```bash
echo "status" | socat - UNIX-CONNECT:$HOME/.config/noisy-keyboard/noisy-keyboard.sock
# → {"mode": "drum", "volume": 0.80}

echo "toggle" | socat - UNIX-CONNECT:$HOME/.config/noisy-keyboard/noisy-keyboard.sock
# → {"mode": "melodic"}

echo "volume 0.5" | socat - UNIX-CONNECT:$HOME/.config/noisy-keyboard/noisy-keyboard.sock
# → {"volume": 0.50}

echo "quit" | socat - UNIX-CONNECT:$HOME/.config/noisy-keyboard/noisy-keyboard.sock
```

## Configuration

Create or edit `~/.config/noisy-keyboard/config.toml`:

```toml
mode = "drum"          # drum | melodic | chime | silent
buffer_size = 512      # audio buffer frames
volume = 0.8           # 0.0 – 1.0
```

The config file is hot-reloaded when you save it.

## Installing as a Service

```bash
# User-level install
mkdir -p ~/.config/noisy-keyboard
cp target/release/noisy-keyboard ~/.local/bin/
cp config.toml ~/.config/noisy-keyboard/

# Systemd user service
cp packaging/systemd/noisy-keyboard.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now noisy-keyboard
```

Assumes `noisy-keyboard` is in `~/.local/bin/`.

## Permissions

Reading `/dev/input/event*` requires your user in the `input` group:

```bash
sudo usermod -aG input $USER
# Then re-login
```

If you see `could not open any input device` in the logs, this is why.
Running as root works too, but that's a different kind of commitment.
