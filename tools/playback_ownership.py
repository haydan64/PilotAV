"""Exercise real console prompts and durable ownership on loopback only."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.request import Request, urlopen

suffix = ".exe" if os.name == "nt" else ""
show = "target/debug/pilotav-show" + suffix
play = "target/debug/pilotav-playback" + suffix


def wait(check):
    for _ in range(100):
        if check():
            return
        time.sleep(.08)
    raise AssertionError("Timed out: " + str(check))


def stop(p):
    p.terminate()
    p.wait(timeout=5)


with tempfile.TemporaryDirectory(dir="target") as tmp:
    folder = str(Path(tmp).resolve())
    env = {k: v for k, v in os.environ.items() if not k.startswith("PILOTAV_")}
    env.update(LOCALAPPDATA=folder, XDG_STATE_HOME=folder, PILOTAV_CACHE=folder+"/cache",
               PILOTAV_PLAYBACK_PORT="0", PILOTAV_OPERATOR="operator-test",
               PILOTAV_TEST_HEADLESS="1", PILOTAV_TEST_LOOPBACK="1", PILOTAV_DEST="127.0.0.1", PILOTAV_OBS_ADDR="127.0.0.1:0")
    processes = []
    owner = Path(folder, "PilotAV/Playback/owner.json")

    def server(name, addr="127.0.0.1:0"):
        p = subprocess.Popen([show], env=dict(env, PILOTAV_BIND=addr, PILOTAV_DATA=folder+"/"+name),
                             stdout=subprocess.PIPE, text=True)
        processes.append(p)
        url = p.stdout.readline().split()[1]
        token = ""

        def api(route="playback/link", data=None):
            body = None if data is None else json.dumps(data).encode()
            req = Request(url+"/"+route, body, {"Content-Type": "application/json", "Authorization": token})
            with urlopen(req, timeout=4) as response:
                return json.load(response)

        token = api("login", dict(user="operator", password="operator-test"))["token"]
        return p, url.split("//")[1], api

    def player(addr, manual=False):
        p = subprocess.Popen([play], env=env if manual else dict(env, PILOTAV_SHOW=addr),
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        processes.append(p)
        if manual:
            time.sleep(.65)
            api_a(data=dict(invite="127.0.0.1"))
        return p

    def claim(api):
        wait(lambda: any(not d["claimed"] for d in api()))
        d = next(d for d in api() if not d["claimed"])
        api(data=dict(handle=d["handle"], claim=True, output="Lobby"))
        wait(owner.exists)
        return d["handle"]

    try:
        a, first, api_a = server("first")
        b, second, api_b = server("second")
        p = player(first, manual=True)
        handle = claim(api_a)
        config = api_a()[0]["config"]
        config["grace"] = 5
        config["outputs"][0].update(width=854, height=480, volume=0)
        api_a(data=dict(handle=handle, output="Lobby", config=config))
        assert not api_a()[0]["active"]
        api_a(data=dict(handle=handle, run=True))
        try:
            wait(lambda: (api_a()[0]["report"]["renderer"] or {}).get("running"))
        finally:
            api_a(data=dict(handle=handle,run=False))
            wait(lambda: not api_a()[0]["report"]["outputs"])
        print("Managed headless browser launched and stopped by Show Engine")
        stop(p)
        stop(a)
        a, _, api_a = server("first", first)
        assert api_a()[0]["output"] == "Lobby" and api_a()[0]["config"]["grace"] == 5 and not api_a()[0]["active"]
        denied = player(second)
        assert denied.wait(timeout=4) != 0 and not api_b()
        p = player(first)
        wait(lambda: api_a()[0]["online"])
        stop(p)
        api_a(data=dict(handle=handle, remove=True))
        assert owner.exists()
        p = player(first)
        wait(lambda: not owner.exists())
        stop(p)
        p = player(second)
        claim(api_b)
        stop(p)
        subprocess.run([play, "--reset"], check=True, env=env)
        assert not owner.exists()
        p = player(first)
        claim(api_a)
        print("Invitation, output settings, ownership across restarts, refusal, offline release and local reset passed")
    finally:
        for process in processes:
            if process.poll() is None:
                stop(process)
