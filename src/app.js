// Res Checker - front end. Talks to the Rust side through the `get_displays` command.
import { ICONS } from "./icons.js";

/* ============================ helpers ============================ */
const $ = (sel, root = document) => root.querySelector(sel);

const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
/** Everything coming from EDID / drivers is untrusted text: always escape before innerHTML. */
const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (c) => ESC[c]);

const icon = (name, cls = "") =>
  `<svg class="icon ${cls}" viewBox="0 0 256 256" aria-hidden="true" focusable="false">${ICONS[name] ?? ""}</svg>`;

const store = {
  get(key, fallback = null) {
    try { return localStorage.getItem(key) ?? fallback; } catch { return fallback; }
  },
  set(key, value) {
    try { localStorage.setItem(key, value); } catch { /* storage unavailable */ }
  },
};

function hydrateIcons(root = document) {
  root.querySelectorAll("[data-icon]").forEach((el) => { el.innerHTML = ICONS[el.dataset.icon] ?? ""; });
}

let toastTimer = 0;
function toast(message) {
  const el = $("#toast");
  el.textContent = message;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, 3200);
}

/* ============================ data access ============================ */
async function call(cmd, args) {
  const tauri = window.__TAURI__;
  if (tauri?.core?.invoke) return tauri.core.invoke(cmd, args);
  // Plain browser (design preview): fall back to sample data.
  const { mockInvoke } = await import("./mock-data.js");
  return mockInvoke(cmd, args);
}

const fetchDisplays = () => call("get_displays");

/* ============================ mode analysis ============================ */
const pixels = (m) => m.width * m.height;
const progressive = (modes) => {
  const p = modes.filter((m) => !m.interlaced);
  return p.length ? p : modes;
};
const bestResolution = (modes) =>
  progressive(modes).reduce((b, m) => (!b || pixels(m) > pixels(b) || (pixels(m) === pixels(b) && m.hz > b.hz) ? m : b), null);
const bestRefresh = (modes) =>
  progressive(modes).reduce((b, m) => (!b || Math.round(m.hz) > Math.round(b.hz) || (Math.round(m.hz) === Math.round(b.hz) && pixels(m) > pixels(b)) ? m : b), null);
const maxHzAt = (modes, w, h) =>
  Math.max(0, ...progressive(modes).filter((m) => m.width === w && m.height === h).map((m) => m.hz));

const fmtHz = (hz) => (Math.abs(hz - Math.round(hz)) < 0.005 ? String(Math.round(hz)) : hz.toFixed(2));
const fmtRes = (w, h) => `${w}×${h}`;

const RATIOS = [[16, 9], [16, 10], [4, 3], [5, 4], [21, 9], [32, 9], [3, 2], [32, 10], [43, 18], [1, 1], [9, 16]];
function aspectOf(w, h) {
  const r = w / h;
  for (const [a, b] of RATIOS) if (Math.abs(r - a / b) / (a / b) < 0.012) return `${a}:${b}`;
  return r.toFixed(2) + ":1";
}

/** Group modes by resolution -> [{width,height,rates:[{hz,interlaced}]}], biggest first. */
function groupByResolution(modes) {
  const map = new Map();
  for (const m of modes) {
    const key = `${m.width}x${m.height}`;
    if (!map.has(key)) map.set(key, { width: m.width, height: m.height, rates: new Map() });
    map.get(key).rates.set(`${m.hz.toFixed(3)}${m.interlaced ? "i" : ""}`, { hz: m.hz, interlaced: m.interlaced });
  }
  return [...map.values()]
    .map((g) => ({ ...g, rates: [...g.rates.values()].sort((a, b) => b.hz - a.hz) }))
    .sort((a, b) => pixels(b) - pixels(a) || b.width - a.width);
}

/** Can the driver actually set this mode? It only knows integer rates (59.94 -> 59 or 60). */
const driverOffers = (driverModes, w, h, hz, interlaced) =>
  driverModes.some((m) => m.width === w && m.height === h && !!m.interlaced === !!interlaced && Math.abs(m.hz - hz) <= 1);

/** Modes one side advertises that sit beyond the other side's maximum (resolution or refresh). */
function compare(edidModes, driverModes) {
  const e = progressive(edidModes), d = progressive(driverModes);
  if (!e.length || !d.length) return null;
  const eRes = bestResolution(e), eHz = bestRefresh(e), dRes = bestResolution(d), dHz = bestRefresh(d);
  const beyond = (modes, res, hz) => modes.filter((m) => pixels(m) > pixels(res) || m.hz > hz.hz + 1);
  const sort = (a) => a.sort((x, y) => pixels(y) - pixels(x) || y.hz - x.hz).slice(0, 8);
  return { limited: sort(beyond(e, dRes, dHz)), extra: sort(beyond(d, eRes, eHz)) };
}

