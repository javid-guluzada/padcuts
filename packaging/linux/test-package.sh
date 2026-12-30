#!/bin/sh
# Installs the package as the README says, opens the window as a normal user, and removes the package again. It is for
# containers on GitHub's machines, one for each distribution, with DISPLAY set to a screen. Run it as root.
set -eu
cd "$(dirname "$0")/../../dist"
has() { command -v "$1" > /dev/null; }
check() { what=$1; shift; if "$@"; then echo "ok    $what"; else echo "WRONG $what"; exit 1; fi; }

if has apt; then
    apt update
    install="apt install -y ./padcuts_*.deb" again="apt install -y --reinstall ./padcuts_*.deb" remove="apt remove -y padcuts"
elif has zypper; then
    install="zypper -n install --allow-unsigned-rpm ./padcuts-*.rpm" again="zypper -n install --force --allow-unsigned-rpm ./padcuts-*.rpm" remove="zypper -n remove padcuts"
elif has dnf; then
    install="dnf install -y ./padcuts-*.rpm" again="dnf reinstall -y ./padcuts-*.rpm" remove="dnf remove -y padcuts"
else
    pacman -Syu --noconfirm
    install="pacman -U --noconfirm ./padcuts-*.pkg.tar.zst" again=$install remove="pacman -R --noconfirm padcuts"
fi

may_read_keyboards() { [ "$(stat -c '%G %a' /usr/lib/padcuts/padcuts-keys)" = "input 2755" ]; }
stays_open() {
    code=0
    timeout 8 chroot --userspec=someone / env HOME=/home/someone padcuts || code=$?
    [ $code = 124 ] # it was still open when the time was over
}
keys=/home/someone/.config/padcuts/keys.tsv
nothing_is_left() { [ -z "$(find /etc /usr /var/lib/dpkg/info -name '*padcuts*' 2> /dev/null)" ]; }

$install
check "it is installed" has padcuts
check "its small part may read keyboards" may_read_keyboards
id someone > /dev/null 2>&1 || useradd -m someone
mkdir -p "${keys%/*}"
printf '7\tapp\tfirefox\tFirefox\n' > $keys
chown -R someone /home/someone
check "the window opens" stays_open
$again
check "after an update, its small part still may" may_read_keyboards
$remove
check "it is removed" nothing_is_left
check "the user's keys are kept" [ -s $keys ]
