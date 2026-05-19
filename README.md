# musical_keyboard

Keyboard sound generator — each key plays a different note.

## Building

```
cargo build --release
```

Requires a Linux system with X11 (for keyboard monitoring).

## Running

```bash
./target/release/musical_keyboard                    # foreground
./target/release/musical_keyboard --daemon           # background
./target/release/musical_keyboard --config /path/to/config.toml
```

## Modes

- `drum` — each key triggers a synthesized drum hit (16 variations cycling)
- `melodic` — each key plays a note across 2 octaves (C4–B5)
- `chime` — each key plays a chime
- `silent` — no sound

## IPC Commands

Send commands via Unix socket at `~/.config/musical_keyboard/musical_keyboard.sock`:

```bash
echo "status" | socat - UNIX-CONNECT:$HOME/.config/musical_keyboard/musical_keyboard.sock
echo "toggle" | socat - UNIX-CONNECT:$HOME/.config/musical_keyboard/musical_keyboard.sock
echo "quit"   | socat - UNIX-CONNECT:$HOME/.config/musical_keyboard/musical_keyboard.sock
```

## Configuration

Edit `~/.config/musical_keyboard/config.toml`:

```toml
mode = "drum"          # drum | melodic | chime | silent
buffer_size = 512      # audio buffer frames
volume = 0.8           # 0.0 – 1.0
sample_bank_path = "~/.config/musical_keyboard/samples"
```

## Installing

```bash
# user-level install
mkdir -p ~/.config/musical_keyboard
cp target/release/musical_keyboard ~/.local/bin/
cp config.toml ~/.config/musical_keyboard/

# systemd service (user level)
cp packaging/systemd/musical_keyboard.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now musical_keyboard
```