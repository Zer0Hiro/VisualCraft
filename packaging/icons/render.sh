#!/bin/sh
# Renders the icon files from ../visualcraft.svg: the PNG sizes for the Linux icon theme and the
# window icon, and visualcraft.ico for the Windows program. Needs rsvg-convert and ImageMagick.
# The background stays transparent. At 16 and 32 px the same drawing is cropped to the mark, so
# the shapes fill the square instead of leaving a margin that costs them pixels.
set -eu
cd "$(dirname "$0")"
svg=../visualcraft.svg
box='viewBox="0 0 256 256"'
grep -q "$box" "$svg"
for s in 16 32; do
  sed "s|$box|viewBox=\"18 14 222 222\"|" "$svg" | rsvg-convert -w $s -h $s -o visualcraft-$s.png
done
for s in 48 64 128 256 512; do rsvg-convert -w $s -h $s "$svg" -o visualcraft-$s.png; done
magick visualcraft-16.png visualcraft-32.png visualcraft-48.png visualcraft-64.png visualcraft-256.png visualcraft.ico
