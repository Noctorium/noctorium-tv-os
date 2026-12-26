#!/bin/bash
# Runs inside the VM: on the live system it installs, on the installed one it looks at the result.
export LC_ALL=C.UTF-8
api() { curl -s -m 120 -H "X-Noctorium-Key: $(cat /run/noctorium-tv/key)" "http://127.0.0.1:7301$1" ${2:+-d "$2"}; }
check() { if [[ "$2" == *"$3"* ]]; then echo "PASS $1"; else echo "FAIL $1: wanted [$3], got [$2]"; fi; }
finish() { echo "TEST FINISHED"; sync; systemctl poweroff --force --force; }
trap finish EXIT
for _ in $(seq 60); do [ -s /run/noctorium-tv/key ] && systemctl -q is-active NetworkManager && break; sleep 1; done
sleep 5

if ! grep -q boot=live /proc/cmdline; then
    check "installed: not live" "$(api /status)" '"live":false'
    check "installed: language and zone" "$(api /status)" '"language":"ru","live":false,"online":true,"timezone":"Europe/Moscow"'
    check "installed: no disks" "$(api /disks)" 'USB stick'
    check "installed: root" "$(findmnt -no SOURCE,FSTYPE /)" "vda3 ext4"
    check "installed: EFI partition" "$(findmnt -no SOURCE /boot/efi)" "vda2"
    check "installed: own machine-id" "$([ "$(cat /etc/machine-id)" != "$(cat /opt/test/machine-id)" ] && wc -c < /etc/machine-id)" "3"
    check "installed: Wi-Fi kept" "$(stat -c '%a %U' /etc/NetworkManager/system-connections/*)" "600 root"
    check "installed: nothing failed" "$(systemctl --failed --no-legend | wc -l)" "0"
    if [ -d /sys/firmware/efi ]; then
        check "installed: Secure Boot" "$(mokutil --sb-state)" "SecureBoot enabled"
        exit
    fi
    check "update: offered" "$(api /update)" '"newest":'
    check "update: starts" "$(api /update '{}')" '"state":"working"'
    for _ in $(seq 150); do state=$(api /update); [[ $state == *working* ]] || break; sleep 2; done
    check "update: done" "$state" '"state":"done"'
    echo "$state"; ls -l /opt/noctorium /opt/noctorium/current/
    exit
fi

cat /etc/machine-id > /tmp/live-id
check "live" "$(api /status)" '"live":true'
check "live: no update" "$(api /update '{}')" 'Install Noctorium TV OS first'

# Wi-Fi: a pretend radio is the access point, another one is ours.
modprobe mac80211_hwsim radios=2; sleep 2
nmcli device set wlan0 managed no; ip addr add 10.9.9.1/24 dev wlan0
cat > /tmp/hostapd.conf <<'H'
interface=wlan0
ssid2=P"Дом: 5\\G;"
utf8_ssid=1
channel=1
hw_mode=g
wpa=2
wpa_key_mgmt=WPA-PSK
rsn_pairwise=CCMP
wpa_passphrase= s3cret\pass;#
H
hostapd -B /tmp/hostapd.conf | tail -1
dnsmasq --interface=wlan0 --bind-interfaces --dhcp-range=10.9.9.10,10.9.9.20 --dhcp-option=3 --port=0
ssid='Дом: 5\\G;'
for _ in $(seq 15); do list=$(api /wifi); [[ $list == *Дом* ]] && break; sleep 2; done
check "wifi: listed" "$list" "\"secure\":true"
check "wifi: name" "$list" "$ssid"
# The word comes from a file, or grep would find its own command line.
echo s3cret > /tmp/word
( while :; do cat /proc/[0-9]*/cmdline 2>/dev/null | tr '\0' ' ' | grep -aFf /tmp/word >> /tmp/leak; echo x >> /tmp/rounds; done ) & watcher=$!
bash -c 'sleep 1; : s3cret'; check "wifi: the watcher sees a leak" "$(cat /tmp/leak)" "s3cret"; : > /tmp/leak
check "wifi: needs a password" "$(api /wifi/connect "{\"ssid\":\"$ssid\"}")" "needs a password"
check "wifi: wrong password" "$(api /wifi/connect "{\"ssid\":\"$ssid\",\"password\":\"wrong-password\"}")" "error"
check "wifi: connects" "$(curl -s -m 120 -H "X-Noctorium-Key: $(cat /run/noctorium-tv/key)" http://127.0.0.1:7301/wifi/connect -d @/opt/test/connect.json)" '"ok":true'
kill $watcher
check "wifi: status" "$(api /status)" "\"wifi\":{\"ssid\":\"$ssid\"}"
check "wifi: one saved" "$(ls /etc/NetworkManager/system-connections | wc -l)" "1"
check "wifi: password not in the process list ($(wc -l < /tmp/rounds) looks)" "$(wc -l < /tmp/leak)" "0"
check "wifi: password not in the journal" "$(journalctl -b | grep -cF 's3cret')" "0"
check "wifi: reconnects without a password" "$(api /wifi/connect "{\"ssid\":\"$ssid\"}")" '"ok":true'

check "bluetooth: says it is missing" "$(api /bluetooth)" "no Bluetooth"
for _ in $(seq 10); do sound=$(api /sound); [[ $sound == *'"selected":true'* ]] && break; sleep 2; done
echo "SOUND $sound"
check "sound: listed" "$sound" '"selected":true'
check "sound: chosen" "$(api /sound "{\"id\":$(jq '.outputs[-1].id' <<< "$sound")}")" '"ok":true'
sleep 1; check "sound: selected" "$(api /sound | jq -c '.outputs[-1].selected')" "true"
echo "SCREEN $(api /screen)"
check "screen" "$(api /screen)" '"id":"auto"'

disks=$(api /disks); echo "DISKS $disks"
check "disks: only the empty one" "$(jq -c '[.disks[].path]' <<< "$disks")" '["/dev/vdb"]'
order() { echo "{\"disk\":\"$1\",\"fingerprint\":\"$2\",\"language\":\"ru\",\"timezone\":\"Europe/Moscow\"}"; }
print() { api /disks | jq -r '.disks[0].fingerprint'; }
first=$(print)
check "install: not the stick" "$(api /install "$(order /dev/vda "$first")")" "USB stick"
mkfs.ext4 -q -F /dev/vdb; udevadm settle
check "install: not a changed disk" "$(api /install "$(order /dev/vdb "$first")")" "has changed"
mount /dev/vdb /mnt
check "install: not a mounted disk" "$(api /install "$(order /dev/vdb "$(print)")")" "in use"
umount /mnt
check "install: still idle" "$(api /install)" '"state":"idle"'
check "install: starts" "$(api /install "$(order /dev/vdb "$(print)")")" '"state":"working"'
check "install: no second one" "$(api /install "$(order /dev/vdb x)")" "already"
check "install: no power off" "$(api /power '{"action":"off"}')" "being installed"
while :; do
    state=$(api /install); [ "$state" = "$last" ] || echo "INSTALL $state"; last=$state
    [[ $state == *working* ]] || break; sleep 1
done
check "install: done" "$state" '"state":"done"'
check "install: nothing left mounted" "$(lsblk -nro MOUNTPOINTS /dev/vdb | tr -d '\n')|" "|"
[[ $state == *done* ]] || journalctl -b -u noctorium-tv-system --no-pager | tail -40
