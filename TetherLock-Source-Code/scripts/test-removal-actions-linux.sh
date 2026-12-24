#!/bin/bash
# Removes a simulated key once per action. loginctl, systemctl and busctl are
# replaced with scripts that only record how they were called.
# Usage: scripts/test-removal-actions-linux.sh <binary built with --features simulate>
set -u
EXE=$(realpath "$1"); T=$(mktemp -d); mkdir "$T/bin" "$T/home"
for tool in loginctl systemctl busctl logger notify-send; do
    printf '#!/bin/sh\necho "%s $*" >> "$CALLS"\ncase "%s" in busctl) echo "s \\"$HIBERNATE\\"";; esac\ncase "$*" in *"$FAIL"*) echo "denied" >&2; exit 1;; esac\n' $tool $tool > "$T/bin/$tool"
    chmod +x "$T/bin/$tool"
done
export PATH="$T/bin:$PATH" HOME="$T/home"; unset XDG_SESSION_ID
DEV='{"vendor":"Sim","product":"Key","serial":"SIM123","vid":1,"pid":2,"capacity":1000,"instance_id":"sim-1","removable":true,"volumes":[]}'
failed=0
run() { # name action hibernate-answer failing-call expected-calls
    W="$T/$1"; mkdir -p "$W/data"; cp "$EXE" "$W/app"; echo "[$DEV]" > "$W/data/sim.json"
    export CALLS="$W/calls" HIBERNATE="$3" FAIL="$4"; : > "$CALLS"
    python3 -I - "$W/data/tetherlock.db" "$2" "$DEV" <<'P'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("CREATE TABLE kv(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
c.execute("INSERT INTO kv VALUES('registration', ?)", ('{"device":%s,"token":"t","registered_at":"test"}' % sys.argv[3],))
c.execute("INSERT INTO kv VALUES('config', ?)", ('{"armed":true,"action":"%s"}' % sys.argv[2],))
c.commit()
P
    "$W/app" --monitor & local pid=$!
    sleep 2; echo "[]" > "$W/data/sim.json"; sleep "$([[ $2 == Shutdown || $2 == Restart ]] && echo 34 || echo 3)"
    kill $pid 2>/dev/null; wait $pid 2>/dev/null
    local got; got=$(grep -E '^(loginctl|systemctl)' "$CALLS" | grep -v is-system-running | sed 's/--no-ask-password //' | paste -sd ';')
    if [[ $got == "$5" ]]; then echo "OK   $1: $got"; else echo "FAIL $1: got '$got', expected '$5'"; failed=1; fi
}
L="loginctl lock-session"
run Lock Lock yes NONE "$L"
run Sleep Sleep yes NONE "$L;systemctl suspend"
run Hibernate Hibernate yes NONE "$L;systemctl hibernate"
run HibernateOff Hibernate no NONE "$L"
# The fake computer stays on, so both count as "not started" and lock.
run Shutdown Shutdown yes NONE "systemctl poweroff;$L"
run Restart Restart yes NONE "systemctl reboot;$L"
run RestartDenied Restart yes reboot "systemctl reboot;$L"
rm -rf "$T"
exit $failed
