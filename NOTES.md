The second beta. The TV now has most of what Noctorium has on a computer, and it can live on a USB stick.

**New**

- **Sign in on the TV itself** to YouTube Music, SoundCloud, Spotify, Last.fm and more, with only the remote. The service's own page opens, with letters on the screen to type with. Settings, then Services.
- **Your phone as the remote** for the music. Turn it on under Devices. Your phone needs Noctorium and the same Noctorium account.
- **A firewall.** Nobody on your network or the internet can connect to the TV. Only your own devices on the home network are let in, and only after you turn on the phone remote. Settings, System, Firewall shows it.
- **Install onto another USB stick or an SD card**, as well as a disk in the PC. You can then carry it to any PC, with your sign-ins and settings on it.
- **Much more on the screen**: a menu for every song (hold OK), playlists, downloads, sleep timer, speed, visualiser, your stats, every theme, and a clock when nobody presses anything. This comes with Noctorium 0.82.0.

If you have beta 1 installed, both parts arrive by themselves within a day.

**What it is:** a small system that turns a PC or a Raspberry Pi into a Noctorium TV. It starts straight into Noctorium, for a remote or a keyboard, and does nothing else. It runs on 64-bit PCs with 2 GB of memory, with Secure Boot on or off, and on a Raspberry Pi 4 or 5. It updates itself.

How to make the USB stick or memory card: https://noctorium.xyz/docs/tv-os

`noctorium-tv-os-*-pc.iso` is for a PC, and `noctorium-tv-os-*-pi.img.xz` for a Raspberry Pi. The `.tar.gz` is what installed systems update themselves from.

**This is a beta.** We test it in virtual machines. Real Bluetooth and switching to HDMI sound have not been tried by us yet. **The Raspberry Pi one has never run on a real Raspberry Pi**, only on an emulated one without a screen. Installing erases the whole disk or stick you choose.

Based on Debian 13. Noctorium is not part of the Debian project.
