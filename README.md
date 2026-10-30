# Res Checker (GUI)

Tauri 2 + Rust + plain HTML/CSS/JS app implementing `spec.md`: lists the connected
displays in a collapsible left panel and shows, for the selected one, its connection
technology (HDMI / DisplayPort / ...), status, EDID information and every supported
resolution / refresh rate (from the monitor's EDID and from the graphics driver).

## Run

```bash
cd gui
npm install
npm run dev        # tauri dev
npm run build      # release build + installer (src-tauri/target/release)
```

Requires Rust (stable), Node.js and the WebView2 runtime (Windows 10/11).

## Layout

| Path | Purpose |
| :--- | :--- |
| `src-tauri/src/edid.rs` | EDID / CTA-861 / DisplayID parser (port of `../edid.py`) |
| `src-tauri/src/displays.rs` | Win32 + CCD enumeration, registry EDID read (port of `../res_checker.py`) |
| `src-tauri/src/lib.rs` | `get_displays` Tauri command |
| `src/` | Front end (`index.html`, `styles.css`, `app.js`, bundled fonts + inline Phosphor icons) |

Opening `src/index.html` through a static server (no Tauri) shows sample data from
`src/mock-data.js`, which is handy for UI work.

`cargo test -- --nocapture` (in `src-tauri`) dumps the real machine's display data as JSON.
