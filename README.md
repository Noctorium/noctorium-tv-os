# Noctorium TV OS

A small system, based on Debian 13, that turns a PC or a Raspberry Pi 4 or 5 into a [Noctorium](https://noctorium.xyz) TV. How to use it: [noctorium.xyz/docs/tv-os](https://noctorium.xyz/docs/tv-os).

## What is in it

| | |
|---|---|
| `system/` | `noctorium-tv-system`, a small Rust service for what a page cannot do: Wi-Fi, Bluetooth, sound output, screen size, the firewall, signing in on a service's own page, updates, and installing onto a disk, another USB stick or an SD card. On 127.0.0.1:7301, and only for the page's key. |
| `parts/` | The services and scripts that run Noctorium and put its TV page on the screen. An update replaces these and the helper together. |
| `signin/` | What makes a service's sign-in page work with a remote: an extension for WebKit and the script it puts in the page. The arrows move, OK presses, and there are letters on the screen. |
| `image/` | The system itself: `Dockerfile` makes it, `pc.sh` packs it into a file for a USB stick and `pi.sh` into one for a memory card. `test.sh` and `test-pi.sh` start them in QEMU. |

What happens at start: `noctorium-tv-player` runs `noctorium web --shell --computer` on 127.0.0.1:7300, which plays the sound with mpv. `noctorium-tv-screen` then shows its `tv.html` with cog (WebKit), straight on the screen, without a desktop. Where the graphics card has no 3D, that crashes, and cog runs in `cage` instead. The TV page is in [noctorium-web-player](https://github.com/Noctorium/noctorium-web-player).

## Building

With Docker, on Linux:

```
./build.sh $(cat VERSION) 0.81.0 pc
```

The files end up in `out/`. The second number is the Noctorium that comes with it. `pi` instead of `pc` makes the one for a Raspberry Pi, on a 64-bit ARM machine.

## Releasing

Change `VERSION` and `NOTES.md`, and push a tag `v<version>`. The build starts and installs the system in a virtual machine first, and then makes a draft release. Installed systems follow the release marked *latest*, so publish betas as latest too, not as pre-releases.

## Licence

GPL-3.0. The system holds software from Debian and firmware from hardware makers under their own licences, in `/usr/share/doc` on the system. Noctorium is not part of the Debian project.
