#!/bin/bash
# Prepare the two files of a GitHub release: the exe alone (updates) and the whole portable folder.
# publication.sh <new exe> <Zelda-portable.zip of the previous version> <empty or new output folder>
# The launcher and the licences come from the previous zip; nothing else is taken from a used folder.
set -euo pipefail
exe=$(realpath "$1"); before=$(realpath "$2"); out=$(realpath -m "$3")
repo=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out"
[ -z "$(ls -A "$out")" ] || { echo "Le dossier de sortie n'est pas vide : $out" >&2; exit 1; }
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
unzip -q "$before" -d "$work"
root="$work/Zelda portable"
[ -f "$root/OoT Remake Toolbox.exe" ] || { echo "Zip portable inattendu : $before" >&2; exit 1; }
cp "$exe" "$root/OoT Remake Toolbox.exe"
cp "$repo/CREDITS.md" "$repo/LICENCES-BIBLIOTHEQUES.txt" "$root/Licences/"
if ! grep -q "Mise à jour" "$root/LISEZ-MOI.txt"; then
  crlf=$(grep -c $'\r' "$root/LISEZ-MOI.txt" || true)
  sed -i '/^Aide et nouvelles versions/i Mise à jour : ferme la Toolbox et remplace seulement « OoT Remake Toolbox.exe ». Garde les\nautres dossiers : ils contiennent ton jeu, tes parties et tes réglages.\n' "$root/LISEZ-MOI.txt"
  [ "$crlf" = 0 ] || sed -i 's/\r*$/\r/' "$root/LISEZ-MOI.txt"
fi
# Never a file of the game, a key or a seed.
if find "$root" -type f | grep -iE '\.(nup|nx|nsp|xci|keys|aprmk|archipelago)$|/(data|Parties)/'; then echo "Fichier interdit dans le zip" >&2; exit 1; fi
(cd "$work" && zip -qrX "$out/Zelda-portable.zip" "Zelda portable")
# GitHub writes dots in place of the spaces of a file name: named that way from the start.
cp "$exe" "$out/OoT.Remake.Toolbox.exe"
(cd "$out" && sha256sum OoT.Remake.Toolbox.exe Zelda-portable.zip | tee SHA-256.txt)
