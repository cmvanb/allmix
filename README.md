# darkfader

A volume mixer for PipeWire and PulseAudio, laid out like a digital mixing
console.
It does what pavucontrol does, with vertical faders in narrow channel strips
instead of full-width sliders.

![darkfader Outputs tab](docs/outputs.png)

## Requirements

- A Wayland compositor.
- PulseAudio, or PipeWire with `pipewire-pulse`.
- `libpulse` and the Vulkan loader.
- `rustup`.
  The first build installs the toolchain pinned in `rust-toolchain.toml`.

## Build and run

```sh
cargo run --release
```

To try the interface without touching your audio, run the demo:

```sh
cargo run --release -- --demo
```

## Install on Arch Linux

`pkg/arch/PKGBUILD` builds the committed `HEAD` of this checkout as
`darkfader-git`, with a desktop entry and icons.

```sh
cd pkg/arch
makepkg -si
```

To update, commit your changes and run `makepkg -si` again.

## Use the mixer

The **Mixer** tab shows every strip in one row, in four sections.
The **Configuration** tab sets card profiles.

| Section | Strips |
|---|---|
| Outputs | Sinks: speakers, headphones, HDMI, buses |
| Playback | Applications that play sound, and sends |
| Inputs | Sources: microphones, line inputs, bus microphones |
| Recording | Applications that record sound |

Each strip has a fader, a balance knob, a level meter, and a **MUTE** key.
Device strips add a **DEFAULT** key and a **SETUP** popover with the port,
latency offset, passthrough formats, and sends.
Application strips add a **PLAYS ON** or **RECORDS FROM** key that moves the
stream to another device.
**SHOW** in the top bar filters each section, as in pavucontrol.

| Gesture | Effect |
|---|---|
| Drag a fader or knob | Set volume or balance |
| Mouse wheel on a fader | Change volume by 2% per notch |
| Double-click a fader | Return to 0 dB |
| Double-click a knob | Center the balance |
| Drag a strip's label | Move the strip within its section |
| Hold the middle button and move | Scroll the mixer sideways |

When you move an output device's fader, darkfader plays a short sound on
that device at the new volume.
The sound repeats during a drag and plays on each wheel notch and
double-click.
It is the freedesktop volume-change sound that pavucontrol plays.
[`assets/CREDITS`](assets/CREDITS) gives its author and license.

## Route with buses and sends

A bus is a virtual output that darkfader creates.
Apps play into a bus, and sends carry its mix on to other outputs.
A send copies what a device plays or records to an output at its own level,
so one app can play loud in one place and soft in another.

| Control | Effect |
|---|---|
| **BUS +** in the top bar | Create a named bus |
| **PLAYS ON** › **New bus for this app** | Give the app its own bus, sent on to where it played |
| **SETUP** › **SEND TO** | Toggle a send from this device to each output |
| **SETUP** › **Also as a microphone** | Offer a bus's mix as an input |
| **SETUP** › **Remove bus** | Remove the bus with its sends |
| **SENDS TO** on a send strip | Move the send to another output, or remove it |

Each send has a strip in the Playback section.
Its fader sets the send level.
darkfader refuses a send that would loop back into its own source.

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

The sound server keeps buses and sends after darkfader exits, and restores
their levels by name.
After a restart of the sound server or a new login, open darkfader or run
`darkfader --restore` to bring them back.
`--restore` opens no window and exits once the server matches the saved
routing, so it suits login autostart:

```sh
# ~/.config/sway/config
exec darkfader --restore
```

## Configure it

darkfader reads `$XDG_CONFIG_HOME/darkfader/config.toml`, which defaults to
`~/.config/darkfader/config.toml`, and reloads it when it changes.
Every key is optional.
[`config.example.toml`](config.example.toml) lists every key with its
default.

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

## State files

darkfader keeps state in `$XDG_STATE_HOME/darkfader/`, which defaults to
`~/.local/state/darkfader/`.
The demo reads and writes neither file.

| File | Holds |
|---|---|
| `order.toml` | The strip order. Devices keep their place by sink or source name, and apps by app name. |
| `routing.toml` | Buses, sends, and the bus each app plays into. Open darkfader windows follow changes to it. |