/* ============================ state ============================ */
const state = {
  displays: [],
  selectedId: null,
  tab: "edid", // "edid" | "driver"
  filter: "",
  hexOpen: false,
  loading: true,
  error: "",
  lastLoad: 0,
};

const selected = () => state.displays.find((d) => d.id === state.selectedId) ?? null;
const connIcon = (kind) =>
  ({ internal: "laptop", wireless: "wifiHigh", usb: "usb", indirect: "monitorPlay" })[kind] ?? "plugsConnected";

/* ============================ sidebar ============================ */
function renderSidebar() {
  $("#display-count").textContent = state.displays.length;
  const list = $("#display-list");
  list.innerHTML = state.displays
    .map((d, i) => {
      const current = d.id === state.selectedId;
      const sub = [d.connection.label, d.isPrimary ? "主螢幕" : ""].filter(Boolean).join(" · ");
      const label = `${d.name}，${sub}`;
      return `<li>
        <button class="display-item" type="button" data-id="${esc(d.id)}" ${current ? 'aria-current="true"' : ""}
                aria-label="${esc(label)}" title="${esc(d.name)}">
          <span class="display-thumb">${icon("monitor")}<span class="display-index" aria-hidden="true">${i + 1}</span></span>
          <span class="display-text">
            <span class="display-name">${esc(d.name)}</span>
            <span class="display-sub">${esc(sub)}</span>
          </span>
        </button></li>`;
    })
    .join("");
}

function setSidebar(collapsed) {
  $("#app").dataset.sidebar = collapsed ? "collapsed" : "expanded";
  const btn = $("#sidebar-toggle");
  btn.setAttribute("aria-expanded", String(!collapsed));
  const label = collapsed ? "展開側邊欄" : "收合側邊欄";
  btn.setAttribute("aria-label", label);
  btn.title = `${label} (Ctrl+B)`;
  store.set("rc-sidebar", collapsed ? "collapsed" : "expanded");
}

/* ============================ main panel ============================ */
function statCard(iconName, label, value, sub = "", opts = {}) {
  return `<div class="stat ${opts.accent ? "is-accent" : ""}">
    <span class="stat-label">${icon(iconName)}${esc(label)}</span>
    <span class="stat-value ${opts.text ? "text" : ""}">${esc(value)}</span>
    <span class="stat-sub">${esc(sub) || "&nbsp;"}</span>
  </div>`;
}

function kv(rows) {
  return `<dl class="kv">${rows
    .filter(([, v]) => v !== null && v !== undefined && v !== "")
    .map(([k, v, sans]) => `<div class="kv-item"><dt>${esc(k)}</dt><dd class="${sans ? "sans" : ""}">${esc(v)}</dd></div>`)
    .join("")}</dl>`;
}

function renderSkeleton() {
  return `<div class="view" aria-hidden="true">
    <div class="skeleton sk-title"></div>
    <div class="sk-stats">${'<div class="skeleton sk-stat"></div>'.repeat(5)}</div>
    <div class="skeleton sk-card"></div>
  </div>`;
}

function renderEmpty() {
  return `<div class="state">${icon("monitor")}
    <h2>找不到已連接的螢幕</h2>
    <p>目前沒有偵測到任何啟用中的顯示器。請確認線材與電源後重新偵測。</p>
    <button class="btn btn-outline" type="button" data-action="refresh">${icon("arrowsClockwise")}重新偵測</button></div>`;
}

function renderError() {
  return `<div class="state error">${icon("warningCircle")}
    <h2>無法取得螢幕資訊</h2>
    <p>${esc(state.error)}</p>
    <button class="btn btn-outline" type="button" data-action="refresh">${icon("arrowsClockwise")}重試</button></div>`;
}

function modesFor(d) {
  const edid = (d.edidModes ?? []).map((m) => ({ ...m }));
  const driver = (d.driverModes ?? []).map((m) => ({ ...m }));
  return { edid, driver };
}

