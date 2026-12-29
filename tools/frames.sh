#!/usr/bin/env bash
# A game's recorded frames as we draw them beside Dolphin's of the very same ones: what we draw wrong shows by itself, with no console at hand.
# Why: thirty-one events were taken for good from our own pictures, with the water of a pool broken in them; beside another renderer it was found
#      in minutes, and so was the filtering of every slanted surface. A fix is then tried on every frame in seconds, without playing.
# A frame is recorded by the order `frame FILE.dff` (crates/orders) while a game is played: a port writes its own script for that, and this does the rest.
# Usage, from the port's folder:
#   frames.sh dolphin FILE.dff OUT.png   one frame drawn by Dolphin, hidden. BACKEND="Software Renderer" SECS=20: its slow and exact one, to settle who is right
#   frames.sh ours FILE.dff OUT.png      the same by the port, hidden and without playing (the aids of crates/render, WII_..., can be set)
#   frames.sh compare [NAME...]          the frames of FRAMES whose names begin so, or all, drawn by us now and compared, worst first: how much its worst square
#                                        differs (0-1; under 0.05 nothing is seen), the mean, and where. Those of Dolphin are made if missing. DRAWN=1: with our pictures as they are.
#                                        And those that are not as they were the last time each was compared, better or worse: what a fix has done, to all of them
#   frames.sh zoom NAME X,Y [SIZE]       a piece of both, larger, at the place `compare` says (of 1280x720)
#   frames.sh who NAME X,Y               which draws paint that point, in order, with the colour each leaves (about 20 s)
# FRAMES (scratchpad/frames): NAME.dff, NAME-dolphin.png, NAME-port.png, NAME.jpg with both and what differs, NAME.draws.txt, result.txt.
# PROGRAM: the port's program (the newest target/release/*-game). GAME (game), CODE (data/code): as the port is run. SETTINGS: lines of settings.ini.
# It needs gamescope, ImageMagick and ripgrep. Dolphin is not installed: the packages of Arch are unpacked in scratchpad/dolphin, without root.
set -euo pipefail
me=$(realpath "$0") root=$PWD
frames=$(realpath -m "${FRAMES:-scratchpad/frames}") place=$root/scratchpad/dolphin
usage() { sed -n '2,20p' "$me"; exit 2; }
program() {
    PROGRAM=${PROGRAM:-$(find target/release -maxdepth 1 -name '*-game' -type f -printf '%T@ %p\n' 2> /dev/null | sort -rn | head -n 1 | cut -d' ' -f2)}
    [ -x "$PROGRAM" ] || { echo "no program of the port in $root: build it, or say PROGRAM=" >&2; exit 1; }
    PROGRAM=$(realpath "$PROGRAM"); export PROGRAM
}
fetch_dolphin() {
    local new package lock
    mkdir -p "$place"; exec {lock}> "$place/lock"; flock "$lock"  # (several frames at once want it the first time)
    if [ ! -x "$place/usr/bin/dolphin-emu" ]; then
        new=$(mktemp -d "$root/scratchpad/dolphin.XXXX")
        (cd "$new" && pacman -Sp --nodeps --nodeps dolphin-emu enet sfml libspng miniupnpc | sed 'p; s/$/.sig/' | xargs -P5 -n1 curl -sSfLO)
        for package in "$new"/*.zst; do
            pacman-key --verify "$package.sig" "$package" > /dev/null 2>&1 || { echo "the signature of $(basename "$package") is not good" >&2; rm -r "$new"; exit 1; }
            bsdtar -xf "$package" -C "$new" usr
        done
        mv "$new/usr" "$place/"; rm -r "$new"
    fi
    exec {lock}>&-
}

case ${1:-} in
dolphin)
    [ $# = 3 ] || usage
    f=$(realpath "$2") out=$(realpath -m "$3"); mkdir -p "$root/scratchpad"; fetch_dolphin; cd "$place"
    u=$(mktemp -d "$PWD/u.XXXX"); trap 'rm -rf "$u"' EXIT; mkdir "$u/Config"
    # (ForceTrueColor off: with it Dolphin keeps the 16-bit copies in 24, and every glow is stronger than on the console.)
    printf '%s\n' '[Settings]' 'InternalResolution = 1' 'DumpFramesAsImages = True' 'DumpFormat = png' 'FrameDumpsResolutionType = 2' 'PNGCompressionLevel = 1' \
        '[Enhancements]' 'ForceTrueColor = False' > "$u/Config/GFX.ini"
    printf '%s\n' '[Core]' "GFXBackend = ${BACKEND:-Vulkan}" '[Interface]' 'ConfirmStop = False' '[Analytics]' 'PermissionAsked = True' 'Enabled = False' \
        '[AutoUpdate]' 'UpdateTrack =' '[DSP]' 'Backend = No Audio Output' '[Movie]' 'DumpFrames = True' 'DumpFramesSilent = True' '[Input]' 'BackgroundInput = True' > "$u/Config/Dolphin.ini"
    LD_LIBRARY_PATH=$PWD/usr/lib QT_QPA_PLATFORM=xcb SDL_AUDIO_DRIVER=dummy timeout 25 gamescope --backend headless -W 1280 -H 720 -- \
        timeout "${SECS:-8}" usr/bin/dolphin-emu -b -u "$u" -e "$f" > "$u/log.txt" 2>&1 || true
    last=$(find "$u/Dump/Frames" -name '*.png' 2> /dev/null | sort -V | tail -n 2 | head -n 1) || true
    [ -n "$last" ] || { echo "Dolphin drew nothing:"; tail -n 5 "$u/log.txt"; exit 1; } >&2
    cp "$last" "$out"; echo "$out" ;;
ours)
    [ $# = 3 ] || usage
    program; f=$(realpath "$2") out=$(realpath -m "$3"); mkdir -p "$place/cache"
    d=$(mktemp -d "$root/scratchpad/uno.XXXX"); trap 'rm -rf "$d"' EXIT
    # (Twice, as Dolphin goes round it: a screen inside the scene shows the picture before.)
    printf 'run 30\nplay %s %s\nplay %s %s\nexit\n' "$f" "$out" "$f" "$out" > "$d/orders"
    printf '%b' "${SETTINGS:-}" > "$d/settings.ini"
    ln -s "$(realpath "${CODE:-data/code}")" "$d/code"; ln -s "$place/cache" "$d/cache"; rm -f "$out"
    SDL_AUDIO_DRIVER=dummy timeout 25 gamescope --backend headless -W 1280 -H 720 -- \
        "$PROGRAM" --play --data "$d" --disc "${GAME:-game}" --orders "$d/orders" > "$d/log" 2>&1 || true
    [ -s "$out" ] || { echo "we drew nothing:"; tail -n 5 "$d/log"; exit 1; } >&2
    echo "$out" ;;
one)  # (compare's own)
    n=$2 a=$frames/$2-port.png b=$frames/$2-dolphin.png
    [ "$b" -nt "$frames/$n.dff" ] || "$me" dolphin "$frames/$n.dff" "$b" > /dev/null 2>&1 || { echo "9 9 $n nothing of Dolphin's"; exit; }
    [ -n "${DRAWN:-}" ] || rm -f "$a"
    [ -e "$a" ] || "$me" ours "$frames/$n.dff" "$a" > /dev/null 2>&1 || { echo "9 9 $n nothing of ours"; exit; }
    rm -rf "$frames/$n-port.draws"; size=$(magick identify -format '%wx%h!' "$a")
    # (Blurred: one draws the edges softer than the other.)
    diff=$(magick "$b" -resize "$size" -blur 0x3 \( "$a" -blur 0x3 \) -metric MAE -compare -format '%[distortion]' info: 2> /dev/null)
    magick "$b" -resize "$size" -blur 0x3 \( "$a" -blur 0x3 \) -compose difference -composite -depth 16 "$frames/$n-d.png"
    # The worst of its 40x24 squares, and where: a small fault does not show in the mean of the whole picture.
    peak=$(magick "$frames/$n-d.png" -colorspace Gray -scale '40x24!' -depth 16 txt:- |
        awk -F'[,: ()]+' 'NR>1 && $3+0>m {m=$3+0; x=$1; y=$2} END {printf "%.3f %d,%d", m/65535, x*32, y*30}')
    magick "$frames/$n-d.png" -evaluate multiply 4 "$frames/$n-d.png"  # (to be seen)
    montage -label "$n ours" "$a" -label Dolphin "$b" -label "differs $diff, most $peak" "$frames/$n-d.png" -resize '640x380!' -tile 3x -geometry +2+2 "$frames/$n.jpg"
    rm "$frames/$n-d.png"; echo "${peak% *} $diff $n ${peak#* }" ;;
compare)
    shift; program
    mapfile -t names < <(for name in "${@:-}"; do find "$frames" -maxdepth 1 -name "$name*.dff" -printf '%f\n'; done | sed 's/\.dff$//' | sort -u)
    [ ${#names[@]} != 0 ] || { echo "no frame of those in $frames" >&2; exit 1; }
    # (Fetched here if any wants it: what goes wrong is said, and once.)
    for name in "${names[@]}"; do [ "$frames/$name-dolphin.png" -nt "$frames/$name.dff" ] || { fetch_dolphin; break; }; done
    new=$(mktemp "$frames/result.XXXX"); trap 'rm -f "$new"' EXIT
    printf '%s\n' "${names[@]}" | xargs -P 4 -I{} "$me" one {} > "$new"
    sort -rg "$new" | sed -n '1,40p'  # (`head` would leave before `sort` is done, and that ends the script.)
    # The frames not asked for keep what they had (lines: worst, mean, name, place), and those that have moved are said.
    all=$frames/result.txt; touch "$all"
    awk 'NR == FNR {worst[$3] = $1; mean[$3] = $2; next}
        $3 in worst {far = $1 - worst[$3]; if (far > 0.002 || far < -0.002 || ($2 - mean[$3]) ^ 2 > 1e-7) print (far + ($2 - mean[$3]) > 0 ? "worse " : "better"), $3, worst[$3], "->", $1, "(mean", mean[$3], "->", $2 ")"}' "$all" "$new" | sort
    awk 'NR == FNR {seen[$3] = 1; print; next} !($3 in seen)' "$new" "$all" | sort -rg > "$new.all"; mv "$new.all" "$all" ;;
zoom)
    [ $# -ge 3 ] || usage
    s=${4:-160}; IFS=, read -r x y <<< "$3"; x=$((x + 16 - s / 2)) y=$((y + 15 - s / 2)); ((x >= 0)) || x=0; ((y >= 0)) || y=0
    a=(); for w in port dolphin; do a+=(\( "$frames/$2-$w.png" -resize '1280x720!' -crop "${s}x$s+$x+$y" +repage -scale 600x600 \)); done
    magick "${a[@]}" +append "$frames/zoom-$2.png"; echo "$frames/zoom-$2.png" ;;
at)  # (who's own: the point with every draw from N on left out)
    p=$frames/q/$4.png; WII_LEAVE_OUT=$4-$LAST "$me" ours "$frames/$2.dff" "$p" > /dev/null 2>&1 || exit 0
    rm -rf "${p%.png}.draws"; echo "$4 $(magick "$p" -resize '1280x720!' -format "%[pixel:p{$3}]" info:)" ;;
who)
    # The frame is drawn without any draw from one on, at 24 places at once, and again inside each stretch where the point changes.
    [ $# = 3 ] || usage
    program; name=$2 point=$3 q=$frames/q list=$frames/$2.draws.txt; rm -rf "$q"; mkdir -p "$q"
    "$me" ours "$frames/$name.dff" "$q/all.png" > /dev/null; mv "$q/all.draws/draws.txt" "$list"; rm -rf "$q/all.draws"
    # (Not the glow put over the whole picture at the end: without it nothing is seen.)
    last=$(awk '/^[0-9]+:/ {n=$1+0} /^   x / {full=/x \(0.0, 640.0\) y \(0.0, 480.0\)/}
        /^   textures/ && !done[n]++ {if (full && /copy/) {if (n!=glow+1) first=n; glow=n}} END {print first ? first-1 : n}' "$list")
    export LAST=$last; seen=$q/seen; : > "$seen"
    look() {
        # shellcheck disable=SC2094  # (it is read to the end before anything is written)
        sort -nu | while read -r n; do rg -q "^$n " "$seen" || echo "$n"; done | xargs -r -P 8 -I{} "$me" at "$name" "$point" {} >> "$seen"
        sort -no "$seen" "$seen"
    }
    seq 0 $((last / 24 + 1)) $((last + 1)) | look; echo $((last + 1)) | look
    for _ in 1 2 3; do
        awk '{c=$1; $1=""; if (NR>1 && $0!=was && c-at>1) {s=int((c-at)/8)+1; for (i=at+s;i<c;i+=s) print i} was=$0; at=c}' "$seen" | look
    done
    awk '{c=$1; $1=""; if (NR>1 && $0!=was) print (c-at>1 ? at "-" c-1 : at) " leaves" $0; was=$0; at=c}' "$seen" ;;
*) usage ;;
esac
