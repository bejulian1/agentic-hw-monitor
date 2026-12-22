#!/usr/bin/env bash
# Måler sidene med tung grafikk (Kretskort, Skjema, PC-visning og RGB-lys):
# grafikkminne, prosessortid og antall tegnede bilder mens de er synlige,
# skjulte og i et minimert vindu, og hvor lenge retur tar. Planen er
# `RIGG_PLAN=ytelse` (skjermbilder_ytelse.rs). Den kontrollerer også at skjulte
# flater står stille, at grafikkminnet er sluppet, og at kameraet og valgene er
# de samme etterpå. Ved avvik (`YTELSE-FEIL`) slutter skriptet med kode 1.
#
# Kjører i en privat, hodeløs økt (scripts/okt.sh) med den simulerte kilden.
# Grafikkminnet per prosess leses med `nvidia-smi` (bare spørring) hvert 0,5 s.
#
# Bruk: RIGG_BIN=/mappe/med/binærene scripts/maal-3d.sh UTFIL
#   RIGG_YTELSE_STR=1440x900   størrelsen på vinduet
#   RIGG_YTELSE_RUNDER=20      bare 20 runder innom 3D-flatene: vokser minnet?
#   GSK_RENDERER=gl            en annen tegner enn standarden (cairo)
#   RIGG_YTELSE_BILDER=/mappe  behold bildene som tas etter retur
# Sammenlign bare kjøringer på samme maskin, i samme størrelse og med samme
# byggeprofil.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
out=$(realpath -m -- "${1:?utfil}")
bin=${RIGG_BIN:?mappen med binærene}
work=$(mktemp -d "$HOME/.cache/rigg-maal-3d.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
cat >"$work/runner.sh" <<'RUN'
set -u
"$RIGG_BIN/agentic-riggd" --grace-ms 600000 --backend sim 2>"$OKT_BASE/riggd.log" &
d=$!
sleep 4
RIGG_PLAN=ytelse RIGG_SKJERMBILDER="$RIGG_MAAL_DIR/bilder" timeout 600 "$RIGG_BIN/agentic-rigg" 2>"$RIGG_MAAL_DIR/rigg.log" &
w=$!
while [ -d "/proc/$w" ] && kill -0 "$w" 2>/dev/null; do
    # `timeout` er forelderen; appen er barnet dens.
    p=$(pgrep -P "$w" | head -1)
    [ -n "$p" ] && printf '%s %s\n' "${EPOCHREALTIME/[.,]/}" "$(nvidia-smi -q -x | python3 -I -c '
import sys, xml.etree.ElementTree as E
pid = sys.argv[1]
r = E.parse(sys.stdin)
print(next((p.findtext("used_memory").split()[0] for p in r.iter("process_info") if p.findtext("pid") == pid), "0"),
      next((g.text.split()[0] for g in r.iterfind("gpu/fb_memory_usage/used")), "0"))' "$p") $(awk '/^Rss:/ {print int($2/1024)}' "/proc/$p/smaps_rollup" 2>/dev/null)" >>"$RIGG_MAAL_DIR/minne.txt"
    sleep 0.5
done
wait "$w"
rc=$?
kill -TERM "$d" 2>/dev/null
wait "$d" 2>/dev/null
exit $rc
RUN
export RIGG_MAAL_DIR=$work
RIGG_BIN=$bin "$here/scripts/okt.sh" --bredde 1920x1080 -- bash "$work/runner.sh"
grep -vE "^YTELSE |^YTELSE-FEIL|^RIGG_" "$work/rigg.log" | head -20 >&2 || true
python3 -I - "$work" <<'PY' | tee "$out"
import re, sys
d = sys.argv[1]
mem = [tuple(map(int, l.split())) for l in open(d + "/minne.txt") if len(l.split()) == 4]
marks = []
for l in open(d + "/rigg.log"):
    m = re.match(r"YTELSE t=(\d+) cpu=([\d.]+) forste=(\S+) fase=(.*?)((?: \S+=\d+)*)\s*$", l)
    if m:
        marks.append((int(m[1]), float(m[2]), m[3], m[4], {k: int(v) for k, v in (x.rsplit("=", 1) for x in m[5].split())}))
if len(marks) < 2:
    sys.exit("Mangler målepunkter. Kontroller at RIGG_BIN støtter planen ytelse.")
print(f"{'fase':<34}{'VRAM MiB':>9}{'maks':>6}{'RSS':>6}{'CPU %':>8}  tegnet i perioden")
for a, b in zip(marks, marks[1:]):
    if b[3].startswith("retur/"):
        t = b[4]
        print(f"{b[3]:<34}første bilde etter {b[2]} ms (bygg {t.get('bygg', '-')} ms, opplasting {t.get('opplasting', '-')} ms)")
        continue
    after = b[3].startswith("etter/")
    if not a[3].endswith("/start") and not after:
        continue
    s = (b[0] - a[0]) / 1000
    at = [m for m in mem if a[0] <= m[0] / 1000 <= b[0]]
    v = sorted(m[1] for m in at) or [0]
    rss = sorted(m[3] for m in at) or [0]
    drawn = ", ".join(f"{k} {(n - a[4].get(k, 0)) / s:.1f}/s" for k, n in b[4].items() if k not in ("bygg", "opplasting") and n != a[4].get(k, 0)) or "ingenting"
    print(f"{b[3] if after else a[3][:-6]:<34}{v[len(v) // 2]:>9}{v[-1]:>6}{rss[len(rss) // 2]:>6}{(b[1] - a[1]) / 10 / s:>8.2f}  {drawn}")
PY
if [ -n "${RIGG_YTELSE_BILDER:-}" ]; then
    mkdir -p -- "$RIGG_YTELSE_BILDER"
    find "$work/bilder" -name '*.png' -exec cp -t "$RIGG_YTELSE_BILDER" -- {} +
fi
if grep "^YTELSE-FEIL" "$work/rigg.log" >&2; then exit 1; fi