function renderModes(d) {
  const { edid, driver } = modesFor(d);
  const hasEdid = edid.length > 0;
  const tab = state.tab === "edid" && !hasEdid ? "driver" : state.tab;
  const modes = tab === "edid" ? edid : driver;

  const cur = d.current;
  const exactHz = d.timing?.hz ?? null;
  const preferred = d.edid?.preferred ?? null;
  const q = state.filter.trim().toLowerCase().replace(/[x×]/g, "x");

  const maxRes = modes.length ? bestResolution(modes) : null;
  const maxHz = modes.length ? bestRefresh(modes) : null;

  let groups = groupByResolution(modes);
  if (q) groups = groups.filter((g) => `${g.width}x${g.height}`.includes(q) || g.rates.some((r) => fmtHz(r.hz).startsWith(q)));

  const isCurrentRes = (g) => cur && g.width === cur.width && g.height === cur.height;
  const rateIsCurrent = (g, r) => {
    if (!isCurrentRes(g)) return false;
    const ref = tab === "driver" ? cur.hz : (exactHz ?? cur.hz);
    return Math.round(r.hz) === Math.round(ref) && !r.interlaced;
  };

  const rows = groups
    .map((g) => {
      const native = preferred && g.width === preferred.width && g.height === preferred.height;
      const current = isCurrentRes(g);
      const mp = (pixels(g) / 1e6).toFixed(2);
      const chips = g.rates
        .map((r) => {
          const isNow = rateIsCurrent(g, r);
          const isMax = maxHz && Math.round(r.hz) === Math.round(maxHz.hz) && g.width === maxHz.width && g.height === maxHz.height;
          const label = `${fmtHz(r.hz)}<span aria-hidden="true">Hz</span>${r.interlaced ? ' <span class="tag il" title="交錯式 (Interlaced)">i</span>' : ""}`;
          const mode = `${fmtRes(g.width, g.height)} @ ${fmtHz(r.hz)} Hz${r.interlaced ? "（交錯式）" : ""}`;
          if (isNow) {
            return `<span class="chip is-current" aria-current="true" title="目前使用中的更新率" aria-label="${mode}，目前使用中">${icon("check")}${label}</span>`;
          }
          const data = `data-w="${g.width}" data-h="${g.height}" data-hz="${r.hz}" data-il="${r.interlaced ? 1 : 0}"`;
          if (!driverOffers(driver, g.width, g.height, r.hz, r.interlaced)) {
            return `<button type="button" class="chip is-unavailable" data-action="mode-unavailable" ${data} aria-disabled="true"
                title="顯示卡驅動未提供此模式，無法套用" aria-label="${mode}，顯示卡驅動未提供，無法套用">${label}</button>`;
          }
          return `<button type="button" class="chip is-action ${isMax ? "is-max" : ""}" data-action="set-mode" ${data}
              title="切換為 ${mode}" aria-label="切換為 ${mode}">${label}</button>`;
        })
        .join("");
      return `<li class="mode-row ${current ? "is-current" : ""}">
        <span class="mode-res">${fmtRes(g.width, g.height)}${native && tab === "edid" ? '<span class="tag native">原生</span>' : ""}${current ? '<span class="tag now">使用中</span>' : ""}</span>
        <span class="mode-meta mode-aspect">${aspectOf(g.width, g.height)}</span>
        <span class="mode-meta mode-mp">${mp} MP</span>
        <span class="chips" role="group" aria-label="${fmtRes(g.width, g.height)} 支援的更新率">${chips}</span>
      </li>`;
    })
    .join("");

  const cmp = hasEdid && driver.length ? compare(edid, driver) : null;
  const fmtList = (list) => `<ul>${list.map((m) => `<li>${fmtRes(m.width, m.height)} @ ${fmtHz(m.hz)} Hz</li>`).join("")}</ul>`;
  const callouts = cmp
    ? (!cmp.limited.length && !cmp.extra.length
        ? `<div class="callout info">${icon("info")}<div>顯示卡驅動提供螢幕宣告的完整範圍，且沒有超出該範圍的模式。</div></div>`
        : [
            cmp.limited.length ? `<div class="callout warn">${icon("warningCircle")}<div>螢幕有宣告、但驅動未提供的模式（可能受驅動 / 線材 / 連結頻寬限制）：${fmtList(cmp.limited)}</div></div>` : "",
            cmp.extra.length ? `<div class="callout info">${icon("info")}<div>驅動有提供、但螢幕未宣告的模式（縮放 / 自訂模式？）：${fmtList(cmp.extra)}</div></div>` : "",
          ].join(""))
    : "";

  return `<section class="card" aria-labelledby="modes-h">
    <div class="card-head">
      <h2 id="modes-h">${icon("listBullets")}支援的解析度 / 更新頻率</h2>
      <div class="toolbar">
        <div class="segmented" role="group" aria-label="資料來源">
          <button type="button" data-tab="edid" aria-pressed="${tab === "edid"}" ${hasEdid ? "" : "disabled"}>螢幕 EDID<span class="n">${edid.length}</span></button>
          <button type="button" data-tab="driver" aria-pressed="${tab === "driver"}">顯示卡驅動<span class="n">${driver.length}</span></button>
        </div>
        <label class="search">${icon("magnifyingGlass")}
          <input type="search" id="mode-filter" value="${esc(state.filter)}" placeholder="篩選，例如 1920x1080 或 144" aria-label="篩選解析度或更新率" autocomplete="off" spellcheck="false" />
        </label>
      </div>
    </div>
    ${groups.length
      ? `<div class="mode-table">
          <div class="mode-head" aria-hidden="true"><span>解析度</span><span class="h-aspect">比例</span><span class="h-mp">像素</span><span>更新率</span></div>
          <ul>${rows}</ul>
        </div>`
      : `<div class="state" style="padding:40px var(--s-4)"><p>${modes.length ? "沒有符合篩選條件的模式。" : "此來源沒有可用的模式資料。"}</p></div>`}
    <div class="legend">
      <span><span class="chip is-current" style="min-height:20px;padding:0 6px">${icon("check")}目前</span> 使用中的更新率</span>
      <span><span class="chip is-max" style="min-height:20px;padding:0 6px">最高</span> 此來源的最高更新率</span>
      ${tab === "edid" ? '<span><span class="chip is-unavailable" style="min-height:20px;padding:0 6px">60</span> 驅動未提供，無法套用</span>' : ""}
      <span>點選更新率即可切換至該解析度與更新率。</span>
      <span>${tab === "edid" ? "CTA-861 的更新率為標稱值（60 = 59.94）。僅由範圍限制推得的模式不會展開。" : "驅動模式來自 EnumDisplaySettings (raw)，已排除交錯式的最大值計算。"}</span>
    </div>
    ${callouts}
  </section>`;
}

