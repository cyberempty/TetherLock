#!/bin/bash
# Removes a simulated key once per action and shows which Windows calls the
# real executable makes. Lock, shutdown and so on are Wine's implementations.
# Usage: scripts/test-removal-actions-windows.sh <exe built with --features simulate>
set -u
EXE=$(realpath "$1"); WINE=$(command -v wine64 || echo /usr/lib/wine/wine64)
T=$(mktemp -d); export WINEPREFIX="$T/prefix" WINEDEBUG=-all
"$WINE" reg add 'HKCU\Software\Wine\Debug' /v RelayInclude /d 'user32.LockWorkStation;user32.ExitWindowsEx;powrprof.SetSuspendState;powrprof.IsPwrHibernateAllowed' /f >/dev/null 2>&1
DEV='{"vendor":"Sim","product":"Key","serial":"SIM123","vid":1,"pid":2,"capacity":1000,"instance_id":"USB\\VID_0001&PID_0002\\SIM123","removable":true,"volumes":[]}'
for action in Lock Sleep Hibernate Shutdown Restart Command; do
    wineserver -k 2>/dev/null; sleep 1
    W="$T/$action"; mkdir -p "$W/data"; cp "$EXE" "$W/app.exe"; cd "$W"
    echo "[$DEV]" > data/sim.json
    python3 -I - "$action" "$DEV" <<'P'
import sqlite3, sys
c = sqlite3.connect("data/tetherlock.db")
c.execute("CREATE TABLE kv(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
c.execute("INSERT INTO kv VALUES('registration', ?)", ('{"device":%s,"token":"t","registered_at":"test"}' % sys.argv[2],))
c.execute("INSERT INTO kv VALUES('config', ?)", ('{"armed":true,"action":"%s","command":"echo x> executed.txt"}' % sys.argv[1],))
c.commit()
P
    WINEDEBUG=-all,+relay "$WINE" app.exe --monitor > relay.log 2>&1 &
    for i in $(seq 90); do grep -qs Armed <(python3 -I -c "import sqlite3;print(sqlite3.connect('data/tetherlock.db').execute('select detail from events').fetchall())" 2>/dev/null) && break; sleep 1; done
    echo "[]" > data/sim.json; sleep $([[ $action == Shutdown || $action == Restart ]] && echo 45 || echo 10)
    echo "=== $action"
    echo "  Windows calls:"; grep -E "Call (user32\.(LockWorkStation|ExitWindowsEx)|powrprof\.)" relay.log | sed -E 's/.*Call /    /; s/ ret=.*//' 
    echo "  Event log:"; python3 -I -c 'import sqlite3
for k,d in sqlite3.connect("data/tetherlock.db").execute("SELECT kind,detail FROM events ORDER BY id"): print("   ",k,d)'
    cd "$T"
done
wineserver -k 2>/dev/null; rm -rf "$T"
