/* 小智音箱控制台 —— 原生 JS，无外部依赖 */
(() => {
  "use strict";

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  const state = {
    status: null,
    ws: null,
    wsTimer: null,
    dragging: false,
    volumeTimer: null,
    volumeHold: 0,
    lastVolume: 60,
    radioPlaying: false,
    currentTab: "overview",
    wifiTarget: "",
    logTimer: null,
    player: null,
    playerAt: 0,
    onlineSource: "wy",
    onlineItems: [],
    onlineQuery: "",
    onlineLoaded: false,
    onlineLoading: false,
    onlineIndex: -1,
    onlineMode: "recommend",
    musicAt: 0,
    lyricKey: "",
    lyricLines: [],
    lyricAt: -1,
    lyricP: 0,
    lyricBuilt: false,
    lyricScrollIdx: -1,
    lyricClockKey: "",
    lyricClockBase: 0,
    lyricClockAt: 0,
    lyricClockPaused: false,
    lyricLastMs: 0,
    lyricPlaceholderText: "暂无歌词",
    lyricScroll: 0,
    lyricCanvas: null,
    lyricCtx: null,
    lyricCanvasW: 0,
    lyricCanvasH: 0,
    lyricDpr: 1,
    btCoverKey: "",
    btCover: "",
  };

  const LYRIC_CANVAS = (() => {
    try {
      return !!document.createElement("canvas").getContext("2d");
    } catch (_) {
      return false;
    }
  })();

  const STATE_TEXT = {
    boot: "启动中",
    provision: "配网模式",
    connecting: "连接网络中",
    idle: "待机",
    listening: "聆听中",
    thinking: "思考中",
    speaking: "播报中",
    bt_playing: "蓝牙播放",
    music: "音乐播放",
    ota: "升级中",
    error: "故障",
  };

  

  // ---------- 基础 ----------
  async function api(path, body) {
    const opt = body === undefined
      ? { method: "GET" }
      : {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        };
    const res = await fetch(path, opt);
    let json = null;
    try {
      json = await res.json();
    } catch (_) {
      throw new Error(`响应格式错误 (HTTP ${res.status})`);
    }
    if (!res.ok || json.ok === false) {
      throw new Error(json.error || `HTTP ${res.status}`);
    }
    return json;
  }

  function toast(msg, type = "") {
    const el = document.createElement("div");
    el.className = `toast ${type}`;
    el.textContent = msg;
    $("#toastWrap").appendChild(el);
    setTimeout(() => {
      el.style.opacity = "0";
      el.style.transform = "translateY(6px)";
      setTimeout(() => el.remove(), 220);
    }, 2600);
  }

  function esc(s) {
    return String(s ?? "").replace(/[&<>"']/g, (c) => ({
      "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
    }[c]));
  }

  function fmtUptime(sec) {
    sec = Math.max(0, Math.floor(sec || 0));
    const d = Math.floor(sec / 86400);
    const h = Math.floor((sec % 86400) / 3600);
    const m = Math.floor((sec % 3600) / 60);
    if (d) return `${d}天${h}时`;
    if (h) return `${h}时${m}分`;
    return `${m}分`;
  }

  function fmtMb(kb) {
    return `${Math.round((kb || 0) / 1024)} MB`;
  }

  function signalBars(rssi) {
    let n = 0;
    if (rssi < 0) {
      if (rssi >= -50) n = 4;
      else if (rssi >= -60) n = 3;
      else if (rssi >= -70) n = 2;
      else n = 1;
    }
    const label = n >= 4 ? "信号很强" : n === 3 ? "信号良好" : n === 2 ? "信号一般" : n === 1 ? "信号较弱" : "无信号";
    return `<span class="signal" role="img" aria-label="${label}">${[0, 1, 2, 3].map((i) => `<i class="${i < n ? "on" : ""}"></i>`).join("")}</span>`;
  }

  // ---------- WebSocket ----------
  function connectWS() {
    clearTimeout(state.wsTimer);
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const ws = new WebSocket(`${proto}://${location.host}/api/v1/ws`);
    state.ws = ws;

    ws.onopen = () => {
      if (state.status) renderConnection(state.status);
      else $("#connDot").className = "dot online";
    };
    ws.onmessage = (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch (_) { return; }
      if (msg.event) {
        if (msg.event === "state" && state.status) {
          state.status.state = msg.state;
          renderConnection(state.status);
        }
        return;
      }
      render(msg);
    };
    ws.onclose = () => {
      $("#connDot").className = "dot offline";
      state.wsTimer = setTimeout(connectWS, 2000);
    };
    ws.onerror = () => ws.close();
  }

  // ---------- 渲染 ----------
  function render(st) {
    if (!st || st.ok === false) return;
    state.status = st;
    renderConnection(st);

    const vol = Number(st.volume ?? 0);
    if (!state.dragging && Date.now() >= state.volumeHold) {
      $("#volume").value = vol;
      $("#volValue").textContent = vol;
    }
    if (vol > 0) state.lastVolume = vol;
    const volMuted = vol <= 0;
    $("#iconVolOn").classList.toggle("hidden", volMuted);
    $("#iconVolOff").classList.toggle("hidden", !volMuted);
    $("#btnMute").classList.toggle("active", volMuted);
    $("#btnMute").setAttribute("aria-pressed", String(volMuted));

    const mic = st.mic || {};
    const micLevel = Number(mic.level ?? 0);
    const micMuted = !!mic.mute;
    $("#micBar").style.width = `${micLevel}%`;
    $("#micText").textContent = micMuted ? "静音" : `${micLevel}%`;
    $("#micMeter").setAttribute("aria-valuenow", String(Math.round(micLevel)));
    $("#micMeter").setAttribute("aria-valuetext", micMuted ? "已静音" : `${Math.round(micLevel)}%`);
    $("#iconMicOn").classList.toggle("hidden", micMuted);
    $("#iconMicOff").classList.toggle("hidden", !micMuted);
    $("#btnMicQuick").classList.toggle("active", micMuted);
    $("#btnMicQuick").setAttribute("aria-pressed", String(micMuted));
    $("#micChannels").innerHTML = (mic.channels || [])
      .slice(0, 4)
      .map((v, i) => `<span class="pill">CH${i} ${v}%</span>`)
      .join("");

    const wifi = st.wifi || {};
    const bt = st.bt || {};
    const sys = st.sys || {};
    const dev = st.device || {};
    const voice = st.voice || {};

    $("#deviceName").textContent = dev.name || "小智音箱";
    $("#verChip").textContent = `v${dev.version || "0.1"}`;
    $("#wifiStat").textContent = wifi.connected ? "已连接" : "未连接";
    $("#wifiSub").textContent = wifi.connected
      ? `${wifi.ssid || "—"} · ${wifi.signal || 0} dBm`
      : "等待配网";
    $("#btStat").textContent = bt.connected ? "已连接" : "未连接";
    $("#btSub").textContent = bt.connected ? (bt.alias || "—") : (bt.powered ? "可连接" : "未开启");

    renderBt(st);
    renderWifi(st);
    renderProvision(st);
    renderMusic(st);
    renderPlayer(st);
    renderVoice(st);
    renderLed(st);
    renderKeys(st);
    renderServices(st);
    renderSystem(st);
    renderAbout(st);
  }

  function renderConnection(st) {
    let name = STATE_TEXT[st.state] || st.state || "未知";
    if (st.state === "music") {
      const kind = st.music?.kind || "radio";
      name = kind === "online" ? "在线音乐" : (kind === "local" ? "本地音乐" : "电台播放");
    }
    $("#stateText").textContent = name;
    const dot = $("#connDot");
    dot.className = "dot";
    if (st.music?.playing) dot.classList.add("playing");
    else if (st.state === "error") dot.classList.add("offline");
    else dot.classList.add("online");

    /* state is shown once in the voice orb below */
    $("#voiceOrb").classList.toggle("active", ["listening", "thinking", "speaking"].includes(st.state));
    const orbText = { listening: "聆听中", thinking: "思考中", speaking: "播报中" }[st.state] || "待机";
    $("#voiceOrb span").textContent = orbText;
  }

  

  function renderBt(st) {
    const bt = st.bt || {};
    $("#btAlias").textContent = bt.alias || "—";
    $("#btAlias2").textContent = bt.alias || "小智音响-XXXX";
    $("#btAddr").textContent = bt.adapter || "—";
    $("#btDiscoverable").textContent = bt.discoverable ? "是" : "否";
    $("#btConnected").textContent = `${bt.connected || 0} 台`;
    $("#btCodec").textContent = bt.codec || "—";
    $("#btPower").checked = !!bt.powered;
  }

  function renderWifi(st) {
    const wifi = st.wifi || {};
    $("#wifiTag").textContent = wifi.connected ? "已连接" : "未连接";
    $("#wifiSsid").textContent = wifi.ssid || "—";
    $("#wifiIp").textContent = wifi.ip || "—";
    $("#wifiSignal").innerHTML = wifi.connected
      ? `${signalBars(wifi.signal)} <span class="mono small">${wifi.signal || 0} dBm</span>`
      : "—";
    $("#wifiUrl").textContent = wifi.ip ? `http://${wifi.ip}/` : "—";
  }

  function fmtTime(ms) {
    ms = Math.max(0, Number(ms) || 0);
    const s = Math.floor(ms / 1000);
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  }

  const LYRIC_CACHE = new Map();
  const LYRIC_WINDOW = 7;

  function lyricProgressAt(lines, idx, ms) {
    const cur = lines[idx];
    if (!cur) return 0;
    const next = lines[idx + 1];
    const fallback = Number(state.status?.music?.duration_ms || state.player?.duration_ms || 0);
    const end = next ? next.t : Math.max(cur.t + 6000, fallback || cur.t + 6000);
    const span = Math.max(1, end - cur.t);
    return Math.max(0, Math.min(100, ((ms - cur.t) / span) * 100));
  }

  function lyricCanvasTheme() {
    const light = document.documentElement.dataset.theme === "light";
    return {
      normal: light ? "#52606f" : "#9aa8b8",
      dim: light ? "rgba(15,23,42,.30)" : "rgba(255,255,255,.30)",
      active: light ? "#0f172a" : "#f8fbff",
    };
  }

  function drawLyricCanvas(ms) {
    const c = state.lyricCanvas;
    const ctx = state.lyricCtx;
    if (!c || !ctx) return;
    const w = state.lyricCanvasW;
    const h = state.lyricCanvasH;
    if (w <= 0 || h <= 0) return;
    const theme = lyricCanvasTheme();
    const vp = $("#playerLyrics");
    const lh = parseFloat(getComputedStyle(vp).getPropertyValue("--lyric-line-h")) || 24;
    const lines = state.lyricLines || [];

    ctx.setTransform(state.lyricDpr, 0, 0, state.lyricDpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.save();
    ctx.beginPath();
    ctx.rect(8, 0, w - 16, h);
    ctx.clip();

    if (!lines.length) {
      ctx.font = '500 15px "HarmonyOS Sans SC", "PingFang SC", sans-serif';
      ctx.fillStyle = theme.normal;
      ctx.fillText(state.lyricPlaceholderText || "暂无歌词", w / 2, h / 2);
      ctx.restore();
      applyLyricCanvasFade(ctx, w, h);
      c.setAttribute("aria-label", state.lyricPlaceholderText || "暂无歌词");
      return;
    }

    const idx = Math.max(0, Math.min(lines.length - 1, state.lyricAt));
    if (state.lyricScroll === null || state.lyricScroll === undefined) state.lyricScroll = idx;
    state.lyricScroll += (idx - state.lyricScroll) * 0.18;
    if (Math.abs(state.lyricScroll - idx) < 0.01) state.lyricScroll = idx;

    const first = Math.max(0, Math.floor(state.lyricScroll) - 6);
    const last = Math.min(lines.length - 1, Math.ceil(state.lyricScroll) + 6);
    const p = state.lyricP || 0;
    let activeText = "";
    for (let i = first; i <= last; i++) {
      const y = h / 2 + (i - state.lyricScroll) * lh;
      if (y < -lh || y > h + lh) continue;
      const active = i === idx;
      const dist = Math.min(1, Math.abs(i - state.lyricScroll));
      const size = 15 + 3 * Math.max(0, 1 - dist);
      const text = lines[i].text;
      ctx.font = `${active ? 600 : 500} ${size}px "HarmonyOS Sans SC", "PingFang SC", sans-serif`;
      ctx.fillStyle = active ? theme.dim : theme.normal;
      ctx.globalAlpha = active ? 1 : Math.max(0.35, 0.72 - dist * 0.12);
      ctx.fillText(text, w / 2, y);
      if (active) {
        activeText = text;
        if (p > 0.01) {
          const tw = ctx.measureText(text).width;
          ctx.save();
          ctx.beginPath();
          ctx.rect(w / 2 - tw / 2, y - size, tw * (p / 100), size * 2);
          ctx.clip();
          ctx.fillStyle = theme.active;
          ctx.fillText(text, w / 2, y);
          ctx.restore();
        }
      }
    }
    ctx.globalAlpha = 1;
    ctx.restore();
    applyLyricCanvasFade(ctx, w, h);
    if (activeText) c.setAttribute("aria-label", `歌词：${activeText}`);
  }

  function applyLyricCanvasFade(ctx, w, h) {
    const g = ctx.createLinearGradient(0, 0, 0, h);
    g.addColorStop(0, "rgba(0,0,0,0)");
    g.addColorStop(0.16, "rgba(0,0,0,1)");
    g.addColorStop(0.84, "rgba(0,0,0,1)");
    g.addColorStop(1, "rgba(0,0,0,0)");
    ctx.globalCompositeOperation = "destination-in";
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, w, h);
    ctx.globalCompositeOperation = "source-over";
  }

  function resizeLyricCanvas() {
    if (!LYRIC_CANVAS || !state.lyricCanvas) return;
    const vp = $("#playerLyrics");
    const c = state.lyricCanvas;
    const w = Math.max(1, Math.round(vp.clientWidth));
    const h = Math.max(1, Math.round(vp.clientHeight));
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    state.lyricCanvasW = w;
    state.lyricCanvasH = h;
    state.lyricDpr = dpr;
    c.width = Math.round(w * dpr);
    c.height = Math.round(h * dpr);
    c.style.width = `${w}px`;
    c.style.height = `${h}px`;
  }

  function initLyricCanvas() {
    if (!LYRIC_CANVAS) return;
    const vp = $("#playerLyrics");
    const c = $("#lyricCanvas");
    if (!vp || !c) return;
    state.lyricCanvas = c;
    state.lyricCtx = c.getContext("2d");
    if (!state.lyricCtx) return;
    vp.classList.add("canvas-mode");
    const track = $("#lyricTrack");
    if (track) track.setAttribute("aria-hidden", "true");
    resizeLyricCanvas();
    if (window.ResizeObserver) {
      new ResizeObserver(() => {
        resizeLyricCanvas();
        drawLyricCanvas(state.lyricLastMs);
      }).observe(vp);
    }
    if (document.fonts?.ready) {
      document.fonts.ready.then(() => drawLyricCanvas(state.lyricLastMs));
    }
    drawLyricCanvas(0);
  }

  function currentLyricMs() {
    const now = Date.now();
    const m = state.status?.music;
    if (m?.playing && (m.kind === "online" || m.kind === "local")) {
      const key = `${m.source || m.kind}:${m.song_id || m.name || ""}`;
      const pos = Math.max(0, Number(m.position_ms) || 0);
      if (state.lyricClockKey !== key) {
        state.lyricClockKey = key;
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
        state.lyricClockPaused = !!m.paused;
      }
      if (m.paused) {
        if (!state.lyricClockPaused) {
          state.lyricClockPaused = true;
          state.lyricClockBase = pos;
          state.lyricClockAt = now;
        }
        return Math.min(pos, Number(m.duration_ms) || pos);
      }
      if (state.lyricClockPaused) {
        state.lyricClockPaused = false;
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
      }
      let local = state.lyricClockBase + (now - state.lyricClockAt);
      /* Catch up if the server is ahead, but never pull the clock backwards
       * for ordinary status latency. Only a clear restart (pos near 0) resets. */
      if (pos > local + 1500) {
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
        local = pos;
      } else if (pos < 1000 && local > 3000) {
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
        local = pos;
      }
      const dur = Number(m.duration_ms) || 0;
      return dur > 0 ? Math.min(local, dur) : local;
    }

    const p = state.player;
    if (p?.available) {
      const key = `bt:${p.title || ""}:${p.artist || ""}`;
      const pos = Math.max(0, Number(p.position_ms) || 0);
      if (state.lyricClockKey !== key) {
        state.lyricClockKey = key;
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
        state.lyricClockPaused = p.status !== "playing";
      }
      if (p.status !== "playing") return pos;
      if (state.lyricClockPaused) {
        state.lyricClockPaused = false;
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
      }
      let local = state.lyricClockBase + (now - state.lyricClockAt);
      if (pos > local + 1500) {
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
        local = pos;
      } else if (pos < 1000 && local > 3000) {
        state.lyricClockBase = pos;
        state.lyricClockAt = now;
        local = pos;
      }
      return local;
    }
    return state.lyricLastMs || 0;
  }

  function lyricTrackScroll(idx) {
    const vp = $("#playerLyrics");
    const track = $("#lyricTrack");
    if (!vp || !track) return;
    const lh = parseFloat(getComputedStyle(vp).getPropertyValue("--lyric-line-h")) || 24;
    const h = vp.clientHeight || 180;
    track.style.transform = `translateY(${h / 2 - (idx + 0.5) * lh}px)`;
  }

  function setLyricPlaceholder(text) {
    state.lyricPlaceholderText = text || "暂无歌词";
    state.lyricAt = -1;
    state.lyricP = 0;
    state.lyricBuilt = false;
    state.lyricScroll = null;
    if (LYRIC_CANVAS) {
      drawLyricCanvas(state.lyricLastMs);
      return;
    }
    const track = $("#lyricTrack");
    if (!track) return;
    const rows = [];
    for (let i = 0; i < 7; i++) {
      rows.push(`<div class="lyric-line${i === 3 ? " active lyric-placeholder" : ""}">${i === 3 ? esc(text) : ""}</div>`);
    }
    track.innerHTML = rows.join("");
    state.lyricScrollIdx = 3;
    lyricTrackScroll(3);
  }
  const DEFAULT_COVER = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#7dd3fc"/><stop offset="1" stop-color="#a78bfa"/></linearGradient></defs><rect width="200" height="200" rx="100" fill="#0b1118"/><circle cx="100" cy="100" r="72" fill="url(#g)" opacity=".95"/><circle cx="100" cy="100" r="26" fill="#0b1118" opacity=".55"/><text x="100" y="116" text-anchor="middle" font-size="54" fill="#0b1118" font-family="sans-serif">♪</text></svg>`
  );

  function parseLrc(raw) {
    const out = [];
    const lines = String(raw || "").split(/\r?\n/);
    for (const line of lines) {
      const times = [];
      const re = /\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g;
      let m;
      while ((m = re.exec(line))) {
        const ms = m[3] ? Number((m[3] + "00").slice(0, 3)) : 0;
        times.push((Number(m[1]) * 60 + Number(m[2])) * 1000 + ms);
      }
      const text = line.replace(/\[[^\]]*\]/g, "").replace(/<\d+,\d+(?:,\d+)?>/g, "").trim();
      if (!times.length || !text) continue;
      for (const t of times) out.push({ t, text });
    }
    out.sort((a, b) => a.t - b.t);
    return out;
  }

  function renderLyricAt(ms) {
    const lines = state.lyricLines || [];
    if (LYRIC_CANVAS) {
      if (!lines.length) {
        drawLyricCanvas(ms);
        return;
      }
      if (state.lyricAt >= 0 && lines[state.lyricAt] && ms + 500 < lines[state.lyricAt].t) {
        state.lyricAt = -1;
        state.lyricP = 0;
      }
      let idx = 0;
      for (let i = 0; i < lines.length; i++) {
        if (lines[i].t <= ms) idx = i;
        else break;
      }
      if (state.lyricAt >= 0 && idx < state.lyricAt) idx = state.lyricAt;
      if (state.lyricAt !== idx) {
        state.lyricAt = idx;
        state.lyricP = 0;
        if (state.lyricScroll === null || state.lyricScroll === undefined) state.lyricScroll = idx;
      }
      let p = lyricProgressAt(lines, idx, ms);
      if (p < state.lyricP) p = state.lyricP;
      state.lyricP = p;
      state.lyricLastMs = ms;
      drawLyricCanvas(ms);
      return;
    }
    if (!lines.length) {
      if (state.lyricBuilt) setLyricPlaceholder("暂无歌词");
      return;
    }
    /* Playback restarted from the beginning: allow the track to scroll back. */
    if (state.lyricAt >= 0 && lines[state.lyricAt] && ms + 500 < lines[state.lyricAt].t) {
      state.lyricAt = -1;
      state.lyricP = 0;
    }
    let idx = 0;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].t <= ms) idx = i;
      else break;
    }
    /* Do not jump to a previous line when status position jitters. */
    if (state.lyricAt >= 0 && idx < state.lyricAt) idx = state.lyricAt;
    const track = $("#lyricTrack");
    if (!track) return;
    if (!state.lyricBuilt) {
      track.innerHTML = lines.map((line, i) =>
        `<div class="lyric-line" data-i="${i}">${esc(line.text)}</div>`).join("");
      state.lyricBuilt = true;
      state.lyricAt = -1;
      state.lyricP = 0;
      state.lyricScrollIdx = -1;
    }
    if (state.lyricScrollIdx !== idx) {
      state.lyricScrollIdx = idx;
      lyricTrackScroll(idx);
    }
    if (state.lyricAt !== idx) {
      track.querySelectorAll(".lyric-line.active").forEach((el) => {
        el.classList.remove("active");
        const old = el.querySelector(".lyric-fill");
        if (old) old.remove();
      });
      const active = track.querySelector(`.lyric-line[data-i="${idx}"]`);
      if (!active) return;
      active.classList.add("active");
      const fill = document.createElement("span");
      fill.className = "lyric-fill";
      fill.setAttribute("aria-hidden", "true");
      fill.textContent = lines[idx].text;
      active.appendChild(fill);
      state.lyricAt = idx;
      state.lyricP = 0;
    }
    let p = lyricProgressAt(lines, idx, ms);
    /* Server position can jitter backwards; never rewind the wipe. */
    if (p < state.lyricP) p = state.lyricP;
    state.lyricP = p;
    const fill = track.querySelector(`.lyric-line[data-i="${idx}"] .lyric-fill`);
    if (fill) fill.style.setProperty("--p", `${p.toFixed(2)}%`);
    state.lyricLastMs = ms;
  }

  function startLyricAnimation() {
    let last = 0;
    const tick = (ts) => {
      if (state.lyricLines?.length && ts - last >= 16) {
        last = ts;
        renderLyricAt(currentLyricMs());
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  function clearLyrics() {
    state.lyricKey = "";
    state.lyricLines = [];
    state.lyricAt = -1;
    state.lyricP = 0;
    state.lyricBuilt = false;
    setLyricPlaceholder("暂无歌词");
  }

  async function ensureBtLyrics(title, artist) {
    if (!title) {
      if (state.lyricKey) clearLyrics();
      return;
    }
    const key = `bt:${title}:${artist || ""}`;
    if (key === state.lyricKey) return;
    state.lyricKey = key;
    state.lyricLines = [];
    setLyricPlaceholder("加载歌词…");
    if (LYRIC_CACHE.has(key)) {
      state.lyricLines = LYRIC_CACHE.get(key);
      renderLyricAt(state.player?.position_ms || 0);
      return;
    }
    try {
      const j = await api(`/api/v1/online/lyric/search?title=${encodeURIComponent(title)}&artist=${encodeURIComponent(artist || "")}`);
      state.lyricLines = parseLrc(j.lrc || "");
      LYRIC_CACHE.set(key, state.lyricLines);
      renderLyricAt(state.player?.position_ms || 0);
    } catch (_) {
      state.lyricLines = [];
      renderLyricAt(0);
    }
  }

  async function ensureBtCover(title, artist) {
    if (!title) {
      state.btCoverKey = "";
      return;
    }
    const key = `bt:${title}:${artist || ""}`;
    if (key === state.btCoverKey) return;
    state.btCoverKey = key;
    try {
      const j = await api(`/api/v1/player/cover?title=${encodeURIComponent(title)}&artist=${encodeURIComponent(artist || "")}`);
      if (!j.cover || state.btCoverKey !== key) return;
      state.btCover = j.cover;
      const rc = $("#radioCover");
      rc.onerror = () => { rc.onerror = null; rc.src = DEFAULT_COVER; };
      rc.src = j.cover;
      rc.classList.remove("hidden");
    } catch (_) {
      /* keep the default cover */
    }
  }

  async function ensureLyrics(m) {
    if (!m || m.kind !== "online" || !m.source || !m.song_id) {
      if (state.lyricKey) clearLyrics();
      return;
    }
    const key = `${m.source}:${m.song_id}`;
    if (key === state.lyricKey) return;
    state.lyricKey = key;
    state.lyricLines = [];
    setLyricPlaceholder("加载歌词…");
    if (LYRIC_CACHE.has(key)) {
      state.lyricLines = LYRIC_CACHE.get(key);
      renderLyricAt(state.status?.music?.position_ms || 0);
      return;
    }
    try {
      const j = await api(`/api/v1/online/lyric?source=${encodeURIComponent(m.source)}&id=${encodeURIComponent(m.song_id)}`);
      state.lyricLines = parseLrc(j.lrc || "");
      LYRIC_CACHE.set(key, state.lyricLines);
      renderLyricAt(state.status?.music?.position_ms || 0);
    } catch (_) {
      state.lyricLines = [];
      renderLyricAt(0);
    }
  }

  function renderPlayer(st) {
    const p = st.player || {};
    const m = st.music || {};
    const kind = m.kind || "radio";
    const isRadio = !!m.playing && kind === "radio";
    const isStream = !!m.playing && (kind === "online" || kind === "local");
    state.player = p;
    state.playerAt = Date.now();
    state.musicAt = Date.now();
    state.radioPlaying = isRadio;

    if (isRadio || isStream) {
      const hasMeta = !!(m.title || m.artist);
      const paused = !!m.paused;
      const platform = m.platform || (isRadio ? "电台" : (kind === "local" ? "本地" : (ONLINE_SOURCES[m.source] || "在线音乐")));
      $("#playerSource").textContent = isRadio ? "电台" : (kind === "local" ? "本地音乐" : "在线音乐");
      $("#playerApp").textContent = platform;
      $("#trackTitle").textContent = hasMeta ? (m.title || m.name || "在线音乐") : (m.name || "在线音乐");
      $("#trackArtist").textContent = hasMeta
        ? (m.artist || m.name || "在线音乐")
        : `${isRadio ? "在线电台" : "在线音乐"} · ${m.format || ""} · 正在播放`;
      $("#trackAlbum").textContent = paused ? "已暂停" : "正在播放";
      $("#albumArt").classList.toggle("playing", !paused);
      const rc = $("#radioCover");
      const cover = m.cover || DEFAULT_COVER;
      rc.onerror = () => { rc.onerror = null; rc.src = DEFAULT_COVER; };
      if (rc.getAttribute("src") !== cover) rc.src = cover;
      rc.classList.remove("hidden");
      $("#npIconPlay").classList.toggle("hidden", !paused);
      $("#npIconPause").classList.toggle("hidden", paused);
      $("#npStop").classList.remove("hidden");
      $("#npPlay").title = paused ? "播放" : "暂停";
      $("#npPlay").setAttribute("aria-label", paused ? "播放" : "暂停");
      if (!isRadio && m.duration_ms > 0) {
        $("#progressWrap").classList.remove("hidden");
        $("#posTotal").textContent = fmtTime(m.duration_ms);
        $("#posNow").textContent = fmtTime(m.position_ms || 0);
      } else {
        $("#progressWrap").classList.add("hidden");
      }
      $("#npPrev").classList.toggle("hidden", !isStream);
      $("#npNext").classList.toggle("hidden", !isStream);
      if (m.kind === "online") ensureLyrics(m);
      else if (state.lyricKey) clearLyrics();
      return;
    }

    const ok = !!p.available;
    $("#playerApp").textContent = p.available ? "蓝牙" : "—";
    $("#playerSource").textContent = ok ? (p.status === "playing" ? "正在播放" : "已暂停") : "未连接";
    /* platform label stays "蓝牙"; player app is not the platform */
    $("#trackTitle").textContent = ok ? (p.title || "未知曲目") : "未在播放";
    $("#trackArtist").textContent = ok ? (p.artist || "未知歌手") : "连接手机蓝牙并播放音乐";
    $("#trackAlbum").textContent = ok ? (p.album || "—") : "—";
    const rc = $("#radioCover");
    if (ok) {
      const coverKey = `bt:${p.title || ""}:${p.artist || ""}`;
      const cover = p.cover ||
        (state.btCoverKey === coverKey && state.btCover ? state.btCover : DEFAULT_COVER);
      rc.onerror = () => { rc.onerror = null; rc.src = DEFAULT_COVER; };
      if (rc.getAttribute("src") !== cover) rc.src = cover;
      rc.classList.remove("hidden");
    } else {
      rc.classList.add("hidden");
    }
    if (ok && p.title) {
      ensureBtLyrics(p.title, p.artist);
      ensureBtCover(p.title, p.artist);
    } else {
      state.btCoverKey = "";
      state.btCover = "";
      if (state.lyricKey) clearLyrics();
    }
    $("#progressWrap").classList.remove("hidden");
    $("#posTotal").textContent = fmtTime(p.duration_ms);
    $("#albumArt").classList.toggle("playing", ok && p.status === "playing");
    $("#npIconPlay").classList.toggle("hidden", ok && p.status === "playing");
    $("#npIconPause").classList.toggle("hidden", !(ok && p.status === "playing"));
    $("#npStop").classList.remove("hidden");
    $("#npPrev").classList.remove("hidden");
    $("#npNext").classList.remove("hidden");
    $("#npPlay").title = "播放/暂停";
    $("#npPlay").setAttribute("aria-label", ok && p.status === "playing" ? "暂停蓝牙播放" : "播放蓝牙音乐");
  }

  function updateProgress() {
    const m = state.status?.music;
    if (m?.playing && (m.kind === "online" || m.kind === "local") && m.duration_ms > 0) {
      let pos = Number(m.position_ms) || 0;
      if (!m.paused) pos += Date.now() - state.musicAt;
      const dur = Number(m.duration_ms) || 0;
      if (dur > 0) pos = Math.min(pos, dur);
      const pct = dur > 0 ? Math.min(100, (pos / dur) * 100) : 0;
      $("#progressFill").style.width = `${pct}%`;
      $("#posNow").textContent = fmtTime(pos);
      $("#posTotal").textContent = fmtTime(dur);
      $("#progressBar").setAttribute("aria-valuenow", String(Math.round(pct)));
      $("#progressBar").setAttribute("aria-valuetext", `${fmtTime(pos)} / ${fmtTime(dur)}`);
      return;
    }
    const p = state.player;
    if (state.radioPlaying || m?.playing || !p || !p.available) return;
    let pos = Number(p.position_ms) || 0;
    if (p.status === "playing") pos += Date.now() - state.playerAt;
    const dur = Number(p.duration_ms) || 0;
    if (dur > 0) pos = Math.min(pos, dur);
    const pct = dur > 0 ? Math.min(100, (pos / dur) * 100) : 0;
    $("#progressFill").style.width = `${pct}%`;
    $("#posNow").textContent = fmtTime(pos);
    $("#progressBar").setAttribute("aria-valuenow", String(Math.round(pct)));
    $("#progressBar").setAttribute("aria-valuetext", `${fmtTime(pos)} / ${fmtTime(dur)}`);
  }

  function renderMusic(st) {
    const m = st.music || {};
    const isRadio = !!m.playing && (m.kind || "radio") === "radio";
    $("#musicTag").textContent = isRadio ? `播放中 · ${m.name || ""}` : "未播放";
    $("#radioNowName").textContent = isRadio ? (m.title || m.name || "在线电台") : "未播放";
    $("#radioNowFormat").textContent = isRadio
      ? (m.artist ? `${m.artist}${m.format ? " · " + m.format : ""}` : (m.format || ""))
      : "";
    $("#radioNow").classList.toggle("playing", isRadio);
  }

  function renderProvision(st) {
    const p = st.provision || {};
    $("#apTag").textContent = p.active ? "已开启" : "未开启";
    $("#apSsid").textContent = p.ssid || "—";
    $("#btnAp").textContent = p.active ? "退出配网模式" : "进入配网模式";
  }

  function renderVoice(st) {
    const voice = st.voice || {};
    const mic = st.mic || {};
    $("#voiceEnabled").checked = !!voice.enabled;
    $("#wakeupText").textContent = voice.wakeup || "你好小智";
    if (document.activeElement !== $("#wakeupInput")) {
      $("#wakeupInput").value = voice.wakeup || "你好小智";
    }
    $("#micState").textContent = mic.mute ? "已静音" : "正常";

    const vs = voice.state || "off";
    const names = {
      off: "已关闭", idle: "待机", connecting: "连接中", listening: "聆听中",
      thinking: "思考中", speaking: "播报中", activation: "待激活", error: "连接失败",
    };
    $("#cloudState").textContent = voice.connected ? "已连接" : (names[vs] || vs);
    $("#kwsState").textContent = voice.kws ? "已加载" : "未加载";
    $("#dspState").textContent = `AEC ${voice.aec ? "开" : "关"} / VAD ${voice.vad ? "开" : "关"}`;
    $("#voiceRss").textContent = voice.rss_kb ? `${Math.round(voice.rss_kb / 1024)} MB` : "—";
    $("#voiceContinuous").checked = !!voice.continuous;
    $("#voiceText").textContent = voice.text || "—";
    const beamNames = ["正前", "右前", "正右", "右后", "正后", "左后", "正左", "左前"];
    $("#beamDir").textContent = voice.text && Number.isInteger(voice.beam_dir) && voice.beam_dir >= 0
      ? (beamNames[voice.beam_dir] || "—") : "—";
    const activated = !!voice.activated || !!voice.connected;
    $("#voiceActivation").textContent = activated ? "已绑定" : (voice.activation || "—");
    const orb = $("#voiceOrb");
    orb.classList.toggle("active", ["listening", "thinking", "speaking"].includes(vs));
    orb.querySelector("span").textContent = names[vs] || "待机";
  }

  function formatBuild(s) {
    const m = String(s || "").match(/^([A-Z][a-z]{2})\s+(\d{1,2})\s+(\d{4})\s+(\d{2}:\d{2}:\d{2})$/);
    if (!m) return s || "—";
    const months = { Jan: "1", Feb: "2", Mar: "3", Apr: "4", May: "5", Jun: "6",
                     Jul: "7", Aug: "8", Sep: "9", Oct: "10", Nov: "11", Dec: "12" };
    return `${m[3]}年${months[m[1]] || m[1]}月${Number(m[2])}日 ${m[4]}`;
  }

  function renderAbout(st) {
    const sys = st.sys || {};
    $("#aboutName").textContent = "广联达小智智能音箱 B10";
    $("#aboutVersion").textContent = `v${sys.app_version || "0.1.5"}`;
    $("#aboutFirmware").textContent = sys.firmware || "—";
    $("#aboutSoc").textContent = sys.soc || "Rockchip RK3308";
    const rawSn = String(sys.serial || "").trim();
    if (rawSn) {
      const cleanSn = rawSn.replace(/^0+/, "") || rawSn;
      $("#aboutSerial").textContent = cleanSn.toUpperCase().replace(/(.{4})(?=.)/g, "$1-");
      $("#aboutSerial").title = rawSn;
    } else {
      $("#aboutSerial").textContent = "—";
      $("#aboutSerial").removeAttribute("title");
    }
  }

  const LED_STATES = [
    ["boot", "开机"], ["provision", "配网"], ["connecting", "连接网络"],
    ["idle", "待机"], ["listening", "聆听"], ["thinking", "思考"],
    ["speaking", "播报"], ["bt_playing", "蓝牙播放"], ["music", "音乐播放"],
    ["ota", "升级"], ["error", "故障"]
  ];
  const LED_COLOR_LABELS = {
    red: "红", green: "绿", blue: "蓝", cyan: "青",
    magenta: "紫", yellow: "黄", white: "白"
  };

  function buildLedStates() {
    $("#ledStates").innerHTML = LED_STATES.map(([key, label]) => `
      <div class="led-state-row" data-state="${key}">
        <span class="led-state-name">${label}</span>
        <select class="led-state-color">${Object.entries(LED_COLOR_LABELS)
          .map(([v, t]) => `<option value="${v}">${t}</option>`).join("")}</select>
        <select class="led-state-effect">
          <option value="solid">常亮</option>
          <option value="blink">闪烁</option>
          <option value="off">关闭</option>
        </select>
      </div>`).join("");
  }

  function renderLed(st) {
    const l = st.led || {};
    const b = Number(l.brightness ?? 80);
    const mode = l.mode || "status";
    $("#ledEnabled").checked = !!l.enabled;
    $("#ledBrightness").value = b;
    $("#ledBrightnessText").textContent = `${b}%`;
    $("#ledMode").value = mode;
    $$("#ledColors .led-color").forEach((el) => {
      el.classList.toggle("active", el.dataset.color === (l.color || "blue"));
    });
    $("#ledColors").classList.toggle("disabled", mode !== "solid" || !l.enabled);
    $("#ledStatesWrap").classList.toggle("hidden", mode !== "status");
    if (!$("#ledStates").children.length) buildLedStates();
    const states = l.states || {};
    $$("#ledStates .led-state-row").forEach((row) => {
      const v = states[row.dataset.state] || {};
      row.querySelector(".led-state-color").value = v.color || "blue";
      row.querySelector(".led-state-effect").value = v.effect || "solid";
    });
    $("#ledStates").classList.toggle("disabled", !l.enabled);
  }

  async function saveLed(patch) {
    try {
      await api("/api/v1/config", patch);
      toast("灯光已更新");
      setTimeout(refreshStatus, 300);
    } catch (e) { toast(e.message, "err"); }
  }

  function renderKeys(st) {
    const k = st.keys || {};
    if (k.play) $("#keyPlayAction").value = k.play;
    if (k.mic) $("#keyMicAction").value = k.mic;
    if (k.mic_long) $("#keyMicLong").value = k.mic_long;
  }

  function renderServices(st) {
    const s = st.services || {};
    const db = s.dropbear || {};
    const md = s.mdns || {};
    $("#svcDropbear").checked = !!db.enabled;
    $("#svcMdns").checked = !!md.enabled;
    $("#dropbearState").textContent = db.enabled
      ? (db.running ? "运行中" : "启动失败/未运行")
      : "已关闭";
    $("#mdnsState").textContent = md.enabled
      ? (md.running ? "广播中" : "启动失败/未运行")
      : "已关闭";
    const dl = s.dlna || {};
    $("#svcDlna").checked = !!dl.enabled;
    $("#dlnaState").textContent = dl.enabled
      ? (dl.running ? "可被发现/投放" : "启动失败/未运行")
      : "已关闭";
    $("#dlnaPort").textContent = dl.port ? String(dl.port) : "—";
    const uac = s.uac2 || {};
    $("#svcUac2").checked = !!uac.muted;
    $("#uac2State").textContent = uac.running
      ? (uac.muted ? "已静音" : "正常")
      : "未检测到 UAC2";
    $("#uac2Card").textContent = uac.running ? (uac.card || "UAC2Gadget") : "—";
    $("#uacHostVol").textContent = uac.running
      ? `${uac.host_volume ?? "—"} (${(uac.host_volume ?? 0) - 100} dB)${uac.host_muted ? " / 静音" : ""}`
      : "—";
    $("#uacMicVol").textContent = uac.running
      ? `${uac.mic_volume ?? "—"} (${(uac.mic_volume ?? 0) - 100} dB)${uac.mic_muted ? " / 静音" : ""}`
      : "—";
  }

  async function saveKeys(patch) {
    try {
      await api("/api/v1/config", patch);
      toast("按键设置已更新");
      setTimeout(refreshStatus, 300);
    } catch (e) { toast(e.message, "err"); }
  }

  function renderSystem(st) {
    const sys = st.sys || {};
    const temp = Number(sys.temp_c);
    const model = sys.model || "—";
    const soc = sys.soc || "—";
    $("#sysHost").textContent = sys.hostname || "—";
    $("#sysArch").textContent = sys.arch || "—";
    $("#sysModel").textContent = model;
    $("#sysSoc").textContent = temp >= 0 ? `${soc} (${Math.round(temp)}°C)` : soc;
    $("#sysFirmware").textContent = sys.firmware || "—";
    $("#sysKernel").textContent = sys.kernel || "—";
    $("#sysBuild").textContent = formatBuild(sys.build);
    $("#sysUptime").textContent = fmtUptime(sys.uptime);

    const cpu = Math.max(0, Math.min(100, Number(sys.cpu_pct) || 0));
    const memTotal = Number(sys.mem_total_kb) || 0;
    const memUsed = Number(sys.mem_used_kb) || 0;
    const memPct = memTotal ? Math.max(0, Math.min(100, memUsed * 100 / memTotal)) : 0;
    const diskTotal = Number(sys.storage_total_mb) || 0;
    const diskUsed = Number(sys.storage_used_mb) || 0;
    const diskPct = diskTotal ? Math.max(0, Math.min(100, diskUsed * 100 / diskTotal)) : 0;

    $("#resCpu").textContent = `${Math.round(cpu)}%`;
    $("#resMem").textContent = `${Math.round(memPct)}% · ${fmtMb(memUsed)} / ${fmtMb(memTotal)}`;
    $("#resDisk").textContent = `${Math.round(diskPct)}% · ${diskUsed.toFixed(1)} / ${diskTotal.toFixed(1)} MB`;
    $("#resCpuBar").style.width = `${cpu}%`;
    $("#resMemBar").style.width = `${memPct}%`;
    $("#resDiskBar").style.width = `${diskPct}%`;
    $("#resCpuBarWrap").setAttribute("aria-valuenow", String(Math.round(cpu)));
    $("#resMemBarWrap").setAttribute("aria-valuenow", String(Math.round(memPct)));
    $("#resDiskBarWrap").setAttribute("aria-valuenow", String(Math.round(diskPct)));
    $("#resSummary").textContent = sys.watchdog ? "实时 · 看门狗正常" : "实时";
  }

  // ---------- 动作 ----------
  async function pushVolume(v) {
    try {
      await api("/api/v1/volume", { level: Number(v) });
    } catch (e) {
      toast(e.message, "err");
    }
  }

  function setVolume(v) {
    v = Math.max(0, Math.min(100, Number(v)));
    $("#volValue").textContent = v;
    $("#volume").value = v;
    state.volumeHold = Date.now() + 1200;
    pushVolume(v);
  }

  async function togglePlay() {
    try {
      await api("/api/v1/player", { action: "toggle" });
    } catch (e) {
      toast(e.message, "err");
    }
  }

  async function refreshStatus() {
    try {
      const st = await api("/api/v1/status");
      render(st);
    } catch (_) { /* WS 会重连 */ }
  }

  async function loadBtDevices() {
    try {
      const j = await api("/api/v1/bt/devices");
      const list = j.devices || [];
      const ul = $("#btList");
      if (!list.length) {
        ul.innerHTML = `<li class="empty">暂无已配对设备</li>`;
        return;
      }
      ul.innerHTML = list.map((d) => `
        <li>
          <div class="li-main">
            <div class="li-title">${esc(d.name || d.address)}</div>
            <div class="li-sub mono">${esc(d.address)} · ${d.connected ? "已连接" : "已配对"}</div>
          </div>
          <div class="li-actions">
            ${d.connected
              ? `<button class="ghost" data-bt="disconnect" data-addr="${esc(d.address)}">断开</button>`
              : `<button class="ghost" data-bt="connect" data-addr="${esc(d.address)}">连接</button>`}
            <button class="ghost danger" data-bt="remove" data-addr="${esc(d.address)}">删除</button>
          </div>
        </li>`).join("");
    } catch (e) {
      toast(e.message, "err");
    }
  }

  async function scanWifi() {
    const btn = $("#btnWifiScan");
    btn.disabled = true;
    btn.textContent = "扫描中…";
    $("#wifiList").innerHTML = `<li class="empty">正在扫描…</li>`;
    try {
      const j = await api("/api/v1/wifi/scan", {});
      const aps = j.aps || [];
      if (!aps.length) {
        $("#wifiList").innerHTML = `<li class="empty">没有扫描到网络，可在下方手动输入 SSID</li>`;
      } else {
        $("#wifiList").innerHTML = aps.map((a) => `
          <li>
            ${signalBars(a.signal)}
            <div class="li-main">
              <div class="li-title">${esc(a.ssid)} ${a.secure ? '<span class="lock">🔒</span>' : ""}</div>
              <div class="li-sub">${a.signal} dBm</div>
            </div>
            <div class="li-actions">
              <button class="ghost" data-wifi="${esc(a.ssid)}" data-secure="${a.secure ? 1 : 0}">连接</button>
            </div>
          </li>`).join("");
      }
    } catch (e) {
      toast(`${e.message}；可手动输入 SSID`, "err");
      $("#wifiList").innerHTML = `<li class="empty">扫描失败，请用下方手动连接</li>`;
    } finally {
      btn.disabled = false;
      btn.textContent = "扫描";
    }
  }

  let stationData = [];
  let stationFavorites = new Set();
  let customStations = [];
  let stationPage = 0;
  let editingStationUrl = null;
  const STATION_PAGE_SIZE = 24;

  function stationFormat(url) {
    return /\.m3u8(\?|$)/i.test(url || "") ? "hls" : "aac";
  }

  function stationCover(s) {
    const initial = esc((s.name || "?").slice(0, 1).toUpperCase());
    const img = s.cover
      ? `<img src="${esc(s.cover)}" alt="" loading="lazy" onerror="this.style.display='none'">`
      : "";
    return `<div class="station-cover"><span>${initial}</span>${img}</div>`;
  }

  function renderStations() {
    const q = ($("#stationSearch").value || "").trim().toLowerCase();
    const filter = $("#stationFilter").value || "all";
    const filtered = stationData.filter((s) => {
      if (filter === "fav" && !stationFavorites.has(s.url)) return false;
      if (filter === "custom" && !s.custom) return false;
      return !q || s.name.toLowerCase().includes(q) || s.url.toLowerCase().includes(q);
    });
    const pages = Math.max(1, Math.ceil(filtered.length / STATION_PAGE_SIZE));
    stationPage = Math.max(0, Math.min(stationPage, pages - 1));
    const pageItems = filtered.slice(stationPage * STATION_PAGE_SIZE,
      (stationPage + 1) * STATION_PAGE_SIZE);

    $("#stationCount").textContent = `${filtered.length} 个电台` +
      (filter === "fav" ? " · 收藏" : filter === "custom" ? " · 自定义" : "");

    $("#stationList").innerHTML = pageItems.length
      ? pageItems.map((s) => {
        const fav = stationFavorites.has(s.url);
        return `
        <li class="station-row" data-url="${esc(s.url)}">
          ${stationCover(s)}
          <div class="station-row-main">
            <div class="station-name">${esc(s.name)}${s.custom ? ' <span class="tag">自定义</span>' : ""}</div>
            <div class="station-sub">${s.custom ? "自定义电台 · " : "在线电台 · "}${(s.format || "").toUpperCase()}</div>
          </div>
          <div class="station-actions">
            <button class="ghost fav ${fav ? "on" : ""}" data-fav="${esc(s.url)}" title="${fav ? "取消收藏" : "收藏"}">★</button>
            ${s.custom ? `<button class="ghost" data-edit="${esc(s.url)}" title="编辑自定义电台">编辑</button>
            <button class="ghost del" data-del="${esc(s.url)}" title="删除自定义电台">×</button>` : ""}
            <button class="ghost" data-play="${esc(s.url)}">播放</button>
          </div>
        </li>`;
      }).join("")
      : `<li class="empty">没有匹配的电台</li>`;

    $("#stationPager").innerHTML = pages > 1 ? `
      <button class="ghost" data-page="prev" ${stationPage === 0 ? "disabled" : ""}>上一页</button>
      <span class="page-info">第 ${stationPage + 1} / ${pages} 页</span>
      <button class="ghost" data-page="next" ${stationPage >= pages - 1 ? "disabled" : ""}>下一页</button>` : "";
  }

  async function loadStationLibrary() {
    try {
      const j = await api("/api/v1/music/library");
      stationFavorites = new Set(Array.isArray(j.favorites) ? j.favorites : []);
      customStations = (Array.isArray(j.custom) ? j.custom : [])
        .filter((s) => s && s.name && /^https?:\/\//.test(s.url || ""));
    } catch (e) {
      stationFavorites = new Set();
      customStations = [];
    }
  }

  async function loadStations() {
    await loadStationLibrary();
    let builtin = [];
    try {
      const res = await fetch("/fm.json", { cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const j = await res.json();
      builtin = (j.channels || [])
        .filter((s) => s && s.name && /^https?:\/\//.test(s.url || ""))
        .map((s) => ({ name: s.name, url: s.url, cover: s.cover || "", format: s.format || stationFormat(s.url), custom: false }));
    } catch (e) {}
    const byUrl = new Map();
    for (const s of builtin) byUrl.set(s.url, s);
    for (const s of customStations) {
      byUrl.set(s.url, {
        name: s.name, url: s.url,
        cover: s.cover || "", format: stationFormat(s.url), custom: true
      });
    }
    stationData = [...byUrl.values()];
    stationPage = 0;
    renderStations();
  }

  let nasPath = "/";

  function switchLibraryTab(name) {
    $$("#libraryTabs button").forEach((b) =>
      b.classList.toggle("active", b.dataset.library === name));
    $("#library-online").classList.toggle("hidden", name !== "online");
    $("#library-webdav").classList.toggle("hidden", name !== "webdav");
    if (name === "webdav") loadNasConfig();
    if (name === "online" && !state.onlineLoaded) {
      showOnlineRecommend();
      state.onlineLoaded = true;
    }
  }

  const ONLINE_RECOMMEND = [
    { q: "华语流行", title: "华语流行", sub: "经典与热歌", tone: "sky" },
    { q: "摇滚", title: "摇滚现场", sub: "热血与失真", tone: "violet" },
    { q: "民谣", title: "民谣时光", sub: "木吉他与故事", tone: "amber" },
    { q: "电子音乐", title: "电子律动", sub: "节奏与合成器", tone: "cyan" },
    { q: "轻音乐", title: "轻音乐", sub: "安静专注", tone: "green" },
    { q: "经典老歌", title: "怀旧金曲", sub: "回到过去", tone: "rose" },
    { q: "影视原声", title: "影视原声", sub: "画面与旋律", tone: "indigo" },
    { q: "古风", title: "古风国韵", sub: "东方意境", tone: "teal" },
  ];

  function showOnlineRecommend() {
    state.onlineMode = "recommend";
    state.onlineItems = [];
    $("#onlineResults").setAttribute("aria-busy", "false");
    $$("#onlineGenres button").forEach((b) =>
      b.classList.toggle("active", b.dataset.recommend === "1"));
    $("#onlineTitle").textContent = "推荐";
    $("#onlineCount").textContent = "选择分类开始";
    $("#onlineResults").innerHTML = `<div class="online-recommend-grid">${ONLINE_RECOMMEND.map((r) => `
      <button type="button" class="online-recommend-card ${r.tone}" data-online-q="${esc(r.q)}">
        <span class="online-recommend-note">♪</span>
        <b>${esc(r.title)}</b>
        <small>${esc(r.sub)}</small>
      </button>`).join("")}</div>`;
  }

  const ONLINE_SOURCES = { wy: "网易云", tx: "QQ音乐" };

  function onlineEmpty(text, sub) {
    $("#onlineResults").innerHTML = `
      <div class="online-empty">
        <div class="online-empty-icon">♪</div>
        <b>${esc(text || "没有找到歌曲")}</b>
        <span>${esc(sub || "换个关键词或音源再试")}</span>
      </div>`;
  }

  function setOnlineState(text, kind = "") {
    $("#onlineState").textContent = text;
    const dot = $("#onlineDot");
    dot.className = "dot";
    if (kind === "ok") dot.classList.add("online");
    else if (kind === "err") dot.classList.add("offline");
  }

  function renderOnline() {
    const items = state.onlineItems || [];
    $("#onlineTitle").textContent = state.onlineMode === "recommend" ? "推荐" : "搜索结果";
    $("#onlineCount").textContent = items.length
      ? `${ONLINE_SOURCES[state.onlineSource] || state.onlineSource} · ${items.length} 首`
      : "没有结果";
    if (!items.length) {
      onlineEmpty("没有找到歌曲", "换个关键词或音源再试");
      return;
    }
    $("#onlineResults").innerHTML = items.map((it, i) => {
      const cover = (it.cover || "").replace("{size}", "300");
      const art = cover
        ? `<img src="${esc(cover)}" alt="" loading="lazy" onerror="this.parentElement.textContent='♪'">`
        : "♪";
      return `<div class="online-item" data-online-index="${i}">
        <div class="online-cover">${art}</div>
        <div class="online-copy">
          <b>${esc(it.name || "未知歌曲")}</b>
          <span>${esc(it.artist || "未知歌手")}${it.album ? " · " + esc(it.album) : ""}</span>
        </div>
        <span class="online-duration">${fmtTime((it.duration || 0) * 1000)}</span>
        <button type="button" class="online-play" data-online-play="${i}" aria-label="播放 ${esc(it.name || "在线音乐")}">播放</button>
      </div>`;
    }).join("");
  }

  async function onlineSearch() {
    if (state.onlineLoading) return;
    const q = ($("#onlineQuery").value || "").trim();
    if (!q) {
      $("#onlineQuery").focus();
      return;
    }
    state.onlineQuery = q;
    state.onlineMode = "search";
    state.onlineLoading = true;
    state.onlineLoaded = true;
    $("#onlineResults").setAttribute("aria-busy", "true");
    $("#onlineResults").innerHTML = `<div class="online-empty"><div class="online-empty-icon">…</div><b>正在搜索</b><span>${esc(ONLINE_SOURCES[state.onlineSource] || "")}</span></div>`;
    setOnlineState("搜索中");
    try {
      const j = await api(`/api/v1/online/search?source=${encodeURIComponent(state.onlineSource)}&q=${encodeURIComponent(q)}&page=0`);
      state.onlineItems = j.items || [];
      state.onlineIndex = -1;
      renderOnline();
      setOnlineState(state.onlineItems.length ? "已就绪" : "没有结果", state.onlineItems.length ? "ok" : "");
    } catch (e) {
      state.onlineItems = [];
      setOnlineState("搜索失败", "err");
      $("#onlineResults").innerHTML = `<div class="online-error">${esc(e.message || "搜索失败")}</div>`;
    } finally {
      state.onlineLoading = false;
      $("#onlineResults").setAttribute("aria-busy", "false");
    }
  }

  async function playOnline(index) {
    const it = (state.onlineItems || [])[index];
    if (!it) return;
    state.onlineIndex = index;
    const btn = document.querySelector(`[data-online-play="${index}"]`);
    if (btn) btn.disabled = true;
    const quality = $("#onlineQuality").value === "auto" ? "320k" : $("#onlineQuality").value;
    try {
      await api("/api/v1/online/play", {
        source: it.source || state.onlineSource,
        id: it.id,
        name: it.name,
        artist: it.artist,
        quality,
        duration: it.duration || 0,
        cover: it.cover || "",
      });
      toast(`正在播放：${it.name || "在线音乐"}`);
    } catch (e) {
      toast(e.message || "播放失败", "err");
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  function currentOnlineIndex() {
    if (state.onlineIndex >= 0) return state.onlineIndex;
    const m = state.status?.music || {};
    const target = m.title || m.name || "";
    return (state.onlineItems || []).findIndex((it) =>
      (it.name && it.name === target) || (it.id && it.id === m.id));
  }

  async function playOnlineOffset(delta) {
    if (!state.onlineItems?.length) {
      toast("没有在线音乐队列", "err");
      return;
    }
    let idx = currentOnlineIndex();
    if (idx < 0) idx = delta > 0 ? -1 : state.onlineItems.length;
    const next = idx + delta;
    if (next < 0 || next >= state.onlineItems.length) {
      toast(delta > 0 ? "已经是最后一首" : "已经是第一首");
      return;
    }
    await playOnline(next);
  }

  function nasParent(path) {
    const p = (path || "/").replace(/\/+$/, "");
    if (!p) return "/";
    const i = p.lastIndexOf("/");
    return i <= 0 ? "/" : p.slice(0, i);
  }

  async function loadNasConfig() {
    try {
      const j = await api("/api/v1/nas/config");
      $("#nasUrl").value = j.url || "";
      $("#nasUser").value = j.user || "";
      $("#nasPass").value = "";
      $("#nasPass").placeholder = j.has_pass ? "已保存，留空保持不变" : "可选";
      $("#nasTag").textContent = j.url ? "已配置" : "未配置";
      if (j.url) nasBrowse(nasPath);
      else $("#nasList").innerHTML = `<li class="empty">保存 WebDAV 配置后加载</li>`;
    } catch (e) {
      $("#nasTag").textContent = "读取失败";
    }
  }

  async function saveNasConfig() {
    const url = $("#nasUrl").value.trim();
    const user = $("#nasUser").value.trim();
    const pass = $("#nasPass").value;
    if (!/^https?:\/\//.test(url)) { toast("请填写 http(s) WebDAV 地址", "err"); return; }
    const payload = { url, user };
    if (pass) payload.password = pass;
    try {
      await api("/api/v1/nas/config", payload);
      toast("WebDAV 已保存");
      nasPath = "/";
      await loadNasConfig();
    } catch (e) { toast(e.message, "err"); }
  }

  async function nasBrowse(path) {
    nasPath = path || "/";
    $("#nasPathLabel").textContent = nasPath;
    $("#btnNasUp").disabled = nasPath === "/";
    $("#nasList").innerHTML = `<li class="empty">加载中…</li>`;
    try {
      const j = await api(`/api/v1/nas/list?path=${encodeURIComponent(nasPath)}`);
      const entries = (j.entries || []).slice().sort((a, b) =>
        (b.is_dir - a.is_dir) || a.name.localeCompare(b.name));
      $("#nasTag").textContent = "已连接";
      $("#nasList").innerHTML = entries.length ? entries.map((x) => `
        <li>
          <div class="station-cover" style="background:${x.is_dir ? "linear-gradient(135deg,#fbbf24,#f97316)" : "linear-gradient(135deg,#7dd3fc,#a78bfa)"}">
            <span>${x.is_dir ? "▸" : "♪"}</span>
          </div>
          <div class="station-row-main">
            <div class="station-name">${esc(x.name)}</div>
            <div class="station-sub">${x.is_dir ? "文件夹" : "音频"}</div>
          </div>
          <button class="ghost" data-nas-path="${esc(x.path)}" data-nas-dir="${x.is_dir ? 1 : 0}" data-nas-name="${esc(x.name)}">${x.is_dir ? "打开" : "播放"}</button>
        </li>`).join("") : `<li class="empty">这个目录没有音频</li>`;
    } catch (e) {
      $("#nasTag").textContent = "连接失败";
      $("#nasList").innerHTML = `<li class="empty">${esc(e.message)}</li>`;
    }
  }

  async function playNas(path, name) {
    try {
      await api("/api/v1/nas/play", { path, name });
      toast("正在播放 " + name);
    } catch (e) { toast(e.message, "err"); }
  }

  async function loadLog() {
    try {
      const j = await api("/api/v1/log?lines=200");
      const box = $("#logBox");
      const year = new Date().getFullYear();
      box.textContent = (j.log || "(空)").replace(
        /^(\d{2})-(\d{2}) (\d{2}:\d{2}:\d{2}(?:\.\d{3})?)/gm,
        `${year}-$1-$2 $3`
      );
      box.scrollTop = box.scrollHeight;
    } catch (e) {
      $("#logBox").textContent = e.message;
    }
  }

  function askConfirm(title, text) {
    return new Promise((resolve) => {
      const dlg = $("#confirmDialog");
      $("#confirmTitle").textContent = title;
      $("#confirmText").textContent = text;
      const onClose = () => {
        dlg.removeEventListener("close", onClose);
        resolve(dlg.returnValue === "ok");
      };
      dlg.addEventListener("close", onClose);
      dlg.showModal();
    });
  }

  // ---------- 事件绑定 ----------
  function closeSidebar() {
    const sidebar = $("#sidebar");
    const backdrop = $("#sidebarBackdrop");
    const toggle = $("#sidebarToggle");
    if (sidebar) sidebar.classList.remove("open");
    if (backdrop) backdrop.classList.remove("show");
    document.body.classList.remove("sidebar-open");
    if (toggle) toggle.setAttribute("aria-expanded", "false");
  }

  function bindSidebar() {
    const sidebar = $("#sidebar");
    const backdrop = $("#sidebarBackdrop");
    const toggle = $("#sidebarToggle");
    if (!sidebar || !toggle) return;
    toggle.addEventListener("click", () => {
      const open = !sidebar.classList.contains("open");
      sidebar.classList.toggle("open", open);
      if (backdrop) backdrop.classList.toggle("show", open);
      document.body.classList.toggle("sidebar-open", open);
      toggle.setAttribute("aria-expanded", String(open));
    });
    if (backdrop) backdrop.addEventListener("click", closeSidebar);
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") closeSidebar();
    });
    window.addEventListener("resize", () => {
      if (window.innerWidth > 900) closeSidebar();
    });
  }

  function bindTabs() {
    $$("#tabs button").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tab = btn.dataset.tab;
        state.currentTab = tab;
        $$("#tabs button").forEach((b) => {
          b.classList.toggle("active", b === btn);
          if (b === btn) b.setAttribute("aria-current", "page");
          else b.removeAttribute("aria-current");
        });
        $$(".tab-panel").forEach((p) => p.classList.toggle("active", p.id === `tab-${tab}`));
        const label = btn.querySelector("span");
        const title = $("#mobileTitle");
        if (title && label) title.textContent = label.textContent;
        closeSidebar();
        location.hash = tab;
        if (tab === "bt") loadBtDevices();
        if (tab === "music") loadStations();
        if (tab === "library") {
          if (!$("#library-online").classList.contains("hidden") && !state.onlineLoaded) {
            showOnlineRecommend();
            state.onlineLoaded = true;
          }
          if (!$("#library-webdav").classList.contains("hidden")) loadNasConfig();
        }
        if (tab === "system") { refreshStatus(); loadLog(); }
        if (tab === "wifi" && !$("#wifiList").children.length) scanWifi();
      });
    });
    const initial = (location.hash || "#overview").slice(1);
    const btn = $(`#tabs button[data-tab="${initial}"]:not(.hidden)`);
    if (btn) btn.click();
    else {
      const overview = $('#tabs button[data-tab="overview"]');
      if (overview) overview.click();
    }
  }

  function bindControls() {
    const range = $("#volume");
    range.addEventListener("pointerdown", () => { state.dragging = true; });
    range.addEventListener("pointerup", () => { state.dragging = false; });
    range.addEventListener("input", () => {
      const v = Number(range.value);
      $("#volValue").textContent = v;
      state.dragging = true;
      state.volumeHold = Date.now() + 1500;
      clearTimeout(state.volumeTimer);
      state.volumeTimer = setTimeout(() => pushVolume(v), 150);
    });
    range.addEventListener("change", () => {
      const v = Number(range.value);
      state.dragging = false;
      state.volumeHold = Date.now() + 1500;
      clearTimeout(state.volumeTimer);
      pushVolume(v);
    });

    $("#btnMute").addEventListener("click", () => {
      const cur = Number(range.value);
      if (cur > 0) {
        state.lastVolume = cur;
        setVolume(0);
        toast("已静音");
      } else {
        setVolume(state.lastVolume || 30);
        toast("已恢复音量");
      }
    });

    $("#btnMicQuick").addEventListener("click", async () => {
      const mute = state.status?.mic?.mute;
      try {
        await api("/api/v1/config", { mic_mute: !mute });
        toast(!mute ? "麦克风已禁用" : "麦克风已恢复");
        setTimeout(refreshStatus, 400);
      } catch (e) { toast(e.message, "err"); }
    });

    $("#ledEnabled").addEventListener("change", (e) => {
      saveLed({ led_enabled: e.target.checked });
    });
    $("#ledBrightness").addEventListener("input", (e) => {
      $("#ledBrightnessText").textContent = `${e.target.value}%`;
    });
    $("#ledBrightness").addEventListener("change", (e) => {
      saveLed({ led_brightness: Number(e.target.value) });
    });
    $("#ledMode").addEventListener("change", (e) => {
      saveLed({ led_mode: e.target.value });
    });
    $("#ledColors").addEventListener("click", (e) => {
      const btn = e.target.closest(".led-color");
      if (!btn) return;
      $$("#ledColors .led-color").forEach((el) => el.classList.toggle("active", el === btn));
      saveLed({ led_color: btn.dataset.color });
    });

    $("#keyPlayAction").addEventListener("change", (e) => saveKeys({ key_play_action: e.target.value }));
    $("#keyMicAction").addEventListener("change", (e) => saveKeys({ key_mic_action: e.target.value }));
    $("#keyMicLong").addEventListener("change", (e) => saveKeys({ key_mic_long: e.target.value }));

    $("#svcDropbear").addEventListener("change", async (e) => {
      if (!e.target.checked && !confirm("关闭 Dropbear 会立即断开当前 SSH 连接，确定？")) {
        e.target.checked = true;
        return;
      }
      try {
        await api("/api/v1/services", { name: "dropbear", enabled: e.target.checked });
        toast(e.target.checked ? "SSH 已开启" : "SSH 已关闭");
        setTimeout(refreshStatus, 600);
      } catch (err) {
        e.target.checked = !e.target.checked;
        toast(err.message, "err");
      }
    });
    $("#svcUac2").addEventListener("change", async (e) => {
      try {
        await api("/api/v1/services", { name: "uac2", enabled: e.target.checked });
        toast(e.target.checked ? "UAC 已静音" : "UAC 已取消静音");
        setTimeout(refreshStatus, 1200);
      } catch (err) {
        e.target.checked = !e.target.checked;
        toast(err.message, "err");
      }
    });
    $("#svcDlna").addEventListener("change", async (e) => {
      try {
        await api("/api/v1/services", { name: "dlna", enabled: e.target.checked });
        toast(e.target.checked ? "DLNA 已开启" : "DLNA 已关闭");
        setTimeout(refreshStatus, 800);
      } catch (err) {
        e.target.checked = !e.target.checked;
        toast(err.message, "err");
      }
    });
    $("#svcMdns").addEventListener("change", async (e) => {
      try {
        await api("/api/v1/services", { name: "mdns", enabled: e.target.checked });
        toast(e.target.checked ? "mDNS 已开启" : "mDNS 已关闭");
        setTimeout(refreshStatus, 600);
      } catch (err) {
        e.target.checked = !e.target.checked;
        toast(err.message, "err");
      }
    });

    $("#ledStates").addEventListener("change", (e) => {
      const row = e.target.closest(".led-state-row");
      if (!row) return;
      saveLed({
        led_state: row.dataset.state,
        led_state_color: row.querySelector(".led-state-color").value,
        led_state_effect: row.querySelector(".led-state-effect").value
      });
    });

    $("#npPlay").addEventListener("click", async () => {
      try {
        const m = state.status?.music;
        if (m?.playing) {
          await api("/api/v1/music/pause", { on: !m.paused });
          toast(m.paused ? "继续播放" : "已暂停");
        } else {
          await api("/api/v1/player", { action: "toggle" });
        }
        setTimeout(refreshStatus, 400);
      } catch (e) { toast(e.message, "err"); }
    });
    $("#npStop").addEventListener("click", async () => {
      try {
        if (state.status?.music?.playing) await api("/api/v1/music/stop", {});
        else await api("/api/v1/player", { action: "stop" });
        toast("已停止播放");
        setTimeout(refreshStatus, 400);
      } catch (e) { toast(e.message, "err"); }
    });
    $("#npPrev").addEventListener("click", async () => {
      try {
        const m = state.status?.music;
        if (m?.playing && (m.kind === "online" || m.kind === "local")) {
          await playOnlineOffset(-1);
        } else {
          await api("/api/v1/player", { action: "previous" });
        }
        setTimeout(refreshStatus, 400);
      } catch (e) { toast(e.message, "err"); }
    });
    $("#npNext").addEventListener("click", async () => {
      try {
        const m = state.status?.music;
        if (m?.playing && (m.kind === "online" || m.kind === "local")) {
          await playOnlineOffset(1);
        } else {
          await api("/api/v1/player", { action: "next" });
        }
        setTimeout(refreshStatus, 400);
      } catch (e) { toast(e.message, "err"); }
    });

    $$("[data-prompt]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        try {
          await api("/api/v1/prompt", { name: btn.dataset.prompt });
          toast("已播放提示音");
        } catch (e) { toast(e.message, "err"); }
      });
    });

    $("#btPower").addEventListener("change", async (e) => {
      const on = e.target.checked;
      try {
        await api("/api/v1/bt/power", { on });
        toast(on ? "蓝牙已开启" : "蓝牙已关闭");
      } catch (err) { toast(err.message, "err"); }
    });

    $("#btnPairing").addEventListener("click", async () => {
      try {
        await api("/api/v1/bt/pairing", { on: true });
        toast("已开放配对，3 分钟内可被搜索");
        setTimeout(() => api("/api/v1/bt/pairing", { on: false }).catch(() => {}), 180000);
      } catch (e) { toast(e.message, "err"); }
    });

    $("#btnBtRefresh").addEventListener("click", loadBtDevices);
    $("#btList").addEventListener("click", async (e) => {
      const btn = e.target.closest("button[data-bt]");
      if (!btn) return;
      const addr = btn.dataset.addr;
      const action = btn.dataset.bt;
      if (action === "remove" && !(await askConfirm("删除设备", "确定要从配对列表移除该设备吗？"))) return;
      try {
        await api(`/api/v1/bt/${action}`, { address: addr });
        toast("操作已下发");
        setTimeout(loadBtDevices, 800);
      } catch (err) { toast(err.message, "err"); }
    });

    $("#btnWifiScan").addEventListener("click", scanWifi);
    $("#wifiList").addEventListener("click", (e) => {
      const btn = e.target.closest("button[data-wifi]");
      if (!btn) return;
      state.wifiTarget = btn.dataset.wifi;
      $("#wifiDialogSsid").textContent = state.wifiTarget;
      $("#wifiPassword").value = "";
      $("#wifiDialog").showModal();
    });

    $("#wifiShowPass").addEventListener("change", (e) => {
      $("#wifiPassword").type = e.target.checked ? "text" : "password";
    });

    $("#wifiDialog").addEventListener("close", async () => {
      if ($("#wifiDialog").returnValue !== "ok" || !state.wifiTarget) return;
      try {
        await api("/api/v1/wifi/connect", {
          ssid: state.wifiTarget,
          password: $("#wifiPassword").value,
        });
        toast("已提交连接，等待获取 IP");
        setTimeout(refreshStatus, 3000);
      } catch (e) { toast(e.message, "err"); }
    });

    $("#btnAp").addEventListener("click", async () => {
      const active = state.status?.provision?.active;
      try {
        await api("/api/v1/provision", { action: active ? "stop" : "start" });
        toast(active ? "已退出配网模式" : "配网热点已开启，请用手机连接");
        setTimeout(refreshStatus, 1500);
      } catch (e) { toast(e.message, "err"); }
    });

    $("#manualShowPass").addEventListener("change", (e) => {
      $("#manualPass").type = e.target.checked ? "text" : "password";
    });

    $("#btnManualConnect").addEventListener("click", async () => {
      const ssid = $("#manualSsid").value.trim();
      if (!ssid) return toast("请填写 WiFi 名称", "err");
      try {
        await api("/api/v1/wifi/connect", { ssid, password: $("#manualPass").value });
        toast("已提交连接，热点将关闭，请留意提示音");
      } catch (e) { toast(e.message, "err"); }
    });

    $("#btnWifiDisconnect").addEventListener("click", async () => {
      try {
        await api("/api/v1/wifi/disconnect", {});
        toast("已断开");
      } catch (e) { toast(e.message, "err"); }
    });

    $("#btnWifiForget").addEventListener("click", async () => {
      const ssid = state.status?.wifi?.ssid;
      if (!ssid) return toast("当前没有已保存网络", "err");
      if (!(await askConfirm("忘记网络", `确定删除「${ssid}」的配置吗？`))) return;
      try {
        await api("/api/v1/wifi/forget", { ssid });
        toast("已删除");
      } catch (e) { toast(e.message, "err"); }
    });

    $("#stationList").addEventListener("click", async (e) => {
      const favBtn = e.target.closest("button[data-fav]");
      if (favBtn) {
        const url = favBtn.dataset.fav;
        const on = !stationFavorites.has(url);
        try {
          await api("/api/v1/music/favorite", { url, on });
          if (on) stationFavorites.add(url);
          else stationFavorites.delete(url);
          renderStations();
          toast(on ? "已收藏" : "已取消收藏");
        } catch (err) { toast(err.message, "err"); }
        return;
      }
      const editBtn = e.target.closest("button[data-edit]");
      if (editBtn) {
        const s = stationData.find((x) => x.url === editBtn.dataset.edit);
        if (!s) return;
        editingStationUrl = s.url;
        $("#stationDialogTitle").textContent = "编辑自定义电台";
        $("#customStationName").value = s.name || "";
        $("#customStationUrl").value = s.url || "";
        $("#customStationCover").value = s.cover || "";
        $("#stationDialog").showModal();
        return;
      }
      const delBtn = e.target.closest("button[data-del]");
      if (delBtn) {
        const url = delBtn.dataset.del;
        if (!confirm("删除这个自定义电台？")) return;
        try {
          await api("/api/v1/music/custom", { action: "delete", url });
          customStations = customStations.filter((s) => s.url !== url);
          stationData = stationData.filter((s) => !(s.custom && s.url === url));
          renderStations();
          toast("已删除");
        } catch (err) { toast(err.message, "err"); }
        return;
      }
      const playBtn = e.target.closest("button[data-play]");
      if (!playBtn) return;
      const s = stationData.find((x) => x.url === playBtn.dataset.play);
      if (!s) return;
      try {
        await api("/api/v1/music/play", { name: s.name, url: s.url });
        toast("正在连接电台…");
      } catch (err) {
        toast(err.message, "err");
      }
    });

    $("#stationSearch").addEventListener("input", () => { stationPage = 0; renderStations(); });
    $("#stationFilter").addEventListener("change", () => { stationPage = 0; renderStations(); });
    $("#stationPager").addEventListener("click", (e) => {
      const btn = e.target.closest("button[data-page]");
      if (!btn || btn.disabled) return;
      stationPage += btn.dataset.page === "next" ? 1 : -1;
      renderStations();
    });

    $("#btnAddStation").addEventListener("click", () => {
      editingStationUrl = null;
      $("#stationDialogTitle").textContent = "自定义电台";
      $("#customStationName").value = "";
      $("#customStationUrl").value = "";
      $("#customStationCover").value = "";
      $("#stationDialog").showModal();
    });
    $("#stationForm").addEventListener("submit", async (e) => {
      if (e.submitter && e.submitter.value === "cancel") return;
      e.preventDefault();
      const name = $("#customStationName").value.trim();
      const url = $("#customStationUrl").value.trim();
      const cover = $("#customStationCover").value.trim();
      if (!name || !/^https?:\/\//.test(url)) {
        toast("请填写名称和 http(s) 地址", "err");
        return;
      }
      try {
        const oldUrl = editingStationUrl;
        await api("/api/v1/music/custom", { action: "add", name, url, cover });
        if (oldUrl && oldUrl !== url)
          await api("/api/v1/music/custom", { action: "delete", url: oldUrl });
        editingStationUrl = null;
        $("#stationDialog").close();
        await loadStations();
        toast("自定义电台已保存");
      } catch (err) { toast(err.message, "err"); }
    });

    $("#libraryTabs").addEventListener("click", (e) => {
      const btn = e.target.closest("button[data-library]");
      if (btn) switchLibraryTab(btn.dataset.library);
    });

    $("#onlineForm").addEventListener("submit", (e) => {
      e.preventDefault();
      onlineSearch();
    });
    $("#onlineSources").addEventListener("click", (e) => {
      const btn = e.target.closest("button[data-source]");
      if (!btn) return;
      state.onlineSource = btn.dataset.source;
      $$("#onlineSources button").forEach((b) =>
        b.classList.toggle("active", b === btn));
      if (state.onlineMode === "recommend") showOnlineRecommend();
      else if (state.onlineQuery) onlineSearch();
    });
    $("#onlineGenres").addEventListener("click", (e) => {
      const rec = e.target.closest("button[data-recommend]");
      if (rec) {
        showOnlineRecommend();
        return;
      }
      const btn = e.target.closest("button[data-q]");
      if (!btn) return;
      $$("#onlineGenres button").forEach((b) =>
        b.classList.toggle("active", b === btn));
      $("#onlineQuery").value = btn.dataset.q;
      state.onlineMode = "search";
      onlineSearch();
    });
    $("#onlineResults").addEventListener("click", (e) => {
      const rec = e.target.closest("button[data-online-q]");
      if (rec) {
        $("#onlineQuery").value = rec.dataset.onlineQ;
        state.onlineMode = "search";
        onlineSearch();
        return;
      }
      const btn = e.target.closest("button[data-online-play]");
      if (btn) playOnline(Number(btn.dataset.onlinePlay));
    });
    $("#onlineQuality").addEventListener("change", () => {
      toast("音质将在下一次播放时生效");
    });
    $("#btnNasSave").addEventListener("click", saveNasConfig);
    $("#btnNasUp").addEventListener("click", () => nasBrowse(nasParent(nasPath)));
    $("#nasList").addEventListener("click", (e) => {
      const btn = e.target.closest("button[data-nas-path]");
      if (!btn) return;
      if (btn.dataset.nasDir === "1") nasBrowse(btn.dataset.nasPath);
      else playNas(btn.dataset.nasPath, btn.dataset.nasName);
    });

    $("#btnMusicStop").addEventListener("click", async () => {
      try {
        await api("/api/v1/music/stop", {});
        toast("已停止播放");
      } catch (e) { toast(e.message, "err"); }
    });

    $("#voiceContinuous").addEventListener("change", async (e) => {
      try {
        await api("/api/v1/config", { continuous: e.target.checked });
        toast(e.target.checked ? "连续对话已开启" : "连续对话已关闭");
      } catch (err) { toast(err.message, "err"); }
    });

    $("#voiceEnabled").addEventListener("change", async (e) => {
      try {
        await api("/api/v1/config", { voice_enabled: e.target.checked });
        if (!e.target.checked) await api("/api/v1/voice", { action: "stop" });
        toast(e.target.checked ? "语音已开启" : "语音已关闭");
      } catch (err) { toast(err.message, "err"); }
    });

    $("#btnVoiceStart").addEventListener("click", async () => {
      try {
        await api("/api/v1/voice", { action: "start" });
        toast("已唤醒，请说话");
      } catch (e) { toast(e.message, "err"); }
    });
    $("#btnVoiceStop").addEventListener("click", async () => {
      try {
        await api("/api/v1/voice", { action: "stop" });
        toast("已停止");
      } catch (e) { toast(e.message, "err"); }
    });
    $("#btnSaveVoice").addEventListener("click", async () => {
      try {
        await api("/api/v1/config", { wakeup: $("#wakeupInput").value.trim() });
        toast("已保存唤醒词");
      } catch (e) { toast(e.message, "err"); }
    });

    $("#btnReboot").addEventListener("click", async () => {
      if (!confirm("确定重启设备？重启期间网页会断开。")) return;
      try {
        await api("/api/v1/system", { action: "reboot" });
        toast("设备将在 2 秒后重启");
      } catch (e) { toast(e.message, "err"); }
    });
    $("#btnSysRefresh").addEventListener("click", refreshStatus);
    $("#btnLogRefresh").addEventListener("click", loadLog);
  }

  function applyAmbientTheme() {
    const now = new Date();
    const hour = now.getHours() + now.getMinutes() / 60;
    const day = hour >= 6 && hour < 18;
    document.documentElement.dataset.theme = day ? "light" : "dark";
    // 太阳从左（日出）到右（日落）；阴影方向随之翻转，夜间用轻微左上环境光
    const x = day ? Math.round(Math.cos(((hour - 6) / 12) * Math.PI) * 8) : -4;
    document.documentElement.style.setProperty("--shadow-x", `${x}px`);
    document.documentElement.style.setProperty("--shadow-y", "18px");
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute("content", day ? "#eef2f7" : "#0a0e13");
  }

  // ---------- 启动 ----------
  function applyA11y() {
    document.querySelectorAll("svg").forEach((svg) => {
      if (!svg.hasAttribute("aria-label") && !svg.querySelector("title"))
        svg.setAttribute("aria-hidden", "true");
    });
  }

  async function boot() {
    applyA11y();
    applyAmbientTheme();
    setInterval(applyAmbientTheme, 10 * 60 * 1000);
    bindSidebar();
    bindTabs();
    bindControls();
    connectWS();
    await refreshStatus();
    loadBtDevices();
    loadStations();
    initLyricCanvas();
    startLyricAnimation();
    setInterval(updateProgress, 500);
    setInterval(() => {
      if (state.currentTab === "system") loadLog();
    }, 5000);
    window.addEventListener("visibilitychange", () => {
      if (!document.hidden && (!state.ws || state.ws.readyState > 1)) connectWS();
    });
  }

  document.addEventListener("DOMContentLoaded", boot);
})();