function renderConnection(d) {
  const t = d.timing;
  const cur = d.current;
  const rows = [
    ["連接方式", d.connection.label, true],
    ["狀態", "已連接 · 使用中", true],
    ["主螢幕", d.isPrimary ? "是" : "否", true],
    ["目前模式", cur ? `${fmtRes(cur.width, cur.height)} @ ${cur.hz} Hz · ${cur.bpp}-bit` : null],
    ["精確更新率", t?.hz ? `${t.hz.toFixed(3)} Hz (${t.vsyncNum}/${t.vsyncDen})` : null],
    ["像素時脈", t?.pixelClockMhz ? `${t.pixelClockMhz.toFixed(3)} MHz` : null],
    ["有效區域", t?.activeW ? fmtRes(t.activeW, t.activeH) : null],
    ["總掃描區域", t?.totalW ? fmtRes(t.totalW, t.totalH) : null],
    ["顯示卡", d.adapterDesc, true],
    ["裝置名稱", d.id],
    ["監視器描述", d.monitorDesc, true],
  ];
  return `<section class="card" aria-labelledby="conn-h">
    <div class="card-head"><h2 id="conn-h">${icon("plugsConnected")}連接與狀態</h2></div>
    <div class="card-body">${kv(rows)}</div>
  </section>`;
}

function renderEdid(d) {
  const e = d.edid;
  if (!e) {
    return `<section class="card" aria-labelledby="edid-h">
      <div class="card-head"><h2 id="edid-h">${icon("info")}EDID 資訊</h2></div>
      <div class="callout warn" style="border-top:0">${icon("warningCircle")}<div>無法讀取 EDID：${esc(d.edidError || "未知原因")}</div></div>
    </section>`;
  }
  const lim = e.limits;
  const date = e.manufactureYear ? `${e.manufactureYear} 年${e.manufactureWeek ? `第 ${e.manufactureWeek} 週` : ""}` : null;
  const size = e.widthCm ? `${e.widthCm} × ${e.heightCm} cm（約 ${(Math.hypot(e.widthCm, e.heightCm) / 2.54).toFixed(1)}"）` : null;
  const rows = [
    ["EDID 版本", `v${e.version}`],
    ["製造商 ID", e.manufacturer],
    ["產品代碼", `0x${e.productCode.toString(16).toUpperCase().padStart(4, "0")}`],
    ["型號名稱", e.name || null, true],
    ["序號", e.serialText || (e.serialNumber ? String(e.serialNumber) : null)],
    ["製造日期", date, true],
    ["輸入類型", e.digitalInput ? "數位" : "類比", true],
    ["EDID 宣告介面", e.interface, true],
    ["色彩深度", e.bitDepth ? `${e.bitDepth}-bit / 色版` : null],
    ["實體尺寸", size, true],
    ["Gamma", e.gamma ? e.gamma.toFixed(2) : null],
    ["原生時序", e.preferred ? `${fmtRes(e.preferred.width, e.preferred.height)} @ ${fmtHz(e.preferred.hz)} Hz` : null],
    ["垂直頻率範圍", lim ? `${lim.minVHz}–${lim.maxVHz} Hz` : null],
    ["水平頻率範圍", lim ? `${lim.minHKhz}–${lim.maxHKhz} kHz` : null],
    ["最大像素時脈", lim?.maxPclkMhz ? `${lim.maxPclkMhz} MHz` : null],
    ["延伸區塊", String(e.extensionBlocks)],
  ];
  const notes = (e.notes ?? []).map((n) => `<div class="callout warn">${icon("warningCircle")}<div>${esc(n)}</div></div>`).join("");
  return `<section class="card" aria-labelledby="edid-h">
    <div class="card-head"><h2 id="edid-h">${icon("info")}EDID 資訊</h2></div>
    <div class="card-body">${kv(rows)}</div>${notes}
  </section>`;
}

