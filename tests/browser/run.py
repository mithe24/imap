import argparse
import http.server
import json
import os
import shutil
import socket
import subprocess
import threading
import time
import urllib.error
import urllib.request
from contextlib import ExitStack
from functools import partial
from pathlib import Path

ELEMENT_KEY = "element-6066-11e4-a52e-4f735466cecf"
ROOM_A = {"roomId": "room-a", "ordinal": 0}
ROOM_B = {"roomId": "room-b", "ordinal": 0}


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def stop(process):
    process.terminate()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def wait_until(read, accept):
    for _ in range(120):
        try:
            value = read()
            if accept(value):
                return value
        except (ConnectionError, urllib.error.URLError):
            pass
        time.sleep(0.25)
    response = repr(locals().get("value"))[:240]
    raise RuntimeError(f"browser timed out, latest response was {response}")


def request(method, url, body=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        url,
        data=data,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req, timeout=60) as response:
            return json.load(response)["value"]
    except urllib.error.HTTPError as error:
        message = json.load(error)["value"]["message"]
        raise RuntimeError(f"{method} {url}: {message}") from error


class Browser:
    def __init__(self, session, site):
        self.session = session
        self.site = site
        self.canvas = None

    def close(self):
        request("DELETE", self.session)

    def js(self, script):
        return request(
            "POST",
            self.session + "/execute/sync",
            {"script": script, "args": []},
        )

    def navigate(self, path):
        request("POST", self.session + "/url", {"url": self.site + path})

    def open_fixture(self, query=""):
        self.navigate("/tests/browser/map.html" + query)
        status = wait_until(
            lambda: self.js("return document.body.dataset.result"),
            bool,
        )
        assert status == "ready", status
        self.canvas = request(
            "POST",
            self.session + "/element",
            {"using": "css selector", "value": "#map"},
        )

    def screenshot(self):
        return request(
            "GET",
            f"{self.session}/element/{self.canvas[ELEMENT_KEY]}/screenshot",
        )

    def change_frame(self, script):
        before = self.screenshot()
        self.js(script)
        return wait_until(self.screenshot, lambda frame: frame != before)

    def expect_frame(self, frame):
        wait_until(self.screenshot, lambda current: current == frame)

    def assert_throws(self, script, expected):
        error = self.js(
            f"try {{ {script} }} "
            "catch (error) { return String(error) } return null"
        )
        assert error is not None and expected in error, (script, error)

    def pointer_gesture(self, drag=0):
        actions = [
            {
                "type": "pointerMove",
                "origin": self.canvas,
                "x": 0,
                "y": 0,
                "duration": 0,
            },
            {"type": "pointerDown", "button": 0},
        ]
        if drag:
            actions.append(
                {
                    "type": "pointerMove",
                    "origin": "pointer",
                    "x": drag,
                    "y": 0,
                    "duration": 0,
                }
            )
        actions.append({"type": "pointerUp", "button": 0})
        request(
            "POST",
            self.session + "/actions",
            {
                "actions": [
                    {
                        "type": "pointer",
                        "id": "mouse",
                        "parameters": {"pointerType": "mouse"},
                        "actions": actions,
                    }
                ]
            },
        )


def start_firefox(stack, gecko, firefox, site):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    options = dict(
        os.environ, LIBGL_ALWAYS_SOFTWARE="1", MOZ_ENABLE_WAYLAND="0"
    )
    process = subprocess.Popen([gecko, "--port", str(port)], env=options)
    stack.callback(stop, process)
    api = f"http://127.0.0.1:{port}"
    wait_until(
        lambda: request("GET", api + "/status"), lambda s: s.get("ready")
    )
    session = request(
        "POST",
        api + "/session",
        {
            "capabilities": {
                "alwaysMatch": {
                    "browserName": "firefox",
                    "moz:firefoxOptions": {
                        "binary": firefox,
                        "prefs": {
                            "webgl.force-enabled": True,
                            "gfx.webrender.software": True,
                        },
                    },
                }
            }
        },
    )
    browser = Browser(f"{api}/session/{session['sessionId']}", site)
    stack.callback(browser.close)
    return browser


