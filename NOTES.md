The first beta of Noctorium TV OS: a small system that turns a PC into a Noctorium TV. It starts straight into Noctorium, for a remote or a keyboard, and does nothing else.

- **Try or install.** Started from a USB stick, it asks. Trying changes nothing on the PC. Installing takes a whole disk and erases it, after showing you which one and asking you to hold OK for three seconds.
- **New and old PCs**, with Secure Boot on or off. 64-bit only, with 2 GB of memory and an 8 GB disk or more.
- **Wi-Fi, Bluetooth, sound output and screen size** are in Settings, under System.
- **It updates itself** once a day: Debian's security fixes and new versions of Noctorium. They start when nothing is playing.
- **Nothing on your network can connect to it.** It has no open ports.

How to make the USB stick: https://noctorium.xyz/docs/tv-os

`noctorium-tv-os-*-pc.iso` is the one you want. The `.tar.gz` is what installed systems update themselves from.

**This is a beta.** We tested it in virtual machines, not on many real PCs. Real Bluetooth and switching to HDMI sound have not been tried yet. Do not install it on a PC with files you have not backed up.

Based on Debian 13. Noctorium is not part of the Debian project.
