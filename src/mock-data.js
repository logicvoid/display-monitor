// Sample data used only when the page is opened in a plain browser (design preview, no Tauri backend).
const m = (width, height, hz, interlaced = false, source = "cta-vic") => ({ width, height, hz, interlaced, source });
const dm = (width, height, hz, bpp = 32, interlaced = false) => ({ width, height, hz, bpp, interlaced });

const hex = (() => {
  const b = new Uint8Array(256);
  b.set([0, 255, 255, 255, 255, 255, 255, 0, 0x04, 0x72, 0x56, 0x27, 1, 0, 0, 0, 12, 33, 1, 4, 0xb5, 60, 34, 0x78, 0x3a]);
  b.set([...("DELL U2723QE\n").split("").map((c) => c.charCodeAt(0))], 77);
  b[126] = 1; b[128] = 0x02; b[129] = 3;
  return [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
})();

export const MOCK_DISPLAYS = [
  {
    id: "\\.\DISPLAY1", name: "DELL U2723QE", adapterDesc: "NVIDIA GeForce RTX 4080", monitorDesc: "Generic PnP Monitor",
    isPrimary: true, connection: { kind: "displayport", label: "DisplayPort", code: 10 },
    current: dm(3840, 2160, 60), timing: { vsyncNum: 59997, vsyncDen: 1000, hz: 59.997, pixelClockMhz: 533.25, activeW: 3840, activeH: 2160, totalW: 4000, totalH: 2222 },
    driverModes: [dm(3840, 2160, 60), dm(3840, 2160, 30), dm(2560, 1440, 144), dm(2560, 1440, 120), dm(2560, 1440, 60), dm(1920, 1080, 144), dm(1920, 1080, 120), dm(1920, 1080, 60), dm(1680, 1050, 60), dm(1280, 720, 60), dm(1024, 768, 60), dm(800, 600, 60), dm(640, 480, 60)],
    edid: {
      version: "1.4", manufacturer: "DEL", productCode: 0xa0b1, name: "DELL U2723QE", serialText: "7Y3K9X3", serialNumber: 0x4c5a, manufactureYear: 2023, manufactureWeek: 12,
      digitalInput: true, bitDepth: 10, interface: "DisplayPort", widthCm: 60, heightCm: 34, gamma: 2.2,
      preferred: m(3840, 2160, 59.997, false, "detailed"), limits: { minVHz: 24, maxVHz: 75, minHKhz: 30, maxHKhz: 140, maxPclkMhz: 600 },
      extensionBlocks: 1, notes: [], modes: [],
    },
    edidError: "", edidHex: hex, edidModes: [
      m(3840, 2160, 59.997, false, "detailed"), m(3840, 2160, 30), m(2560, 1440, 144), m(2560, 1440, 60), m(1920, 1080, 120), m(1920, 1080, 60), m(1920, 1080, 50),
      m(1680, 1050, 60, false, "standard"), m(1280, 720, 60), m(1024, 768, 75, false, "established"), m(1024, 768, 60, false, "established"), m(800, 600, 60, false, "established"), m(640, 480, 60, false, "established"),
    ],
  },
  {
    id: "\\.\DISPLAY2", name: "ASUS ROG PG279QM", adapterDesc: "NVIDIA GeForce RTX 4080", monitorDesc: "Generic PnP Monitor",
    isPrimary: false, connection: { kind: "hdmi", label: "HDMI", code: 5 },
    current: dm(2560, 1440, 120), timing: { vsyncNum: 119880, vsyncDen: 1000, hz: 119.88, pixelClockMhz: 497.75, activeW: 2560, activeH: 1440, totalW: 2720, totalH: 1525 },
    driverModes: [dm(2560, 1440, 120), dm(2560, 1440, 60), dm(1920, 1080, 120), dm(1920, 1080, 60), dm(1280, 720, 60)],
    edid: {
      version: "1.3", manufacturer: "AUS", productCode: 0x27a2, name: "ASUS PG279QM", serialText: "", serialNumber: 0, manufactureYear: 2022, manufactureWeek: 41,
      digitalInput: true, bitDepth: null, interface: null, widthCm: 60, heightCm: 34, gamma: 2.2,
      preferred: m(2560, 1440, 119.88, false, "detailed"), limits: { minVHz: 48, maxVHz: 240, minHKhz: 80, maxHKhz: 400, maxPclkMhz: 1000 },
      extensionBlocks: 1, notes: ["base block checksum mismatch"], modes: [],
    },
    edidError: "", edidHex: hex, edidModes: [m(2560, 1440, 240, false, "detailed"), m(2560, 1440, 144), m(2560, 1440, 120), m(2560, 1440, 60), m(1920, 1080, 240), m(1920, 1080, 120), m(1920, 1080, 60), m(1280, 720, 60)],
  },
  {
    id: "\\.\DISPLAY3", name: "Generic PnP Monitor", adapterDesc: "Intel(R) UHD Graphics", monitorDesc: "Generic PnP Monitor",
    isPrimary: false, connection: { kind: "internal", label: "DisplayPort (eDP 內建面板)", code: 11 },
    current: dm(1920, 1200, 60), timing: null, driverModes: [dm(1920, 1200, 60), dm(1920, 1080, 60)],
    edid: null, edidError: "EDID not found in the registry", edidHex: null, edidModes: [],
  },
];
// the mock EDID mode lists live on the display object; keep edid.modes in sync
MOCK_DISPLAYS.forEach((d) => { if (d.edid) d.edid.modes = d.edidModes; });

/** Browser stand-in for the Tauri commands. */
export function mockInvoke(cmd, args = {}) {
  if (cmd === "get_displays") return Promise.resolve(structuredClone(MOCK_DISPLAYS));
  if (cmd === "set_display_mode") {
    const d = MOCK_DISPLAYS.find((x) => x.id === args.id);
    const { width, height, hz, interlaced = false } = args.mode;
    const target = d?.driverModes.find((m) => m.width === width && m.height === height && Math.abs(m.hz - hz) <= 1);
    if (!target) return Promise.reject(`顯示卡驅動未提供 ${width}×${height} @ ${hz} Hz，無法套用`);
    d.current = { ...target };
    d.timing = d.timing && { ...d.timing, hz: target.hz, activeW: width, activeH: height };
    const applied = { width, height, hz: target.hz, bpp: target.bpp, interlaced, restartRequired: false };
    return new Promise((resolve) => setTimeout(() => resolve(applied), 400));
  }
  return Promise.reject(`unknown command ${cmd}`);
}
