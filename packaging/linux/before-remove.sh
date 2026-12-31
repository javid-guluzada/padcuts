#!/bin/sh
# Stops it before it is removed, and its window, which would start it again. They go on during an update.
case ${1-} in upgrade | 1) ;; *) pkill -f '^[^ ]*padcuts( background.*)?$' ;; esac
exit 0
