# The system as a folder of files, for a PC or a Raspberry Pi. pc.sh and pi.sh make the file to download. See build.sh.
ARG HARDWARE=pc
FROM debian:trixie-slim AS base
ENV DEBIAN_FRONTEND=noninteractive
COPY files/etc/apt /etc/apt
# The cache keeps packages out of the image, and there for the next build.
RUN --mount=type=cache,target=/var/cache/apt/archives rm /etc/apt/apt.conf.d/docker-clean \
 && sed -i 's/^Components: .*/Components: main non-free-firmware/' /etc/apt/sources.list.d/debian.sources \
 && apt-get update && apt-get install -y --no-install-recommends \
    systemd-sysv udev dbus dbus-user-session libpam-systemd kmod systemd-timesyncd nftables \
    ca-certificates curl locales tzdata zstd \
    network-manager wpasupplicant wireless-regdb bluez \
    pipewire pipewire-bin pipewire-alsa pipewire-pulse wireplumber libspa-0.2-bluetooth rtkit alsa-ucm-conf \
    mpv cog libgl1-mesa-dri libegl1 libgles2 fonts-noto-core fonts-droid-fallback fonts-noto-color-emoji \
    plymouth initramfs-tools fdisk e2fsprogs dosfstools

FROM base AS pc
RUN --mount=type=cache,target=/var/cache/apt/archives echo 'grub-efi-amd64-signed grub2/force_efi_extra_removable boolean true' | debconf-set-selections \
 && apt-get install -y --no-install-recommends \
    linux-image-amd64 live-boot live-boot-initramfs-tools squashfs-tools \
    firmware-linux-free firmware-misc-nonfree firmware-iwlwifi firmware-realtek firmware-atheros \
    firmware-brcm80211 firmware-mediatek firmware-libertas firmware-ti-connectivity \
    firmware-amd-graphics firmware-intel-graphics firmware-nvidia-graphics firmware-intel-sound firmware-sof-signed \
    intel-microcode amd64-microcode \
    grub2-common grub-pc-bin grub-efi-amd64-bin grub-efi-amd64-signed shim-signed efibootmgr

# Raspberry Pi's own kernel and firmware, because Debian's does not know all of a Raspberry Pi 5. The rest is Debian's.
FROM base AS pi
COPY pi /
RUN --mount=type=cache,target=/var/cache/apt/archives curl -fsSL -o /usr/share/keyrings/raspberrypi.asc https://archive.raspberrypi.com/debian/raspberrypi.gpg.key \
 && mkdir -p /boot/firmware && apt-get update && apt-get install -y --no-install-recommends \
    raspi-firmware linux-image-rpi-v8 linux-image-rpi-2712 firmware-brcm80211 bluez-firmware v4l-utils

FROM ${HARDWARE}
COPY files /
COPY parts /opt/noctorium-tv/new
COPY player /opt/noctorium/new
COPY setup.sh /tmp/
ARG VERSION PLAYER
RUN sh -e /tmp/setup.sh "$VERSION" "$PLAYER"
