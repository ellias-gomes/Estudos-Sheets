/* ============================================================================
   STUDY HUB — SAMSUNG NOTES DIGITAL INK ENGINE (Pointer Events + Vector Canvas)
   Suporta mesa digitalizadora / S Pen (pressão + inclinação + rejeição de palma)
   e mouse no PC. Alimenta tanto blocos de desenho quanto a camada sobre a página.
   ============================================================================ */
(function (global) {
  'use strict';

  const INK_TOOLS = [
    { id: 'ballpoint', label: 'Caneta', icon: 'fa-solid fa-pen', defaultSize: 3.2, defaultOpacity: 1 },
    { id: 'fountain', label: 'Tinteiro', icon: 'fa-solid fa-pen-nib', defaultSize: 4.5, defaultOpacity: 1 },
    { id: 'calligraphy', label: 'Caligrafia', icon: 'fa-solid fa-feather-pointed', defaultSize: 9, defaultOpacity: 1 },
    { id: 'pencil', label: 'Lápis', icon: 'fa-solid fa-pencil', defaultSize: 4, defaultOpacity: 0.85 },
    { id: 'highlighter', label: 'Marca-texto', icon: 'fa-solid fa-highlighter', defaultSize: 20, defaultOpacity: 0.36 },
    { id: 'eraser-stroke', label: 'Apagar traço', icon: 'fa-solid fa-eraser', defaultSize: 16, defaultOpacity: 1 },
    { id: 'eraser-area', label: 'Apagar área', icon: 'fa-regular fa-circle-xmark', defaultSize: 18, defaultOpacity: 1 }
  ];

  const INK_SWATCHES = [
    { hex: '#1C1917', label: 'Tinta Preta' },
    { hex: '#B84B28', label: 'Terracota Atelier' },
    { hex: '#1D4ED8', label: 'Azul Caneta' },
    { hex: '#15803D', label: 'Verde Estudo' },
    { hex: '#DC2626', label: 'Vermelho Revisão' },
    { hex: '#7C3AED', label: 'Roxo Destaque' },
    { hex: '#FACC15', label: 'Amarelo Marca-texto' },
    { hex: '#FB7185', label: 'Rosa Marca-texto' },
    { hex: '#06B6D4', label: 'Ciano' },
    { hex: '#FFFEFB', label: 'Branco / Giz' }
  ];

  const state = {
    tool: 'fountain',
    color: '#1C1917',
    size: 4.5,
    opacity: 1,
    straightLine: false,
    palmRejection: false,
    toolPrefs: {
      ballpoint: { color: '#1C1917', size: 3.2, opacity: 1 },
      fountain: { color: '#1C1917', size: 4.5, opacity: 1 },
      calligraphy: { color: '#B84B28', size: 9, opacity: 1 },
      pencil: { color: '#57534E', size: 4, opacity: 0.85 },
      highlighter: { color: '#FACC15', size: 22, opacity: 0.38 },
      'eraser-stroke': { color: '#1C1917', size: 16, opacity: 1 },
      'eraser-area': { color: '#1C1917', size: 18, opacity: 1 }
    },
    activeCanvas: null,
    instances: new Set(),
    listeners: new Set()
  };

  // Ajusta cor padrão inicial da caneta se o usuário estiver no tema escuro
  function getDefaultInkColor() {
    return document.documentElement.classList.contains('dark') ? '#F2EFE9' : '#1C1917';
  }

  function initThemeAwareDefaults() {
    const def = getDefaultInkColor();
    state.color = def;
    state.toolPrefs.ballpoint.color = def;
    state.toolPrefs.fountain.color = def;
  }

  function notifyToolbarListeners() {
    state.listeners.forEach(fn => {
      try { fn(state); } catch (e) {}
    });
    state.instances.forEach(inst => inst.syncCursorAndTouch());
  }

  function setTool(toolId) {
    if (!INK_TOOLS.some(t => t.id === toolId)) return;
    // Salva preferência da ferramenta anterior
    if (state.toolPrefs[state.tool]) {
      state.toolPrefs[state.tool] = { color: state.color, size: state.size, opacity: state.opacity };
    }
    state.tool = toolId;
    const pref = state.toolPrefs[toolId];
    if (pref) {
      state.color = pref.color;
      state.size = pref.size;
      state.opacity = pref.opacity;
    }
    notifyToolbarListeners();
  }

  function setColor(hex) {
    state.color = hex;
    if (state.toolPrefs[state.tool]) state.toolPrefs[state.tool].color = hex;
    notifyToolbarListeners();
  }

  function setSize(val) {
    const num = Math.max(1, Math.min(48, Number(val) || 4));
    state.size = num;
    if (state.toolPrefs[state.tool]) state.toolPrefs[state.tool].size = num;
    notifyToolbarListeners();
  }

  function setOpacity(val) {
    const num = Math.max(0.12, Math.min(1, Number(val) || 1));
    state.opacity = num;
    if (state.toolPrefs[state.tool]) state.toolPrefs[state.tool].opacity = num;
    notifyToolbarListeners();
  }

  function setStraightLine(flag) {
    state.straightLine = !!flag;
    notifyToolbarListeners();
  }

  function setPalmRejection(flag) {
    state.palmRejection = !!flag;
    notifyToolbarListeners();
  }

  function hexToRgba(hex, alpha) {
    const clean = (hex || '#1C1917').replace('#', '');
    const full = clean.length === 3
      ? clean.split('').map(c => c + c).join('')
      : clean.padEnd(6, '0').slice(0, 6);
    const n = parseInt(full, 16);
    const r = (n >> 16) & 255;
    const g = (n >> 8) & 255;
    const b = n & 255;
    return `rgba(${r}, ${g}, ${b}, ${alpha})`;
  }

  // Distância de ponto até segmento (para borracha vetorial)
  function distPointToSegSq(px, py, x1, y1, x2, y2) {
    const dx = x2 - x1;
    const dy = y2 - y1;
    const lenSq = dx * dx + dy * dy;
    if (lenSq === 0) return (px - x1) * (px - x1) + (py - y1) * (py - y1);
    let t = ((px - x1) * dx + (py - y1) * dy) / lenSq;
    t = Math.max(0, Math.min(1, t));
    const cx = x1 + t * dx;
    const cy = y1 + t * dy;
    return (px - cx) * (px - cx) + (py - cy) * (py - cy);
  }

  // Renderizador de um único traço vetorial com fidelidade Samsung Notes
  function renderStroke(ctx, stroke, scaleX, isDarkSurface) {
    const pts = stroke.points;
    if (!pts || pts.length === 0) return;

    const sx = scaleX || 1;
    const baseSize = Math.max(0.8, (stroke.size || 4) * sx);
    const alpha = Math.max(0.08, Math.min(1, stroke.opacity ?? 1));
    const tool = stroke.tool || 'ballpoint';
    let color = stroke.color || '#1C1917';

    // Em modo escuro na camada overlay, evita tinta preta pura invisível se escrita no modo claro (opcional suave)
    if (isDarkSurface && color.toLowerCase() === '#1c1917') {
      color = '#F2EFE9';
    }

    ctx.save();

    if (tool === 'highlighter') {
      ctx.globalCompositeOperation = isDarkSurface ? 'screen' : 'multiply';
      ctx.strokeStyle = hexToRgba(color, isDarkSurface ? Math.min(alpha, 0.34) : alpha);
      ctx.lineWidth = baseSize;
      ctx.lineCap = 'butt';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      ctx.moveTo(pts[0][0] * sx, pts[0][1]);
      if (pts.length === 1) {
        ctx.lineTo(pts[0][0] * sx + 0.5, pts[0][1]);
      } else {
        for (let i = 1; i < pts.length - 1; i++) {
          const xc = ((pts[i][0] + pts[i + 1][0]) * 0.5) * sx;
          const yc = (pts[i][1] + pts[i + 1][1]) * 0.5;
          ctx.quadraticCurveTo(pts[i][0] * sx, pts[i][1], xc, yc);
        }
        const last = pts[pts.length - 1];
        ctx.lineTo(last[0] * sx, last[1]);
      }
      ctx.stroke();
      ctx.restore();
      return;
    }

    if (tool === 'calligraphy') {
      const nibAngle = -0.62; // ~ -35 graus
      const cosA = Math.cos(nibAngle);
      const sinA = Math.sin(nibAngle);
      ctx.fillStyle = hexToRgba(color, alpha);
      ctx.strokeStyle = hexToRgba(color, alpha);

      for (let i = 0; i < pts.length; i++) {
        const p0 = pts[i];
        const p1 = pts[Math.min(i + 1, pts.length - 1)];
        const pr0 = Math.max(0.25, p0[2] ?? 0.5);
        const pr1 = Math.max(0.25, p1[2] ?? 0.5);
        const half0 = baseSize * (0.42 + pr0 * 0.58);
        const half1 = baseSize * (0.42 + pr1 * 0.58);

        const x0 = p0[0] * sx, y0 = p0[1];
        const x1 = p1[0] * sx, y1 = p1[1];
        const dx0 = cosA * half0, dy0 = sinA * half0;
        const dx1 = cosA * half1, dy1 = sinA * half1;

        ctx.beginPath();
        ctx.moveTo(x0 - dx0, y0 - dy0);
        ctx.lineTo(x0 + dx0, y0 + dy0);
        ctx.lineTo(x1 + dx1, y1 + dy1);
        ctx.lineTo(x1 - dx1, y1 - dy1);
        ctx.closePath();
        ctx.fill();
      }
      ctx.restore();
      return;
    }

    if (tool === 'pencil') {
      // Lápis grafite com grão determinístico (não pisca ao redesenhar!)
      ctx.fillStyle = hexToRgba(color, alpha * 0.52);
      for (let i = 0; i < pts.length; i++) {
        const p0 = pts[i];
        const p1 = pts[Math.min(i + 1, pts.length - 1)];
        const x0 = p0[0] * sx, y0 = p0[1];
        const x1 = p1[0] * sx, y1 = p1[1];
        const dist = Math.hypot(x1 - x0, y1 - y0);
        const steps = Math.max(1, Math.ceil(dist / 1.8));
        const pressure = Math.max(0.18, p0[2] ?? 0.5);
        const tiltMag = Math.min(1, Math.hypot(p0[3] || 0, p0[4] || 0) / 60);
        const radius = baseSize * (0.45 + pressure * 0.65 + tiltMag * 0.9);
        const grains = Math.max(3, Math.round(radius * 2.1));

        for (let s = 0; s < steps; s++) {
          const t = s / steps;
          const cx = x0 + (x1 - x0) * t;
          const cy = y0 + (y1 - y0) * t;
          for (let g = 0; g < grains; g++) {
            // Hash determinístico por coordenada para grão estável
            const seed = Math.sin((cx * 12.9898 + cy * 78.233 + g * 37.719)) * 43758.5453;
            const r1 = seed - Math.floor(seed);
            const seed2 = Math.sin((cx * 93.989 + cy * 67.345 + g * 19.13)) * 28461.231;
            const r2 = seed2 - Math.floor(seed2);
            const angle = r1 * Math.PI * 2;
            const rad = Math.sqrt(r2) * radius;
            const gx = cx + Math.cos(angle) * rad;
            const gy = cy + Math.sin(angle) * rad;
            const dotSize = Math.max(0.75, (0.65 + r1 * 0.85) * Math.min(1.6, sx));
            ctx.fillRect(gx, gy, dotSize, dotSize);
          }
        }
      }
      ctx.restore();
      return;
    }

    // Ballpoint & Fountain (curvas suaves com espessura variável)
    ctx.strokeStyle = hexToRgba(color, alpha);
    ctx.fillStyle = hexToRgba(color, alpha);
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';

    if (pts.length === 1) {
      const r = Math.max(1, baseSize * 0.5 * (0.6 + (pts[0][2] ?? 0.5) * 0.7));
      ctx.beginPath();
      ctx.arc(pts[0][0] * sx, pts[0][1], r, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
      return;
    }

    if (tool === 'ballpoint') {
      ctx.beginPath();
      ctx.lineWidth = baseSize;
      ctx.moveTo(pts[0][0] * sx, pts[0][1]);
      for (let i = 1; i < pts.length - 1; i++) {
        const xc = ((pts[i][0] + pts[i + 1][0]) * 0.5) * sx;
        const yc = (pts[i][1] + pts[i + 1][1]) * 0.5;
        ctx.quadraticCurveTo(pts[i][0] * sx, pts[i][1], xc, yc);
      }
      const last = pts[pts.length - 1];
      ctx.lineTo(last[0] * sx, last[1]);
      ctx.stroke();
      ctx.restore();
      return;
    }

    // Fountain Pen: variação orgânica por pressão + velocidade
    let prevW = baseSize * (0.5 + (pts[0][2] ?? 0.5) * 0.9);
    for (let i = 1; i < pts.length; i++) {
      const p0 = pts[i - 1];
      const p1 = pts[i];
      const x0 = p0[0] * sx, y0 = p0[1];
      const x1 = p1[0] * sx, y1 = p1[1];
      const dist = Math.hypot(x1 - x0, y1 - y0);
      const speedFactor = Math.max(0.45, 1.15 - Math.min(dist, 28) / 36);
      const pressure = Math.max(0.15, p1[2] ?? 0.5);
      const targetW = Math.max(0.8, baseSize * (0.35 + pressure * 1.15) * speedFactor);
      const w = prevW * 0.55 + targetW * 0.45;
      prevW = w;

      ctx.beginPath();
      ctx.lineWidth = w;
      ctx.moveTo(x0, y0);
      ctx.lineTo(x1, y1);
      ctx.stroke();
    }
    ctx.restore();
  }

  class StudyInkCanvas {
    constructor(canvasEl, options = {}) {
      this.canvas = canvasEl;
      this.ctx = canvasEl.getContext('2d');
      this.mode = options.mode || 'block'; // 'block' | 'overlay'
      this.readOnly = !!options.readOnly;
      this.onChange = typeof options.onChange === 'function' ? options.onChange : () => {};
      this.getDarkSurface = typeof options.getDarkSurface === 'function'
        ? options.getDarkSurface
        : () => document.documentElement.classList.contains('dark');

      this.data = this._normalizeData(options.initialData);
      this.undoStack = [];
      this.redoStack = [];
      this.isDrawing = false;
      this.activePointerId = null;
      this.currentStroke = null;
      this.drawingEnabled = this.mode === 'block';
      this.lastPointTime = 0;

      this._bindEvents();
      this.resize();
      this.syncCursorAndTouch();
      state.instances.add(this);

      if (typeof ResizeObserver !== 'undefined') {
        this._ro = new ResizeObserver(() => this.resize());
        this._ro.observe(this.canvas.parentElement || this.canvas);
      }
    }

    _normalizeData(raw) {
      if (raw && typeof raw === 'object' && Array.isArray(raw.strokes)) {
        return {
          baseWidth: Number(raw.baseWidth) || 760,
          paper: raw.paper || 'plain',
          height: Number(raw.height) || 340,
          strokes: raw.strokes.map(s => ({
            tool: s.tool || 'ballpoint',
            color: s.color || '#1C1917',
            size: Number(s.size) || 4,
            opacity: s.opacity !== undefined ? Number(s.opacity) : 1,
            points: Array.isArray(s.points) ? s.points.map(p => p.slice()) : []
          }))
        };
      }
      return { baseWidth: 760, paper: 'plain', height: 340, strokes: [] };
    }

    setEnabled(flag) {
      this.drawingEnabled = !!flag;
      this.canvas.classList.toggle('drawing-active', this.drawingEnabled);
      this.syncCursorAndTouch();
    }

    syncCursorAndTouch() {
      this.canvas.classList.toggle('palm-reject', !!state.palmRejection);
    }

    resize() {
      const parent = this.canvas.parentElement;
      if (!parent) return;
      const rect = parent.getBoundingClientRect();
      const cssW = Math.max(100, Math.round(rect.width));
      const cssH = this.mode === 'overlay'
        ? Math.max(300, Math.round(parent.scrollHeight || rect.height))
        : Math.max(180, Math.round(this.data.height || rect.height || 340));

      const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
      if (this.canvas.width !== Math.round(cssW * dpr) || this.canvas.height !== Math.round(cssH * dpr)) {
        this.canvas.width = Math.round(cssW * dpr);
        this.canvas.height = Math.round(cssH * dpr);
        this.canvas.style.width = cssW + 'px';
        this.canvas.style.height = cssH + 'px';
      }
      this._cssWidth = cssW;
      this._cssHeight = cssH;
      this._dpr = dpr;
      this.redraw();
    }

    _pushUndo() {
      const snap = JSON.stringify(this.data.strokes);
      this.undoStack.push(snap);
      if (this.undoStack.length > 50) this.undoStack.shift();
      this.redoStack = [];
    }

    undo() {
      if (!this.undoStack.length) return false;
      this.redoStack.push(JSON.stringify(this.data.strokes));
      this.data.strokes = JSON.parse(this.undoStack.pop());
      this.redraw();
      this.onChange(this.exportData());
      return true;
    }

    redo() {
      if (!this.redoStack.length) return false;
      this.undoStack.push(JSON.stringify(this.data.strokes));
      this.data.strokes = JSON.parse(this.redoStack.pop());
      this.redraw();
      this.onChange(this.exportData());
      return true;
    }

    clear() {
      if (!this.data.strokes.length) return;
      this._pushUndo();
      this.data.strokes = [];
      this.redraw();
      this.onChange(this.exportData());
    }

    setPaper(paper) {
      this.data.paper = paper || 'plain';
      this.onChange(this.exportData());
    }

    setHeight(h) {
      this.data.height = Math.max(200, Math.min(1600, Number(h) || 340));
      if (this.canvas.parentElement) {
        this.canvas.parentElement.style.height = this.data.height + 'px';
      }
      this.resize();
      this.onChange(this.exportData());
    }

    exportData() {
      return {
        baseWidth: this.data.baseWidth || this._cssWidth || 760,
        paper: this.data.paper || 'plain',
        height: this.data.height || 340,
        strokes: this.data.strokes
      };
    }

    toDataURL() {
      const tmp = document.createElement('canvas');
      tmp.width = this.canvas.width;
      tmp.height = this.canvas.height;
      const tctx = tmp.getContext('2d');
      const isDark = this.getDarkSurface();
      tctx.fillStyle = isDark ? '#191815' : '#FFFEFB';
      tctx.fillRect(0, 0, tmp.width, tmp.height);
      tctx.drawImage(this.canvas, 0, 0);
      return tmp.toDataURL('image/png');
    }

    redraw() {
      const ctx = this.ctx;
      if (!ctx) return;
      const dpr = this._dpr || 1;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

      const scaleX = (this._cssWidth || 760) / (this.data.baseWidth || 760);
      const isDark = this.getDarkSurface();

      for (let i = 0; i < this.data.strokes.length; i++) {
        renderStroke(ctx, this.data.strokes[i], scaleX, isDark);
      }
      if (this.currentStroke) {
        renderStroke(ctx, this.currentStroke, scaleX, isDark);
      }
    }

    _coordsFromEvent(e) {
      const rect = this.canvas.getBoundingClientRect();
      const scaleX = (this._cssWidth || rect.width || 760) / (this.data.baseWidth || 760);
      const x = (e.clientX - rect.left) / (scaleX || 1);
      const y = e.clientY - rect.top;
      let pressure = typeof e.pressure === 'number' ? e.pressure : 0.5;
      if (e.pointerType === 'mouse' || pressure === 0) pressure = 0.5;
      const tx = typeof e.tiltX === 'number' ? e.tiltX : 0;
      const ty = typeof e.tiltY === 'number' ? e.tiltY : 0;
      return [
        Math.round(x * 10) / 10,
        Math.round(y * 10) / 10,
        Math.round(pressure * 100) / 100,
        Math.round(tx),
        Math.round(ty)
      ];
    }

    _eraseAt(pt, mode) {
      const scaleX = (this._cssWidth || 760) / (this.data.baseWidth || 760);
      const radius = Math.max(8, state.size * 0.85) / (scaleX || 1);
      const rSq = radius * radius;
      const px = pt[0], py = pt[1];
      let changed = false;

      if (mode === 'eraser-stroke') {
        const kept = [];
        for (const s of this.data.strokes) {
          let hit = false;
          const pts = s.points || [];
          if (pts.length === 1) {
            const dx = pts[0][0] - px, dy = pts[0][1] - py;
            if (dx * dx + dy * dy <= rSq) hit = true;
          } else {
            for (let i = 0; i < pts.length - 1; i++) {
              if (distPointToSegSq(px, py, pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1]) <= rSq) {
                hit = true;
                break;
              }
            }
          }
          if (hit) changed = true;
          else kept.push(s);
        }
        if (changed) this.data.strokes = kept;
      } else {
        // Borracha por área: divide traços nos pontos tocados
        const nextStrokes = [];
        for (const s of this.data.strokes) {
          const pts = s.points || [];
          let segment = [];
          let strokeTouched = false;
          for (let i = 0; i < pts.length; i++) {
            const dx = pts[i][0] - px;
            const dy = pts[i][1] - py;
            if (dx * dx + dy * dy <= rSq) {
              strokeTouched = true;
              if (segment.length >= 2) {
                nextStrokes.push({ ...s, points: segment });
              }
              segment = [];
            } else {
              segment.push(pts[i]);
            }
          }
          if (segment.length >= (strokeTouched ? 2 : 1)) {
            nextStrokes.push({ ...s, points: segment });
          }
          if (strokeTouched) changed = true;
        }
        if (changed) this.data.strokes = nextStrokes;
      }

      if (changed) {
        this.redraw();
      }
      return changed;
    }

    _bindEvents() {
      this._onDown = (e) => {
        if (this.readOnly || !this.drawingEnabled) return;
        if (e.button !== 0 && e.pointerType === 'mouse') return;
        // Rejeição de palma ("Somente Caneta"): ignora toque de dedo/palma
        if (state.palmRejection && e.pointerType === 'touch') return;

        // Botão lateral da caneta/borracha de stylus (pointer button 5)
        const stylusEraser = e.pointerType === 'pen' && (e.buttons === 32 || e.button === 5);

        e.preventDefault();
        state.activeCanvas = this;
        this.isDrawing = true;
        this.activePointerId = e.pointerId;
        this._erasedDuringDrag = false;
        this._eraseMode = stylusEraser ? 'eraser-stroke' : (state.tool.startsWith('eraser') ? state.tool : null);

        if (this.data.strokes.length === 0 && this._cssWidth) {
          this.data.baseWidth = this._cssWidth;
        }

        try { this.canvas.setPointerCapture(e.pointerId); } catch (_) {}

        const pt = this._coordsFromEvent(e);
        this._startPoint = pt;

        if (this._eraseMode) {
          this._pushUndo();
          this._erasedDuringDrag = this._eraseAt(pt, this._eraseMode);
          return;
        }

        this._pushUndo();
        this.currentStroke = {
          tool: state.tool,
          color: state.color,
          size: state.size,
          opacity: state.opacity,
          points: [pt]
        };
        this.redraw();
      };

      this._onMove = (e) => {
        if (!this.isDrawing || e.pointerId !== this.activePointerId) return;
        if (state.palmRejection && e.pointerType === 'touch') return;
        e.preventDefault();

        const coalesced = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : [e];
        const events = coalesced && coalesced.length ? coalesced : [e];

        if (this._eraseMode) {
          for (const ev of events) {
            if (this._eraseAt(this._coordsFromEvent(ev), this._eraseMode)) {
              this._erasedDuringDrag = true;
            }
          }
          return;
        }

        if (!this.currentStroke) return;
        const straight = state.straightLine || e.shiftKey;
        if (straight) {
          const endPt = this._coordsFromEvent(e);
          this.currentStroke.points = [this._startPoint, endPt];
          this.redraw();
          return;
        }

        for (const ev of events) {
          const pt = this._coordsFromEvent(ev);
          const pts = this.currentStroke.points;
          const last = pts[pts.length - 1];
          const dist = Math.hypot(pt[0] - last[0], pt[1] - last[1]);
          if (dist >= 1.2) {
            pts.push(pt);
          }
        }
        this.redraw();
      };

      this._onUp = (e) => {
        if (!this.isDrawing || e.pointerId !== this.activePointerId) return;
        this.isDrawing = false;
        this.activePointerId = null;
        try { this.canvas.releasePointerCapture(e.pointerId); } catch (_) {}

        if (this._eraseMode) {
          if (!this._erasedDuringDrag) {
            this.undoStack.pop(); // Nada apagado
          } else {
            this.onChange(this.exportData());
          }
          this._eraseMode = null;
          return;
        }

        if (this.currentStroke) {
          this.data.strokes.push(this.currentStroke);
          this.currentStroke = null;
          this.redraw();
          this.onChange(this.exportData());
        }
      };

      this.canvas.addEventListener('pointerdown', this._onDown);
      this.canvas.addEventListener('pointermove', this._onMove);
      this.canvas.addEventListener('pointerup', this._onUp);
      this.canvas.addEventListener('pointercancel', this._onUp);
    }

    destroy() {
      this.canvas.removeEventListener('pointerdown', this._onDown);
      this.canvas.removeEventListener('pointermove', this._onMove);
      this.canvas.removeEventListener('pointerup', this._onUp);
      this.canvas.removeEventListener('pointercancel', this._onUp);
      if (this._ro) this._ro.disconnect();
      state.instances.delete(this);
      if (state.activeCanvas === this) state.activeCanvas = null;
    }
  }

  // Renderiza a Barra Samsung Notes dentro de qualquer container alvo
  function renderToolbar(containerEl, opts = {}) {
    if (!containerEl) return;
    const onUndo = opts.onUndo || (() => state.activeCanvas && state.activeCanvas.undo());
    const onRedo = opts.onRedo || (() => state.activeCanvas && state.activeCanvas.redo());
    const onClear = opts.onClear || null;
    const onClose = opts.onClose || null;
    const contextLabel = opts.contextLabel || 'Caneta Samsung Notes';

    const updateUI = () => {
      const toolBtns = INK_TOOLS.map(t => `
        <button type="button" data-ink-tool="${t.id}" class="snotes-tool-btn ${state.tool === t.id ? 'active' : ''}" title="${t.label}">
          <i class="${t.icon} text-[11px]"></i>
          <span class="hidden sm:inline">${t.label}</span>
        </button>
      `).join('');

      const swatches = INK_SWATCHES.map(sw => `
        <button type="button" data-ink-color="${sw.hex}" class="snotes-swatch ${state.color.toLowerCase() === sw.hex.toLowerCase() ? 'active' : ''}"
          style="background:${sw.hex};" title="${sw.label}"></button>
      `).join('');

      containerEl.innerHTML = `
        <div class="flex items-center space-x-1.5 pr-1 text-[11px] font-bold uppercase tracking-wider" style="color: var(--accent);">
          <i class="fa-solid fa-pen-fancy"></i>
          <span class="hidden md:inline">${contextLabel}</span>
        </div>

        <div class="snotes-tool-group">${toolBtns}</div>

        <div class="flex items-center gap-1.5 px-1.5 py-1 rounded-xl" style="background: var(--bg-subtle); border: 1px solid var(--border-subtle);">
          ${swatches}
          <label class="w-6 h-6 rounded-full overflow-hidden border cursor-pointer flex items-center justify-center" style="border-color: var(--border-strong);" title="Cor personalizada">
            <input type="color" data-ink-custom-color value="${state.color}" class="w-8 h-8 -m-1 cursor-pointer border-0 p-0">
          </label>
        </div>

        <div class="flex items-center gap-2 px-2 py-1 rounded-xl text-[11px]" style="background: var(--bg-subtle); border: 1px solid var(--border-subtle); color: var(--text-secondary);">
          <span class="font-semibold">Tam</span>
          <input type="range" data-ink-size min="1" max="36" step="0.5" value="${state.size}" class="w-16 accent-amber-700">
          <span class="font-mono-num w-6 text-right">${Math.round(state.size)}</span>
          <span class="opacity-40">|</span>
          <span class="font-semibold">Op</span>
          <input type="range" data-ink-opacity min="15" max="100" step="5" value="${Math.round(state.opacity * 100)}" class="w-14 accent-amber-700">
          <span class="font-mono-num w-7 text-right">${Math.round(state.opacity * 100)}%</span>
        </div>

        <div class="flex items-center gap-1 ml-auto">
          <button type="button" data-ink-straight class="snotes-tool-btn ${state.straightLine ? 'active' : ''}" title="Linha reta (ou segure Shift)">
            <i class="fa-solid fa-ruler text-[11px]"></i>
            <span class="hidden lg:inline">Reta</span>
          </button>
          <button type="button" data-ink-palm class="snotes-tool-btn ${state.palmRejection ? 'active' : ''}" title="Somente Caneta / S Pen (ignora toques da palma e dedos)">
            <i class="fa-solid fa-hand-sparkles text-[11px]"></i>
            <span>${state.palmRejection ? 'Só Caneta' : 'Caneta+Toque'}</span>
          </button>
          <button type="button" data-ink-undo class="snotes-tool-btn" title="Desfazer (Ctrl+Z)"><i class="fa-solid fa-rotate-left"></i></button>
          <button type="button" data-ink-redo class="snotes-tool-btn" title="Refazer (Ctrl+Y)"><i class="fa-solid fa-rotate-right"></i></button>
          ${onClear ? `<button type="button" data-ink-clear class="snotes-tool-btn" style="color:var(--crimson);" title="Limpar camada de tinta"><i class="fa-solid fa-broom"></i></button>` : ''}
          ${onClose ? `<button type="button" data-ink-close class="atelier-btn-primary px-2.5 py-1.5 rounded-lg text-[11px] font-semibold">Concluir</button>` : ''}
        </div>
      `;

      containerEl.querySelectorAll('[data-ink-tool]').forEach(btn => {
        btn.addEventListener('click', () => setTool(btn.dataset.inkTool));
      });
      containerEl.querySelectorAll('[data-ink-color]').forEach(btn => {
        btn.addEventListener('click', () => setColor(btn.dataset.inkColor));
      });
      const customColor = containerEl.querySelector('[data-ink-custom-color]');
      if (customColor) {
        customColor.addEventListener('input', (e) => setColor(e.target.value));
      }
      const sizeSlider = containerEl.querySelector('[data-ink-size]');
      if (sizeSlider) {
        sizeSlider.addEventListener('input', (e) => {
          state.size = Number(e.target.value);
          if (state.toolPrefs[state.tool]) state.toolPrefs[state.tool].size = state.size;
          const lbl = sizeSlider.nextElementSibling;
          if (lbl) lbl.textContent = Math.round(state.size);
        });
      }
      const opSlider = containerEl.querySelector('[data-ink-opacity]');
      if (opSlider) {
        opSlider.addEventListener('input', (e) => {
          state.opacity = Number(e.target.value) / 100;
          if (state.toolPrefs[state.tool]) state.toolPrefs[state.tool].opacity = state.opacity;
          const lbl = opSlider.nextElementSibling;
          if (lbl) lbl.textContent = Math.round(state.opacity * 100) + '%';
        });
      }
      const straightBtn = containerEl.querySelector('[data-ink-straight]');
      if (straightBtn) straightBtn.addEventListener('click', () => setStraightLine(!state.straightLine));
      const palmBtn = containerEl.querySelector('[data-ink-palm]');
      if (palmBtn) palmBtn.addEventListener('click', () => setPalmRejection(!state.palmRejection));
      const undoBtn = containerEl.querySelector('[data-ink-undo]');
      if (undoBtn) undoBtn.addEventListener('click', onUndo);
      const redoBtn = containerEl.querySelector('[data-ink-redo]');
      if (redoBtn) redoBtn.addEventListener('click', onRedo);
      const clearBtn = containerEl.querySelector('[data-ink-clear]');
      if (clearBtn && onClear) clearBtn.addEventListener('click', onClear);
      const closeBtn = containerEl.querySelector('[data-ink-close]');
      if (closeBtn && onClose) closeBtn.addEventListener('click', onClose);
    };

    updateUI();
    state.listeners.add(updateUI);
    return () => state.listeners.delete(updateUI);
  }

  initThemeAwareDefaults();

  global.StudyInk = {
    TOOLS: INK_TOOLS,
    SWATCHES: INK_SWATCHES,
    state,
    StudyInkCanvas,
    renderToolbar,
    setTool,
    setColor,
    setSize,
    setOpacity,
    setStraightLine,
    setPalmRejection
  };
})(window);
