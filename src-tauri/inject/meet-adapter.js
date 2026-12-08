// cooee's Meet adapter — the ONLY code that knows Google Meet's DOM. It reads the call into a
// platform-neutral model ({ inCall, adapterOk, participants: [{ id, name, isBot, ... }], others, self: { micOn, cameraOn,
// stream }, presentation: { id, name, stream } | null }) and performs Meet's own
// controls. Everything else in cooee consumes `window.__cooee` and never touches Meet's DOM, so a
// Meet redesign is fixed here, in SELECTORS and the readers below it.
(function () {
  if (window.top !== window || location.host !== "meet.google.com") return;
  if (window.__cooee) return;

  // Meet's markers. aria-labels are English-UI strings; a non-English UI needs its own set.
  const SELECTORS = {
    leave: 'button[aria-label^="Leave call" i]',
    mic: 'button[aria-label*="microphone" i][aria-label^="Turn" i]',
    camera: 'button[aria-label*="camera" i][aria-label^="Turn" i]',
    // One element per rendered tile; a participant's id is stable for the call.
    tile: "[data-participant-id]",
    tileId: "data-participant-id",
    // Name text inside a tile, most specific first. Icon glyphs (aria-hidden, e.g. the self
    // tile's "frame_person" Reframe icon) are never a name.
    name: ["[data-self-name]", "[data-tooltip]", ".notranslate", "span"],
    // A tile whose label or text says it is a presentation.
    presentation: /present/i,
    // Your own presentation's tile, which never opens the share window.
    selfPresentation: /you(['’]re| are) presenting/i,
    // A mic/camera button labelled "Turn on …" means that device is off.
    deviceOff: /^turn on/i,
    // Self: Meet marks the local tile, the People panel's row says "(You)", only your own tile
    // carries the Reframe control, and your video is mirrored.
    selfAttr: "data-self-name",
    selfText: /^\(?you\)?$/i,
    selfIcon: /^frame_person$/,
    // A notetaker bot joins as an ordinary guest, often streaming a branded card as its camera;
    // only its display name tells it apart.
    bot: /\bnote[- ]?taker\b|fireflies|otter\.ai|read\.ai|\bfathom\b|tl;?dv|meetgeek|bluedot|\bsembly\b/i,
    // The active-speaker cue on a tile (calibrated against a live call; empty = unknown).
    speaking: "",
  };
  const HEALTH_GRACE_MS = 10000;

  // Local camera/mic tracks, captured by wrapping getUserMedia before Meet's scripts run. This
  // is the selector-free signal that a call (or its preview) is live, so a join never silently
  // drops a call the DOM readers below have lost track of.
  // Wrapped on MediaDevices.prototype, not the navigator.mediaDevices instance: a call made
  // through the prototype skips an instance property.
  const proto = window.MediaDevices?.prototype;
  function track(method, into, settled) {
    const original = proto?.[method];
    if (!original) return;
    proto[method] = async function (constraints) {
      const pending = original.call(this, constraints);
      const stream = await (settled ? pending.finally(settled) : pending);
      for (const t of stream.getTracks()) {
        into.add(t);
        t.addEventListener("ended", () => into.delete(t));
      }
      return stream;
    };
  }
  const localTracks = new Set();
  track("getUserMedia", localTracks);
  const capturing = () => [...localTracks].some((t) => t.readyState === "live");

  // Your own screen-share tracks, captured the same way: a presentation tile playing one is yours
  // whatever Meet's DOM says, so your share can never open the share window. However the request
  // settles, the picker is closed: darkfield parks its canvas window again.
  const displayTracks = new Set();
  track("getDisplayMedia", displayTracks, () => ipc("share_picker_closed").catch(() => {}));
  const isOwnShare = (stream) => !!stream?.getTracks?.().some((t) => displayTracks.has(t));

  // Meet's peer connections, kept so a stream's received frame size can be read from its stats.
  // Wrapped with a Proxy, so `instanceof` and the prototype are Meet's own.
  const peers = new Set();
  const PC = window.RTCPeerConnection;
  if (PC) {
    window.RTCPeerConnection = new Proxy(PC, {
      construct(target, args, newTarget) {
        const pc = Reflect.construct(target, args, newTarget);
        peers.add(pc);
        pc.addEventListener("connectionstatechange", () => {
          if (pc.connectionState === "closed") peers.delete(pc);
        });
        return pc;
      },
    });
  }

  // What the network delivers for `stream`'s video track: its inbound-rtp stats, or null.
  // `kbps` is the bitrate since the previous call for the same track; `link` is the connection's
  // own estimate of what it can receive, and its round trip.
  const lastBytes = new Map(); // track id → { bytes, at }
  async function received(stream) {
    const track = stream?.getVideoTracks?.()[0];
    if (!track) return null;
    for (const pc of peers) {
      if (!pc.getReceivers().some((r) => r.track === track)) continue;
      const stats = await pc.getStats(track);
      let link = null;
      for (const s of stats.values()) {
        if (s.type === "candidate-pair" && s.nominated && s.state === "succeeded") {
          link = {
            availableKbps: s.availableIncomingBitrate && Math.round(s.availableIncomingBitrate / 1000),
            rttMs: s.currentRoundTripTime && Math.round(s.currentRoundTripTime * 1000),
          };
        }
      }
      for (const s of stats.values()) {
        if (s.type === "inbound-rtp" && s.kind === "video") {
          const prev = lastBytes.get(track.id);
          lastBytes.set(track.id, { bytes: s.bytesReceived, at: s.timestamp });
          const kbps =
            prev && s.timestamp > prev.at
              ? Math.round(((s.bytesReceived - prev.bytes) * 8) / (s.timestamp - prev.at))
              : null;
          return {
            frame: [s.frameWidth, s.frameHeight],
            fps: s.framesPerSecond,
            kbps,
            lost: s.packetsLost,
            dropped: s.framesDropped,
            plis: s.pliCount,
            link,
            decoder: s.decoderImplementation,
            codec: stats.get(s.codecId)?.mimeType,
          };
        }
      }
    }
    return null;
  }

  // Always a promise, so a caller can retry on failure.
  const ipc = (cmd, args) => {
    try {
      const p = window.__TAURI_INTERNALS__?.invoke(cmd, args);
      return p || Promise.reject(new Error("no Tauri IPC"));
    } catch (e) {
      return Promise.reject(e);
    }
  };

  // A tile's video stays "on" through a brief freeze (a network blip mutes the track for a
  // moment), so the faces window doesn't flip it to a name chip and back.
  const CAMERA_OFF_GRACE_MS = 1500;
  const lastLive = new Map(); // participant id → last time its video was live

  function visibleVideo(v) {
    if (!v || !v.srcObject || v.videoWidth === 0) return false;
    const track = v.srcObject.getVideoTracks?.()[0];
    if (!track || track.readyState !== "live" || track.muted) return false;
    return v.offsetParent !== null && getComputedStyle(v).visibility !== "hidden";
  }

  const isIcon = (el) => !!el.closest('[aria-hidden="true"]');

  function tileName(tile) {
    for (const sel of SELECTORS.name) {
      for (const el of tile.querySelectorAll(sel)) {
        if (isIcon(el)) continue;
        const t = (el.getAttribute(SELECTORS.selfAttr) || el.textContent || "").trim();
        if (t) return t;
      }
    }
    return "";
  }

  // `els`: every element carrying this participant's id — the tile, and the People panel's
  // row when that panel is open.
  function isSelf(els, video) {
    for (const el of els) {
      if (el.querySelector(`[${SELECTORS.selfAttr}]`)) return true;
      const leaves = [...el.querySelectorAll("span,div,i")].filter((e) => e.children.length === 0);
      for (const leaf of leaves) {
        const t = leaf.textContent.trim();
        if (SELECTORS.selfText.test(t) || SELECTORS.selfIcon.test(t)) return true;
      }
    }
    const tracks = video?.srcObject?.getTracks?.() || [];
    if (tracks.some((t) => localTracks.has(t))) return true;
    return !!video && /matrix\(-1|scaleX\(-1\)/.test(getComputedStyle(video).transform);
  }

  // A tile renders its stream through more than one <video>, some hidden: the visible one is the
  // camera; failing that, any carrying a stream.
  function tileVideo(tile) {
    const videos = [...tile.querySelectorAll("video")];
    return videos.find(visibleVideo) || videos.find((v) => v.srcObject) || null;
  }

  function readParticipants() {
    const elsById = new Map();
    for (const el of document.querySelectorAll(SELECTORS.tile)) {
      const id = el.getAttribute(SELECTORS.tileId);
      if (!id) continue;
      if (!elsById.has(id)) elsById.set(id, []);
      elsById.get(id).push(el);
    }
    const byId = new Map();
    for (const [id, els] of elsById) {
      // The tile is the element with a <video>; otherwise the first (camera off, no media yet).
      const tile = els.find((el) => el.querySelector("video")) || els[0];
      const video = tileVideo(tile);
      const label = `${tile.getAttribute("aria-label") || ""} ${tile.textContent.slice(0, 200)}`;
      const now = Date.now();
      if (visibleVideo(video)) lastLive.set(id, now);
      const cameraOn = !!video?.srcObject && now - (lastLive.get(id) || 0) < CAMERA_OFF_GRACE_MS;
      const name = tileName(tile);
      byId.set(id, {
        id,
        name,
        isBot: SELECTORS.bot.test(name),
        isSelf: isSelf(els, video),
        isPresentation: SELECTORS.presentation.test(label),
        isOwnPresentation: SELECTORS.selfPresentation.test(label),
        cameraOn,
        speaking: !!SELECTORS.speaking && !!tile.querySelector(SELECTORS.speaking),
        stream: cameraOn ? video.srcObject : null,
      });
    }
    return [...byId.values()];
  }

  // A device's on/off state from Meet's own toggle button; null when the button isn't on the page.
  function deviceOn(kind) {
    const label = document.querySelector(SELECTORS[kind])?.getAttribute("aria-label");
    return label == null ? null : !SELECTORS.deviceOff.test(label);
  }

  // The live camera track wrapped once per track, so the preview's stream keeps its identity
  // across reads (a new MediaStream each read would rebuild the preview every tick).
  let localPreview = null;
  function localCameraStream() {
    const track = [...localTracks].find((t) => t.kind === "video" && t.readyState === "live");
    if (!track) return null;
    if (localPreview?.track !== track) localPreview = { track, stream: new MediaStream([track]) };
    return localPreview.stream;
  }

  // You: mic and camera from Meet's buttons; the preview is your tile's stream, else the camera
  // track Meet captured (your tile may be off-screen or unrecognised).
  function readSelf(participants) {
    const cameraOn = deviceOn("camera");
    const tile = participants.find((p) => p.isSelf && !p.isPresentation);
    const stream = cameraOn === false ? null : tile?.stream || localCameraStream();
    return { micOn: deviceOn("mic"), cameraOn, stream };
  }

  // Another participant's screen share; never your own.
  function readPresentation(participants) {
    const p = participants.find(
      (p) => p.isPresentation && !p.isSelf && !p.isOwnPresentation && p.stream && !isOwnShare(p.stream)
    );
    return p ? { id: p.id, name: p.name, stream: p.stream } : null;
  }

  let inCallSince = 0;
  function read() {
    const inCall = !!document.querySelector(SELECTORS.leave);
    const participants = inCall ? readParticipants() : [];
    if (!inCall) inCallSince = 0;
    else if (!inCallSince) inCallSince = Date.now();
    const adapterOk =
      !inCall || participants.length > 0 || Date.now() - inCallSince < HEALTH_GRACE_MS;
    return {
      inCall,
      adapterOk,
      participants,
      // The people on the call besides you: no self tile, presentation or notetaker bot.
      others: participants.filter((p) => !p.isSelf && !p.isPresentation && !p.isBot),
      self: readSelf(participants),
      presentation: inCall ? readPresentation(participants) : null,
    };
  }

  const signature = (m) =>
    JSON.stringify([
      m.inCall,
      m.adapterOk,
      m.participants.map((p) => [p.id, p.name, p.isSelf, p.isPresentation, p.isOwnPresentation, p.cameraOn, p.speaking, p.stream?.id]),
      [m.self.micOn, m.self.cameraOn, m.self.stream?.id],
      m.presentation && [m.presentation.id, m.presentation.name, m.presentation.stream.id],
    ]);

  let model = read();
  let sig = signature(model);
  const listeners = new Set();
  let lastReported = "";
  let delivered = ""; // the last report Rust accepted

  function report() {
    const live = capturing();
    const sharing = !!model.presentation;
    const r = JSON.stringify([model.inCall, live, sharing]);
    if (r === lastReported) return;
    lastReported = r;
    ipc("meet_state", { inCall: model.inCall, capturing: live, sharing }).then(
      () => {
        delivered = r;
      },
      () => {
        if (lastReported === r) lastReported = ""; // resend on the next tick
      }
    );
  }

  let queued = false;
  function refresh() {
    queued = false;
    const next = read();
    const s = signature(next);
    if (s === sig) {
      report(); // capture state changes without a model change; report() dedups
      return;
    }
    model = next;
    sig = s;
    report();
    for (const fn of listeners) {
      try {
        fn(model);
      } catch (e) {
        console.error("cooee listener", e);
      }
    }
  }
  const schedule = () => {
    if (!queued) {
      queued = true;
      setTimeout(refresh, 250);
    }
  };

  function start() {
    new MutationObserver(schedule).observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["aria-label", "class", "style", SELECTORS.tileId],
    });
    // Video tracks mute/unmute without DOM changes, and the health grace needs a clock.
    setInterval(schedule, 1000);
    report();
  }

  window.__cooee = {
    model: () => model,
    // Whether Rust holds the call state behind the current model; it refuses any popup that
    // state doesn't allow.
    synced: () => lastReported !== "" && delivered === lastReported,
    subscribe(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    received,
    // Meet's own <video>s playing `stream`: their rendered box and decoded size.
    rendered(stream) {
      return [...document.querySelectorAll("video")]
        .filter((v) => v.srcObject === stream)
        .map((v) => ({
          box: [v.clientWidth, v.clientHeight],
          video: [v.videoWidth, v.videoHeight],
          shown: visibleVideo(v),
        }));
    },
    act(kind) {
      const el = document.querySelector(SELECTORS[kind]);
      if (el) el.click();
      return !!el;
    },
    // Diagnostics: the tiles' structure (no media, no page text beyond names) for recalibrating
    // SELECTORS after a Meet redesign. Saved by the tray's "Save Meet layout snapshot".
    dump() {
      const tiles = [...document.querySelectorAll(SELECTORS.tile)].map((t) => ({
        id: t.getAttribute(SELECTORS.tileId),
        ariaLabel: t.getAttribute("aria-label"),
        attrs: [...t.attributes].map((a) => a.name),
        html: t.outerHTML.replace(/>[^<]{40,}</g, ">…<").slice(0, 30000),
      }));
      const buttons = [...document.querySelectorAll("button[aria-label]")].map((b) =>
        b.getAttribute("aria-label")
      );
      const participants = model.participants.map(({ stream, ...p }) => p);
      const { stream: selfStream, ...self } = model.self;
      const presentation = model.presentation && { id: model.presentation.id, name: model.presentation.name };
      ipc("adapter_dump", {
        json: JSON.stringify(
          {
            at: new Date().toISOString(),
            model: { ...model, participants, self: { ...self, preview: !!selfStream }, presentation },
            tiles,
            buttons,
            popups: window.__cooeePopups?.diag?.() ?? null,
          },
          null,
          2
        ),
      }).catch((e) => console.error("cooee snapshot", e));
    },
  };

  if (document.body) start();
  else document.addEventListener("DOMContentLoaded", start, { once: true });
})();
