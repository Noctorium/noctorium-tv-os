# The last step of the Dockerfile: puts the parts in their places and switches everything on.
version=$1 player=$2
mv /opt/noctorium-tv/new "/opt/noctorium-tv/$version" && ln -s "$version" /opt/noctorium-tv/current
mv /opt/noctorium/new "/opt/noctorium/$player" && ln -s "$player" /opt/noctorium/current

# Built on Windows, every file would be a program.
chmod 644 /opt/noctorium-tv/current/units/* && chmod 755 /opt/noctorium-tv/current/bin/*
find /etc/systemd /etc/wireplumber /etc/nftables.conf /etc/default/grub /etc/os-release /etc/apt -type f -exec chmod 644 {} +

useradd -m -u 1000 -s /usr/sbin/nologin -G audio,video,render,input noctorium
# yt-dlp, which Noctorium would otherwise fetch at its first start, before there is a Wi-Fi network. It updates it later.
tools=/home/noctorium/.local/share/noctorium/cli/bin
name=yt-dlp_linux
[ "$(dpkg --print-architecture)" = amd64 ] || name=yt-dlp_linux_aarch64
from=https://github.com/yt-dlp/yt-dlp/releases/latest/download
mkdir -p "$tools"
curl -fsSL --retry 3 -o "$tools/yt-dlp" "$from/$name"
curl -fsSL --retry 3 "$from/SHA2-256SUMS" | grep " $name\$" | sed "s|$name|$tools/yt-dlp|" | sha256sum -c -
chmod 755 "$tools/yt-dlp"
chown -R noctorium:noctorium /home/noctorium
passwd -l root
mkdir -p /var/lib/systemd/linger && touch /var/lib/systemd/linger/noctorium

# The services are links into the version in use, so an update brings its own.
units=/opt/noctorium-tv/current/units
cd /etc/systemd/system
mkdir -p multi-user.target.wants timers.target.wants
for unit in "$units"/*; do ln -s "$unit" .; done
for unit in system player screen; do ln -s "$units/noctorium-tv-$unit.service" multi-user.target.wants/; done
ln -s "$units/noctorium-tv-update.timer" timers.target.wants/
for unit in noctorium-pi-*.service; do [ ! -f "$unit" ] || systemctl enable "$unit"; done
systemctl enable nftables
systemctl set-default multi-user.target
# Nobody signs in here, the logo stays until the page is there, and tv-update does what Debian's own timers would.
systemctl mask getty@.service serial-getty@.service plymouth-quit.service plymouth-quit-wait.service \
    apt-daily.timer apt-daily-upgrade.timer

printf 'en_US.UTF-8 UTF-8\nru_RU.UTF-8 UTF-8\n' > /etc/locale.gen
locale-gen
echo LANG=en_US.UTF-8 > /etc/locale.conf
plymouth-set-default-theme noctorium
update-initramfs -u -k all
rm -rf /var/lib/apt/lists/* /var/cache/apt/*.bin /etc/apt/apt.conf.d/docker-* /etc/dpkg/dpkg.cfg.d/docker* \
    /var/log/*.log /usr/sbin/policy-rc.d
