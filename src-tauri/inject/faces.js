// cooee's faces window: the other people's faces, and nothing else. Knows nothing about Meet: it
// renders the adapter's neutral model (window.__cooee) into the popup popup.js opens.
(function () {
  if (window.top !== window || location.host !== "meet.google.com") return;

  const PULSE_MS = 600;
  const { media, release, diag: mediaDiag } = window.__cooeeMedia;

  const GAP = 4;
  const TILE_ASPECT = 16 / 9;
  const SIZE_NAMES = { 1: ["Size"], 2: ["Small", "Large"], 3: ["Small", "Medium", "Large"] };

  const CSS = `
    #root { display:flex; flex-direction:column; }
    #stage { flex:1; position:relative; min-height:0; }
    #grid { position:absolute; inset:0; display:grid; gap:${GAP}px; padding:${GAP}px; }
    .tile { position:relative; background:#000; border-radius:8px; overflow:hidden; outline:3px solid transparent; outline-offset:-3px; transition:outline-color .15s; }
    .tile.speaking { outline-color:var(--accent); }
    .tile video, .tile canvas { width:100%; height:100%; object-fit:cover; display:block; }
    .tile .name { position:absolute; left:6px; bottom:5px; padding:1px 6px; border-radius:4px; background:rgba(0,0,0,.55); font-size:11px; }
    #bar { flex:none; display:flex; align-items:flex-start; gap:4px; padding:0 4px 4px; }
    #chips { flex:1; min-width:0; display:flex; gap:4px; flex-wrap:wrap; }
    #sizes { flex:none; display:flex; gap:2px; }
    #sizes button { all:unset; padding:2px 7px; border-radius:5px; background:var(--chip); color:var(--muted); font-size:11px; cursor:pointer; }
    #sizes button:hover { background:#3a4045; color:var(--fg); }
    #sizes button.current { color:var(--fg); box-shadow: inset 0 0 0 1px var(--muted); }
    .chip { padding:2px 8px; border-radius:10px; background:var(--chip); color:var(--muted); font-size:11px; border:1px solid transparent; }
    .chip.speaking { color:var(--fg); border-color:var(--accent); }
    #message { position:absolute; inset:0; display:none; align-items:center; justify-content:center; text-align:center; padding:16px; color:var(--muted); font-size:14px; }
    #message.show { display:flex; }
    body.pulse #root { animation: pulse ${PULSE_MS}ms ease-out; }
    @keyframes pulse { 0% { box-shadow: inset 0 0 0 4px var(--accent); } 100% { box-shadow: inset 0 0 0 0 transparent; } }
  `;

  const tiles = new Map(); // participant id → { el, name, stream, m }
  let lastOthers = 0;

  function drop(t) {
    release(t.m);
    t.el.remove();
  }

  // The column count that shows `n` 16:9 faces largest in a `w`×`h` grid; on a tie, the one
  // leaving fewer empty cells.
  function bestColumns(n, w, h) {
    let best = 1;
    let bestFit = -1;
    let bestEmpty = Infinity;
    for (let cols = 1; cols <= Math.max(1, n); cols++) {
      const rows = Math.ceil(n / cols) || 1;
      const cw = (w - GAP * (cols + 1)) / cols;
      const ch = (h - GAP * (rows + 1)) / rows;
      const fit = Math.round(Math.min(cw, ch * TILE_ASPECT));
      const empty = cols * rows - n;
      if (fit > bestFit || (fit === bestFit && empty < bestEmpty)) {
        best = cols;
        bestFit = fit;
        bestEmpty = empty;
      }
    }
    return best;
  }

  function layout(ui) {
    const n = ui.grid.children.length;
    const cols = bestColumns(n, ui.grid.clientWidth, ui.grid.clientHeight);
    ui.grid.style.gridTemplateColumns = `repeat(${cols}, 1fr)`;
    ui.grid.style.gridTemplateRows = `repeat(${Math.max(1, Math.ceil(n / cols))}, 1fr)`;
  }

  // Mark the size button matching the window's width.
  function markSize(ui) {
    const width = ui.d.defaultView.innerWidth;
    for (const b of ui.sizes.children) b.classList.toggle("current", Math.abs(b.sizeWidth - width) < 2);
  }

  function build(d) {
    const div = (id) => Object.assign(d.createElement("div"), { id });
    const stage = div("stage");
    const grid = div("grid");
    const chips = div("chips");
    const sizes = div("sizes");
    const bar = div("bar");
    const message = div("message");
    stage.append(grid, message);
    bar.append(chips, sizes);
    const root = d.createElement("div");
    root.append(stage, bar);
    const ui = { root, grid, chips, sizes, message, d };

    const invoke = window.__TAURI_INTERNALS__?.invoke;
    invoke?.("faces_sizes")
      .then((list) => {
        const names = SIZE_NAMES[list.length] || list.map((_, i) => String(i + 1));
        sizes.replaceChildren(
          ...list.map(([w, h], index) => {
            const b = Object.assign(d.createElement("button"), { textContent: names[index], title: `${w}×${h}` });
            b.sizeWidth = w;
            b.onclick = () => invoke("faces_size", { index }).catch((e) => console.warn("cooee: faces size", e));
            return b;
          })
        );
        markSize(ui);
      })
      .catch((e) => console.warn("cooee: faces sizes", e));
    d.defaultView.addEventListener("resize", () => {
      layout(ui);
      markSize(ui);
    });
    return ui;
  }

  function render(ui, model) {
    const { d, grid, chips, message } = ui;
    const { others } = model;
    const faces = others.filter((p) => p.cameraOn && p.stream);
    const off = others.filter((p) => !(p.cameraOn && p.stream));

    // Tiles: reuse each participant's element; only a new stream replaces its media.
    const keep = new Set(faces.map((p) => p.id));
    for (const [id, t] of tiles) {
      if (!keep.has(id)) {
        drop(t);
        tiles.delete(id);
      }
    }
    for (const p of faces) {
      let t = tiles.get(p.id);
      if (!t || t.stream !== p.stream) {
        if (t) drop(t);
        const el = d.createElement("div");
        el.className = "tile";
        const m = media(d, p.stream);
        const name = Object.assign(d.createElement("span"), { className: "name" });
        el.append(m.media, name);
        t = { el, name, stream: p.stream, m };
        tiles.set(p.id, t);
      }
      t.name.textContent = p.name;
      t.el.classList.toggle("speaking", p.speaking);
    }
    // Re-order only when the order changed: moving a <video> in the DOM can make WebKit tear
    // down and rebuild its render layer (a visible flicker).
    const order = faces.map((p) => tiles.get(p.id).el);
    if (order.length !== grid.children.length || order.some((el, i) => grid.children[i] !== el)) {
      grid.replaceChildren(...order);
    }
    chips.replaceChildren(
      ...off.map((p) => Object.assign(d.createElement("span"), { className: "chip" + (p.speaking ? " speaking" : ""), textContent: p.name || "Guest" }))
    );
    // After the chips: their rows take height from the grid.
    layout(ui);

    let text = "";
    if (!model.adapterOk) text = "Meet's layout changed. cooee can't find the video tiles.";
    else if (others.length === 0) text = "Waiting for others";
    message.textContent = text;
    message.classList.toggle("show", !!text);

    if (others.length > lastOthers) {
      d.body.classList.remove("pulse");
      void d.body.offsetWidth;
      d.body.classList.add("pulse");
      setTimeout(() => d.body.classList.remove("pulse"), PULSE_MS);
    }
    lastOthers = others.length;
  }

  window.__cooeePopup("faces", {
    css: CSS,
    build,
    render,
    wanted: (model) => model.inCall,
    reset() {
      for (const t of tiles.values()) drop(t);
      tiles.clear();
      lastOthers = 0;
    },
    diag: () => ({
      tiles: [...tiles].map(([id, t]) => ({ id, name: t.name.textContent, ...mediaDiag(t.m, t.stream) })),
    }),
  });
})();
