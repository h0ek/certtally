#!/usr/bin/env bash
set -Eeuo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
fixture=$temp/fixture
mkdir -p "$fixture/scripts" "$fixture/target/release" "$fixture/src-tauri/icons" "$temp/data space/space.outer.certtally" "$temp/data space/certtally"
cp "$root/scripts/desktop.sh" "$fixture/scripts/"
cp "$root/src-tauri/icons/256x256.png" "$fixture/src-tauri/icons/"
printf '#!/usr/bin/env bash\nprintf "test binary\\n"\n' > "$fixture/target/release/certtally"
chmod +x "$fixture/target/release/certtally"
export XDG_DATA_HOME="$temp/data space"
export HOME="$temp/home"
mkdir -p "$HOME"
printf 'keep' > "$XDG_DATA_HOME/space.outer.certtally/data.db"
printf 'keep current' > "$XDG_DATA_HOME/certtally/data.db"
entry=$XDG_DATA_HOME/applications/space.outer.certtally.desktop
mkdir -p "$(dirname "$entry")"
printf 'unmanaged\n' > "$entry"
if "$fixture/scripts/desktop.sh" install; then exit 1; fi
[[ $(< "$entry") == unmanaged ]]
rm "$entry"
mkdir "$temp/failing-install"
printf '#!/usr/bin/env bash\nexit 42\n' > "$temp/failing-install/install"
chmod +x "$temp/failing-install/install"
if PATH="$temp/failing-install:$PATH" "$fixture/scripts/desktop.sh" install; then exit 1; fi
[[ ! -e $XDG_DATA_HOME/certtally-desktop && ! -e $entry ]]
"$fixture/scripts/desktop.sh" install
"$fixture/scripts/desktop.sh" status
grep -Fxq "Exec=\"$XDG_DATA_HOME/certtally-desktop/certtally\"" "$entry"
grep -Fxq "Icon=$XDG_DATA_HOME/certtally-desktop/certtally.png" "$entry"
"$fixture/scripts/desktop.sh" install
"$fixture/scripts/desktop.sh" uninstall
[[ ! -e $entry && ! -e $XDG_DATA_HOME/certtally-desktop ]]
[[ $(< "$XDG_DATA_HOME/space.outer.certtally/data.db") == keep ]]
[[ $(< "$XDG_DATA_HOME/certtally/data.db") == 'keep current' ]]
if "$fixture/scripts/desktop.sh" status; then exit 1; fi
ln -s "$temp" "$XDG_DATA_HOME/certtally-desktop"
if "$fixture/scripts/desktop.sh" install; then exit 1; fi
printf 'Desktop integration tests passed.\n'
