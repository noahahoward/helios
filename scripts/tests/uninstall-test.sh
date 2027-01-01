#!/bin/bash
# Tests uninstall.sh in a home of its own. What does not go by the home folder (the keychain, permissions, settings in memory, the
# processes of this Mac) is pretended, and written down, so this Mac's own Helios is never touched.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
work=$(cd "$(mktemp -d "${TMPDIR:-/tmp}/uninstall-test.XXXXXX")" && pwd -P)
trap 'kill $(cat "$work/pids" 2>/dev/null) 2>/dev/null; chmod -R u+w "$work"; rm -rf "$work"' EXIT
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.com
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }
id=io.github.noahahoward.helios

fake="$work/system"; mkdir -p "$fake"
pretend() { printf '#!/bin/bash\n%s\n' "$2" > "$fake/$1"; chmod +x "$fake/$1"; }
for name in security tccutil defaults; do pretend "$name" "echo \"$name \$*\" >> '$work/asked'"; done
pretend getconf "case \"\$1\" in DARWIN_USER_CACHE_DIR) echo '$work/cache/' ;; DARWIN_USER_TEMP_DIR) echo '$work/temp/' ;; esac"
# Only what this test has started is running on this Mac.
pretend ps "[ -s '$work/pids' ] || exit 0; exec /bin/ps -o pid=,comm= -p \"\$(tr '\n' , < '$work/pids' | sed 's/,\$//')\""
export PATH="$fake:/usr/bin:/bin:/usr/sbin:/sbin" HELIOS_SYSTEM_APPS="$work/system-apps"
# The sign and the space are there on purpose.
export HOME="$work/ho me+(1)"
support="$HOME/Library/Application Support/Helios"
remove() { /bin/bash "$root/uninstall.sh" "$@" 2>&1; }
all() { (cd "$work" && find "ho me+(1)" cache temp system-apps ! -type d 2>/dev/null | sort); }
put() { local path; for path in "$@"; do mkdir -p "$(dirname "$path")"; echo x > "$path"; done; }
app_of() {                                   # app_of <folder> <identifier> <version>
  mkdir -p "$1/Contents/MacOS"
  /usr/libexec/PlistBuddy -c "Add CFBundleIdentifier string $2" -c "Add CFBundleShortVersionString string $3" "$1/Contents/Info.plist" > /dev/null
  printf '#!/bin/bash\necho "app $3 $*" >> "%s"\n' "$work/asked" > "$1/Contents/MacOS/Helios"; sed -i '' "s/app \$3 /app $3 /" "$1/Contents/MacOS/Helios"
  chmod +x "$1/Contents/MacOS/Helios"
}
git init -q --initial-branch=main "$work/origin"; echo one > "$work/origin/file"; echo target > "$work/origin/.gitignore"
git -C "$work/origin" add . && git -C "$work/origin" commit -qm one
theirs=()
fresh() {                                    # everything Helios ever writes, and things of others beside it
  rm -rf "$HOME" "$work/cache" "$work/temp" "$work/system-apps" "$work/asked"; : > "$work/pids"; mkdir -p "$HOME" "$work/cache" "$work/temp"
  app_of "$HOME/Applications/Helios.app" "$id" 0.19.0
  mkdir -p "$HOME/.helios"; git clone -q "$work/origin" "$HOME/.helios/source"; git -C "$HOME/.helios/source" checkout -q --detach origin/main
  put "$HOME/.helios/source/target/release/much" "$support/Search/program" "$support/run/main.key" "$support/running.lock" "$support/signing.pass" \
    "$HOME/Library/Keychains/helios-signing.keychain-db" "$HOME/Library/Keychains/.fl2CCC384A" "$HOME/Library/Caches/$id/a" "$HOME/Library/Preferences/$id.plist" \
    "$HOME/Library/Saved Application State/$id.savedState/a" "$work/cache/$id/a" "$work/cache/$id.engine/a" "$work/temp/helios-update.Ab12Cd/version" "$work/temp/helios-uninstall.Ab12Cd"
  put "$support/settings.json" "$support/history.jsonl" "$support/actions.json" "$support/net.json" "$support/shortcuts.json" "$support/voiceprint.txt" "$support/logs/helios.log" "$support/Artifacts/task/a.txt" "$support/something new" \
    "$HOME/Library/Logs/DiagnosticReports/Helios-2027-01-01.ips" "$HOME/Library/Logs/DiagnosticReports/helios-guard-2027-01-01.ips" \
    "$HOME/Library/Application Support/CrashReporter/Helios_1.plist"
  put "$support/Models/maker/model.gguf"
  put "$HOME/.cache/huggingface/hub/model" "$HOME/.cargo/registry/a" "$HOME/Library/Caches/$id.other/a" "$HOME/Library/Application Support/Heliospheric/a" \
    "$HOME/Library/Logs/DiagnosticReports/helioscope-2027-01-01.ips" "$HOME/Library/Logs/DiagnosticReports/llama-server-2027-01-01.ips" "$work/cache/com.example/a" "$HOME/Applications/Other.app/a"
}
only_theirs=8

