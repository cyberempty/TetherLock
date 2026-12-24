#!/bin/bash
# End-to-end monitor test under Wine with a simulated key.
# Usage: scripts/test-protection-states-windows.sh <exe built with --features simulate>
set -u
EXE=$(realpath "$1"); W=$(mktemp -d); cp "$EXE" "$W/app.exe"; mkdir -p "$W/data"; cd "$W"
export WINEDEBUG=-all
fail=0
db() { python3 -I - "$W/data/tetherlock.db" "$@" <<'P'
import sqlite3, sys, json
c = sqlite3.connect(sys.argv[1], timeout=5); cmd = sys.argv[2]
if cmd == "put":
    c.execute("INSERT OR REPLACE INTO kv VALUES(?,?)", (sys.argv[3], sys.argv[4])); c.commit()
elif cmd == "get":
    r = c.execute("SELECT value FROM kv WHERE key=?", (sys.argv[3],)).fetchone(); print(r[0] if r else "")
elif cmd == "state":
    r = c.execute("SELECT value FROM kv WHERE key='status'").fetchone(); print(json.loads(r[0])["state"] if r else "")
elif cmd == "events":
    for r in c.execute("SELECT kind,detail FROM events ORDER BY id"): print("   ", *r)
P
}
expect() { sleep "${2:-3}"; s=$(db state); if [ "$s" = "$1" ]; then echo "OK   state: $s"; else echo "FAIL expected '$1', got '$s'"; fail=1; fi; }
DEV='{"vendor":"Sim","product":"Key","serial":"SIM123","vid":1,"pid":2,"capacity":1000,"instance_id":"USB\\VID_0001&PID_0002\\SIM123","removable":true,"volumes":[]}'
plug() { echo "[$DEV]" > data/sim.json; }
unplug() { echo "[]" > data/sim.json; }

unplug
wine app.exe --monitor >/dev/null 2>&1 &
for i in $(seq 60); do [ -f data/tetherlock.db ] && [ -n "$(db state 2>/dev/null)" ] && break; sleep 1; done
expect "Disarmed" 1
db put registration "{\"device\":$DEV,\"token\":\"t\",\"registered_at\":\"test\"}"
db put config '{"armed":true,"action":"Lock","delay_secs":0}'
expect "Waiting for key"
plug;   expect "Protected"
unplug; expect "Action executed"
plug;   expect "Protected"
db put config '{"armed":true,"action":"Lock","delay_secs":8}'
unplug; expect "Countdown" 2
plug;   expect "Protected" 2
unplug; expect "Action executed" 11
db put config '{"armed":true,"action":"Lock","auto_rearm":false}'
plug;   expect "Disarmed"
# unauthorized command: must not run
db put config '{"armed":true,"action":"Command","command":"echo x> executed.txt"}'
expect "Protected"; unplug; expect "Action executed"
if [ -f executed.txt ]; then echo "FAIL unauthorized command ran"; fail=1; else echo "OK   unauthorized command refused"; fi
db put stop_requested true; sleep 4
[ "$(db get clean_exit)" = "true" ] && echo "OK   clean stop" || { echo "FAIL stop"; fail=1; }
echo "Event log:"; db events
wineserver -k 2>/dev/null
rm -rf "$W"
exit $fail
