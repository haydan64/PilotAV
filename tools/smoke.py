"""Run built Show Engine processes against isolated storage and loopback UDP."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
from urllib.request import Request, urlopen
from urllib.error import HTTPError
import zipfile


def run(protocol, port, multicast=False):
    with tempfile.TemporaryDirectory() as folder, socket.socket(type=socket.SOCK_DGRAM) as udp:
        if multicast:
            udp.bind(("0.0.0.0", port))
            group = socket.inet_aton("239.255.1.44") + socket.inet_aton("127.0.0.1")
            udp.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, group)
        else:
            udp.bind(("127.0.0.1", port))
        udp.settimeout(.15)
        exe = Path("target/debug/pilotav-show" + (".exe" if os.name == "nt" else ""))
        env = {k: v for k, v in os.environ.items() if not k.startswith("PILOTAV_")}
        env.update(PILOTAV_OBS_ADDR="127.0.0.1:0", PILOTAV_DATA=folder, PILOTAV_BIND="127.0.0.1:0",
                   PILOTAV_OPERATOR="operator-test", PILOTAV_VIEWER="viewer-test-123",
                   PILOTAV_DEST="127.0.0.1", PILOTAV_PROTOCOL=protocol)
        if multicast:
            del env["PILOTAV_DEST"]
            Path(folder, "network.json").write_text(json.dumps(dict(
                interface="127.0.0.1", subnet="127.0.0.0/8", destination="multicast"
            )), encoding="utf8")
        proc = subprocess.Popen([exe], env=env, stdout=subprocess.PIPE, text=True)
        try:
            url = proc.stdout.readline().split()[1]
            key = ""

            def request(path, data=None, status=200, headers=None):
                req = Request(url + "/" + path, None if data is None else json.dumps(data).encode(),
                              {"Content-Type": "application/json", "Authorization": key, **(headers or {})})
                try:
                    with urlopen(req, timeout=3) as response:
                        assert status == response.status
                        return json.load(response)
                except HTTPError as e:
                    assert e.code == status, (e.code, e.read())

            def edit(op, status=200, selection=None, **fields):
                rev = request("state")["rev"]
                return request("action", dict(rev=rev, sheet="Main", selection=selection or [],
                                              action=dict(op=op, **fields)), status)

            request("state", status=401)
            key = request("login", dict(user="viewer", password="viewer-test-123"))["token"]
            request("files", status=403)
            edit("arm", status=403, enable=True)
            edit("obs", status=403, index=0)
            edit("preview", status=403,index=0)
            edit("locate", enable=True, status=403, id=21)
            edit("labelFixtures", ids=[21], label="Blocked", status=403)
            request("obs/scenes",status=403)
            request("obs/sources", dict(scene="Intro"), status=403)
            edit("magic", status=403, layout=dict(name="Test", items=[]))
            key = request("login", dict(user="operator", password="operator-test"))["token"]
            edit("patch", first=21, count=8, fixture=dict(label="Front", profile="RGB", universe=1, address=1))
            request("action", dict(rev=1, action=dict(op="arm", enable=True)), 409)
            edit("group", id=1, members="21 Thru 28")
            edit("group", id=2, members="22 + 21", name="Stage", create=True)
            edit("group", id=2, members="23", name="Duplicate", create=True,status=400)
            edit("group", id=2, members="24 + 21 + 22", name="Stage front", create=False)
            edit("group", id=2, members="999", name="Invalid",create=False,status=400)
            assert request("resolve",dict(expression="Group 2",selection=[]))["ids"]==[24,21,22]
            edit("command", line="Group 1 At 75")
            if protocol=="sacn" and not multicast:
                before=request("state")
                edit("locate", enable=True, id=21)
                edit("labelFixtures", ids=[21], label="Front")
                time.sleep(.3)
                flash=request("state")
                assert flash["locating"]==21 and flash["dmx"]["1"][:6]==[255]*3+[191]*3
                assert flash["show"]==before["show"] and not flash["armed"]
                edit("command", line="21 At 30")
                # Observe two complete pulses while playback is stopped.
                for expected in [0, 255, 0, 255]:
                    deadline=time.monotonic()+1.2
                    while True:
                        held=request("state")
                        assert held["locating"]==21 and held["dmx"]["1"][3:6]==[191]*3
                        if held["dmx"]["1"][:3]==[expected]*3:
                            break
                        assert time.monotonic()<deadline, "Locate stopped flashing"
                        time.sleep(.05)
                edit("locate", enable=True, id=22)
                edit("locate", enable=False, id=21)
                assert request("state")["locating"]==22
                edit("locate", enable=False, id=22)
                assert request("state")["locating"] is None
                edit("locate", enable=True, id=21)
                edit("arm",enable=False)
                after=request("state")
                assert after["locating"] is None and after["values"]["21"]["intensity"]==30
                edit("command", line="21 At 75")
            request("action", dict(rev=request("state")["rev"], sheet="Main", selection=[21],
                                   action=dict(op="command", line="Record 1")))
            edit("command", line="Go 1")
            edit("blind", number=1, id=21, values=dict(intensity=10, red=100, green=100, blue=100))
            assert request("state")["values"]["21"]["intensity"] == 75
            edit("command", line="Go 1")
            assert request("state")["values"]["21"]["intensity"] == 10
            edit("command", line="Group 1 At 75")
            edit("editPatch", selection=[22, 21], edit=dict(mode="duplicate", first=40,
                                                          universe=2, address=510, wrap=True))
            patch = request("state")["show"]["patch"]["fixtures"]
            assert patch["41"]["universe"] == 3 and patch["41"]["address"] == 1
            edit("editPatch", selection=[41, 21], edit=dict(mode="remove"), status=400)
            edit("editPatch", selection=[40, 41], edit=dict(mode="remove"))
            tile = dict(kind="fixture", id=21, label="", x=-12034.5, y=21000, w=80, h=48, color="#123abc")
            layout = dict(name="Rig", items=[tile, dict(tile, kind="colorPalette", id=1,
                                                       levels={"21": dict(red=12.5, blue=100)}),
                dict(tile,kind="group",id=2),dict(tile,kind="groupFader",id=2)])
            edit("magic", layout=layout)
            edit("magic", layout=layout, status=400)
            edit("magic", index=0, layout=dict(name="Rig", items=[dict(tile, id=999)]), status=400)
            edit("magicColor", index=0, item=1, selection=[21, 22])
            manual = request("state")["show"]["manual"]
            assert manual["21"]["red"] == 12.5 and "red" not in manual["22"]
            # Restore white before checking the existing 75% neutral DMX frame.
            edit("command", line="21 Set red 100")
            edit("magic", layout=dict(name="Other", items=[]))
            edit("magic", index=1, layout=None)
            edit("parameter", name="intensity", value=75, selection=[21, 22])
            edit("parameter", name="tilt", value=45, selection=[21], status=400)
            edit("timeline", name="Act")
            assert request("state")["obs"]["timeline"] is None
            edit("obs", index=0, status=400)
            edit("obsTrack", index=0, track=dict(start=-1), status=400)
            request("obs/scenes",status=502)
            request("obs/sources", dict(scene="Intro"), status=502)
            source = dict(container="Intro", item=2, source="Video", keys={
                "visible": [dict(time=0, value=100, curve="Hold")],
                "volume": [dict(time=1, value=40, curve="Smooth")]})
            scenes = [dict(start=8, scene="Intro", sources=[source]), dict(start=16, scene="Video")]
            for param, value in [("visible", 23), ("volume", 110), ("unknown", 0)]:
                invalid = dict(source, keys={param: [dict(time=0, value=value, curve="Hold")]})
                edit("obsTrack", index=0, track=dict(start=0, clips=[
                    dict(start=0, scene="Intro", sources=[invalid])]), status=400)
            edit("obsTrack", index=0, track=dict(start=2.5, clips=scenes[::-1]),status=400)
            edit("obsTrack", index=0, track=dict(start=2.5, clips=[scenes[0]]*2),status=400)
            edit("obsTrack", index=0, track=dict(start=2.5, clips=scenes))
            edit("obs", index=0)
            edit("obsTrack", index=0, track=None)
            assert request("state")["obs"]["timeline"] is None
            edit("undo")
            edit("obs", index=0)
            edit("transport", index=0, mode="play")
            time.sleep(.12)
            synced = request("state")
            assert synced["obs"]["timeline"] == "Act" and not synced["armed"]
            assert synced["positions"][0] > 0
            edit("transport", index=0, mode="stop")
            edit("arm", enable=False)
            assert request("state")["obs"]["timeline"] is None
            assert request("resolve", dict(expression="23 + 21 Thru 22", selection=[]))["ids"] == [23, 21, 22]
            edit("tracks", index=0, targets=["21","999"], obs=False, status=400)
            assert not request("state")["show"]["timelines"][0]["tracks"]
            edit("tracks", index=0, targets=["23","21","22"], obs=False)
            assert [t["target"] for t in request("state")["show"]["timelines"][0]["tracks"]] == ["23","21","22"]
            edit("undo")
            assert not request("state")["show"]["timelines"][0]["tracks"]
            edit("tracks", index=0, targets=["Group 2","GROUP 02+21 - group 1+Group 2"],obs=False)
            edit("undo")
            edit("group",id=1,previous=2,create=False,members="24 + 21 + 22",status=400)
            assert request("state")["show"]["patch"]["groups"]["2"]==[24,21,22]
            edit("group",id=40,previous=2,create=False,members="24 + 21 + 22")
            edit("redo")
            renamed=request("state")["show"]
            assert [t["target"] for t in renamed["timelines"][0]["tracks"]]==["Group 40","GROUP 40+21 - group 1+Group 40"]
            assert [item["id"] for item in renamed["magic"][0]["items"]]==[21,1,40,40]
            assert renamed["patch"]["group_names"]=={"40":"Stage front"}
            edit("group",id=2,previous=40,create=False,members="Group 40")
            edit("undo")
            edit("track", index=0, target="Group 1")
            edit("clip", index=0, track=0, clip=dict(start=0, length=10, offset=0, keys={
                "intensity": [dict(time=0, value=20, curve="Linear"), dict(time=10, value=100, curve="Hold")]}))
            def tracks():
                return request("state")["show"]["timelines"][0]["tracks"]

            def track_edit(mode, track=0, status=200, **kwargs):
                edit("editTrack", index=0, track=track, status=status, edit=dict(mode=mode, **kwargs))

            original = tracks()
            edit("transport",index=0,mode="seek",position=5)
            baseline=request("state")
            edit("preview",index=0)
            preview=request("state")
            assert preview["preview"] and not preview["playing"][0]
            assert preview["values"]["21"]["intensity"]==60 and preview["show"]==baseline["show"]
            edit("transport",index=0,mode="seek",position=2.5)
            assert request("state")["values"]["21"]["intensity"]==40
            edit("preview",index=None)
            assert request("state")["dmx"]==baseline["dmx"]
            markers=[dict(time=0,number=0,pause=True,repeat=False,name="Standby"),
                     dict(time=.15,number=1,pause=True,repeat=False,name="Hold"),
                     dict(time=3,number=2,pause=True,repeat=False,name="End")]
            edit("markers",index=0,markers=markers)
            edit("markers",index=0,markers=[markers[0],dict(markers[1],number=0)],status=400)
            edit("transport",index=0,mode="goto",cue=0)
            time.sleep(.35)
            held=request("state")
            assert not held["playing"][0] and held["positions"][0]==.15
            edit("transport",index=0,mode="next")
            resumed=request("state")
            assert resumed["playing"][0] and .15<=resumed["positions"][0]<3
            edit("preview",index=0)
            edit("transport",index=0,mode="stop")
            assert request("state")["preview"] is None
            edit("markers",index=0,markers=[])
            edit("tracks", index=0, before=0, targets=["22","21"], obs=False)
            assert [t["target"] for t in tracks()] == ["22","21","Group 1"]
            assert "intensity" in request("state")["trackParams"][0][0]
            track_edit("moveTo",2,to=0)
            assert tracks()[0] == original[0]
            track_edit("moveTo",0,to=3,status=400)
            edit("undo")
            edit("undo")
            assert tracks() == original
            rev = request("state")["rev"]
            track_edit("moveUp", status=400)
            track_edit("delete", track=42, status=400)
            track_edit("duplicate")
            assert tracks() == original * 2
            request("action", dict(rev=rev, action=dict(op="editTrack", index=0,
                                                       track=0, edit=dict(mode="delete"))), 409)
            track_edit("retarget", 1, target="21")
            track_edit("moveUp", 1)
            assert tracks()[0]["target"] == "21"
            track_edit("moveDown")
            track_edit("clear", 1)
            assert not tracks()[1]["clips"] and tracks()[0] == original[0]
            edit("undo")
            assert tracks()[1]["clips"] == original[0]["clips"]
            track_edit("delete", 1)
            assert tracks() == original
            track_edit("delete")
            assert tracks() == []
            edit("undo")
            assert tracks() == original
            edit("redo")
            assert tracks() == []
            edit("undo")
            edit("timeline", name="Intro")
            edit("timecode", index=1, frame=30, status=400)
            edit("embed", index=0, child=1, start=8, length=10)
            assert tracks()[-1]["target"] == "@Intro"
            edit("mainClock", index=1, status=400)
            edit("undo")
            edit("undo")
            edit("timecode", index=0, frame=30)
            assert request("state")["positions"][0] == 1
            edit("timecode", index=0, frame=3600)
            edit("transport", index=0, mode="play")
            time.sleep(.15)
            beyond=request("state")
            assert beyond["playing"][0] and beyond["positions"][0]>120
            edit("transport",index=0,mode="pause")
            assert not request("state")["playing"][0]
            edit("timecode", index=0, frame=0)
            stroke = dict(start=1, length=2, offset=0, keys={
                "red": [dict(time=0, value=0, curve="Linear"), dict(time=3, value=100, curve="Linear")]})
            edit("brush", index=0, track=0, clip=stroke, spread=0, reverse=False)
            clips = request("state")["show"]["timelines"][0]["tracks"][0]["clips"]
            assert len(clips) == 1 and set(clips[0]["keys"]) == {"red", "intensity"}
            edit("undo")
            edit("brush", index=0, track=0, clip=stroke, spread=1, reverse=True)
            stagger = request("state")["show"]["timelines"][0]["tracks"]
            assert len(stagger) == 9 and stagger[0]["target"] == "28"
            assert stagger[1]["clips"][0]["offset"] == .875
            edit("undo")
            if multicast:
                edit("map", logical=1, output=300)
                state = request("state")
                assert state["targets"] == {"300": "239.255.1.44"}
                assert state["interface"] == "127.0.0.1" and state["destination"] == "multicast"
            assert request("state")["dmx"]["300" if multicast else "1"][:24] == [191]*24
            try:
                udp.recv(1024)
                raise AssertionError("sandbox transmitted")
            except TimeoutError:
                pass
            static = request("state")
            headers = {"X-Show-Revision": str(static["rev"]), "X-Frame-Generation": str(static["generation"])}
            delta = request("state", headers=headers)
            assert "show" not in delta and "values" not in delta and "dmx" not in delta
            edit("arm", enable=True)
            assert "show" in request("state", headers=headers)
            udp.settimeout(2)
            packet, source = udp.recvfrom(1024)
            assert source[0] == "127.0.0.1"
            if multicast:
                assert int.from_bytes(packet[113:115], "big") == 300
            assert len(packet) == (638 if protocol == "sacn" else 530)
            assert packet[-512:-488] == bytes([191]*24)
            before=request("state")
            edit("labelFixtures", ids=[21,9999], label="Invalid",status=400)
            assert request("state")["show"]==before["show"]
            edit("editPatch", selection=[21], edit=dict(mode="label", label="Live"))
            edit("labelFixtures", ids=[21,22], label="Stage left")
            renamed=request("state")
            assert renamed["armed"] and renamed["generation"]==before["generation"]
            assert renamed["dmx"]==before["dmx"] and renamed["values"]==before["values"]
            for channel in ["21","22"]:
                before["show"]["patch"]["fixtures"][channel]["label"]="Stage left"
            assert renamed["show"]==before["show"]
            edit("editPatch",selection=[21],edit=dict(mode="repatch", universe=2,address=1,wrap=False),status=400)
            edit("arm", enable=False)
            edit("transport", index=0, mode="play")
            running = request("state")
            time.sleep(.15)
            delta = request("state", headers={"X-Show-Revision": str(running["rev"]),
                                              "X-Frame-Generation": str(running["generation"])})
            assert "show" not in delta and "values" in delta
            assert delta["positions"][0] > running["positions"][0]
            assert delta["timing"]["ticks"] > running["timing"]["ticks"]
            edit("save", name="First")
            with zipfile.ZipFile(Path(folder, "First.pilotav")) as z:
                assert z.namelist() == ["show.json"] and z.testzip() is None
            edit("new", name="Second")
            edit("open", name="First", backup=False)
            s = request("state")
            assert s["show"]["patch"]["groups"]["2"]==[24,21,22]
            assert s["show"]["patch"]["group_names"]["2"]=="Stage front"
            assert s["show"]["patch"]["fixtures"]["21"]["label"]=="Stage left"
            assert s["show"]["timelines"][0]["obs_track"] == {"start": 2.5,"clips": scenes}
            assert s["obs"]["timeline"] is None
            assert len(s["show"]["magic"]) == 1
            assert s["show"]["magic"][0]["items"][0]["x"] == -12034.5
            assert s["show"]["magic"][0]["items"][0]["y"] == 21000
            assert s["show"]["magic"][0]["items"][1]["levels"]["21"]["red"] == 12.5
            assert s["playing"] == [False] and not s["armed"]
            assert s["show"]["timelines"][0]["position"] > 0
            assert 20 < s["values"]["21"]["intensity"] < 75
            edit("command", line="21 At 99")
            edit("save", name="First")
            files = request("files")
            version = next(f for f in files if f["source"] == "show")["versions"][0]
            assert any(f["source"] == "backup" for f in files)
            edit("open", name="First", backup=False, version=version)
            restored = request("state")
            assert restored["values"] == s["values"] and not restored["armed"]
            edit("open", name="First", backup=False)
            assert request("state")["values"]["21"]["intensity"] == 99
            if protocol == "sacn" and not multicast:
                def restart():
                    nonlocal proc, url, key
                    proc.terminate()
                    proc.wait(timeout=5)
                    proc = subprocess.Popen([exe], env=env, stdout=subprocess.PIPE, text=True)
                    url = proc.stdout.readline().split()[1]
                    key = request("login", dict(user="operator", password="operator-test"))["token"]
                    return request("state")

                edit("obsTrack", index=0, track=dict(start=10))
                edit("obs", index=0)
                edit("transport", index=0, mode="seek", position=-1, status=400)
                edit("transport", index=0, mode="seek", position=112.875)
                resumed = restart()
                assert resumed["obs"]["timeline"] == "Act"
                assert resumed["positions"] == [112.875] and resumed["playing"] == [False]
                assert resumed["show"]["timelines"][0]["obs_track"] == {"start": 10}
                assert not resumed["armed"]
                edit("obs", index=None)
                assert restart()["obs"]["timeline"] is None
                edit("obs", index=0)
                edit("arm", enable=False)
                assert restart()["obs"]["timeline"] is None
            edit("logout")
            request("state", status=401)
            print(protocol, "multicast" if multicast else "unicast", "passed")
        finally:
            proc.terminate()
            proc.wait(timeout=5)


if __name__ == "__main__":
    run("sacn", 5568)
    run("artnet", 6454)
    run("sacn", 5568, multicast=True)
