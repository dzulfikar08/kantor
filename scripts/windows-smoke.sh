#!/usr/bin/env bash
# windows-smoke.sh SETUP.exe PORTABLE.zip VERSION [SCREENSHOT.png]
#
# On a Windows runner (Git Bash): install Kantor silently with the installer,
# check what it registered, run the command line (kantor.com): a
# conversion, docs and slides builds, start the app and talk to it over MCP, take a screenshot, check
# the window title, that a file opened meanwhile becomes a tab and that every window's tabs come
# back after a kill, check the portable zip, try to
# uninstall while Kantor runs, then uninstall silently and check nothing is left.
set -euo pipefail
[ $# -ge 3 ] || { sed -n '2,9p' "$0" >&2; exit 2; }
setup="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
zip="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
version="$3"
shot="${4:-}"
root="$(cd "$(dirname "$0")/.." && pwd)"
export MSYS2_ARG_CONV_EXCL='*'

fail() { echo "::error::$*"; exit 1; }
expect_version() { # LABEL OUTPUT
  echo "$1: $2"
  case "$2" in "kantor ${version}"*) ;; *) fail "$1 does not report kantor ${version}" ;; esac
}

work="$(cygpath -u "$RUNNER_TEMP")/kantor-smoke"
rm -rf "$work"; mkdir -p "$work"
app="$(cygpath -u "$LOCALAPPDATA")/Programs/Kantor"

echo "── silent install"
"$setup" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- "/LOG=$(cygpath -w "$work/install.log")"
test -f "$app/kantor.exe" || { cat "$work/install.log" || true; fail "kantor.exe not in $app"; }
ls -l "$app"
test -f "$app/kantor.com" || fail "kantor.com missing"
test -f "$app/unins000.exe" || fail "no uninstaller"
test ! -e "$app/kantor-portable.txt" || fail "the portable marker was installed"
reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E4B1C52-8F0A-4C1E-9D7B-4B3A2F6C9E11}_is1' /v DisplayVersion
for ext in .xlsx .docx .pptx .csv .pub .wpd; do
  reg query "HKCU\\Software\\Classes\\${ext}\\OpenWithProgids" >/dev/null || fail "no Open with entry for ${ext}"
done
# "Open with", not a new default: the extension's own default value is untouched.
if reg query 'HKCU\Software\Classes\.xlsx' /ve 2>/dev/null | grep -q Kantor; then
  fail "the installer made Kantor the default for .xlsx"
fi
ls "$(cygpath -u "$APPDATA")/Microsoft/Windows/Start Menu/Programs/" | grep -i kantor || fail "no Start menu shortcut"

echo "── command line"
expect_version "kantor.com --version" "$("$app/kantor.com" --version)"
# The GUI-subsystem exe through a pipe, as the updater runs it.
expect_version "kantor.exe --version (piped)" "$("$app/kantor.exe" --version | cat)"
"$app/kantor.com" --help | head -3
cp "$root/tests/corpus/xlsx/01_formulas.xlsx" "$work/book.xlsx"
"$app/kantor.com" convert "$(cygpath -w "$work/book.xlsx")" "$(cygpath -w "$work/book.pdf")"
head -c 5 "$work/book.pdf" | grep -q '%PDF-' || fail "convert did not write a PDF"
"$app/kantor.com" convert "$(cygpath -w "$work/book.xlsx")" "$(cygpath -w "$work/book.csv")"
head -3 "$work/book.csv"
"$app/kantor.com" pdf --help | head -2
# The windowless subcommands are waited for, print to this console and pass
# their exit code on (kantor.com once opened them as the app, detached: no
# output, exit 0 at once, nothing written).
cli_writes() { # KANTOR.COM LABEL OUT -- ARGS…
  local com="$1" label="$2" out="$3"; shift 4
  rm -f "$out"
  "$com" "$@" || fail "$label exited $?"
  test -s "$out" || fail "$label wrote no $(basename "$out") (kantor.com did not wait for it?)"
}
cli_prints() { # KANTOR.COM LABEL ARGS…
  local com="$1" label="$2" text; shift 2
  text="$("$com" "$@")" || fail "$label exited $?"
  [ -n "$text" ] || fail "$label printed nothing (kantor.com did not wait for it?)"
  printf '%s\n' "$text" | head -3
}
cli_tools() { # KANTOR.COM
  local com="$1"
  cli_writes "$com" "docs build" "$work/doc.docx" -- docs build \
    "$(cygpath -w "$root/docs/examples/docs/proposal.json")" -o "$(cygpath -w "$work/doc.docx")" -f
  cli_prints "$com" "docs list" docs list "$(cygpath -w "$work/doc.docx")" --text
  cli_writes "$com" "slides build" "$work/deck.pptx" -- slides build \
    "$(cygpath -w "$root/docs/examples/slides/deck.json")" -o "$(cygpath -w "$work/deck.pptx")" -f
  cli_prints "$com" "slides list" slides list "$(cygpath -w "$work/deck.pptx")"
  cli_prints "$com" "sheets --help" sheets --help
}
cli_tools "$app/kantor.com"

echo "── the app, and MCP against it"
"$app/kantor.exe" &
pid=$!
run="$(cygpath -u "$LOCALAPPDATA")/Kantor/run"
for _ in $(seq 1 60); do
  ls "$run"/kantor-*.port >/dev/null 2>&1 && break
  sleep 1
