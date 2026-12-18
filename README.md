# darkfader

A volume mixer for PipeWire and PulseAudio, laid out like a digital mixing
console.
It covers what pavucontrol does, with vertical faders in narrow channel
strips instead of full-width sliders.

![darkfader Outputs tab](docs/outputs.png)

## Requirements

- A Wayland compositor.
- PulseAudio, or PipeWire with `pipewire-pulse`.
- `libpulse` and the Vulkan loader.
- `rustup`.
  The pinned toolchain in `rust-toolchain.toml` installs on the first build.

## Build and run

```sh
cargo run --release
```

To try the interface without touching your audio, run the built-in demo:

```sh
cargo run --release -- --demo
```

## Install on Arch Linux

`pkg/arch/PKGBUILD` builds the committed `HEAD` of this checkout as
`darkfader-git`.
It installs the `darkfader` binary and a desktop entry.

```sh
cd pkg/arch
makepkg -si
```

To update, commit your changes and run `makepkg -si` again.

## Use it

| Tab | Shows |
|---|---|
| Mixer | Every strip in one row, grouped in four sections |
| Configuration | Card profiles |

| Section | Strips |
|---|---|
| Outputs | Sinks: speakers, headphones, HDMI, buses |
| Playback | Applications that play sound, and sends |
| Inputs | Sources: microphones, line inputs, bus microphones |
| Recording | Applications that record sound |

Each strip has a fader, a balance knob, a level meter, and a **MUTE** key.
Device strips have a **DEFAULT** key and a **SETUP** popover with the port,
latency offset, passthrough formats, and sends.
Application strips have a **PLAYS ON** or **RECORDS FROM** key that moves
the stream to another device.
**SHOW** in the top bar filters each section, as in pavucontrol.

| Gesture | Effect |
|---|---|
| Drag a fader or knob | Set volume or balance |
| Mouse wheel on a fader | Change volume by 2% per notch |
| Double-click a fader | Return to 0 dB |
| Double-click a knob | Center the balance |
| Drag a strip's label | Pick the strip up and move it within its section |
| Hold the middle button and move | Scroll the mixer sideways |

darkfader saves the strip order in `$XDG_STATE_HOME/darkfader/order.toml`, which
defaults to `~/.local/state/darkfader/order.toml`.
Devices keep their place by sink or source name, applications by app name.
The demo does not read or write this file.

When you change an output device's volume, darkfader plays a short sound on
that device at its new volume.
The sound is the freedesktop volume-change sound that pavucontrol plays,
bundled with darkfader.
The sound repeats while you drag a fader, and plays on each wheel notch and
on double-click.
Set `enabled = false` under `[feedback]` to turn it off.
Set `sound` under `[feedback]` to use a sample from the server's sample
cache instead.
[`assets/CREDITS`](assets/CREDITS) credits the author and gives the license
of the sound.

## Buses and sends

A bus is a virtual output that darkfader creates.
Apps play into a bus, and sends carry its mix on to other outputs.
A send copies what a device plays or records to an output at a level of its
own, so one app can play loud in one place and soft in another.

| Control | Effect |
|---|---|
| **BUS +** in the top bar | Create a named bus |
| **PLAYS ON** › **New bus for this app** | Give the app its own bus, sent on to where it played |
| **SETUP** › **SEND TO** | Toggle a send from this device to each output |
| **SETUP** › **Also as a microphone** | Offer a bus's mix as an input |
| **SETUP** › **Remove bus** | Remove the bus with its sends |
| **SENDS TO** on a send strip | Move the send to another output, or remove it |

Each send has a strip in the Playback section; its fader sets the send level.
darkfader refuses sends that would loop back into their own source.

For example, to play Spotify loud for Discord viewers and soft for yourself:

1. On the Spotify strip, choose **PLAYS ON** › **New bus for this app**.
   The Spotify bus sends to your headphones.
2. Create a bus named **Stream Mix** with **BUS +**, and turn on
   **SETUP** › **Also as a microphone**.
3. In the Spotify bus's **SETUP**, send to **Stream Mix**.
   In your microphone's **SETUP**, send to **Stream Mix** too.
4. Choose **Stream Mix** as the input device in Discord.
5. Set the two Spotify send faders: low for your headphones, high for
   Stream Mix.

darkfader keeps buses, sends, and the bus each app plays into in
`$XDG_STATE_HOME/darkfader/routing.toml`, which defaults to
`~/.local/state/darkfader/routing.toml`.
The sound server keeps the buses and sends after darkfader exits, and
restores their levels.
Open darkfader windows follow changes to the file.
The demo does not read or write this file.

After a restart of the sound server or a new login, open darkfader or run
`darkfader --restore` to bring the buses and sends back.
`--restore` opens no window and exits once the server matches the file, so
it suits login autostart:

```sh
# ~/.config/sway/config
exec darkfader --restore
```

## Configure it

darkfader reads `$XDG_CONFIG_HOME/darkfader/config.toml`, which defaults to
`~/.config/darkfader/config.toml`.
Every key is optional, and darkfader reloads the file when it changes.
[`config.example.toml`](config.example.toml) lists every key with its
default value.

```toml
[font]
family = "Inter"
mono = "JetBrains Mono"

[colors]
background = "#232836"
outputs = "#3580e4"

[feedback]
enabled = false
```
