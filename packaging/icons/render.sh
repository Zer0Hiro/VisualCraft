#!/bin/sh
# Renders the icon files from ../visualcraft.svg: the PNG sizes for the Linux icon theme and the
# window icon, and visualcraft.ico for the Windows program. Needs rsvg-convert and ImageMagick.
# At 16 and 32 px the tile fills the whole square, which puts every edge of the mark on a pixel.
set -eu
cd "$(dirname "$0")"
svg=../visualcraft.svg
tile='<rect x="12" y="12" width="232" height="232" rx="54"'
grep -q "$tile" "$svg"
for s in 16 32; do
  sed "s|$tile|<rect x=\"0\" y=\"0\" width=\"256\" height=\"256\" rx=\"56\"|" "$svg" | rsvg-convert -w $s -h $s -o visualcraft-$s.png
done
for s in 48 64 128 256 512; do rsvg-convert -w $s -h $s "$svg" -o visualcraft-$s.png; done
magick visualcraft-16.png visualcraft-32.png visualcraft-48.png visualcraft-64.png visualcraft-256.png visualcraft.ico