done
ls -l "$run" || true
ls "$run"/kantor-*.port >/dev/null 2>&1 || fail "Kantor started no MCP endpoint within 60 s (did the window open?)"
sleep 3
if [ -n "$shot" ]; then
  powershell -NoProfile -Command "
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    \$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    \$img = New-Object System.Drawing.Bitmap \$b.Width, \$b.Height
    \$g = [System.Drawing.Graphics]::FromImage(\$img)
    \$g.CopyFromScreen(\$b.Location, [System.Drawing.Point]::Empty, \$b.Size)
    \$img.Save('$(cygpath -w "$shot")', [System.Drawing.Imaging.ImageFormat]::Png)
  " || echo "::warning::no screenshot"
fi
reply="$(printf '%s\n' \
  '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_documents","arguments":{}}}' \
  | "$app/kantor.com" mcp --no-launch)"
echo "$reply"
echo "$reply" | grep '"id":1' | grep -q '"isError":false' || fail "MCP list_documents failed against the running app"
stop_kantor() { # as a restart of the computer ends it: nothing is closed
  taskkill /IM kantor.exe /F || true
  for _ in $(seq 1 20); do
    tasklist /FI "IMAGENAME eq kantor.exe" | grep -qi kantor.exe || break
    sleep 1
  done
  rm -f "$run"/kantor-*.port
}
stop_kantor
wait "$pid" 2>/dev/null || true

echo "── window title, and the tabs of two windows after a kill"
open_list() { # what the newest window has open, over MCP
  printf '%s\n' \
    '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
    '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
    '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_documents","arguments":{}}}' \
    | "$app/kantor.com" mcp --no-launch | grep '"id":1' || true
}
wait_windows() { # COUNT: that many running Kantors have their endpoint
  for _ in $(seq 1 60); do
    [ "$(ls "$run"/kantor-*.port 2>/dev/null | wc -l)" -ge "$1" ] && return
    sleep 1
  done
  fail "$1 Kantor window(s) did not open within 60 s"
}
"$app/kantor.exe" "$(cygpath -w "$work/book.xlsx")" "$(cygpath -w "$work/doc.docx")" "$(cygpath -w "$work/deck.pptx")" &
wait_windows 1
# Until the workbook, opened first, has long finished loading behind the others.
sleep 10
title="$(powershell -NoProfile -Command "(Get-Process kantor | Where-Object MainWindowTitle | Select-Object -First 1).MainWindowTitle" | tr -d '\r')"
echo "title: $title"
case "$title" in *deck.pptx*) ;; *) fail "deck.pptx is in front, but the window is called '$title'" ;; esac
# A file opened now goes to a tab of that window, and its own process ends.
timeout 60 "$app/kantor.exe" "$(cygpath -w "$work/book.pdf")" \
  || fail "opening a file while Kantor runs did not hand it over (exit $?)"
sleep 5
[ "$(ls "$run"/kantor-*.port | wc -l)" -eq 1 ] || fail "a file opened while Kantor runs got a window of its own"
case "$(open_list)" in *book.pdf*) ;; *) fail "a file opened while Kantor runs is not in its tabs" ;; esac
"$app/kantor.exe" --new-window "$(cygpath -w "$work/book.csv")" &
wait_windows 2
sleep 5
stop_kantor
"$app/kantor.exe" &
wait_windows 1
sleep 5
restored="$(open_list)"
echo "$restored"
for f in book.xlsx doc.docx deck.pptx book.pdf book.csv; do
  case "$restored" in *"$f"*) ;; *) fail "$f did not come back after Kantor was killed with two windows open" ;; esac
done

echo "── silent uninstall while Kantor runs: refused, nothing removed"
uninstall_key='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E4B1C52-8F0A-4C1E-9D7B-4B3A2F6C9E11}_is1'
code=0
"$app/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/LOG=$(cygpath -w "$work/uninstall-running.log")" || code=$?
echo "exit code $code"
sleep 3
tail -5 "$work/uninstall-running.log" || true
[ "$code" -ne 0 ] || fail "uninstalling a running Kantor reported success"
for f in kantor.exe kantor.com unins000.exe unins000.dat; do
  test -f "$app/$f" || fail "$f was removed although Kantor is running"
done
reg query "$uninstall_key" /v DisplayVersion >/dev/null || fail "the uninstall entry was removed although Kantor is running"
tasklist /FI "IMAGENAME eq kantor.exe" | grep -qi kantor.exe || fail "the uninstaller ended the running Kantor"

echo "── silent update while another window is open"
# As the in-app updater runs it (its own process has quit by then).
"$setup" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCANCEL /SP- /WAITPID=0 "/LOG=$(cygpath -w "$work/update.log")" \
  || { tail -20 "$work/update.log"; fail "the silent update exited $?"; }
expect_version "kantor.com --version after the update" "$("$app/kantor.com" --version)"
stop_kantor

echo "── portable zip"
mkdir -p "$work/portable"
7z x -y "-o$(cygpath -w "$work/portable")" "$(cygpath -w "$zip")" >/dev/null
ls -l "$work/portable"
test -f "$work/portable/kantor-portable.txt" || fail "no portable marker in the zip"
expect_version "portable kantor.com --version" "$("$work/portable/kantor.com" --version)"
cli_tools "$work/portable/kantor.com"

echo "── silent uninstall"
"$app/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
# The uninstaller runs from a temporary copy and returns at once.
for _ in $(seq 1 60); do
  [ -e "$app/kantor.exe" ] || break
  sleep 1
done
[ ! -e "$app/kantor.exe" ] || fail "kantor.exe still installed after uninstall"
if reg query 'HKCU\Software\Classes\.xlsx\OpenWithProgids' /v Kantor.Sheet >/dev/null 2>&1; then
  fail "the Open with entry outlived the uninstall"
fi
if reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E4B1C52-8F0A-4C1E-9D7B-4B3A2F6C9E11}_is1' >/dev/null 2>&1; then
  fail "the uninstall entry outlived the uninstall"
fi
echo "Windows smoke test passed"
