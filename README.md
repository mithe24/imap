# Map Engine
Map Engine renders indoor maps from IMDF GeoJSON on an HTML canvas.
Written in Rust and compiled to WebAssembly, it supports floor switching,
room clicks, location markers, and routing between rooms and floors.
Drag to pan and use the mouse wheel to zoom.

## Run the demo
From the repository root, build the browser module and serve the project over
HTTP. The Nix development shell supplies the build tools.

```sh
nix develop
wasm-pack build --target web
python3 -m http.server 3000
```

Or using Just
```sh
just dev
```

Open [the demo](http://localhost:3000). The build writes the JavaScript module,
WebAssembly binary, and TypeScript declarations to `pkg/`. Keep these files
together when serving your own app.

## JavaScript
Place this HTML in a page at the repository root. Giving the canvas an explicit
size and setting `touch-action` lets users pan the map with touch.

```html
<canvas id="map" style="width: 100%; height: 65vh; touch-action: none"></canvas>
<output id="room"></output>
<script type="module" src="./app.js"></script>
```

In `app.js`, initialize WebAssembly once, then create the view and load a map.

```js
import init, { MapView } from "./pkg/map_engine.js";

await init();
const map = await MapView.create(document.querySelector("#map"));
const response = await fetch("./examples/routing/map.geojson");
if (!response.ok) throw new Error(`Map request failed (${response.status})`);
map.setImdf([await response.text()]);

const output = document.querySelector("#room");
map.onRoomClick(({ roomId, ordinal }) => {
  output.textContent = `Room ${roomId}, floor ${ordinal}`;
});
```

## API reference
The module exports the default async initializer `init()`, the `MapView` class,
and `setLogLevel(app, dependencies?)`. Log levels are `off`, `error`, `warn`,
`info`, `debug`, and `trace`. The defaults are `info` for the engine and `warn`
for dependencies.

| MapView API | Behavior |
| --- | --- |
| `await MapView.create(canvas)` | Create a view for an HTML canvas. |
| `map.setImdf(files)` | Load an array of GeoJSON file **contents** and fit the camera. Pass one combined collection or separate level, unit, opening, and building files. |
| `map.levels()` / `map.level()` | Get available floor ordinals as a sorted `Int32Array`, or the current ordinal as a number. |
| `map.setLevel(ordinal)` | Display a loaded floor. |
| `map.centerOn(lat, lon, visibleWidthMeters?)` | Center the camera. Supply a visible width in meters to set the zoom too. |
| `map.fitBounds(south, west, north, east)` | Fit the camera to geographic bounds in degrees. |
| `map.setZoom(factor)` | Multiply the current zoom around the viewport center. |
| `map.resize()` | Sync the view after a canvas layout change. Window resize is handled automatically. |
| `map.onRoomClick(callback)` | Receive `{ roomId, ordinal }` when a primary click or tap starts and ends in the same identified room. Returns a numeric subscription handle. Dragging more than 5 CSS pixels suppresses the click. |
| `map.offRoomClick(handle)` | Remove that subscription. Returns whether it existed. |
| `map.setRoomAttentionBatch(entries)` | Apply a list such as `[["room-a", "high"], ["room-b", null]]` in one redraw. Only listed rooms are updated. The last entry for a repeated ID wins. An invalid pair, level, or ID rejects the entire batch. |
| `map.setRoomAttention(roomId, level)` | Draw a centered ! on the unit's floor. Use `"low"` (circle), `"med"` (diamond), `"high"` (triangle), or `null` to clear. Unknown IDs throw. Loading a new map clears badges. |
| `map.setColorScheme(colors)` | Apply an object of `#RRGGBB` overrides. Each call starts from defaults. The palette persists across map loads. |
| `map.setLocation(id, lat, lon, ordinal)` | Add a marker on a floor or move an existing marker by reusing its string ID. |
| `map.removeLocation(id)` / `map.clearLocations()` | Remove one marker (returns whether it existed) or remove all markers. |
| `map.routeBetweenRooms(from, to)` | Draw a route between two IMDF unit IDs, switch to its starting floor, and return its length in meters. |
| `map.routeFromLocation(locationId, to)` | Route from a registered marker to an IMDF unit ID, with the same floor and distance behavior. |
| `map.clearRoute()` | Remove the displayed route. |
| `map.free()` | Release the view and its listeners when the canvas is removed. |

Palette keys are `background`, `floor`, `wall`, `footprint`, `opening`,
`room`, `walkway`, `stairs`, `elevator`, `escalator`, `restroom`, `other`,
`location`, `route`, `start`, `end`, `low`, `med`, and `high`. Invalid keys or
values throw before the scheme is applied. Use `map.setColorScheme({})` to
restore the defaults.

Map loading, floor selection, and routing can throw. The
[demo source](index.html) shows how to report routing errors and build floor
controls from the loaded data.

## Integration tests

Run the public Rust routing integration tests with
`cargo test --locked -p map-engine-core --test map_routes`.
The browser suite exercises the public JavaScript API, checks canvas changes
and pointer events, and loads and routes through both demos.
On Linux, use Firefox, GeckoDriver, and Xvfb. The Nix shell provides uv,
Python, and Ruff:

```sh
nix develop
wasm-pack build --dev --target web -- --locked
xvfb-run -a uv run --no-python-downloads tests/browser/run.py
ruff check tests/browser
ruff format --check tests/browser
```

## Formal verification

On x86-64 Linux, run Kani from the pinned Nix shell:

```sh
nix develop .#verification --command \
  cargo kani --workspace --lib --output-format terse
```

The flake pins Kani and its matching Rust nightly. The harnesses live next to
the functions they check and cover all `f32` zoom requests from a valid zoom,
predecessor reconstruction for up to four nodes, and line indices for up to
four vertices in a preallocated buffer with two existing indices.