function hexDump(hex) {
  const bytes = hex.match(/../g) ?? [];
  const lines = [];
  for (let off = 0; off < bytes.length; off += 16) {
    if (off % 128 === 0) lines.push(`<span class="blk">── ${off === 0 ? "Block 0 · base" : `Block ${off / 128} · extension`} ──</span>`);
    const chunk = bytes.slice(off, off + 16);
    const ascii = chunk.map((b) => { const c = parseInt(b, 16); return c >= 32 && c < 127 ? String.fromCharCode(c) : "."; }).join("");
    lines.push(`<span class="off">${off.toString(16).padStart(4, "0")}</span>  ${chunk.join(" ").padEnd(47, " ")}  <span class="off">${esc(ascii)}</span>`);
  }
  return lines.join("\n");
}

function renderRaw(d) {
  if (!d.edidHex) return "";
  const open = state.hexOpen;
  return `<section class="card" aria-labelledby="hex-h">
    <h2 id="hex-h" style="margin:0"><button class="hex-toggle" type="button" data-action="toggle-hex" aria-expanded="${open}" aria-controls="hex-body">
      ${icon("terminalWindow")}Raw EDID（十六進位）<span class="muted small">${d.edidHex.length / 2} bytes</span>${icon("caretDown", "chev")}
    </button></h2>
    ${open ? `<div class="hex-wrap" id="hex-body">
      <div class="hex-tools"><span class="muted small">偏移量 · 位元組 · ASCII</span>
        <button class="btn btn-outline" type="button" data-action="copy-hex">${icon("copy")}複製 HEX</button></div>
      <pre class="hex" tabindex="0" aria-label="Raw EDID 十六進位內容">${hexDump(d.edidHex)}</pre>
    </div>` : ""}
  </section>`;
}

function renderDisplay(d) {
  const { edid, driver } = modesFor(d);
  const src = edid.length ? edid : driver;
  const srcLabel = edid.length ? "來源：螢幕 EDID" : "來源：顯示卡驅動";
  const res = src.length ? bestResolution(src) : null;
  const hz = src.length ? bestRefresh(src) : null;
  const cur = d.current;
  const pref = d.edid?.preferred;
  const exact = d.timing?.hz;

  const stats = [
    statCard("plugsConnected", "連接方式", d.connection.label, d.edid?.interface ? `EDID 宣告：${d.edid.interface}` : `輸出技術代碼 ${d.connection.code}`, { accent: true, text: true }),
    statCard("monitor", "目前模式", cur ? fmtRes(cur.width, cur.height) : "—", cur ? `@ ${exact ? exact.toFixed(3) : cur.hz} Hz · ${cur.bpp}-bit` : ""),
    statCard("star", "原生解析度", pref ? fmtRes(pref.width, pref.height) : "—", pref ? `@ ${fmtHz(pref.hz)} Hz（EDID 偏好時序）` : "EDID 未提供"),
    statCard("ruler", "最高解析度", res ? fmtRes(res.width, res.height) : "—", res ? `最高 ${fmtHz(maxHzAt(src, res.width, res.height))} Hz · ${srcLabel}` : ""),
    statCard("waveform", "最高更新率", hz ? `${fmtHz(hz.hz)} Hz` : "—", hz ? `@ ${fmtRes(hz.width, hz.height)} · ${srcLabel}` : ""),
  ].join("");

  return `<div class="view" data-view="${esc(d.id)}">
    <header class="page-head">
      <div class="page-title">
        <h1>${esc(d.name)}</h1>
        <p class="mono">${esc(d.id)} · ${esc(d.adapterDesc)}</p>
      </div>
      <div class="badges">
        <span class="badge badge-conn">${icon(connIcon(d.connection.kind))}${esc(d.connection.label)}</span>
        <span class="badge badge-ok"><span class="badge-dot" aria-hidden="true"></span>使用中</span>
        ${d.isPrimary ? `<span class="badge badge-star">${icon("star")}主螢幕</span>` : ""}
      </div>
    </header>
    <div class="stats">${stats}</div>
    ${renderModes(d)}
    <div class="two-col">${renderConnection(d)}${renderEdid(d)}</div>
    ${renderRaw(d)}
  </div>`;
}

