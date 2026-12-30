#!/bin/bash
set -eo pipefail

cd "$(dirname "$0")"
icon_work=$(mktemp -d)
trap 'rm -rf "$icon_work"' EXIT

# Put a new icon in place only if it's different. The studio has these
# compiled in, so a new date alone would build all of it again.
put() { # put <new> <where it goes>
    cmp -s "$1" "$2" || cp "$1" "$2"
}

for appearance in AppIcon AppIcon-dark; do
    iconset="$icon_work/$appearance.iconset"
    mkdir -p "$iconset"
    # A Mac's icon fills 824 of its 1024 pixels: at any other size, macOS 26
    # shows the small ones on a gray tile or cuts off their edge. The pictures
    # have less room around them, for Windows and Linux, and are a little wider
    # than tall (1167 by 1149 of 1254 pixels). Both sides are brought to 824
    # here: left at 812 tall, macOS zooms in and cuts off the edge at 64 pixels.
    mac="$icon_work/$appearance-mac.png"
    sips -z 899 886 "$appearance.png" --out "$mac" >/dev/null
    sips -p 1024 1024 "$mac" >/dev/null
    for size in 16 32 128 256 512; do
        sips -z "$size" "$size" "$mac" --out "$iconset/icon_${size}x${size}.png" >/dev/null
        retina_size=$((size * 2))
        sips -z "$retina_size" "$retina_size" "$mac" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$iconset" -o "$icon_work/$appearance.icns"
    put "$icon_work/$appearance.icns" "$appearance.icns"
    # (And small, for where the studio draws its own icon: see wlan.rs.)
    sips -z 128 128 "$appearance.png" --out "$icon_work/$appearance-128.png" >/dev/null
    put "$icon_work/$appearance-128.png" "../../src/studio/$appearance-128.png"
done
# Windows and Linux: the window's icon, and Linux's menus (see link.rs).
sips -z 256 256 AppIcon.png --out "$icon_work/AppIcon-256.png" >/dev/null
put "$icon_work/AppIcon-256.png" ../../src/studio/AppIcon-256.png
# Linux desktops' larger size, shipped in the download (see packaging/linux).
sips -z 512 512 AppIcon.png --out "$icon_work/AppIcon-512.png" >/dev/null
put "$icon_work/AppIcon-512.png" ../linux/AppIcon-512.png
