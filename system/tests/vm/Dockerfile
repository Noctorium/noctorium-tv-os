# A tiny live system, and QEMU to install it onto an image file. See run.sh.
FROM debian:trixie AS os
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    linux-image-amd64 live-boot systemd-sysv udev dbus dbus-user-session libpam-systemd kmod \
    ca-certificates curl tar locales tzdata \
    network-manager wpasupplicant bluez \
    pipewire pipewire-bin pipewire-alsa wireplumber rtkit \
    fdisk util-linux dosfstools e2fsprogs squashfs-tools \
    grub2-common grub-pc-bin grub-efi-amd64-bin grub-efi-amd64-signed shim-signed efibootmgr mokutil \
 && useradd -m -G audio,video noctorium \
 && mkdir -p /var/lib/systemd/linger && touch /var/lib/systemd/linger/noctorium
RUN apt-get install -y --no-install-recommends hostapd dnsmasq-base jq iproute2 \
 && printf 'en_US.UTF-8 UTF-8\nru_RU.UTF-8 UTF-8\n' > /etc/locale.gen && locale-gen \
 && systemctl disable hostapd

FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    qemu-system-x86 ovmf squashfs-tools e2fsprogs && rm -rf /var/lib/apt/lists/*
COPY --from=os / /os