function renderMain() {
  const host = $("#main-inner");
  host.setAttribute("aria-busy", String(state.loading));
  const d = selected();
  if (state.loading && !state.displays.length) host.innerHTML = renderSkeleton();
  else if (state.error && !state.displays.length) host.innerHTML = renderError();
  else if (!d) host.innerHTML = renderEmpty();
  else host.innerHTML = renderDisplay(d);
}

/** Re-render only the modes card (filter typing must not steal input focus). */
function rerenderModes() {
  const d = selected();
  const card = $("#modes-h")?.closest("section");
  if (!d || !card) return renderMain();
  const wasFiltering = document.activeElement?.id === "mode-filter";
  const caret = wasFiltering ? document.activeElement.selectionStart : null;
  card.outerHTML = renderModes(d);
  if (wasFiltering) {
    const input = $("#mode-filter");
    input.focus();
    input.setSelectionRange(caret, caret);
  }
}

/* ============================ actions ============================ */
function select(id, { focus = false } = {}) {
  if (id === state.selectedId) return;
  state.selectedId = id;
  state.filter = "";
  state.hexOpen = false;
  renderSidebar();
  renderMain();
  $("#main").scrollTop = 0;
  if (focus) $(`.display-item[data-id="${CSS.escape(id)}"]`)?.focus();
}

async function load({ silent = false, quiet = false } = {}) {
  const btn = $("#refresh-btn");
  if (!silent) {
    state.loading = true;
    if (!state.displays.length) renderMain();
  }
  btn.classList.add("is-busy");
  btn.disabled = true;
  try {
    const next = await fetchDisplays();
    const changed = JSON.stringify(next) !== JSON.stringify(state.displays);
    state.error = "";
    state.displays = next;
    if (!next.some((d) => d.id === state.selectedId)) {
      state.selectedId = (next.find((d) => d.isPrimary) ?? next[0])?.id ?? null;
    }
    state.lastLoad = Date.now();
    state.loading = false;
    if (changed || !silent) {
      renderSidebar();
      renderMain();
    }
    if (!silent && !quiet) toast(`已偵測到 ${next.length} 台螢幕`);
  } catch (err) {
    state.loading = false;
    state.error = String(err);
    if (!state.displays.length) renderMain();
    else toast(`重新偵測失敗：${state.error}`);
  } finally {
    state.loading = false;
    $("#main-inner").setAttribute("aria-busy", "false");
    btn.classList.remove("is-busy");
    btn.disabled = false;
  }
}

function applyTheme(theme) {
  const root = document.documentElement;
  root.setAttribute("data-theme", theme);
  store.set("rc-theme", theme);
  $("#theme-icon").innerHTML = ICONS[theme === "dark" ? "sun" : "moon"];
  $("#theme-label").textContent = theme === "dark" ? "淺色主題" : "深色主題";
}
const currentTheme = () =>
  document.documentElement.getAttribute("data-theme") ?? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark");

/* ============================ display mode change ============================ */
// Flow: confirm -> apply dynamically (not saved) -> "keep these settings?" with a
// countdown -> keep (saved to the registry) or revert to the previous mode.
// The countdown protects against a mode the monitor cannot show (black screen).
const KEEP_SECONDS = 15;
const flow = { phase: null, display: null, from: null, to: null, applied: null, busy: false, error: "", remaining: 0, timer: 0 };

const modeText = (m) => `${fmtRes(m.width, m.height)} @ ${fmtHz(m.hz)} Hz${m.interlaced ? "（交錯式）" : ""}`;

