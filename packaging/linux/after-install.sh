#!/bin/sh
# Lets one small program read the keyboard: it runs with the group "input", whoever starts it. The rest of PadCuts has
# no special rights. Packages and install.sh run this as root.
for keys in /usr/lib/padcuts/padcuts-keys /usr/local/lib/padcuts/padcuts-keys; do
    if [ -f "$keys" ]; then chgrp input "$keys" && chmod 2755 "$keys"; fi
done
if [ -d /run/udev ]; then # so that no restart is needed
    modprobe uinput 2> /dev/null
    udevadm control --reload && udevadm trigger --action=change --sysname-match=uinput
fi
exit 0