fresh; before=$(all)
out=$(remove --list --all); check "a list changes nothing" "$? $(all | cksum) $(cat "$work/asked" 2>/dev/null)" "0 $(cksum <<< "$before") "
check "and names all of it" "$(grep -c "Library\|\.helios\|Applications\|cache/\|temp/" <<< "$out")" 28
out=$(remove <<< n); check "no means no" "$? $(all | cksum) $(grep -c 'Nothing was removed' <<< "$out")" "0 $(cksum <<< "$before") 1"
out=$(remove < /dev/null); check "nobody there means no" "$? $(all | cksum)" "0 $(cksum <<< "$before")"

out=$(remove <<< $'y\ny\ny'); check "yes to everything leaves only what belongs to others" "$? $(all | wc -l | tr -d ' ')" "0 $only_theirs"
[ "$(all | wc -l | tr -d ' ')" = "$only_theirs" ] || all
check "no empty folder of Helios stays" "$(cd "$work" && find "ho me+(1)" cache temp -iname '*helios*' ! -iname '*helios.other' ! -iname 'helioscope*' ! -iname 'heliospheric' | wc -l | tr -d ' ')" 0
check "the keys, the permissions and the login list are asked for" "$(sort "$work/asked" | tr '\n' ';')" \
  "app 0.19.0 --leave-login;defaults delete $id;security delete-generic-password -s $id -a agents.always;security delete-generic-password -s $id -a outside.model;security delete-generic-password -s $id -a outside.search;tccutil reset All $id;"

fresh; out=$(remove <<< $'y\nn\nn'); check "data and models stay if that is wanted" "$? $(ls "$support" | tr '\n' ' ')" "0 Artifacts Models actions.json history.jsonl logs net.json settings.json shortcuts.json something new voiceprint.txt "
fresh; out=$(remove --yes); check "without questions they stay too" "$? $(ls "$support" | wc -l | tr -d ' ') $(grep -c 'put this folder into the Trash' <<< "$out")" "0 10 1"
fresh; out=$(remove --yes --models); check "only the models" "$? $(ls "$support" | grep -c Models) $([ -e "$support/history.jsonl" ] && echo history)" "0 0 history"
fresh; out=$(remove --yes --data); check "only the data" "$? $(ls "$support")" "0 Models"
out=$(remove --yes --all); check "the rest later" "$? $(all | wc -l | tr -d ' ')" "0 $only_theirs"
out=$(remove); check "a second time there is nothing" "$? $(grep -c 'nothing of Helios' <<< "$out")" "0 1"

# Somebody's work.
fresh; echo mine > "$HOME/.helios/source/mine"; out=$(remove --yes); check "a new file keeps the source" "$? $(cat "$HOME/.helios/source/mine") $(grep -c ' stays: ' <<< "$out")" "0 mine 1"
fresh; echo mine > "$HOME/.helios/source/file"; git -C "$HOME/.helios/source" stash -q; out=$(remove --yes); check "so does what was put aside" "$? $([ -d "$HOME/.helios/source" ] && echo there)" "0 there"
fresh; git -C "$HOME/.helios/source" commit -q --allow-empty -m mine; out=$(remove --yes); check "and a commit that is nowhere else" "$? $([ -d "$HOME/.helios/source" ] && echo there)" "0 there"
fresh; git -C "$HOME/.helios/source" checkout -q -b work; git -C "$HOME/.helios/source" commit -q --allow-empty -m mine; git -C "$HOME/.helios/source" checkout -q --detach origin/main
out=$(remove --yes); check "also on another branch" "$? $([ -d "$HOME/.helios/source" ] && echo there)" "0 there"
fresh; rm -rf "$HOME/Applications/Helios.app"; app_of "$HOME/Applications/Helios.app" com.example.other 1.0.0
out=$(remove --yes --all); check "another app of the same name stays, and is not started" "$? $([ -d "$HOME/Applications/Helios.app" ] && echo there) $(grep -c '^app' "$work/asked")" "0 there 0"