function renderDialog() {
  const dlg = $("#mode-dialog");
  const busy = flow.busy ? "disabled" : "";
  const spinner = flow.busy ? icon("arrowsClockwise", "spin") : "";
  const compare = `<div class="mode-compare">
      <span class="mc-label">目前</span><span class="mc-value mono">${esc(modeText(flow.from))}</span>
      <span class="mc-label">變更為</span><span class="mc-value mono is-target">${esc(modeText(flow.to))}</span>
    </div>`;
  const error = flow.error ? `<p class="dlg-error" role="alert">${icon("warningCircle")}<span>${esc(flow.error)}</span></p>` : "";

  if (flow.phase === "confirm") {
    dlg.innerHTML = `<div class="dlg">
      <div class="dlg-icon">${icon("monitor")}</div>
      <h2 class="dlg-title" id="dlg-title">變更顯示設定？</h2>
      <p class="dlg-desc" id="dlg-desc">將 <strong>${esc(flow.display.name)}</strong> 的解析度與更新率變更如下。</p>
      ${compare}
      <p class="dlg-note">${icon("info")}<span>套用後會詢問是否保留；若 ${KEEP_SECONDS} 秒內未確認（例如畫面無法顯示），將自動還原為目前的設定。</span></p>
      ${error}
      <div class="dlg-actions">
        <button type="button" class="btn btn-outline" data-dlg="cancel" ${busy} autofocus>取消</button>
        <button type="button" class="btn btn-primary" data-dlg="apply" ${busy}>${spinner}${flow.busy ? "套用中…" : "套用"}</button>
      </div>
    </div>`;
  } else if (flow.phase === "keep") {
    dlg.innerHTML = `<div class="dlg">
      <div class="dlg-icon is-ok">${icon("check")}</div>
      <h2 class="dlg-title" id="dlg-title">要保留這些顯示設定嗎？</h2>
      <p class="dlg-desc" id="dlg-desc">已套用 <strong class="mono">${esc(modeText(flow.applied))}</strong>。
        將在 <strong class="countdown mono" id="countdown">${flow.remaining}</strong> 秒後還原為 <span class="mono">${esc(modeText(flow.from))}</span>。</p>
      <div class="countdown-bar" aria-hidden="true"><span style="animation-duration:${KEEP_SECONDS}s"></span></div>
      ${error}
      <div class="dlg-actions">
        <button type="button" class="btn btn-outline" data-dlg="revert" ${busy}>還原</button>
        <button type="button" class="btn btn-primary" data-dlg="keep" ${busy} autofocus>${spinner}保留變更</button>
      </div>
    </div>`;
  }
  dlg.querySelector("[autofocus]:not([disabled])")?.focus();
}

function openModeDialog(display, to) {
  const cur = display.current;
  flow.phase = "confirm";
  flow.display = display;
  flow.from = { width: cur.width, height: cur.height, hz: cur.hz, interlaced: !!cur.interlaced, exactHz: display.timing?.hz };
  flow.to = to;
  flow.applied = null;
  flow.busy = false;
  flow.error = "";
  renderDialog();
  $("#mode-dialog").showModal();
  renderDialog(); // re-run focus now that the dialog is open
}

function closeModeDialog() {
  clearInterval(flow.timer);
  flow.phase = null;
  const dlg = $("#mode-dialog");
  if (dlg.open) dlg.close();
}

async function applyMode() {
  flow.busy = true;
  flow.error = "";
  renderDialog();
  try {
    const applied = await call("set_display_mode", { id: flow.display.id, mode: flow.to, persist: false });
    if (applied.restartRequired) {
      closeModeDialog();
      toast("此變更需要重新開機才會生效");
      load({ quiet: true });
      return;
    }
    flow.applied = applied;
    flow.phase = "keep";
    flow.busy = false;
    flow.remaining = KEEP_SECONDS;
    renderDialog();
    clearInterval(flow.timer);
    flow.timer = setInterval(() => {
      flow.remaining -= 1;
      const el = $("#countdown");
      if (el) el.textContent = flow.remaining;
      if (flow.remaining <= 0) revertMode({ auto: true });
    }, 1000);
  } catch (err) {
    flow.busy = false;
    flow.error = `無法套用：${err}`;
    renderDialog();
  }
}

async function keepMode() {
  clearInterval(flow.timer);
  flow.busy = true;
  renderDialog();
  try {
    // Re-apply with persist so the mode survives sign-out / reboot.
    await call("set_display_mode", { id: flow.display.id, mode: flow.applied, persist: true });
    const text = modeText(flow.applied);
    closeModeDialog();
    toast(`已套用並保留 ${text}`);
  } catch (err) {
    flow.busy = false;
    flow.error = `無法儲存設定：${err}`;
    renderDialog();
    return;
  }
  load({ quiet: true });
}

