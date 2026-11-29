#!/usr/bin/env bash
set -Eeuo pipefail
[[ $# == 1 ]] || { printf 'Usage: %s install|uninstall|status\n' "$0" >&2; exit 2; }
[[ $(uname -s) == Linux ]] || { printf 'Linux desktop integration only.\n' >&2; exit 1; }
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
data=${XDG_DATA_HOME:-$HOME/.local/share}
[[ $data == /* ]] || data=$HOME/.local/share
managed=$data/certtally-desktop
entry=$data/applications/space.outer.certtally.desktop
marker=$managed/.certtally-managed
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
case "$data" in
    *$'\n'*|*$'\r'*|*$'\t'*|*'"'*|*'\'*|*'$'*|*'`'*|*'%'*|*' ' ) fail 'Unsupported special character or trailing space in data path.' ;;
esac
[[ ! -L $managed && ! -L $entry && ! -L $marker ]] || fail 'Refusing symbolic links at managed paths.'
owned() { [[ -f $marker && $(< "$marker") == 'CertTally desktop integration v1' ]]; }
entry_owned() { [[ -f $entry && ! -L $entry ]] && grep -Fxq 'X-CertTally-Managed=true' "$entry"; }
refresh() { if command -v update-desktop-database >/dev/null; then update-desktop-database "$data/applications" >/dev/null 2>&1 || true; fi; }
case "$1" in
    install)
        [[ -x $root/target/release/certtally && -f $root/src-tauri/icons/256x256.png ]] || fail 'Build CertTally first using scripts/check.sh.'
        [[ ! -e $managed ]] || owned || fail 'Existing launcher directory is not managed by CertTally.'
        [[ ! -e $entry ]] || entry_owned || fail 'Existing desktop entry is not managed by CertTally.'
        mkdir -p -- "$data/applications"
        created_managed=false
        temp=''
        desktop_temp=''
        cleanup_install() {
            if [[ -n $temp ]]; then
                rm -f -- "$temp/certtally" "$temp/certtally.png" "$temp/marker"
                rmdir -- "$temp" 2>/dev/null || true
            fi
            if [[ -n $desktop_temp ]]; then rm -f -- "$desktop_temp"; fi
            if [[ $created_managed == true ]]; then rmdir -- "$managed" 2>/dev/null || true; fi
        }
        trap cleanup_install EXIT
        if [[ ! -e $managed ]]; then
            mkdir -- "$managed"
            created_managed=true
        fi
        for path in "$managed/certtally" "$managed/certtally.png"; do
            [[ ! -L $path && ( ! -e $path || -f $path ) ]] || fail 'Unexpected file at managed path.'
        done
        temp=$(mktemp -d -- "$managed/.install.XXXXXXXX")
        desktop_temp=$(mktemp -- "$data/applications/.certtally.XXXXXXXX.desktop")
        install -m 755 -- "$root/target/release/certtally" "$temp/certtally"
        install -m 644 -- "$root/src-tauri/icons/256x256.png" "$temp/certtally.png"
        printf 'CertTally desktop integration v1\n' > "$temp/marker"
        printf '[Desktop Entry]\nType=Application\nName=CertTally\nComment=Local certification and continuing education manager\nExec="%s/certtally"\nIcon=%s/certtally.png\nTerminal=false\nCategories=Office;Education;\nStartupNotify=true\nStartupWMClass=space.outer.certtally\nX-CertTally-Managed=true\n' "$managed" "$managed" > "$desktop_temp"
        chmod 644 "$desktop_temp"
        if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$desktop_temp"; fi
        mv -Tf -- "$temp/marker" "$marker"
        mv -Tf -- "$temp/certtally" "$managed/certtally"
        mv -Tf -- "$temp/certtally.png" "$managed/certtally.png"
        mv -Tf -- "$desktop_temp" "$entry"
        refresh
        printf 'OK: desktop launcher installed.\n%s\n' "$entry"
        ;;
    uninstall)
        [[ ! -e $managed ]] || owned || fail 'Existing launcher directory is not managed by CertTally.'
        [[ ! -e $entry ]] || entry_owned || fail 'Existing desktop entry is not managed by CertTally.'
        if owned; then
            rm -f -- "$managed/certtally" "$managed/certtally.png" "$marker"
            rmdir -- "$managed" 2>/dev/null || true
        fi
        if entry_owned; then rm -f -- "$entry"; fi
        refresh
        printf 'OK: desktop launcher removed. Application data unchanged.\n'
        ;;
    status)
        if owned && entry_owned && [[ -x $managed/certtally && -f $managed/certtally.png ]]; then
            printf 'OK: desktop launcher installed.\n%s\n' "$entry"
        else
            printf 'Desktop launcher not installed or incomplete.\n'
            exit 1
        fi
        ;;
    *) printf 'Usage: %s install|uninstall|status\n' "$0" >&2; exit 2 ;;
esac