def check_loading(browser):
    browser.open_fixture("?sync")
    assert browser.js("""
        const levels = map.levels();
        return Object.prototype.toString.call(levels) === "[object Int32Array]"
            && levels.length === 0;
    """)
    browser.js("map[Symbol.dispose]()")

    browser.open_fixture()
    browser.assert_throws("map.centerOn(0, 0)", "no map data")
    browser.assert_throws("map.fitBounds(0, 0, 1, 1)", "no map data")
    browser.assert_throws(
        "map.routeBetweenRooms('room-a', 'room-d')", "no map data"
    )
    browser.assert_throws("setLogLevel('nope')", "invalid log level")
    browser.assert_throws("setLogLevel('info', 'bad')", "invalid log level")
    assert browser.js("""
        const debug = console.debug;
        const messages = [];
        console.debug = (message) => messages.push(message);
        try {
            setLogLevel(" TRACE ", "off");
            map.level();
            setLogLevel("off");
            map.level();
            return messages.length === 1
                && messages[0].includes("current level");
        } finally {
            console.debug = debug;
        }
    """)

    ground = browser.change_frame("map.setImdf([sample])")
    assert browser.js("""
        const levels = map.levels();
        return [
            Object.prototype.toString.call(levels),
            Array.from(levels),
            map.level(),
        ];
    """) == [
        "[object Int32Array]",
        [0, 1],
        0,
    ]
    browser.assert_throws("map.setImdf(['{'])", "invalid GeoJSON")
    browser.assert_throws("map.setLevel(99)", "unknown level ordinal 99")
    assert browser.js("return map.level()") == 0
    browser.change_frame("map.setLevel(1)")
    assert browser.js("return map.level()") == 1
    browser.js("map.setImdf(splitSample)")
    browser.expect_frame(ground)
    assert browser.js("return map.level()") == 0
    print("Map loading, floor APIs, and log filtering passed", flush=True)
    return ground


def check_camera(browser, ground):
    zoomed = browser.change_frame("map.setZoom(1.7)")
    browser.js("map.setZoom(NaN)")
    assert browser.screenshot() == zoomed, "NaN changed the canvas"
    browser.change_frame("map.centerOn(0.000035973, 0.0000629525, 12)")
    browser.js("""
        window.roomClicks = [];
        window.secondClicks = [];
        map.onRoomClick((event) => roomClicks.push(event));
        window.secondSubscription = map.onRoomClick(
            (event) => secondClicks.push(event),
        );
    """)
    browser.pointer_gesture()
    assert browser.js("return [roomClicks, secondClicks]") == [
        [ROOM_A],
        [ROOM_A],
    ]
    assert browser.js("""
        return [
            map.offRoomClick(secondSubscription),
            map.offRoomClick(secondSubscription),
        ];
    """) == [
        True,
        False,
    ]
    browser.pointer_gesture(drag=12)
    assert browser.js("return roomClicks") == [ROOM_A], (
        "drag emitted a room click"
    )
    browser.change_frame(
        "map.fitBounds(0, 0.000125905, 0.000071946, 0.00025181)"
    )
    browser.pointer_gesture()
    assert browser.js("return [roomClicks, secondClicks]") == [
        [ROOM_A, ROOM_B],
        [ROOM_A],
    ]
    browser.change_frame(
        "document.querySelector('#map').style.width = '600px'; map.resize()"
    )
    assert browser.js("""
        const canvas = document.querySelector("#map");
        return canvas.width === Math.trunc(600 * devicePixelRatio) &&
            canvas.height === Math.trunc(480 * devicePixelRatio);
    """)
    browser.js("""
        document.querySelector("#map").style.width = "";
        window.dispatchEvent(new Event("resize"));
    """)
    assert browser.js(
        "return document.querySelector('#map').width"
    ) == browser.js("return Math.trunc(720 * devicePixelRatio)")
    browser.js("map.setImdf([sample])")
    browser.expect_frame(ground)
    print("Camera, resize, and room click APIs passed", flush=True)


def check_overlays(browser, ground):
    custom = browser.change_frame(
        "map.setColorScheme({background: '#AA3311', room: '#22AA55'})"
    )
    browser.assert_throws(
        "map.setColorScheme({background: '#000000', room: '#bad'})", "#RRGGBB"
    )
    browser.assert_throws(
        "map.setColorScheme({unknown: '#000000'})", "unknown map color"
    )
    browser.js("map.setImdf([sample])")
    browser.expect_frame(custom)
    browser.js("map.setColorScheme({})")
    browser.expect_frame(ground)

    low = browser.change_frame("map.setRoomAttention('room-a', 'low')")
    browser.assert_throws(
        "map.setRoomAttention('room-a', 'urgent')", "expected low"
    )
    browser.assert_throws(
        "map.setRoomAttentionBatch([['room-a', null], ['missing', 'high']])",
        "unknown room",
    )
    browser.assert_throws(
        "map.setRoomAttentionBatch([['room-a', null], ['room-b']])",
        "[roomId, level]",
    )
    browser.expect_frame(low)
    high = browser.change_frame("map.setRoomAttention('room-a', 'high')")
    browser.js("map.setRoomAttention('room-a', null)")
    browser.expect_frame(ground)
    browser.js(
        "map.setRoomAttentionBatch([['room-a', 'med'], ['room-a', 'high']])"
    )
    browser.expect_frame(high)
    browser.change_frame("map.setRoomAttentionBatch([['room-b', 'med']])")
    browser.js("map.setRoomAttentionBatch([['room-b', null]])")
    browser.expect_frame(high)
    browser.js("map.setImdf([sample])")
    browser.expect_frame(ground)
    print("Palette and attention overlays passed", flush=True)