async function revertMode({ auto = false } = {}) {
  if (flow.phase !== "keep") return;
  clearInterval(flow.timer);
  flow.busy = true;
  renderDialog();
  const from = { width: flow.from.width, height: flow.from.height, hz: flow.from.hz, interlaced: flow.from.interlaced };
  try {
    await call("set_display_mode", { id: flow.display.id, mode: from, persist: false });
    closeModeDialog();
    toast(`${auto ? "未確認，" : ""}已還原為 ${modeText(flow.from)}`);
  } catch (err) {
    closeModeDialog();
    toast(`還原失敗：${err}`);
  }
  load({ quiet: true });
}

function bindModeDialog() {
  const dlg = $("#mode-dialog");
  dlg.addEventListener("click", (ev) => {
    const act = ev.target.closest("[data-dlg]")?.dataset.dlg;
    if (!act || flow.busy) return;
    if (act === "cancel") closeModeDialog();
    else if (act === "apply") applyMode();
    else if (act === "keep") keepMode();
    else if (act === "revert") revertMode();
  });
  // Esc: cancel before applying, revert after applying, ignored while busy.
  dlg.addEventListener("cancel", (ev) => {
    ev.preventDefault();
    if (flow.busy) return;
    if (flow.phase === "keep") revertMode();
    else closeModeDialog();
  });
}

/* ============================ events ============================ */
function bind() {
  $("#sidebar-toggle").addEventListener("click", () => setSidebar($("#app").dataset.sidebar !== "collapsed"));
  $("#refresh-btn").addEventListener("click", () => load());
  $("#theme-btn").addEventListener("click", () => applyTheme(currentTheme() === "dark" ? "light" : "dark"));

  $("#display-list").addEventListener("click", (ev) => {
    const btn = ev.target.closest(".display-item");
    if (btn) select(btn.dataset.id);
  });
  // Arrow keys move through the display list (selection follows focus).
  $("#display-list").addEventListener("keydown", (ev) => {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(ev.key)) return;
    const ids = state.displays.map((d) => d.id);
    let i = ids.indexOf(state.selectedId);
    if (ev.key === "ArrowDown") i = Math.min(ids.length - 1, i + 1);
    else if (ev.key === "ArrowUp") i = Math.max(0, i - 1);
    else i = ev.key === "Home" ? 0 : ids.length - 1;
    ev.preventDefault();
    if (ids[i]) select(ids[i], { focus: true });
  });

  const main = $("#main-inner");
  main.addEventListener("click", async (ev) => {
    const tab = ev.target.closest("[data-tab]");
    if (tab) { state.tab = tab.dataset.tab; rerenderModes(); return; }
    const act = ev.target.closest("[data-action]")?.dataset.action;
    if (act === "refresh") load();
    else if (act === "set-mode" || act === "mode-unavailable") {
      const el = ev.target.closest("[data-action]");
      const to = { width: +el.dataset.w, height: +el.dataset.h, hz: +el.dataset.hz, interlaced: el.dataset.il === "1" };
      const d = selected();
      if (act === "mode-unavailable") toast(`顯示卡驅動未提供 ${modeText(to)}，無法套用`);
      else if (!d?.current) toast("無法讀取目前的顯示設定");
      else openModeDialog(d, to);
    } else if (act === "toggle-hex") {
      state.hexOpen = !state.hexOpen;
      const d = selected();
      const sec = $("#hex-h")?.closest("section");
      if (d && sec) { sec.outerHTML = renderRaw(d); $(".hex-toggle")?.focus(); }
    } else if (act === "copy-hex") {
      const hex = selected()?.edidHex;
      try {
        await navigator.clipboard.writeText(hex.match(/../g).join(" "));
        toast("已複製 EDID 十六進位內容");
      } catch {
        toast("無法存取剪貼簿");
      }
    }
  });
  main.addEventListener("input", (ev) => {
    if (ev.target.id === "mode-filter") { state.filter = ev.target.value; rerenderModes(); }
  });

  document.addEventListener("keydown", (ev) => {
    if (ev.ctrlKey && ev.key.toLowerCase() === "b") { ev.preventDefault(); $("#sidebar-toggle").click(); }
    else if (ev.key === "F5") { ev.preventDefault(); load(); }
  });
  // Pick up hot-plugged displays / changed modes when the user comes back to the window.
  window.addEventListener("focus", () => { if (!flow.phase && Date.now() - state.lastLoad > 3000) load({ silent: true }); });
  bindModeDialog();
}

/* ============================ boot ============================ */
hydrateIcons();
$("#brand-icon").innerHTML = ICONS.monitor;
setSidebar(store.get("rc-sidebar") === "collapsed");
applyTheme(currentTheme());
bind();
renderMain();
load({ quiet: true });