fresh; app_of "$work/system-apps/Helios.app" "$id" 0.18.1; out=$(remove --yes); check "both places, and an old one is not started" "$? $(ls "$work/system-apps") $(grep -c '^app 0.18' "$work/asked")" "0  0"

# Running copies. The stand-in is a real program with the right place.
# It says when it is ready. The first start of a new program takes macOS a while if the computer is busy, and until then every signal ends it.
runs() {
  mkdir -p "$(dirname "$1")"; cp "$work/stays" "$1"; rm -f "$work/ready"; "$1" "$2" "$work/ready" & echo $! >> "$work/pids"
  for _ in $(seq 200); do [ ! -e "$work/ready" ] || break; sleep 0.05; done
}
cat > "$work/stays.c" <<'C'
#include <fcntl.h>
#include <signal.h>
#include <string.h>
#include <unistd.h>
int main(int n, char **word) {
  if (n > 1 && !strcmp(word[1], "stubborn")) signal(SIGTERM, SIG_IGN);
  if (n > 2) { int file = open(word[2], O_CREAT | O_WRONLY, 0600); if (file >= 0) close(file); }
  for (int i = 0; i < 60; i++) sleep(1);
}
C
cc -o "$work/stays" "$work/stays.c"
fresh; runs "$HOME/Applications/Helios.app/Contents/MacOS/Helios" gentle; one=$(tail -1 "$work/pids")
out=$(HELIOS_KEEP_LOGIN=1 remove --yes); check "a running one is quit first" "$? $(kill -0 "$one" 2>/dev/null || echo ended) $([ -e "$HOME/Applications/Helios.app" ] || echo gone)" "0 ended gone"
fresh; rm -rf "$HOME/Applications/Helios.app"; app_of "$HOME/Applications/Helios.app" com.example.other 1.0.0
runs "$HOME/Applications/Helios.app/Contents/MacOS/Helios" gentle; one=$(tail -1 "$work/pids")
out=$(remove --yes); check "nor is it quit" "$? $(kill -0 "$one" 2>/dev/null && echo runs)" "0 runs"; kill "$one"; wait "$one" 2>/dev/null
fresh; runs "$HOME/Applications/Helios.app/Contents/MacOS/Helios" stubborn; one=$(tail -1 "$work/pids"); before=$(all)
out=$(HELIOS_PATIENCE=10 remove --yes --all); check "if it does not quit, nothing is removed" "$? $(all | cksum) $(grep -c 'did not quit' <<< "$out")" "1 $(cksum <<< "$before") 1"
kill -9 "$one"; wait "$one" 2>/dev/null
fresh; before=$(all); lockf -k "$support/running.lock" sleep 20 & lock=$!
for _ in $(seq 200); do [ -e "$support/running.lock" ] && ! lockf -k -s -t 0 "$support/running.lock" true && break; sleep 0.05; done
out=$(remove --yes --all); check "nor while a copy from another place runs" "$? $(all | cksum) $(grep -c 'Another copy' <<< "$out")" "1 $(cksum <<< "$before") 1"
pkill -P "$lock"; kill "$lock" 2>/dev/null; wait "$lock" 2>/dev/null

# From inside the app it deletes, as the README says.
fresh; mkdir -p "$HOME/Applications/Helios.app/Contents/Resources"; cp "$root/uninstall.sh" "$HOME/Applications/Helios.app/Contents/Resources/"
out=$(cd "$HOME/.helios/source" && "$HOME/Applications/Helios.app/Contents/Resources/uninstall.sh" --yes --all 2>&1); check "works from inside the app" "$? $(all | wc -l | tr -d ' ')" "0 $only_theirs"
fresh; chmod a-w "$HOME/Library/Keychains"; out=$(remove --yes); code=$?; chmod u+w "$HOME/Library/Keychains"; check "says what it could not remove" "$code $(grep -c '^LEFT' <<< "$out")" "1 2"
fresh; log="$work/temp/helios-uninstall.Zz99Yy"; echo now > "$log"; out=$(HELIOS_UNINSTALL_LOG="$log" remove --yes --all)
check "what is being written down is kept, an old one is not" "$? $(ls "$work/temp" | tr '\n' ' ')" "0 helios-uninstall.Zz99Yy "
out=$(remove --everything); check "an unknown word does nothing" "$?" 64

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