def check_routes(browser, ground):
    at_a = "map.setLocation('me', 0.000035973, 0.0000629525, 0)"
    marker = browser.change_frame(at_a)
    browser.change_frame("map.setLocation('me', 0.000035973, 0.0001888575, 0)")
    assert browser.js(
        "return [map.removeLocation('me'), map.removeLocation('me')]"
    ) == [True, False]
    browser.expect_frame(ground)
    browser.js(at_a)
    browser.expect_frame(marker)
    browser.assert_throws(
        "map.routeBetweenRooms('room-a', 'closet')", "no walkable route"
    )
    browser.assert_throws(
        "map.routeBetweenRooms('room-a', 'missing')", "unknown room"
    )
    upper_floor = browser.change_frame("map.setLevel(1)")
    distance, level = browser.js(
        "return [map.routeFromLocation('me', 'room-d'), map.level()]"
    )
    assert abs(distance - 22.56) < 0.1 and level == 0, (distance, level)
    wait_until(
        browser.screenshot, lambda frame: frame not in (marker, upper_floor)
    )
    browser.js("map.clearRoute()")
    browser.expect_frame(marker)
    browser.js("""
        map.setLocation("another", 0.000035973, 0.0001888575, 0);
        map.clearLocations();
    """)
    browser.expect_frame(ground)
    assert browser.js(
        "return [map.removeLocation('me'), map.removeLocation('another')]"
    ) == [False, False]
    browser.assert_throws(
        "map.routeFromLocation('me', 'room-d')", "unknown location"
    )

    distance = browser.js("return map.routeBetweenRooms('room-a', 'room-f')")
    assert abs(distance - 58.56) < 0.1, distance
    wait_until(browser.screenshot, lambda frame: frame != ground)
    browser.js("map.clearRoute()")
    browser.expect_frame(ground)
    print("Location and route APIs passed", flush=True)


def check_disposal(browser):
    browser.js("map.centerOn(0.000035973, 0.0000629525, 12)")
    browser.pointer_gesture()
    assert browser.js("return roomClicks") == [ROOM_A, ROOM_B, ROOM_A]
    browser.js("map.free()")
    browser.pointer_gesture()
    assert browser.js("return roomClicks") == [ROOM_A, ROOM_B, ROOM_A], (
        "free left a pointer listener attached"
    )
    assert browser.js("""
        const canvas = document.querySelector("#map");
        const width = canvas.width;
        canvas.style.width = "600px";
        window.dispatchEvent(new Event("resize"));
        return canvas.width === width;
    """), "free left a window resize listener attached"
    print("Map disposal and exported initializers passed", flush=True)


def check_demos(browser):
    for sample in ["routing", "polygons"]:
        browser.navigate("/index.html?map=" + sample)
        status = wait_until(
            lambda: browser.js(
                "return document.querySelector('#status').textContent"
            ),
            bool,
        )
        counts = browser.js("""
            return ["levels", "rooms"].map(
                (id) => document.querySelectorAll(`#${id} button`).length,
            );
        """)
        assert all(counts), (sample, status, counts)
        assert status == f"Map loaded: {sample}", status
        browser.js("document.querySelector('#rooms button').click()")
        status = browser.js(
            "return document.querySelector('#status').textContent"
        )
        assert status.endswith(" m"), (sample, status)
        browser.js("document.querySelector('#clear').click()")
        assert (
            browser.js("return document.querySelector('#status').textContent")
            == ""
        )
        print(f"{sample} demo routing and clearing passed")


def main():
    parser = argparse.ArgumentParser(
        description="Exercise the WebAssembly map in Firefox",
    )
    parser.add_argument(
        "--site-root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
    )
    args = parser.parse_args()
    gecko = shutil.which("geckodriver")
    firefox = shutil.which("firefox")
    if not gecko or not firefox:
        parser.error("Firefox and GeckoDriver must be on PATH")
    if not (args.site_root / "pkg/map_engine.js").is_file():
        parser.error(
            "build the WASM package first: "
            "wasm-pack build --dev --target web -- --locked"
        )

    with ExitStack() as stack:
        handler = partial(QuietHandler, directory=args.site_root)
        server = stack.enter_context(
            http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler),
        )
        threading.Thread(target=server.serve_forever, daemon=True).start()
        stack.callback(server.shutdown)
        site = f"http://127.0.0.1:{server.server_port}"
        browser = start_firefox(stack, gecko, firefox, site)

        ground = check_loading(browser)
        check_camera(browser, ground)
        check_overlays(browser, ground)
        check_routes(browser, ground)
        check_disposal(browser)
        check_demos(browser)


if __name__ == "__main__":
    main()
