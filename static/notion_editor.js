/* ============================================================================
   STUDY HUB — NOTION WORKSPACE & MODULAR BLOCK EDITOR + HYBRID INK INTEGRATION
   ============================================================================ */
(function (global) {
  'use strict';

  const STORAGE_DOC_MODE = 'study_hub_doc_view_mode'; // 'classico' | 'notion'
  const STORAGE_LAST_PAGE = 'study_hub_notion_last_page';

  const COVER_PRESETS = [
    { id: 'gradient:linear-gradient(135deg,#C85A32 0%,#8E3619 52%,#2A1812 100%)', name: 'Terracota Atelier' },
    { id: 'gradient:linear-gradient(135deg,#2D6A56 0%,#1B4337 60%,#11221D 100%)', name: 'Floresta Musgo' },
    { id: 'gradient:linear-gradient(135deg,#2E5A88 0%,#1E3A5F 55%,#0F1B2E 100%)', name: 'Azul Ardósia' },
    { id: 'gradient:linear-gradient(135deg,#C4862C 0%,#8F5814 55%,#2D1B07 100%)', name: 'Ocre Editorial' },
    { id: 'gradient:linear-gradient(135deg,#7A4E74 0%,#4F314C 55%,#1E131D 100%)', name: 'Ameixa Noturna' },
    { id: 'gradient:linear-gradient(135deg,#2B2621 0%,#181613 50%,#B84B28 100%)', name: 'Carvão & Cobre' },
    { id: 'gradient:linear-gradient(120deg,#EFE9DC 0%,#DDD4C2 55%,#C7B9A0 100%)', name: 'Papel Linho' },
    { id: 'gradient:linear-gradient(135deg,#0F766E 0%,#1D4ED8 55%,#4338CA 100%)', name: 'Aurora Acadêmica' }
  ];

  const ICON_PRESETS = [
    '📝', '📚', '📖', '✍️', '🧠', '💡', '🎯', '🔬', '🧪', '📐', '💻', '⚙️',
    '📊', '📈', '🗂️', '📌', '🔖', '🎓', '🏛️', '🌍', '🎨', '🎵', '⚡', '🔥',
    '🌿', '✨', '🧭', '🗓️', '✅', '🧩', '🔭', '🧬', '⚖️', '📜', '🖌️', '🚀'
  ];

  const SLASH_COMMANDS = [
    { type: 'paragraph', label: 'Texto', desc: 'Parágrafo livre com formatação inline', icon: 'fa-solid fa-paragraph', keywords: 'texto paragrafo p normal' },
    { type: 'heading1', label: 'Título 1', desc: 'Seção principal grande', icon: 'fa-solid fa-heading', keywords: 'h1 titulo grande secao' },
    { type: 'heading2', label: 'Título 2', desc: 'Subtítulo de capítulo', icon: 'fa-solid fa-heading', keywords: 'h2 subtitulo capitulo' },
    { type: 'heading3', label: 'Título 3', desc: 'Subtópico menor', icon: 'fa-solid fa-heading', keywords: 'h3 subtopico' },
    { type: 'bullet', label: 'Lista com marcadores', desc: 'Itens simples em tópicos', icon: 'fa-solid fa-list-ul', keywords: 'lista bullet topicos ul' },
    { type: 'numbered', label: 'Lista numerada', desc: 'Passos ordenados sequencialmente', icon: 'fa-solid fa-list-ol', keywords: 'lista numerada passos ol' },
    { type: 'todo', label: 'Checklist / Tarefas', desc: 'Caixas marcáveis de revisão', icon: 'fa-regular fa-square-check', keywords: 'todo checklist tarefa checkbox' },
    { type: 'toggle', label: 'Sanfona / Toggle', desc: 'Bloco expansível para revisão ativa', icon: 'fa-solid fa-caret-right', keywords: 'toggle sanfona recolher spoiler revisao' },
    { type: 'callout', label: 'Destaque / Callout', desc: 'Caixa em destaque com ícone e cor', icon: 'fa-solid fa-lightbulb', keywords: 'callout destaque aviso dica nota' },
    { type: 'columns', label: 'Colunas lado a lado', desc: 'Divida a página em 2 ou 3 colunas', icon: 'fa-solid fa-table-columns', keywords: 'colunas dividir layout lado' },
    { type: 'drawing', label: 'Bloco de Desenho (Caneta)', desc: 'Caderno digital estilo Samsung Notes', icon: 'fa-solid fa-pen-fancy', keywords: 'desenho caneta lousa samsung notes lapis marca texto canvas' },
    { type: 'quote', label: 'Citação', desc: 'Bloco editorial de citação', icon: 'fa-solid fa-quote-left', keywords: 'citacao quote livro' },
    { type: 'code', label: 'Bloco de Código', desc: 'Trecho de código com fonte monoespaçada', icon: 'fa-solid fa-code', keywords: 'codigo code programacao' },
    { type: 'table', label: 'Tabela', desc: 'Tabela editável com linhas e colunas', icon: 'fa-solid fa-table', keywords: 'tabela grade matriz' },
    { type: 'image', label: 'Imagem', desc: 'Enviar foto/print ou colar URL', icon: 'fa-regular fa-image', keywords: 'imagem foto figura upload' },
    { type: 'divider', label: 'Divisor', desc: 'Linha horizontal separadora', icon: 'fa-solid fa-minus', keywords: 'divisor linha hr separador' }
  ];

  const st = {
    viewMode: 'classico', // 'classico' | 'notion'
    sidebarCollapsed: false,
    treeSearch: '',
    collapsedCats: {},
    activeNoteId: null,
    doc: null, // working copy of currently open page
    readOnly: false,
    dirty: false,
    saving: false,
    autosaveTimer: null,
    overlayActive: false,
    overlayVisible: true,
    overlayInk: null,
    blockInkMap: new Map(),
    toolbarUnsub: null,
    sortableInst: null,
    slash: { open: false, blockId: null, colInfo: null, query: '', activeIdx: 0, insertAfter: false },
    repositionCover: false,
    activeBlockMenuId: null
  };

  function uid(prefix = 'blk') {
    return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
  }

  function esc(str) {
    return typeof global.escapeHtml === 'function'
      ? global.escapeHtml(str || '')
      : String(str || '').replace(/[&<>"']/g, m => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[m]));
  }

  // `let listaAnotacoesGlobal` e `let categoriasGlobal` vivem no escopo léxico global
  // do <script> principal (NÃO são propriedades de `window`!).
  function getNotesList() {
    try {
      if (typeof listaAnotacoesGlobal !== 'undefined' && Array.isArray(listaAnotacoesGlobal)) {
        return listaAnotacoesGlobal;
      }
    } catch (_) {}
    return Array.isArray(global.listaAnotacoesGlobal) ? global.listaAnotacoesGlobal : [];
  }

  function setNotesList(arr) {
    const next = Array.isArray(arr) ? arr : [];
    try {
      if (typeof listaAnotacoesGlobal !== 'undefined') {
        listaAnotacoesGlobal = next;
        return;
      }
    } catch (_) {}
    global.listaAnotacoesGlobal = next;
  }

  function getCategoriesList() {
    try {
      if (typeof categoriasGlobal !== 'undefined' && Array.isArray(categoriasGlobal)) {
        return categoriasGlobal;
      }
    } catch (_) {}
    return Array.isArray(global.categoriasGlobal) ? global.categoriasGlobal : [];
  }

  function createEmptyBlock(type = 'paragraph', extra = {}) {
    const base = { id: uid('blk'), type, html: '' };
    if (type === 'todo') return { ...base, checked: false, ...extra };
    if (type === 'toggle') return { ...base, open: true, bodyHtml: '', ...extra };
    if (type === 'callout') return { ...base, icon: '💡', tone: 'accent', ...extra };
    if (type === 'code') return { ...base, language: 'texto', code: '', ...extra };
    if (type === 'divider') return { id: uid('blk'), type: 'divider' };
    if (type === 'image') return { id: uid('blk'), type: 'image', url: '', caption: '', widthPct: 100, ...extra };
    if (type === 'table') return { id: uid('blk'), type: 'table', rows: [['Coluna 1', 'Coluna 2', 'Coluna 3'], ['', '', '']], ...extra };
    if (type === 'columns') {
      return {
        id: uid('blk'),
        type: 'columns',
        cols: [
          [{ id: uid('cblk'), type: 'paragraph', html: '' }],
          [{ id: uid('cblk'), type: 'paragraph', html: '' }]
        ],
        ...extra
      };
    }
    if (type === 'drawing') {
      return {
        id: uid('blk'),
        type: 'drawing',
        title: 'Quadro de Anotações',
        drawingData: { baseWidth: 760, paper: 'ruled', height: 360, strokes: [] },
        ...extra
      };
    }
    return { ...base, ...extra };
  }

  // -------- CONVERSÃO BIDIRECIONAL HTML <-> BLOCOS NOTION --------
  function htmlToNotionBlocks(html) {
    const raw = (html || '').trim();
    if (!raw) return [createEmptyBlock('paragraph')];

    const wrap = document.createElement('div');
    wrap.innerHTML = raw;
    const out = [];

    function pushInlineNode(node) {
      if (node.nodeType === Node.TEXT_NODE) {
        const txt = node.textContent.trim();
        if (txt) out.push(createEmptyBlock('paragraph', { html: esc(txt) }));
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      const tag = node.tagName.toLowerCase();

      if (tag === 'h1') { out.push(createEmptyBlock('heading1', { html: node.innerHTML })); return; }
      if (tag === 'h2') { out.push(createEmptyBlock('heading2', { html: node.innerHTML })); return; }
      if (tag === 'h3' || tag === 'h4') { out.push(createEmptyBlock('heading3', { html: node.innerHTML })); return; }
      if (tag === 'hr') { out.push(createEmptyBlock('divider')); return; }
      if (tag === 'blockquote') { out.push(createEmptyBlock('quote', { html: node.innerHTML })); return; }
      if (tag === 'pre') { out.push(createEmptyBlock('code', { code: node.textContent || '' })); return; }
      if (tag === 'img') {
        const src = node.getAttribute('src') || '';
        if (src) out.push(createEmptyBlock('image', { url: src, caption: node.getAttribute('alt') || '' }));
        return;
      }
      if (tag === 'ul' || tag === 'ol') {
        const btype = tag === 'ol' ? 'numbered' : 'bullet';
        Array.from(node.children).forEach(li => {
          if (li.tagName && li.tagName.toLowerCase() === 'li') {
            out.push(createEmptyBlock(btype, { html: li.innerHTML }));
          }
        });
        return;
      }
      if (tag === 'table') {
        const rows = [];
        node.querySelectorAll('tr').forEach(tr => {
          const cells = Array.from(tr.querySelectorAll('th,td')).map(td => td.innerHTML);
          if (cells.length) rows.push(cells);
        });
        if (rows.length) out.push(createEmptyBlock('table', { rows }));
        return;
      }
      if (tag === 'details') {
        const sum = node.querySelector('summary');
        const titleHtml = sum ? sum.innerHTML : 'Detalhes';
        const clone = node.cloneNode(true);
        const s2 = clone.querySelector('summary');
        if (s2) s2.remove();
        out.push(createEmptyBlock('toggle', { html: titleHtml, bodyHtml: clone.innerHTML.trim(), open: false }));
        return;
      }
      if (tag === 'p' || tag === 'div') {
        const imgs = node.querySelectorAll('img');
        if (imgs.length === 1 && !node.textContent.trim()) {
          out.push(createEmptyBlock('image', { url: imgs[0].getAttribute('src') || '', caption: imgs[0].getAttribute('alt') || '' }));
          return;
        }
        if (node.innerHTML.trim() && node.innerHTML.trim() !== '<br>') {
          out.push(createEmptyBlock('paragraph', { html: node.innerHTML }));
        }
        return;
      }
      if (node.innerHTML && node.innerHTML.trim()) {
        out.push(createEmptyBlock('paragraph', { html: node.outerHTML }));
      }
    }

    Array.from(wrap.childNodes).forEach(pushInlineNode);
    return out.length ? out : [createEmptyBlock('paragraph')];
  }

  function singleBlockToHtml(b) {
    if (!b) return '';
    switch (b.type) {
      case 'heading1': return `<h1>${b.html || ''}</h1>`;
      case 'heading2': return `<h2>${b.html || ''}</h2>`;
      case 'heading3': return `<h3>${b.html || ''}</h3>`;
      case 'bullet': return `<ul><li>${b.html || ''}</li></ul>`;
      case 'numbered': return `<ol><li>${b.html || ''}</li></ol>`;
      case 'todo': return `<p>${b.checked ? '☑' : '☐'} ${b.html || ''}</p>`;
      case 'quote': return `<blockquote>${b.html || ''}</blockquote>`;
      case 'callout': return `<blockquote><strong>${esc(b.icon || '💡')}</strong> ${b.html || ''}</blockquote>`;
      case 'toggle': return `<details><summary>${b.html || ''}</summary><div>${b.bodyHtml || ''}</div></details>`;
      case 'code': return `<pre><code>${esc(b.code || '')}</code></pre>`;
      case 'divider': return `<hr>`;
      case 'image':
        return b.url ? `<p><img src="${esc(b.url)}" alt="${esc(b.caption || '')}">${b.caption ? `<br><em>${esc(b.caption)}</em>` : ''}</p>` : '';
      case 'table': {
        const rows = Array.isArray(b.rows) ? b.rows : [];
        if (!rows.length) return '';
        const trs = rows.map((r, idx) => `<tr>${r.map(c => idx === 0 ? `<th>${c || ''}</th>` : `<td>${c || ''}</td>`).join('')}</tr>`).join('');
        return `<table>${trs}</table>`;
      }
      case 'columns': {
        const cols = Array.isArray(b.cols) ? b.cols : [];
        return cols.map(col => (col || []).map(singleBlockToHtml).join('')).join('');
      }
      case 'drawing': {
        const qtd = b.drawingData?.strokes?.length || 0;
        return qtd ? `<p><em>[Desenho: ${esc(b.title || 'Quadro')} — ${qtd} traço(s)]</em></p>` : '';
      }
      default:
        return b.html ? `<p>${b.html}</p>` : '';
    }
  }

  function notionBlocksToHtml(blocks) {
    if (!Array.isArray(blocks) || !blocks.length) return '';
    // Agrupa itens consecutivos de lista <ul> / <ol>
    const parts = [];
    let i = 0;
    while (i < blocks.length) {
      const b = blocks[i];
      if (b.type === 'bullet' || b.type === 'numbered') {
        const tag = b.type === 'numbered' ? 'ol' : 'ul';
        const items = [];
        while (i < blocks.length && blocks[i].type === b.type) {
          items.push(`<li>${blocks[i].html || ''}</li>`);
          i++;
        }
        parts.push(`<${tag}>${items.join('')}</${tag}>`);
        continue;
      }
      const chunk = singleBlockToHtml(b);
      if (chunk) parts.push(chunk);
      i++;
    }
    return parts.join('\n');
  }

  // -------- ALTERNÂNCIA DE MODO (CLÁSSICO <-> NOTION) --------
  function getSavedViewMode() {
    try {
      const v = localStorage.getItem(STORAGE_DOC_MODE);
      return v === 'notion' ? 'notion' : 'classico';
    } catch (_) {
      return 'classico';
    }
  }

  function setDocViewMode(mode, noteIdToOpen = null) {
    const next = mode === 'notion' ? 'notion' : 'classico';
    st.viewMode = next;
    try { localStorage.setItem(STORAGE_DOC_MODE, next); } catch (_) {}

    const classicContainer = document.getElementById('containerAnotacoesClassico');
    const notionContainer = document.getElementById('notionWorkspaceRoot');
    const btnCls = document.getElementById('btnDocModeClassico');
    const btnNot = document.getElementById('btnDocModeNotion');

    if (classicContainer) classicContainer.classList.toggle('hidden', next === 'notion');
    if (notionContainer) notionContainer.classList.toggle('hidden', next !== 'notion');

    const clsAtivo = 'px-3 py-1.5 rounded-md text-xs font-semibold shadow-sm flex items-center space-x-1.5 transition-colors';
    const clsInativo = 'px-3 py-1.5 rounded-md text-xs font-semibold flex items-center space-x-1.5 transition-colors opacity-75 hover:opacity-100';

    if (btnCls && btnNot) {
      btnCls.className = next === 'classico' ? clsAtivo : clsInativo;
      btnNot.className = next === 'notion' ? clsAtivo : clsInativo;
      btnCls.setAttribute('style', next === 'classico' ? 'background: var(--bg-surface); color: var(--accent);' : 'color: var(--text-secondary);');
      btnNot.setAttribute('style', next === 'notion' ? 'background: var(--accent); color: #FFFEFB;' : 'color: var(--text-secondary);');
    }

    if (next === 'notion') {
      document.body.classList.add('notion-fullbleed');
      if (noteIdToOpen) st.activeNoteId = noteIdToOpen;
      renderNotionWorkspace();
    } else {
      document.body.classList.remove('notion-fullbleed');
      flushPendingSave(true);
      cleanupInkInstances();
      if (typeof global.filtrarAnotacoes === 'function') global.filtrarAnotacoes();
    }
  }

  function openNoteInNotion(noteId) {
    setDocViewMode('notion', noteId);
  }

  // -------- GERENCIAMENTO DE ESTADO DO DOCUMENTO ATUAL --------
  function buildDocStateFromNote(note) {
    let blocks = null;
    if (note.blocosJson && note.blocosJson.trim()) {
      try {
        const parsed = JSON.parse(note.blocosJson);
        if (Array.isArray(parsed) && parsed.length) blocks = parsed;
      } catch (_) {}
    }
    if (!blocks) {
      blocks = htmlToNotionBlocks(note.conteudo || '');
    }

    let overlayData = { baseWidth: 760, paper: 'plain', height: 600, strokes: [] };
    if (note.desenhoOverlayJson && note.desenhoOverlayJson.trim()) {
      try {
        const p = JSON.parse(note.desenhoOverlayJson);
        if (p && Array.isArray(p.strokes)) overlayData = p;
      } catch (_) {}
    }

    return {
      id: note.id,
      materia: note.materia || getCategoriesList()[0] || 'Geral',
      subcategoria: note.subcategoria || '',
      topico: note.topico || '',
      tags: note.tags || '',
      link: note.link || '',
      anexoNome: note.anexoNome || '',
      anexoUrl: note.anexoUrl || '',
      data: note.data || '',
      capaUrl: note.capaUrl || '',
      capaPosicao: typeof note.capaPosicao === 'number' ? note.capaPosicao : 50,
      icone: note.icone || '',
      larguraPagina: note.larguraPagina === 'wide' ? 'wide' : 'normal',
      blocks,
      overlayData,
      rawNote: note
    };
  }

  function selectNotionNote(noteId, skipSavePrev = false) {
    if (!skipSavePrev && st.doc && st.dirty && !st.readOnly) {
      saveCurrentNotionPage(true);
    }
    const lista = getNotesList();
    const found = lista.find(n => n.id === noteId);
    if (!found) {
      st.activeNoteId = null;
      st.doc = null;
      renderNotionSidebar();
      renderNotionPageArea();
      return;
    }

    st.activeNoteId = found.id;
    try { localStorage.setItem(STORAGE_LAST_PAGE, found.id); } catch (_) {}
    st.doc = buildDocStateFromNote(found);
    st.readOnly = typeof global.podeEditarItem === 'function' ? !global.podeEditarItem(found) : false;
    st.dirty = false;
    st.overlayActive = false;
    st.repositionCover = false;
    closePopovers();
    renderNotionSidebar();
    renderNotionPageArea();
  }

  function createNewNotionPage(catPadrao = null, subPadrao = null) {
    if (st.doc && st.dirty && !st.readOnly) {
      saveCurrentNotionPage(true);
    }
    const cat = catPadrao || (st.doc && st.doc.materia) || getCategoriesList()[0] || 'Geral';
    const sub = subPadrao !== null ? subPadrao : '';

    const dados = {
      materia: cat,
      subcategoria: sub,
      topico: 'Nova Página',
      conteudo: '<p></p>',
      tags: '',
      link: '',
      anexoNome: '',
      anexoUrl: '',
      capaUrl: '',
      capaPosicao: 50,
      icone: '📝',
      blocosJson: JSON.stringify([createEmptyBlock('paragraph')]),
      desenhoOverlayJson: '',
      larguraPagina: 'normal'
    };

    if (!global.google || !global.google.script) return;
    global.google.script.run
      .withSuccessHandler(function (resp) {
        if (!resp || !resp.success) {
          if (typeof global.mostrarToast === 'function') global.mostrarToast((resp && resp.message) || 'Erro ao criar página.', 'erro');
          return;
        }
        const novoId = resp.id;
        global.google.script.run.withSuccessHandler(function (data) {
          setNotesList(data || []);
          st.activeNoteId = novoId;
          selectNotionNote(novoId, true);
          const titleEl = document.getElementById('notionTitleInput');
          if (titleEl) { titleEl.focus(); titleEl.select(); }
          if (typeof global.mostrarToast === 'function') global.mostrarToast('Nova página criada!', 'sucesso');
        }).getAnotacoes();
      })
      .salvarAnotacao(dados);
  }

  function markDirty() {
    if (st.readOnly || !st.doc) return;
    st.dirty = true;
    updateSaveIndicator('pending');
    clearTimeout(st.autosaveTimer);
    st.autosaveTimer = setTimeout(() => {
      if (st.dirty && st.doc && !st.saving) {
        saveCurrentNotionPage(true);
      }
    }, 1800);
  }

  function flushPendingSave(silent = true) {
    clearTimeout(st.autosaveTimer);
    if (st.dirty && st.doc && !st.readOnly) {
      saveCurrentNotionPage(silent);
    }
  }

  function updateSaveIndicator(status) {
    const el = document.getElementById('notionSaveStatus');
    if (!el) return;
    if (status === 'saving') {
      el.innerHTML = '<i class="fa-solid fa-spinner fa-spin mr-1"></i>Salvando...';
      el.style.color = 'var(--ochre)';
    } else if (status === 'pending') {
      el.innerHTML = '<i class="fa-solid fa-circle text-[7px] mr-1"></i>Alterações pendentes';
      el.style.color = 'var(--text-muted)';
    } else if (status === 'error') {
      el.innerHTML = '<i class="fa-solid fa-triangle-exclamation mr-1"></i>Erro ao salvar';
      el.style.color = 'var(--crimson)';
    } else {
      el.innerHTML = '<i class="fa-solid fa-cloud-check mr-1"></i>Salvo';
      el.style.color = 'var(--moss)';
    }
  }

  function saveCurrentNotionPage(silent = false) {
    if (!st.doc || st.readOnly) return;
    clearTimeout(st.autosaveTimer);
    st.saving = true;
    updateSaveIndicator('saving');

    // Sincroniza overlay mais recente
    if (st.overlayInk) {
      st.doc.overlayData = st.overlayInk.exportData();
    }
    st.blockInkMap.forEach((inkInst, blkId) => {
      const blk = findBlockById(blkId);
      if (blk) blk.drawingData = inkInst.exportData();
    });

    const htmlCompilado = notionBlocksToHtml(st.doc.blocks);
    const blocosJson = JSON.stringify(st.doc.blocks);
    const overlayHasStrokes = st.doc.overlayData && Array.isArray(st.doc.overlayData.strokes) && st.doc.overlayData.strokes.length > 0;
    const desenhoOverlayJson = overlayHasStrokes ? JSON.stringify(st.doc.overlayData) : '';

    const payload = {
      id: st.doc.id,
      materia: st.doc.materia || 'Geral',
      subcategoria: st.doc.subcategoria || '',
      topico: (st.doc.topico || '').trim() || 'Sem título',
      conteudo: htmlCompilado,
      tags: st.doc.tags || '',
      link: st.doc.link || '',
      anexoNome: st.doc.anexoNome || '',
      anexoUrl: st.doc.anexoUrl || '',
      capaUrl: st.doc.capaUrl || '',
      capaPosicao: st.doc.capaPosicao ?? 50,
      icone: st.doc.icone || '',
      blocosJson,
      desenhoOverlayJson,
      larguraPagina: st.doc.larguraPagina || 'normal'
    };

    global.google.script.run
      .withSuccessHandler(function (resp) {
        st.saving = false;
        if (!resp || !resp.success) {
          updateSaveIndicator('error');
          if (!silent && typeof global.mostrarToast === 'function') {
            global.mostrarToast((resp && resp.message) || 'Erro ao salvar página.', 'erro');
          }
          return;
        }
        st.dirty = false;
        updateSaveIndicator('saved');

        // Atualiza cache local da listaAnotacoesGlobal sem recarregar a página inteira
        const listaCache = getNotesList();
        const idx = listaCache.findIndex(a => a.id === payload.id);
        if (idx !== -1) {
          listaCache[idx] = {
            ...listaCache[idx],
            ...payload
          };
          st.doc.rawNote = listaCache[idx];
        }
        renderNotionSidebar();
        if (!silent && typeof global.mostrarToast === 'function') {
          global.mostrarToast('Página salva com sucesso!', 'sucesso');
        }
      })
      .withFailureHandler(function () {
        st.saving = false;
        updateSaveIndicator('error');
      })
      .salvarAnotacao(payload);
  }

  // -------- RENDERIZAÇÃO DA ÁRVORE LATERAL RETRÁTIL --------
  function renderNotionSidebar() {
    const treeEl = document.getElementById('notionSidebarTree');
    if (!treeEl) return;

    const lista = getNotesList();
    const termo = (st.treeSearch || '').toLowerCase().trim();
    const filtradas = lista.filter(a => {
      if (!termo) return true;
      return (a.topico || '').toLowerCase().includes(termo)
        || (a.materia || '').toLowerCase().includes(termo)
        || (a.subcategoria || '').toLowerCase().includes(termo)
        || (a.tags || '').toLowerCase().includes(termo);
    });

    if (!filtradas.length) {
      treeEl.innerHTML = `
        <div class="text-center py-8 px-3 text-xs space-y-2" style="color: var(--text-muted);">
          <i class="fa-regular fa-file-lines text-2xl opacity-40"></i>
          <p>${termo ? 'Nenhuma página encontrada.' : 'Nenhuma página ainda.'}</p>
        </div>`;
      return;
    }

    const gruposCat = {};
    filtradas.forEach(a => {
      const cat = (a.materia || 'Outros').trim() || 'Outros';
      if (!gruposCat[cat]) gruposCat[cat] = [];
      gruposCat[cat].push(a);
    });

    const catsOrder = Object.keys(gruposCat).sort((a, b) => {
      const cats = getCategoriesList();
      const ia = cats.indexOf(a), ib = cats.indexOf(b);
      if (ia !== -1 && ib !== -1) return ia - ib;
      if (ia !== -1) return -1;
      if (ib !== -1) return 1;
      return a.localeCompare(b, 'pt-BR');
    });

    treeEl.innerHTML = catsOrder.map(cat => {
      const notasCat = gruposCat[cat];
      const isClosed = !!st.collapsedCats[cat] && !termo;
      const bySub = {};
      notasCat.forEach(n => {
        const sub = (n.subcategoria || '').trim() || '__GERAL__';
        if (!bySub[sub]) bySub[sub] = [];
        bySub[sub].push(n);
      });
      const subKeys = Object.keys(bySub).sort((a, b) => {
        if (a === '__GERAL__') return 1;
        if (b === '__GERAL__') return -1;
        return a.localeCompare(b, 'pt-BR');
      });

      const renderPageItem = (n, inSub) => {
        const ativo = n.id === st.activeNoteId;
        const icone = n.icone ? `<span class="text-sm leading-none flex-shrink-0">${esc(n.icone)}</span>` : `<i class="fa-regular fa-file-lines text-[11px] opacity-60 flex-shrink-0"></i>`;
        const hasInk = (n.desenhoOverlayJson && n.desenhoOverlayJson.length > 25) || (n.blocosJson && n.blocosJson.includes('"type":"drawing"'));
        return `
          <div class="notion-tree-page ${inSub ? 'in-sub' : ''} ${ativo ? 'active' : ''}" onclick="NotionEditor.selectNote('${n.id}')">
            ${icone}
            <span class="truncate flex-1">${esc(n.topico || 'Sem título')}</span>
            ${hasInk ? '<i class="fa-solid fa-pen-fancy text-[9px] opacity-60" title="Contém anotações à caneta"></i>' : ''}
            ${n.compartilhado ? '<i class="fa-solid fa-users text-[9px] opacity-60" title="Compartilhado"></i>' : ''}
          </div>
        `;
      };

      const bodyHtml = isClosed ? '' : subKeys.map(sk => {
        if (sk === '__GERAL__' && subKeys.length === 1) {
          return bySub[sk].map(n => renderPageItem(n, false)).join('');
        }
        const label = sk === '__GERAL__' ? 'Geral' : sk;
        return `
          <div class="mt-0.5">
            <div class="notion-tree-sub-label">
              <span class="truncate flex items-center gap-1.5"><i class="fa-solid fa-folder-tree text-[9px] opacity-70"></i>${esc(label)}</span>
              <span class="font-mono-num text-[10px] opacity-60">${bySub[sk].length}</span>
            </div>
            ${bySub[sk].map(n => renderPageItem(n, true)).join('')}
          </div>
        `;
      }).join('');

      return `
        <div class="mb-1.5">
          <div class="notion-tree-cat-header" onclick="NotionEditor.toggleCat('${esc(cat).replace(/'/g, "\\'")}')">
            <span class="flex items-center gap-1.5 truncate">
              <i class="fa-solid fa-chevron-${isClosed ? 'right' : 'down'} text-[9px] w-3 text-center opacity-70"></i>
              <span class="truncate">${esc(cat)}</span>
            </span>
            <span class="flex items-center gap-1.5">
              <span class="font-mono-num text-[10px] opacity-55">${notasCat.length}</span>
              <button type="button" onclick="event.stopPropagation(); NotionEditor.createPage('${esc(cat).replace(/'/g, "\\'")}')" class="atelier-btn-ghost w-5 h-5 rounded flex items-center justify-center" title="Nova página nesta categoria">
                <i class="fa-solid fa-plus text-[9px]"></i>
              </button>
            </span>
          </div>
          ${bodyHtml}
        </div>
      `;
    }).join('');
  }

  // -------- WORKSPACE SHELL --------
  function renderNotionWorkspace() {
    const root = document.getElementById('notionWorkspaceRoot');
    if (!root) return;

    if (!root.dataset.initialized) {
      root.dataset.initialized = '1';
      root.innerHTML = `
        <div class="notion-workspace">
          <!-- SIDEBAR RETRÁTIL DE PÁGINAS -->
          <aside id="notionSidebar" class="notion-sidebar">
            <div class="p-3 border-b space-y-2.5" style="border-color: var(--border-subtle);">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11px] font-bold uppercase tracking-wider flex items-center gap-1.5" style="color: var(--text-muted);">
                  <i class="fa-solid fa-book-open" style="color: var(--accent);"></i> Páginas
                </span>
                <div class="flex items-center gap-1">
                  <button type="button" onclick="NotionEditor.createPage()" class="atelier-btn-primary px-2.5 py-1 rounded-lg text-[11px] font-semibold inline-flex items-center gap-1" title="Criar nova página">
                    <i class="fa-solid fa-plus text-[10px]"></i> Nova
                  </button>
                  <button type="button" onclick="NotionEditor.toggleSidebar()" class="atelier-btn-ghost p-1.5 rounded-lg text-xs" title="Recolher painel">
                    <i class="fa-solid fa-angles-left"></i>
                  </button>
                </div>
              </div>
              <div class="relative">
                <i class="fa-solid fa-magnifying-glass text-[11px] absolute left-2.5 top-1/2 -translate-y-1/2" style="color: var(--text-muted);"></i>
                <input type="text" id="notionTreeSearchInput" oninput="NotionEditor.setTreeSearch(this.value)" placeholder="Filtrar páginas..." class="w-full border rounded-lg pl-7 pr-2.5 py-1.5 text-xs">
              </div>
            </div>
            <div id="notionSidebarTree" class="flex-1 overflow-y-auto p-2.5"></div>
          </aside>

          <!-- ÁREA PRINCIPAL DA PÁGINA NOTION -->
          <div class="notion-main">
            <div id="notionTopbar" class="notion-topbar"></div>
            <div id="notionInkToolbarSlot" class="hidden px-3 pt-2"></div>
            <div id="notionScrollArea" class="notion-scroll-area"></div>
          </div>
        </div>
      `;
    }

    const sb = document.getElementById('notionSidebar');
    if (sb) sb.classList.toggle('collapsed', st.sidebarCollapsed);

    // Seleciona página inicial se nenhuma estiver aberta
    const lista = getNotesList();
    if (!st.activeNoteId || !lista.some(n => n.id === st.activeNoteId)) {
      let lastId = null;
      try { lastId = localStorage.getItem(STORAGE_LAST_PAGE); } catch (_) {}
      const alvo = (lastId && lista.find(n => n.id === lastId)) || lista[0];
      if (alvo) {
        st.activeNoteId = alvo.id;
        st.doc = buildDocStateFromNote(alvo);
        st.readOnly = typeof global.podeEditarItem === 'function' ? !global.podeEditarItem(alvo) : false;
        st.dirty = false;
      } else {
        st.activeNoteId = null;
        st.doc = null;
      }
    } else if (!st.doc || st.doc.id !== st.activeNoteId || !st.dirty) {
      // Garante carregamento inicial da nota selecionada ou sincronia após reload
      const fresh = lista.find(n => n.id === st.activeNoteId);
      if (fresh) {
        st.doc = buildDocStateFromNote(fresh);
        st.readOnly = typeof global.podeEditarItem === 'function' ? !global.podeEditarItem(fresh) : false;
        st.dirty = false;
      }
    }

    renderNotionSidebar();
    renderNotionPageArea();
  }

  function cleanupInkInstances() {
    if (st.overlayInk) {
      st.overlayInk.destroy();
      st.overlayInk = null;
    }
    st.blockInkMap.forEach(inst => inst.destroy());
    st.blockInkMap.clear();
    if (st.toolbarUnsub) {
      st.toolbarUnsub();
      st.toolbarUnsub = null;
    }
    if (st.sortableInst) {
      try { st.sortableInst.destroy(); } catch (_) {}
      st.sortableInst = null;
    }
  }

  function renderTopbar() {
    const bar = document.getElementById('notionTopbar');
    if (!bar) return;

    const hasDoc = !!st.doc;
    const isWide = st.doc && st.doc.larguraPagina === 'wide';
    const hasOverlayStrokes = !!(st.doc && st.doc.overlayData && st.doc.overlayData.strokes && st.doc.overlayData.strokes.length);
    const podeExcluir = hasDoc && st.doc.rawNote && typeof global.podeExcluirItem === 'function' && global.podeExcluirItem(st.doc.rawNote);
    const ehDono = hasDoc && st.doc.rawNote && typeof global.ehDonoItem === 'function' && global.ehDonoItem(st.doc.rawNote);

    bar.innerHTML = `
      <div class="flex items-center gap-2 min-w-0">
        <button type="button" onclick="NotionEditor.toggleSidebar()" class="atelier-btn-secondary px-2.5 py-1.5 rounded-lg text-xs inline-flex items-center gap-1.5" title="Mostrar/ocultar árvore de páginas">
          <i class="fa-solid fa-bars-staggered"></i>
          <span class="hidden sm:inline">Páginas</span>
        </button>

        <!-- Seletor direto Modo Clássico <-> Modo Notion -->
        <div class="p-0.5 rounded-lg inline-flex items-center" style="background: var(--bg-subtle); border: 1px solid var(--border-subtle);">
          <button type="button" onclick="NotionEditor.setViewMode('classico')" class="px-2.5 py-1 rounded-md text-[11px] font-semibold inline-flex items-center gap-1" style="color: var(--text-secondary);" title="Voltar para visão de cards agrupados">
            <i class="fa-solid fa-grip"></i> <span class="hidden md:inline">Clássico</span>
          </button>
          <button type="button" class="px-2.5 py-1 rounded-md text-[11px] font-semibold inline-flex items-center gap-1 shadow-sm" style="background: var(--accent); color: #FFFEFB;">
            <i class="fa-solid fa-file-lines"></i> <span>Notion</span>
          </button>
        </div>

        ${hasDoc ? `<span class="hidden lg:inline-flex items-center gap-1.5 text-xs truncate max-w-[200px]" style="color: var(--text-muted);">
          <span class="truncate">${esc(st.doc.materia)}</span>
          ${st.doc.subcategoria ? `<i class="fa-solid fa-chevron-right text-[9px]"></i><span class="truncate">${esc(st.doc.subcategoria)}</span>` : ''}
        </span>` : ''}
      </div>

      ${hasDoc ? `
      <div class="flex flex-wrap items-center gap-1.5">
        <span id="notionSaveStatus" class="text-[11px] font-semibold px-2 hidden sm:inline" style="color: var(--moss);">
          <i class="fa-solid fa-cloud-check mr-1"></i>${st.readOnly ? 'Somente leitura' : 'Salvo'}
        </span>

        ${!st.readOnly ? `
        <button type="button" id="btnNotionOverlayInk" onclick="NotionEditor.toggleOverlayMode()" class="${st.overlayActive ? 'atelier-btn-primary' : 'atelier-btn-secondary'} px-2.5 py-1.5 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5" title="Ativar caneta / marca-texto por cima da página inteira (Samsung Notes)">
          <i class="fa-solid fa-pen-fancy"></i>
          <span>${st.overlayActive ? 'Caneta Ativa' : 'Caneta na Página'}</span>
        </button>` : ''}

        ${hasOverlayStrokes ? `
        <button type="button" onclick="NotionEditor.toggleOverlayVisibility()" class="atelier-btn-ghost px-2 py-1.5 rounded-lg text-xs" title="${st.overlayVisible ? 'Ocultar rabiscos sobre a página' : 'Mostrar rabiscos sobre a página'}">
          <i class="fa-regular fa-eye${st.overlayVisible ? '' : '-slash'}"></i>
        </button>` : ''}

        ${!st.readOnly ? `
        <button type="button" onclick="NotionEditor.appendBlock('drawing')" class="atelier-btn-secondary px-2.5 py-1.5 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5" title="Inserir quadro de desenho Samsung Notes no documento">
          <i class="fa-solid fa-palette"></i>
          <span class="hidden lg:inline">+ Desenho</span>
        </button>

        <div class="relative inline-block">
          <button type="button" onclick="NotionEditor.toggleAIMenu(this)" class="atelier-btn-secondary px-2.5 py-1.5 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5" title="Assistente IA Gemini">
            <i class="fa-solid fa-wand-magic-sparkles" style="color: var(--accent);"></i>
            <span class="hidden lg:inline">IA</span>
          </button>
        </div>` : ''}

        <button type="button" onclick="NotionEditor.togglePageWidth()" class="atelier-btn-ghost px-2 py-1.5 rounded-lg text-xs" title="${isWide ? 'Expandir para largura total' : 'Centralizar largura de leitura'}">
          <i class="fa-solid fa-${isWide ? 'expand' : 'compress'}"></i>
        </button>

        <button type="button" onclick="NotionEditor.exportABNT()" class="atelier-btn-ghost px-2 py-1.5 rounded-lg text-xs" title="Exportar PDF / ABNT">
          <i class="fa-solid fa-file-pdf"></i>
        </button>
        <button type="button" onclick="NotionEditor.exportMD()" class="atelier-btn-ghost px-2 py-1.5 rounded-lg text-xs" title="Exportar Markdown">
          <i class="fa-brands fa-markdown"></i>
        </button>

        ${ehDono ? `<button type="button" onclick="abrirModalCompartilharItem('anotacao', '${st.doc.id}', NotionEditor.getCurrentTitle())" class="atelier-btn-ghost px-2 py-1.5 rounded-lg text-xs" title="Compartilhar página"><i class="fa-solid fa-share-nodes"></i></button>` : ''}
        ${podeExcluir ? `<button type="button" onclick="NotionEditor.deleteCurrentPage()" class="atelier-btn-ghost px-2 py-1.5 rounded-lg text-xs" style="color: var(--crimson);" title="Excluir página"><i class="fa-solid fa-trash-can"></i></button>` : ''}

        ${!st.readOnly ? `
        <button type="button" onclick="NotionEditor.save(false)" class="atelier-btn-primary px-3 py-1.5 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5" title="Salvar agora (Ctrl+S)">
          <i class="fa-solid fa-floppy-disk"></i>
          <span class="hidden sm:inline">Salvar</span>
        </button>` : ''}
      </div>` : ''}
    `;
  }

  function renderInkToolbarSlot() {
    const slot = document.getElementById('notionInkToolbarSlot');
    if (!slot) return;
    if (st.toolbarUnsub) {
      st.toolbarUnsub();
      st.toolbarUnsub = null;
    }

    const hasDrawingBlock = st.doc && st.doc.blocks.some(b => b.type === 'drawing');
    const shouldShow = !st.readOnly && (st.overlayActive || hasDrawingBlock);
    if (!shouldShow || !global.StudyInk) {
      slot.classList.add('hidden');
      slot.innerHTML = '';
      return;
    }

    slot.classList.remove('hidden');
    slot.innerHTML = `<div id="snotesToolbarInner" class="snotes-toolbar"></div>`;
    const inner = document.getElementById('snotesToolbarInner');
    st.toolbarUnsub = global.StudyInk.renderToolbar(inner, {
      contextLabel: st.overlayActive ? 'Caneta sobre a Página' : 'Ferramentas de Caneta',
      onUndo: () => {
        const target = st.overlayActive ? st.overlayInk : (global.StudyInk.state.activeCanvas || st.overlayInk);
        if (target) target.undo();
      },
      onRedo: () => {
        const target = st.overlayActive ? st.overlayInk : (global.StudyInk.state.activeCanvas || st.overlayInk);
        if (target) target.redo();
      },
      onClear: st.overlayActive ? () => {
        if (confirm('Limpar todas as anotações à caneta sobre esta página?')) {
          if (st.overlayInk) st.overlayInk.clear();
        }
      } : null,
      onClose: st.overlayActive ? () => toggleOverlayMode(false) : null
    });
  }

  function renderNotionPageArea() {
    cleanupInkInstances();
    renderTopbar();
    renderInkToolbarSlot();

    const scrollArea = document.getElementById('notionScrollArea');
    if (!scrollArea) return;

    if (!st.doc) {
      scrollArea.innerHTML = `
        <div class="flex flex-col items-center justify-center py-24 px-6 text-center space-y-4">
          <div class="w-16 h-16 rounded-2xl flex items-center justify-center text-2xl" style="background: var(--accent-soft); color: var(--accent); border: 1px solid var(--accent-border);">
            <i class="fa-solid fa-feather-pointed"></i>
          </div>
          <h3 class="font-editorial text-2xl font-semibold" style="color: var(--text-primary);">Seu Ateliê Estilo Notion</h3>
          <p class="text-sm max-w-md" style="color: var(--text-secondary);">
            Crie sua primeira página com imagem de capa, blocos estruturados, colunas, toggles e caderno digital estilo Samsung Notes.
          </p>
          <button type="button" onclick="NotionEditor.createPage()" class="atelier-btn-primary px-5 py-2.5 rounded-xl text-sm font-semibold inline-flex items-center gap-2">
            <i class="fa-solid fa-plus"></i> Criar Primeira Página
          </button>
        </div>
      `;
      return;
    }

    const d = st.doc;
    const hasCover = !!(d.capaUrl && d.capaUrl.trim());
    const isGradient = hasCover && d.capaUrl.startsWith('gradient:');
    const coverHtml = hasCover ? `
      <div id="notionCoverWrap" class="notion-cover-wrap ${st.repositionCover ? 'repositioning' : ''}">
        ${isGradient
          ? `<div class="notion-cover-gradient" style="background: ${esc(d.capaUrl.slice('gradient:'.length))};"></div>`
          : `<img id="notionCoverImg" src="${esc(d.capaUrl)}" class="notion-cover-img" style="object-position: center ${d.capaPosicao}%;" alt="Capa da página">`}
        ${!st.readOnly ? `
        <div class="notion-cover-actions">
          ${!isGradient && st.repositionCover ? `
            <div class="notion-cover-btn" style="gap:8px;">
              <span>Posição</span>
              <input type="range" min="0" max="100" value="${d.capaPosicao}" oninput="NotionEditor.setCoverPos(this.value)" class="w-24 accent-amber-600">
            </div>
            <button type="button" onclick="NotionEditor.toggleRepositionCover(false)" class="notion-cover-btn" style="background: var(--accent);"><i class="fa-solid fa-check"></i> Salvar posição</button>
          ` : `
            <button type="button" onclick="NotionEditor.openCoverPicker(this)" class="notion-cover-btn"><i class="fa-regular fa-image"></i> Trocar capa</button>
            ${!isGradient ? `<button type="button" onclick="NotionEditor.toggleRepositionCover(true)" class="notion-cover-btn"><i class="fa-solid fa-arrows-up-down"></i> Reposicionar</button>` : ''}
            <button type="button" onclick="NotionEditor.removeCover()" class="notion-cover-btn" title="Remover capa"><i class="fa-solid fa-xmark"></i></button>
          `}
        </div>` : ''}
      </div>
    ` : '';

    // Categorias e subcategorias para o painel de propriedades
    const cats = Array.from(new Set([...getCategoriesList(), d.materia].filter(Boolean)));
    const subs = typeof global.obterSubcategoriasDaCategoria === 'function'
      ? global.obterSubcategoriasDaCategoria(d.materia)
      : [];
    const subsUnique = Array.from(new Set([...subs, d.subcategoria].filter(Boolean)));

    scrollArea.innerHTML = `
      ${coverHtml}
      <div id="notionSheet" class="notion-sheet ${d.larguraPagina === 'wide' ? 'compact' : ''}">
        <!-- CAMADA DE TINTA SOBRE A PÁGINA INTEIRA (SAMSUNG NOTES OVERLAY) -->
        <canvas id="notionOverlayCanvas" class="notion-ink-overlay-canvas ${st.overlayActive ? 'drawing-active' : ''}" style="${st.overlayVisible ? '' : 'display:none;'}"></canvas>

        <!-- ÍCONE + AÇÕES RÁPIDAS DO CABEÇALHO -->
        <div class="notion-icon-row ${hasCover ? 'with-cover' : ''}">
          ${d.icone ? `<button type="button" onclick="NotionEditor.openIconPicker(this)" class="notion-page-icon-btn" title="Trocar ícone">${esc(d.icone)}</button>` : ''}
          ${!st.readOnly ? `
          <div class="notion-header-hover-actions pb-1">
            ${!d.icone ? `<button type="button" onclick="NotionEditor.openIconPicker(this)" class="atelier-btn-ghost px-2.5 py-1 rounded-lg text-xs font-medium inline-flex items-center gap-1.5"><i class="fa-regular fa-face-smile"></i> Adicionar ícone</button>` : ''}
            ${!hasCover ? `<button type="button" onclick="NotionEditor.openCoverPicker(this)" class="atelier-btn-ghost px-2.5 py-1 rounded-lg text-xs font-medium inline-flex items-center gap-1.5"><i class="fa-regular fa-image"></i> Adicionar capa</button>` : ''}
            <button type="button" onclick="NotionEditor.toggleProperties()" class="atelier-btn-ghost px-2.5 py-1 rounded-lg text-xs font-medium inline-flex items-center gap-1.5"><i class="fa-solid fa-sliders"></i> Propriedades</button>
          </div>` : ''}
        </div>

        <!-- TÍTULO EDITÁVEL GRANDE -->
        <textarea id="notionTitleInput" rows="1" ${st.readOnly ? 'readonly' : ''} placeholder="Página sem título..."
          oninput="NotionEditor.onTitleInput(this)"
          onkeydown="NotionEditor.onTitleKeydown(event)"
          class="notion-title-input">${esc(d.topico)}</textarea>

        <!-- BARRA DE PROPRIEDADES -->
        <div id="notionPropsGrid" class="notion-props-grid">
          <div class="notion-prop-item">
            <span class="notion-prop-label"><i class="fa-solid fa-folder text-[9px]"></i> Categoria</span>
            <select id="notionPropMateria" ${st.readOnly ? 'disabled' : ''} onchange="NotionEditor.onPropChange('materia', this.value)" class="notion-prop-control">
              ${cats.map(c => `<option value="${esc(c)}" ${c === d.materia ? 'selected' : ''}>${esc(c)}</option>`).join('')}
            </select>
          </div>
          <div class="notion-prop-item">
            <span class="notion-prop-label"><i class="fa-solid fa-folder-tree text-[9px]"></i> Subcategoria</span>
            <select id="notionPropSubcategoria" ${st.readOnly ? 'disabled' : ''} onchange="NotionEditor.onPropChange('subcategoria', this.value)" class="notion-prop-control">
              <option value="">Geral (nenhuma)</option>
              ${subsUnique.map(s => `<option value="${esc(s)}" ${s === d.subcategoria ? 'selected' : ''}>${esc(s)}</option>`).join('')}
            </select>
          </div>
          <div class="notion-prop-item">
            <span class="notion-prop-label"><i class="fa-solid fa-hashtag text-[9px]"></i> Tags</span>
            <input type="text" ${st.readOnly ? 'readonly' : ''} value="${esc(d.tags)}" oninput="NotionEditor.onPropChange('tags', this.value)" placeholder="ex: resumo, prova" class="notion-prop-control">
          </div>
          <div class="notion-prop-item">
            <span class="notion-prop-label"><i class="fa-solid fa-link text-[9px]"></i> Link de referência</span>
            <div class="flex items-center gap-1">
              <input type="url" ${st.readOnly ? 'readonly' : ''} value="${esc(d.link)}" oninput="NotionEditor.onPropChange('link', this.value)" placeholder="https://..." class="notion-prop-control flex-1">
              ${d.link ? `<a href="${esc(d.link)}" target="_blank" rel="noopener" class="atelier-btn-secondary px-2 py-1 rounded-lg text-[11px]" title="Abrir link"><i class="fa-solid fa-arrow-up-right-from-square"></i></a>` : ''}
            </div>
          </div>
          ${d.anexoUrl ? `
          <div class="notion-prop-item">
            <span class="notion-prop-label"><i class="fa-solid fa-paperclip text-[9px]"></i> Anexo</span>
            <a href="${esc(d.anexoUrl)}" target="_blank" class="notion-prop-control truncate hover:underline inline-flex items-center gap-1.5" style="color: var(--accent) !important;">
              <i class="fa-solid fa-file-arrow-down text-[11px]"></i> <span class="truncate">${esc(d.anexoNome || 'Abrir anexo')}</span>
            </a>
          </div>` : ''}
        </div>

        <!-- LISTA DE BLOCOS MODULARES -->
        <div id="notionBlocksList" class="notion-blocks-list"></div>

        <!-- ÁREA LIVRE CLICÁVEL (escreva em qualquer linha clicando direto abaixo) -->
        ${!st.readOnly ? '<div id="notionFreeClickPad" class="notion-free-click-pad" title="Clique em qualquer altura para escrever imediatamente"></div>' : ''}

        <!-- RODAPÉ RÁPIDO PARA ADICIONAR BLOCO -->
        ${!st.readOnly ? `
        <div class="mt-6 pt-3 border-t flex flex-wrap items-center gap-2 text-xs" style="border-color: var(--border-subtle); color: var(--text-muted);">
          <button type="button" onclick="NotionEditor.appendBlock('paragraph', true)" class="atelier-btn-ghost px-2.5 py-1.5 rounded-lg inline-flex items-center gap-1.5">
            <i class="fa-solid fa-plus text-[10px]"></i> Novo parágrafo
          </button>
          <button type="button" onclick="NotionEditor.appendBlock('heading2', true)" class="atelier-btn-ghost px-2.5 py-1.5 rounded-lg inline-flex items-center gap-1.5">
            <i class="fa-solid fa-heading text-[10px]"></i> Seção
          </button>
          <button type="button" onclick="NotionEditor.appendBlock('columns')" class="atelier-btn-ghost px-2.5 py-1.5 rounded-lg inline-flex items-center gap-1.5">
            <i class="fa-solid fa-table-columns text-[10px]"></i> Colunas
          </button>
          <button type="button" onclick="NotionEditor.appendBlock('toggle', true)" class="atelier-btn-ghost px-2.5 py-1.5 rounded-lg inline-flex items-center gap-1.5">
            <i class="fa-solid fa-caret-right text-[10px]"></i> Toggle
          </button>
          <button type="button" onclick="NotionEditor.appendBlock('callout', true)" class="atelier-btn-ghost px-2.5 py-1.5 rounded-lg inline-flex items-center gap-1.5">
            <i class="fa-solid fa-lightbulb text-[10px]"></i> Destaque
          </button>
          <button type="button" onclick="NotionEditor.appendBlock('drawing')" class="atelier-btn-ghost px-2.5 py-1.5 rounded-lg inline-flex items-center gap-1.5" style="color: var(--accent);">
            <i class="fa-solid fa-pen-fancy text-[10px]"></i> Bloco de Desenho
          </button>
          <span class="ml-auto hidden sm:inline text-[11px] opacity-70">Dica: digite <kbd class="atelier-kbd">/</kbd> em qualquer linha para inserir blocos</span>
        </div>` : ''}
      </div>
    `;

    autoResizeTextarea(document.getElementById('notionTitleInput'));
    renderAllBlocks();
    bindSheetFreeClick();
    initOverlayInkCanvas();
  }

  function bindSheetFreeClick() {
    const sheet = document.getElementById('notionSheet');
    if (!sheet || st.readOnly) return;
    sheet.addEventListener('mousedown', (e) => {
      if (st.overlayActive || st.readOnly || !st.doc) return;
      // Ignora cliques em controles interativos ou dentro de campos já editáveis
      if (e.target.closest('button, a, input, select, textarea, canvas, .notion-editable, .notion-table-cell, .notion-code-wrap, .ink-block-card, .notion-props-grid, .notion-icon-row')) {
        return;
      }

      // 1. Se clicou na margem lateral de um bloco existente, foca esse bloco
      const blockEl = e.target.closest('.notion-block');
      if (blockEl) {
        const ed = blockEl.querySelector('[data-block-edit], [data-code-block]');
        if (ed) {
          e.preventDefault();
          const rect = ed.getBoundingClientRect();
          focusEditable(ed, e.clientX >= rect.left + rect.width / 2);
          return;
        }
      }

      // 2. Clicou na área livre abaixo (ou entre) os blocos -> pula direto para a altura clicada!
      e.preventDefault();
      const blocksList = document.getElementById('notionBlocksList');
      const blockNodes = blocksList ? blocksList.querySelectorAll(':scope > .notion-block') : [];
      const lastNode = blockNodes.length ? blockNodes[blockNodes.length - 1] : null;
      const lastBottom = lastNode ? lastNode.getBoundingClientRect().bottom : (blocksList ? blocksList.getBoundingClientRect().top : e.clientY);
      const gapPx = Math.max(0, e.clientY - lastBottom);

      const lastBlk = st.doc.blocks[st.doc.blocks.length - 1];
      const lastIsEmptyPara = lastBlk && lastBlk.type === 'paragraph' && !((lastBlk.html || '').replace(/<br\s*\/?>/gi, '').replace(/&nbsp;/gi, '').trim());

      if (gapPx <= 38) {
        if (lastIsEmptyPara) {
          const ed = document.querySelector(`[data-block-edit="${lastBlk.id}"]`);
          if (ed) focusEditable(ed, true);
          return;
        }
        const nb = createEmptyBlock('paragraph');
        st.doc.blocks.push(nb);
        markDirty();
        renderAllBlocks(nb.id, true);
        return;
      }

      // Insere linhas suficientes para posicionar o cursor na altura vertical clicada (máx. 18)
      const lineStep = 30;
      const desiredLines = Math.min(18, Math.max(1, Math.round(gapPx / lineStep)));
      const toAdd = lastIsEmptyPara ? Math.max(0, desiredLines - 1) : desiredLines;
      let targetId = lastBlk ? lastBlk.id : null;
      for (let i = 0; i < toAdd; i++) {
        const nb = createEmptyBlock('paragraph');
        st.doc.blocks.push(nb);
        targetId = nb.id;
      }
      markDirty();
      renderAllBlocks(targetId, true);
    });
  }

  function initOverlayInkCanvas() {
    const canvasEl = document.getElementById('notionOverlayCanvas');
    if (!canvasEl || !st.doc || !global.StudyInk) return;
    st.overlayInk = new global.StudyInk.StudyInkCanvas(canvasEl, {
      mode: 'overlay',
      readOnly: st.readOnly,
      initialData: st.doc.overlayData,
      onChange: (data) => {
        if (st.doc) st.doc.overlayData = data;
        markDirty();
        renderTopbar();
      }
    });
    st.overlayInk.setEnabled(st.overlayActive && !st.readOnly);
  }

  function autoResizeTextarea(el) {
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = el.scrollHeight + 'px';
  }

  // -------- RENDERIZAÇÃO DOS BLOCOS MODULARES --------
  function findBlockById(blockId) {
    if (!st.doc) return null;
    for (const b of st.doc.blocks) {
      if (b.id === blockId) return b;
      if (b.type === 'columns' && Array.isArray(b.cols)) {
        for (const col of b.cols) {
          for (const cb of col) {
            if (cb.id === blockId) return cb;
          }
        }
      }
    }
    return null;
  }

  function computeNumberedIndex(blocks, idx) {
    let n = 1;
    for (let i = idx - 1; i >= 0; i--) {
      if (blocks[i].type === 'numbered') n++;
      else break;
    }
    return n;
  }

  function renderBlockInnerHtml(b, idx, parentList, colInfo = null) {
    const roAttr = st.readOnly ? 'contenteditable="false"' : 'contenteditable="true"';
    const colAttr = colInfo ? `data-col-parent="${colInfo.parentId}" data-col-idx="${colInfo.colIdx}"` : '';
    const ph = b.type === 'heading1' ? 'Título 1'
      : b.type === 'heading2' ? 'Título 2'
      : b.type === 'heading3' ? 'Título 3'
      : b.type === 'quote' ? 'Escreva uma citação...'
      : b.type === 'callout' ? 'Destaque importante, fórmula ou lembrete...'
      : b.type === 'toggle' ? 'Título do bloco recolhível...'
      : 'Escreva algo ou digite "/" para comandos...';

    const editAttrs = `${roAttr} data-block-edit="${b.id}" ${colAttr} data-placeholder="${ph}"`;

    if (b.type === 'heading1' || b.type === 'heading2' || b.type === 'heading3' || b.type === 'paragraph') {
      const cls = b.type === 'heading1' ? 'notion-block-h1' : b.type === 'heading2' ? 'notion-block-h2' : b.type === 'heading3' ? 'notion-block-h3' : '';
      return `<div class="${cls}"><div class="notion-editable" ${editAttrs}>${b.html || ''}</div></div>`;
    }

    if (b.type === 'bullet') {
      return `
        <div class="notion-list-row">
          <span class="notion-list-marker">•</span>
          <div class="notion-editable flex-1" ${editAttrs}>${b.html || ''}</div>
        </div>`;
    }

    if (b.type === 'numbered') {
      const num = computeNumberedIndex(parentList, idx);
      return `
        <div class="notion-list-row">
          <span class="notion-list-marker font-mono-num text-xs">${num}.</span>
          <div class="notion-editable flex-1" ${editAttrs}>${b.html || ''}</div>
        </div>`;
    }

    if (b.type === 'todo') {
      return `
        <div class="notion-list-row">
          <input type="checkbox" ${b.checked ? 'checked' : ''} ${st.readOnly ? 'disabled' : ''} onchange="NotionEditor.toggleTodo('${b.id}', this.checked)" class="notion-todo-check">
          <div class="notion-editable flex-1 ${b.checked ? 'notion-todo-done' : ''}" ${editAttrs}>${b.html || ''}</div>
        </div>`;
    }

    if (b.type === 'quote') {
      return `<div class="notion-quote"><div class="notion-editable" ${editAttrs}>${b.html || ''}</div></div>`;
    }

    if (b.type === 'callout') {
      const tones = ['accent', 'moss', 'ochre', 'blue', 'crimson', 'neutral'];
      const toneBtns = !st.readOnly ? `
        <div class="flex items-center gap-1 ml-auto opacity-60 hover:opacity-100 flex-shrink-0">
          ${tones.map(t => `<button type="button" onclick="NotionEditor.setCalloutTone('${b.id}','${t}')" class="w-3.5 h-3.5 rounded-full border" style="background: var(--${t === 'blue' ? 'slate-blue' : t === 'neutral' ? 'border-strong' : t}); border-color: rgba(0,0,0,0.2);" title="Cor ${t}"></button>`).join('')}
        </div>` : '';
      return `
        <div class="notion-callout" data-tone="${esc(b.tone || 'accent')}">
          <button type="button" ${st.readOnly ? 'disabled' : ''} onclick="NotionEditor.cycleCalloutIcon('${b.id}')" class="notion-callout-icon" title="Trocar ícone">${esc(b.icon || '💡')}</button>
          <div class="notion-editable flex-1" ${editAttrs}>${b.html || ''}</div>
          ${toneBtns}
        </div>`;
    }

    if (b.type === 'toggle') {
      return `
        <div class="notion-toggle">
          <div class="notion-toggle-head">
            <button type="button" onclick="NotionEditor.toggleCollapse('${b.id}')" class="notion-toggle-btn ${b.open ? 'open' : ''}" title="Expandir/Recolher">
              <i class="fa-solid fa-caret-right text-xs"></i>
            </button>
            <div class="notion-editable flex-1 font-semibold" ${editAttrs}>${b.html || ''}</div>
          </div>
          <div class="notion-toggle-body ${b.open ? '' : 'hidden'}">
            <div class="notion-editable text-sm" ${roAttr} data-toggle-body="${b.id}" data-placeholder="Conteúdo oculto do toggle (ótimo para perguntas de revisão)...">${b.bodyHtml || ''}</div>
          </div>
        </div>`;
    }

    if (b.type === 'code') {
      const langs = ['texto', 'python', 'javascript', 'rust', 'html', 'css', 'sql', 'bash', 'c', 'java', 'json'];
      return `
        <div class="notion-code-wrap">
          <div class="notion-code-bar">
            <select ${st.readOnly ? 'disabled' : ''} onchange="NotionEditor.setCodeLang('${b.id}', this.value)" class="bg-transparent text-xs font-mono-num outline-none" style="color: #DF734D !important; border: none !important; background: transparent !important;">
              ${langs.map(l => `<option value="${l}" style="background:#171614;color:#F2EFE9;" ${l === (b.language || 'texto') ? 'selected' : ''}>${l}</option>`).join('')}
            </select>
            <button type="button" onclick="NotionEditor.copyCodeBlock('${b.id}')" class="text-[11px] px-2 py-0.5 rounded hover:bg-white/10" style="color: #AAA39A;">
              <i class="fa-regular fa-copy mr-1"></i>Copiar
            </button>
          </div>
          <textarea ${st.readOnly ? 'readonly' : ''} data-code-block="${b.id}" spellcheck="false" placeholder="// Escreva seu código aqui..."
            oninput="NotionEditor.onCodeInput('${b.id}', this)"
            onkeydown="NotionEditor.onCodeKeydown(event, '${b.id}', this)"
            class="notion-code-textarea">${esc(b.code || '')}</textarea>
        </div>`;
    }

    if (b.type === 'divider') {
      return `<hr class="notion-divider">`;
    }

    if (b.type === 'table') {
      const rows = Array.isArray(b.rows) && b.rows.length ? b.rows : [['Coluna 1', 'Coluna 2'], ['', '']];
      return `
        <div class="notion-table-wrap">
          <table class="notion-table">
            <tbody>
              ${rows.map((row, rIdx) => `
                <tr>
                  ${row.map((cell, cIdx) => `
                    <td>
                      <div class="notion-table-cell" ${roAttr} data-table-cell="${b.id}" data-r="${rIdx}" data-c="${cIdx}">${cell || ''}</div>
                    </td>
                  `).join('')}
                </tr>
              `).join('')}
            </tbody>
          </table>
          ${!st.readOnly ? `
          <div class="flex flex-wrap items-center gap-1.5 px-2.5 py-1.5 border-t text-[11px]" style="background: var(--bg-subtle); border-color: var(--border-subtle);">
            <button type="button" onclick="NotionEditor.tableMutate('${b.id}','addRow')" class="atelier-btn-ghost px-2 py-0.5 rounded">+ Linha</button>
            <button type="button" onclick="NotionEditor.tableMutate('${b.id}','addCol')" class="atelier-btn-ghost px-2 py-0.5 rounded">+ Coluna</button>
            <button type="button" onclick="NotionEditor.tableMutate('${b.id}','delRow')" class="atelier-btn-ghost px-2 py-0.5 rounded" style="color:var(--crimson);">- Linha</button>
            <button type="button" onclick="NotionEditor.tableMutate('${b.id}','delCol')" class="atelier-btn-ghost px-2 py-0.5 rounded" style="color:var(--crimson);">- Coluna</button>
          </div>` : ''}
        </div>`;
    }

    if (b.type === 'image') {
      if (!b.url) {
        return `
          <div class="notion-image-card space-y-2.5 py-5">
            <i class="fa-regular fa-image text-2xl opacity-50" style="color: var(--accent);"></i>
            <div class="text-xs font-semibold" style="color: var(--text-primary);">Adicionar imagem ao bloco</div>
            ${!st.readOnly ? `
            <div class="flex flex-wrap items-center justify-center gap-2">
              <label class="atelier-btn-primary px-3 py-1.5 rounded-lg text-xs font-semibold cursor-pointer inline-flex items-center gap-1.5">
                <i class="fa-solid fa-upload"></i> Enviar do dispositivo
                <input type="file" accept="image/*" onchange="NotionEditor.uploadImageForBlock('${b.id}', this)" class="hidden">
              </label>
              <button type="button" onclick="NotionEditor.promptImageUrl('${b.id}')" class="atelier-btn-secondary px-3 py-1.5 rounded-lg text-xs font-semibold inline-flex items-center gap-1.5">
                <i class="fa-solid fa-link"></i> Colar URL
              </button>
            </div>` : ''}
          </div>`;
      }
      return `
        <div class="notion-image-card space-y-2">
          <img src="${esc(b.url)}" alt="${esc(b.caption || '')}" style="width: ${b.widthPct || 100}%;">
          <div class="flex items-center justify-between gap-2 px-1">
            <input type="text" ${st.readOnly ? 'readonly' : ''} value="${esc(b.caption || '')}" oninput="NotionEditor.setImageCaption('${b.id}', this.value)" placeholder="Adicionar legenda..." class="flex-1 text-center text-xs bg-transparent border-0 outline-none" style="color: var(--text-muted); background: transparent !important; border: none !important;">
            ${!st.readOnly ? `
            <div class="flex items-center gap-1">
              <button type="button" onclick="NotionEditor.setImageWidth('${b.id}', 60)" class="atelier-btn-ghost px-1.5 py-0.5 rounded text-[10px]">60%</button>
              <button type="button" onclick="NotionEditor.setImageWidth('${b.id}', 100)" class="atelier-btn-ghost px-1.5 py-0.5 rounded text-[10px]">100%</button>
              <button type="button" onclick="NotionEditor.clearImageBlock('${b.id}')" class="atelier-btn-ghost px-1.5 py-0.5 rounded text-[10px]" style="color:var(--crimson);" title="Trocar imagem"><i class="fa-solid fa-arrows-rotate"></i></button>
            </div>` : ''}
          </div>
        </div>`;
    }

    if (b.type === 'columns') {
      const cols = Array.isArray(b.cols) && b.cols.length >= 2 ? b.cols : [[createEmptyBlock('paragraph')], [createEmptyBlock('paragraph')]];
      const countCls = cols.length === 3 ? 'cols-3' : 'cols-2';
      return `
        <div class="notion-columns-wrap space-y-2">
          ${!st.readOnly ? `
          <div class="flex items-center justify-between text-[11px]" style="color: var(--text-muted);">
            <span class="font-semibold flex items-center gap-1.5"><i class="fa-solid fa-table-columns" style="color: var(--accent);"></i> Divisão em ${cols.length} colunas</span>
            <div class="flex items-center gap-1">
              <button type="button" onclick="NotionEditor.setColumnsCount('${b.id}', 2)" class="px-2 py-0.5 rounded ${cols.length === 2 ? 'atelier-btn-primary' : 'atelier-btn-ghost'} text-[10px]">2 cols</button>
              <button type="button" onclick="NotionEditor.setColumnsCount('${b.id}', 3)" class="px-2 py-0.5 rounded ${cols.length === 3 ? 'atelier-btn-primary' : 'atelier-btn-ghost'} text-[10px]">3 cols</button>
            </div>
          </div>` : ''}
          <div class="notion-columns-grid ${countCls}">
            ${cols.map((colBlocks, cIdx) => `
              <div class="notion-col-cell">
                ${colBlocks.map((cb, cbIdx) => `
                  <div class="relative group flex items-start gap-1">
                    <div class="flex-1 min-w-0">${renderBlockInnerHtml(cb, cbIdx, colBlocks, { parentId: b.id, colIdx: cIdx })}</div>
                    ${!st.readOnly && colBlocks.length > 1 ? `<button type="button" onclick="NotionEditor.deleteColBlock('${b.id}', ${cIdx}, '${cb.id}')" class="opacity-0 group-hover:opacity-70 text-[10px] p-1" style="color:var(--crimson);" title="Remover bloco"><i class="fa-solid fa-xmark"></i></button>` : ''}
                  </div>
                `).join('')}
                ${!st.readOnly ? `
                <button type="button" onclick="NotionEditor.addBlockInColumn('${b.id}', ${cIdx})" class="self-start mt-1 text-[11px] atelier-btn-ghost px-2 py-0.5 rounded" style="color: var(--text-muted);">
                  <i class="fa-solid fa-plus text-[9px] mr-1"></i>Bloco
                </button>` : ''}
              </div>
            `).join('')}
          </div>
        </div>`;
    }

    if (b.type === 'drawing') {
      const dd = b.drawingData || { paper: 'ruled', height: 360, strokes: [] };
      const paperCls = dd.paper === 'ruled' ? 'ink-paper-ruled'
        : dd.paper === 'grid' ? 'ink-paper-grid'
        : dd.paper === 'dots' ? 'ink-paper-dots' : '';
      return `
        <div class="ink-block-card" data-ink-block-card="${b.id}">
          <div class="ink-block-header">
            <div class="flex items-center gap-2 min-w-0">
              <i class="fa-solid fa-pen-fancy text-xs" style="color: var(--accent);"></i>
              <input type="text" ${st.readOnly ? 'readonly' : ''} value="${esc(b.title || 'Quadro de Anotações')}" oninput="NotionEditor.setDrawingTitle('${b.id}', this.value)"
                class="text-xs font-semibold bg-transparent border-0 outline-none w-40 sm:w-52" style="color: var(--text-primary); background: transparent !important; border: none !important;">
            </div>
            <div class="flex flex-wrap items-center gap-1 text-[11px]">
              ${!st.readOnly ? `
              <select onchange="NotionEditor.setDrawingPaper('${b.id}', this.value)" class="border rounded-lg px-2 py-1 text-[11px]" title="Tipo de papel">
                <option value="plain" ${dd.paper === 'plain' ? 'selected' : ''}>Liso</option>
                <option value="ruled" ${dd.paper === 'ruled' ? 'selected' : ''}>Pautado</option>
                <option value="grid" ${dd.paper === 'grid' ? 'selected' : ''}>Quadriculado</option>
                <option value="dots" ${dd.paper === 'dots' ? 'selected' : ''}>Pontilhado</option>
              </select>
              <button type="button" onclick="NotionEditor.resizeDrawingBlock('${b.id}', 120)" class="atelier-btn-ghost px-2 py-1 rounded-lg" title="Aumentar altura"><i class="fa-solid fa-arrows-up-down"></i> +</button>
              <button type="button" onclick="NotionEditor.drawingUndo('${b.id}')" class="atelier-btn-ghost px-2 py-1 rounded-lg" title="Desfazer traço"><i class="fa-solid fa-rotate-left"></i></button>
              <button type="button" onclick="NotionEditor.drawingRedo('${b.id}')" class="atelier-btn-ghost px-2 py-1 rounded-lg" title="Refazer traço"><i class="fa-solid fa-rotate-right"></i></button>
              <button type="button" onclick="NotionEditor.drawingClear('${b.id}')" class="atelier-btn-ghost px-2 py-1 rounded-lg" style="color: var(--crimson);" title="Limpar quadro"><i class="fa-solid fa-broom"></i></button>
              ` : ''}
              <button type="button" onclick="NotionEditor.drawingExportPng('${b.id}')" class="atelier-btn-secondary px-2 py-1 rounded-lg inline-flex items-center gap-1" title="Baixar desenho PNG">
                <i class="fa-solid fa-download text-[10px]"></i> PNG
              </button>
            </div>
          </div>
          <div id="inkStage_${b.id}" class="ink-canvas-stage dark-paper ${paperCls}" style="height: ${dd.height || 360}px;">
            <canvas id="inkCanvas_${b.id}" class="ink-canvas-el"></canvas>
          </div>
        </div>`;
    }

    return `<div class="notion-editable" ${editAttrs}>${b.html || ''}</div>`;
  }

  function renderAllBlocks(focusBlockId = null, caretAtEnd = true) {
    const listEl = document.getElementById('notionBlocksList');
    if (!listEl || !st.doc) return;

    // Limpa instâncias antigas de canvas de blocos
    st.blockInkMap.forEach(inst => inst.destroy());
    st.blockInkMap.clear();

    const blocks = st.doc.blocks;
    listEl.innerHTML = blocks.map((b, idx) => `
      <div class="notion-block" data-block-id="${b.id}">
        ${!st.readOnly ? `
        <div class="notion-block-gutter">
          <button type="button" onclick="NotionEditor.openSlashBelow('${b.id}', this)" class="notion-gutter-btn" title="Adicionar bloco abaixo (+)">
            <i class="fa-solid fa-plus"></i>
          </button>
          <button type="button" onclick="NotionEditor.openBlockMenu('${b.id}', this)" class="notion-gutter-btn notion-drag-handle" title="Arraste para mover · Clique para opções">
            <i class="fa-solid fa-grip-vertical"></i>
          </button>
        </div>` : ''}
        <div class="notion-block-body">
          ${renderBlockInnerHtml(b, idx, blocks)}
        </div>
      </div>
    `).join('');

    // Vincula eventos de edição dos blocos
    listEl.querySelectorAll('[data-block-edit]').forEach(el => {
      const bid = el.dataset.blockEdit;
      const colParent = el.dataset.colParent || null;
      const colIdx = colParent ? Number(el.dataset.colIdx) : null;
      const colInfo = colParent ? { parentId: colParent, colIdx } : null;

      el.addEventListener('input', () => handleEditableInput(bid, el, colInfo));
      el.addEventListener('keydown', (e) => handleEditableKeydown(e, bid, el, colInfo));
      el.addEventListener('paste', (e) => handleEditablePaste(e, bid, el));
    });

    listEl.querySelectorAll('[data-toggle-body]').forEach(el => {
      const bid = el.dataset.toggleBody;
      el.addEventListener('input', () => {
        const blk = findBlockById(bid);
        if (blk) { blk.bodyHtml = el.innerHTML; markDirty(); }
      });
      el.addEventListener('keydown', (e) => handleAuxiliaryArrowNav(e, el));
    });

    listEl.querySelectorAll('[data-table-cell]').forEach(el => {
      const bid = el.dataset.tableCell;
      const r = Number(el.dataset.r), c = Number(el.dataset.c);
      el.addEventListener('input', () => {
        const blk = findBlockById(bid);
        if (blk && blk.rows && blk.rows[r]) {
          blk.rows[r][c] = el.innerHTML;
          markDirty();
        }
      });
      el.addEventListener('keydown', (e) => handleAuxiliaryArrowNav(e, el));
    });

    // Inicializa canvas Samsung Notes em todos os blocos de desenho
    blocks.forEach(b => {
      if (b.type === 'drawing' && global.StudyInk) {
        const canvasEl = document.getElementById(`inkCanvas_${b.id}`);
        if (canvasEl) {
          const inst = new global.StudyInk.StudyInkCanvas(canvasEl, {
            mode: 'block',
            readOnly: st.readOnly,
            initialData: b.drawingData,
            onChange: (data) => {
              b.drawingData = data;
              markDirty();
            }
          });
          st.blockInkMap.set(b.id, inst);
        }
      }
    });

    // Inicializa SortableJS para arrastar blocos
    if (st.sortableInst) {
      try { st.sortableInst.destroy(); } catch (_) {}
      st.sortableInst = null;
    }
    if (!st.readOnly && typeof global.Sortable !== 'undefined') {
      st.sortableInst = new global.Sortable(listEl, {
        handle: '.notion-drag-handle',
        animation: 150,
        ghostClass: 'dragging-ghost',
        onEnd: (evt) => {
          if (evt.oldIndex === evt.newIndex || !st.doc) return;
          const [moved] = st.doc.blocks.splice(evt.oldIndex, 1);
          st.doc.blocks.splice(evt.newIndex, 0, moved);
          markDirty();
          renderAllBlocks();
        }
      });
    }

    renderInkToolbarSlot();
    if (st.overlayInk) setTimeout(() => st.overlayInk && st.overlayInk.resize(), 40);

    if (focusBlockId) {
      const target = listEl.querySelector(`[data-block-edit="${focusBlockId}"]`) || listEl.querySelector(`[data-code-block="${focusBlockId}"]`);
      if (target) focusEditable(target, caretAtEnd);
    }
  }

  function focusEditable(el, atEnd = true) {
    if (!el) return;
    el.focus();
    if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
      const pos = atEnd ? el.value.length : 0;
      el.setSelectionRange(pos, pos);
      return;
    }
    try {
      const range = document.createRange();
      range.selectNodeContents(el);
      range.collapse(!atEnd);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
    } catch (_) {}
  }

  // -------- NAVEGAÇÃO FLUIDA POR SETAS ENTRE LINHAS E BLOCOS --------
  function getFocusableEditables() {
    const sheet = document.getElementById('notionSheet');
    if (!sheet) return [];
    const selector = '#notionTitleInput, [data-block-edit], [data-toggle-body], [data-table-cell], [data-code-block]';
    return Array.from(sheet.querySelectorAll(selector)).filter(el => {
      if (el.offsetParent === null) return false;
      const cs = window.getComputedStyle(el);
      return cs.display !== 'none' && cs.visibility !== 'hidden';
    });
  }

  function getCaretVisualRect(el) {
    if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
      return el.getBoundingClientRect();
    }
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return el.getBoundingClientRect();
    const r = sel.getRangeAt(0).cloneRange();
    r.collapse(true);
    const rects = r.getClientRects();
    if (rects && rects.length > 0) return rects[0];
    const er = el.getBoundingClientRect();
    return { left: er.left + 4, right: er.left + 4, top: er.top + 4, bottom: er.bottom - 4 };
  }

  function isCaretAtBoundaryLine(el, boundary) {
    if (el.tagName === 'TEXTAREA') {
      const val = el.value || '';
      const pos = el.selectionStart || 0;
      if (boundary === 'first') return !val.slice(0, pos).includes('\n');
      return !val.slice(pos).includes('\n');
    }
    if (!(el.textContent || '').length) return true;

    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return true;
    const caretRect = getCaretVisualRect(el);
    const fullRange = document.createRange();
    fullRange.selectNodeContents(el);
    const allRects = Array.from(fullRange.getClientRects()).filter(r => r.height > 0);
    if (!allRects.length) return true;

    const minTop = Math.min(...allRects.map(r => r.top));
    const maxBottom = Math.max(...allRects.map(r => r.bottom));
    if (boundary === 'first') return caretRect.top <= minTop + 6;
    return caretRect.bottom >= maxBottom - 6;
  }

  function isCaretAtEdgeOffset(el, edge) {
    if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
      if (el.selectionStart !== el.selectionEnd) return false;
      return edge === 'start' ? el.selectionStart === 0 : el.selectionStart === el.value.length;
    }
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !sel.isCollapsed) return false;
    const range = sel.getRangeAt(0);
    const testRange = document.createRange();
    testRange.selectNodeContents(el);
    if (edge === 'start') {
      testRange.setEnd(range.startContainer, range.startOffset);
      return testRange.toString().length === 0;
    }
    testRange.setStart(range.endContainer, range.endOffset);
    return testRange.toString().length === 0;
  }

  function focusEditableAtX(el, targetX, fromTop) {
    if (!el) return;
    el.focus();
    el.scrollIntoView({ block: 'nearest' });

    if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
      const pos = fromTop ? 0 : el.value.length;
      el.setSelectionRange(pos, pos);
      return;
    }
    if (!(el.textContent || '').length) {
      focusEditable(el, false);
      return;
    }

    const rect = el.getBoundingClientRect();
    const x = Math.max(rect.left + 2, Math.min(rect.right - 2, targetX || rect.left + 4));
    const y = fromTop ? rect.top + Math.min(12, rect.height / 2) : rect.bottom - Math.min(12, rect.height / 2);

    let placed = false;
    try {
      let range = null;
      if (typeof document.caretRangeFromPoint === 'function') {
        range = document.caretRangeFromPoint(x, y);
      } else if (typeof document.caretPositionFromPoint === 'function') {
        const pos = document.caretPositionFromPoint(x, y);
        if (pos) {
          range = document.createRange();
          range.setStart(pos.offsetNode, pos.offset);
          range.collapse(true);
        }
      }
      if (range && el.contains(range.startContainer)) {
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        placed = true;
      }
    } catch (_) {}

    if (!placed) focusEditable(el, !fromTop);
  }

  function moveFocusAcrossBlocks(currentEl, direction) {
    const list = getFocusableEditables();
    const idx = list.indexOf(currentEl);
    if (idx === -1) return false;
    const nextIdx = direction === 'up' || direction === 'left' ? idx - 1 : idx + 1;
    if (nextIdx < 0 || nextIdx >= list.length) return false;

    const target = list[nextIdx];
    if (direction === 'left') {
      focusEditable(target, true);
    } else if (direction === 'right') {
      focusEditable(target, false);
    } else {
      const caretRect = getCaretVisualRect(currentEl);
      focusEditableAtX(target, caretRect.left, direction === 'down');
    }
    return true;
  }

  function handleAuxiliaryArrowNav(e, el) {
    if (e.key === 'ArrowUp' && isCaretAtBoundaryLine(el, 'first')) {
      if (moveFocusAcrossBlocks(el, 'up')) e.preventDefault();
    } else if (e.key === 'ArrowDown' && isCaretAtBoundaryLine(el, 'last')) {
      if (moveFocusAcrossBlocks(el, 'down')) e.preventDefault();
    } else if (e.key === 'ArrowLeft' && isCaretAtEdgeOffset(el, 'start')) {
      if (moveFocusAcrossBlocks(el, 'left')) e.preventDefault();
    } else if (e.key === 'ArrowRight' && isCaretAtEdgeOffset(el, 'end')) {
      if (moveFocusAcrossBlocks(el, 'right')) e.preventDefault();
    }
  }

  function splitEditableAtCaret(el) {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return { beforeHtml: el.innerHTML, afterHtml: '' };
    const range = sel.getRangeAt(0);
    if (!el.contains(range.startContainer)) return { beforeHtml: el.innerHTML, afterHtml: '' };

    const afterRange = document.createRange();
    afterRange.setStart(range.endContainer, range.endOffset);
    afterRange.setEnd(el, el.childNodes.length);
    const frag = afterRange.extractContents();

    const tmp = document.createElement('div');
    tmp.appendChild(frag);
    return {
      beforeHtml: el.innerHTML,
      afterHtml: tmp.innerHTML
    };
  }

  function setCaretAtCharOffset(el, charOffset) {
    el.focus();
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, null);
    let remaining = Math.max(0, charOffset);
    let node;
    while ((node = walker.nextNode())) {
      const len = node.nodeValue.length;
      if (remaining <= len) {
        const range = document.createRange();
        range.setStart(node, remaining);
        range.collapse(true);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        return;
      }
      remaining -= len;
    }
    focusEditable(el, true);
  }

  // -------- INPUT, MARKDOWN SHORTCUTS E COMANDOS SLASH (/) --------
  function handleEditableInput(blockId, el, colInfo) {
    const blk = findBlockById(blockId);
    if (!blk) return;
    blk.html = el.innerHTML;
    markDirty();

    const plain = (el.textContent || '').replace(/\u00A0/g, ' ');

    // Atalhos Markdown no início do parágrafo
    if (blk.type === 'paragraph') {
      const mdMap = [
        { prefix: '# ', type: 'heading1' },
        { prefix: '## ', type: 'heading2' },
        { prefix: '### ', type: 'heading3' },
        { prefix: '- ', type: 'bullet' },
        { prefix: '* ', type: 'bullet' },
        { prefix: '1. ', type: 'numbered' },
        { prefix: '[] ', type: 'todo' },
        { prefix: '[ ] ', type: 'todo' },
        { prefix: '> ', type: 'quote' },
        { prefix: '---', type: 'divider' },
        { prefix: '```', type: 'code' }
      ];
      for (const m of mdMap) {
        if (plain.startsWith(m.prefix)) {
          const rest = plain.slice(m.prefix.length);
          transformBlockType(blockId, m.type, colInfo, rest);
          return;
        }
      }
    }

    // Detecção do Slash Command ("/")
    const slashMatch = plain.match(/(?:^|\s)\/([a-zA-Z0-9áéíóúãõç_-]*)$/);
    if (slashMatch) {
      const rect = getCaretRect(el);
      openSlashMenu(blockId, colInfo, slashMatch[1] || '', rect, false);
    } else if (st.slash.open && st.slash.blockId === blockId) {
      closeSlashMenu();
    }
  }

  function handleEditablePaste(e, blockId, el) {
    // Suporta colar imagem direto (Ctrl+V) como bloco de imagem!
    const items = e.clipboardData && e.clipboardData.items;
    if (items) {
      for (const item of items) {
        if (item.type && item.type.startsWith('image/')) {
          e.preventDefault();
          const file = item.getAsFile();
          if (file) uploadPastedImageAfterBlock(blockId, file);
          return;
        }
      }
    }
  }

  function handleEditableKeydown(e, blockId, el, colInfo) {
    // Navegação do Slash Menu aberto
    if (st.slash.open && st.slash.blockId === blockId) {
      const items = getFilteredSlashCommands(st.slash.query);
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        st.slash.activeIdx = (st.slash.activeIdx + 1) % Math.max(1, items.length);
        renderSlashPopover();
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        st.slash.activeIdx = (st.slash.activeIdx - 1 + Math.max(1, items.length)) % Math.max(1, items.length);
        renderSlashPopover();
        return;
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        const chosen = items[st.slash.activeIdx] || items[0];
        if (chosen) executeSlashCommand(chosen.type);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        closeSlashMenu();
        return;
      }
    }

    const blk = findBlockById(blockId);
    if (!blk) return;

    // Movimentação fluida por setas entre linhas e blocos
    if (e.key === 'ArrowUp' && !e.shiftKey && !e.altKey && isCaretAtBoundaryLine(el, 'first')) {
      if (moveFocusAcrossBlocks(el, 'up')) {
        e.preventDefault();
        return;
      }
    }
    if (e.key === 'ArrowDown' && !e.shiftKey && !e.altKey && isCaretAtBoundaryLine(el, 'last')) {
      if (moveFocusAcrossBlocks(el, 'down')) {
        e.preventDefault();
        return;
      }
    }
    if (e.key === 'ArrowLeft' && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && isCaretAtEdgeOffset(el, 'start')) {
      if (moveFocusAcrossBlocks(el, 'left')) {
        e.preventDefault();
        return;
      }
    }
    if (e.key === 'ArrowRight' && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && isCaretAtEdgeOffset(el, 'end')) {
      if (moveFocusAcrossBlocks(el, 'right')) {
        e.preventDefault();
        return;
      }
    }

    // Enter divide o bloco na posição do cursor (igual ao Notion) ou cria novo abaixo
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      const plain = (el.textContent || '').trim();
      // Em listas vazias, Enter converte para parágrafo normal
      if (!plain && ['bullet', 'numbered', 'todo'].includes(blk.type)) {
        transformBlockType(blockId, 'paragraph', colInfo, '');
        return;
      }
      const { beforeHtml, afterHtml } = splitEditableAtCaret(el);
      blk.html = beforeHtml;
      const nextType = ['bullet', 'numbered', 'todo'].includes(blk.type) ? blk.type : 'paragraph';
      const newBlk = createEmptyBlock(nextType, { html: afterHtml });
      insertBlockAfter(blockId, newBlk, colInfo, false);
      return;
    }

    // Backspace no início (offset 0) converte bloco ou mescla suavemente com o anterior
    if (e.key === 'Backspace' && isCaretAtEdgeOffset(el, 'start')) {
      const plain = (el.textContent || '').trim();
      if (blk.type !== 'paragraph') {
        e.preventDefault();
        transformBlockType(blockId, 'paragraph', colInfo, null);
        return;
      }
      if (!colInfo && st.doc && st.doc.blocks.length > 1) {
        const idx = st.doc.blocks.findIndex(x => x.id === blockId);
        if (idx > 0) {
          const prev = st.doc.blocks[idx - 1];
          const textTypes = ['paragraph', 'heading1', 'heading2', 'heading3', 'bullet', 'numbered', 'todo', 'quote', 'callout'];
          if (!plain) {
            e.preventDefault();
            st.doc.blocks.splice(idx, 1);
            markDirty();
            renderAllBlocks(prev.id, true);
            return;
          }
          if (textTypes.includes(prev.type)) {
            e.preventDefault();
            const tmpPrev = document.createElement('div');
            tmpPrev.innerHTML = prev.html || '';
            const joinOffset = (tmpPrev.textContent || '').length;
            prev.html = (prev.html || '') + (el.innerHTML || '');
            st.doc.blocks.splice(idx, 1);
            markDirty();
            renderAllBlocks();
            const prevEl = document.querySelector(`[data-block-edit="${prev.id}"]`);
            if (prevEl) setCaretAtCharOffset(prevEl, joinOffset);
            return;
          }
        }
      }
    }
  }

  function insertBlockAfter(refBlockId, newBlock, colInfo = null, caretAtEnd = true) {
    if (!st.doc) return;
    if (colInfo) {
      const parent = findBlockById(colInfo.parentId);
      if (parent && parent.cols && parent.cols[colInfo.colIdx]) {
        const arr = parent.cols[colInfo.colIdx];
        const idx = arr.findIndex(x => x.id === refBlockId);
        arr.splice(idx >= 0 ? idx + 1 : arr.length, 0, newBlock);
      }
    } else {
      const idx = st.doc.blocks.findIndex(x => x.id === refBlockId);
      st.doc.blocks.splice(idx >= 0 ? idx + 1 : st.doc.blocks.length, 0, newBlock);
    }
    markDirty();
    renderAllBlocks(newBlock.id, caretAtEnd);
  }

  function transformBlockType(blockId, newType, colInfo = null, overrideText = null) {
    if (!st.doc) return;
    const list = colInfo
      ? (findBlockById(colInfo.parentId)?.cols?.[colInfo.colIdx] || [])
      : st.doc.blocks;
    const idx = list.findIndex(x => x.id === blockId);
    if (idx === -1) return;

    const old = list[idx];
    // Se dentro de coluna e escolheu colunas/drawing pesado, insere fora na raiz
    if (colInfo && (newType === 'columns' || newType === 'drawing')) {
      const nb = createEmptyBlock(newType);
      insertBlockAfter(colInfo.parentId, nb, null);
      return;
    }

    const fresh = createEmptyBlock(newType);
    fresh.id = old.id;
    if (overrideText !== null) {
      if (newType === 'code') fresh.code = overrideText;
      else fresh.html = esc(overrideText);
    } else if (old.html && !['divider', 'image', 'table', 'columns', 'drawing'].includes(newType)) {
      // Limpa "/query" caso tenha vindo do slash command
      const cleaned = old.html.replace(/(?:^|\s)\/[a-zA-Z0-9áéíóúãõç_-]*$/, '').trim();
      if (newType === 'code') fresh.code = cleaned.replace(/<[^>]+>/g, '');
      else fresh.html = cleaned;
    }
    list[idx] = fresh;

    // Se virou divisor, garante parágrafo abaixo para continuar digitando
    if (newType === 'divider' && !colInfo && idx === list.length - 1) {
      const after = createEmptyBlock('paragraph');
      list.push(after);
      markDirty();
      renderAllBlocks(after.id, true);
      return;
    }

    markDirty();
    renderAllBlocks(fresh.id, true);
  }

  // -------- SLASH MENU POPOVER --------
  function getFilteredSlashCommands(query) {
    const q = (query || '').toLowerCase().trim();
    if (!q) return SLASH_COMMANDS;
    return SLASH_COMMANDS.filter(c =>
      c.label.toLowerCase().includes(q)
      || c.desc.toLowerCase().includes(q)
      || c.keywords.includes(q)
    );
  }

  function getCaretRect(fallbackEl) {
    try {
      const sel = window.getSelection();
      if (sel && sel.rangeCount > 0) {
        const r = sel.getRangeAt(0).getBoundingClientRect();
        if (r && (r.top || r.left)) return r;
      }
    } catch (_) {}
    return fallbackEl ? fallbackEl.getBoundingClientRect() : { left: 160, bottom: 200 };
  }

  function openSlashMenu(blockId, colInfo, query, rect, insertAfter) {
    st.slash = { open: true, blockId, colInfo, query, activeIdx: 0, insertAfter: !!insertAfter, rect };
    renderSlashPopover();
  }

  function renderSlashPopover() {
    let pop = document.getElementById('notionSlashPopover');
    if (!st.slash.open) {
      if (pop) pop.remove();
      return;
    }
    if (!pop) {
      pop = document.createElement('div');
      pop.id = 'notionSlashPopover';
      pop.className = 'notion-popover notion-slash-menu';
      document.body.appendChild(pop);
    }

    const items = getFilteredSlashCommands(st.slash.query);
    if (st.slash.activeIdx >= items.length) st.slash.activeIdx = 0;

    pop.innerHTML = `
      <div class="px-3 py-2 border-b text-[10px] font-bold uppercase tracking-wider flex items-center justify-between" style="border-color: var(--border-subtle); color: var(--text-muted); background: var(--bg-subtle);">
        <span>Inserir Bloco ${st.slash.query ? `· "${esc(st.slash.query)}"` : ''}</span>
        <span>↑↓ Enter</span>
      </div>
      <div class="notion-slash-list">
        ${items.length ? items.map((c, i) => `
          <button type="button" onmousedown="event.preventDefault(); NotionEditor.executeSlash('${c.type}')" class="notion-slash-item ${i === st.slash.activeIdx ? 'active' : ''}">
            <span class="notion-slash-icon"><i class="${c.icon}"></i></span>
            <span class="min-w-0">
              <span class="block text-xs font-semibold truncate">${esc(c.label)}</span>
              <span class="block text-[11px] truncate" style="color: var(--text-muted);">${esc(c.desc)}</span>
            </span>
          </button>
        `).join('') : '<div class="p-4 text-xs text-center" style="color: var(--text-muted);">Nenhum bloco encontrado.</div>'}
      </div>
    `;

    const r = st.slash.rect || { left: 140, bottom: 200 };
    const top = Math.min(window.innerHeight - 375, Math.max(12, (r.bottom || 200) + 6));
    const left = Math.min(window.innerWidth - 310, Math.max(12, r.left || 140));
    pop.style.top = top + 'px';
    pop.style.left = left + 'px';
  }

  function closeSlashMenu() {
    st.slash.open = false;
    const pop = document.getElementById('notionSlashPopover');
    if (pop) pop.remove();
  }

  function executeSlashCommand(type) {
    const { blockId, colInfo, insertAfter } = st.slash;
    closeSlashMenu();
    if (!blockId) return;
    if (insertAfter) {
      const nb = createEmptyBlock(type);
      insertBlockAfter(blockId, nb, colInfo);
    } else {
      transformBlockType(blockId, type, colInfo);
    }
  }

  // -------- BARRA FLUTUANTE DE FORMATAÇÃO INLINE (SELEÇÃO DE TEXTO) --------
  function updateInlineToolbar() {
    let bar = document.getElementById('notionInlineToolbar');
    if (st.viewMode !== 'notion' || st.readOnly || st.overlayActive) {
      if (bar) bar.remove();
      return;
    }
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || !sel.toString().trim()) {
      if (bar) bar.remove();
      return;
    }
    const anchor = sel.anchorNode && (sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement);
    const editable = anchor && anchor.closest && anchor.closest('.notion-editable');
    if (!editable) {
      if (bar) bar.remove();
      return;
    }

    const rect = sel.getRangeAt(0).getBoundingClientRect();
    if (!bar) {
      bar = document.createElement('div');
      bar.id = 'notionInlineToolbar';
      bar.className = 'notion-popover notion-inline-bar';
      document.body.appendChild(bar);
    }

    bar.innerHTML = `
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmt('bold')" class="notion-inline-btn font-bold" title="Negrito">B</button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmt('italic')" class="notion-inline-btn italic font-serif" title="Itálico">I</button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmt('underline')" class="notion-inline-btn underline" title="Sublinhado">U</button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmt('strikeThrough')" class="notion-inline-btn line-through" title="Tachado">S</button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtCode()" class="notion-inline-btn font-mono-num" title="Código inline">&lt;/&gt;</button>
      <span class="w-px h-4 mx-1" style="background: var(--border-subtle);"></span>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtColor('#B84B28')" class="notion-inline-btn" title="Texto Terracota"><span class="w-3.5 h-3.5 rounded-full" style="background:#B84B28;"></span></button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtColor('#2D6A56')" class="notion-inline-btn" title="Texto Verde"><span class="w-3.5 h-3.5 rounded-full" style="background:#2D6A56;"></span></button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtColor('#2E5A88')" class="notion-inline-btn" title="Texto Azul"><span class="w-3.5 h-3.5 rounded-full" style="background:#2E5A88;"></span></button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtBg('rgba(250,204,21,0.38)')" class="notion-inline-btn" title="Destacar em amarelo"><i class="fa-solid fa-highlighter text-[11px]" style="color:#CA8A04;"></i></button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtBg('rgba(184,75,40,0.22)')" class="notion-inline-btn" title="Destacar em terracota"><i class="fa-solid fa-highlighter text-[11px]" style="color:#B84B28;"></i></button>
      <span class="w-px h-4 mx-1" style="background: var(--border-subtle);"></span>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtLink()" class="notion-inline-btn" title="Inserir Link"><i class="fa-solid fa-link text-[11px]"></i></button>
      <button type="button" onmousedown="event.preventDefault(); NotionEditor.fmtBacklink()" class="notion-inline-btn" title="Transformar em [[Backlink]]"><span class="font-mono-num text-[10px] font-bold">[[]]</span></button>
    `;

    const top = Math.max(10, rect.top - 46);
    const left = Math.min(window.innerWidth - 360, Math.max(12, rect.left + rect.width / 2 - 170));
    bar.style.top = top + 'px';
    bar.style.left = left + 'px';
  }

  function syncActiveEditableToModel() {
    const sel = window.getSelection();
    const node = sel && sel.anchorNode && (sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement);
    const ed = node && node.closest && node.closest('[data-block-edit]');
    if (ed) {
      const blk = findBlockById(ed.dataset.blockEdit);
      if (blk) { blk.html = ed.innerHTML; markDirty(); }
    }
  }

  // -------- POPOVERS: CAPA, ÍCONE, AÇÕES DO BLOCO, IA --------
  function closePopovers() {
    closeSlashMenu();
    ['notionFloatingPopover', 'notionInlineToolbar'].forEach(id => {
      const el = document.getElementById(id);
      if (el) el.remove();
    });
  }

  function openAnchoredPopover(anchorEl, width, html) {
    closePopovers();
    const pop = document.createElement('div');
    pop.id = 'notionFloatingPopover';
    pop.className = 'notion-popover p-3';
    pop.style.width = width + 'px';
    pop.innerHTML = html;
    document.body.appendChild(pop);

    const r = anchorEl.getBoundingClientRect();
    const top = Math.min(window.innerHeight - 320, r.bottom + 8);
    const left = Math.min(window.innerWidth - width - 12, Math.max(12, r.left));
    pop.style.top = Math.max(12, top) + 'px';
    pop.style.left = left + 'px';
  }

  function openCoverPicker(anchorEl) {
    if (!st.doc || st.readOnly) return;
    const presetsHtml = COVER_PRESETS.map(p => `
      <button type="button" onclick="NotionEditor.setCover('${esc(p.id)}')" class="h-12 rounded-lg border overflow-hidden hover:scale-[1.03] transition-transform" style="background: ${esc(p.id.slice('gradient:'.length))}; border-color: var(--border-subtle);" title="${esc(p.name)}"></button>
    `).join('');

    openAnchoredPopover(anchorEl, 340, `
      <div class="space-y-3">
        <div class="flex items-center justify-between">
          <span class="text-xs font-bold uppercase tracking-wider" style="color: var(--text-muted);">Imagem de Capa</span>
          <button type="button" onclick="NotionEditor.closePopovers()" class="text-xs atelier-btn-ghost p-1 rounded"><i class="fa-solid fa-xmark"></i></button>
        </div>
        <div class="grid grid-cols-4 gap-2">${presetsHtml}</div>
        <div class="pt-2 border-t space-y-2" style="border-color: var(--border-subtle);">
          <label class="w-full atelier-btn-primary py-2 px-3 rounded-xl text-xs font-semibold cursor-pointer flex items-center justify-center gap-2">
            <i class="fa-solid fa-upload"></i> Enviar imagem do computador
            <input type="file" accept="image/*" onchange="NotionEditor.uploadCoverFile(this)" class="hidden">
          </label>
          <div class="flex gap-1.5">
            <input type="url" id="notionCoverUrlInput" placeholder="Ou cole URL de imagem (https://...)" class="flex-1 border rounded-lg px-2.5 py-1.5 text-xs">
            <button type="button" onclick="NotionEditor.applyCoverUrlInput()" class="atelier-btn-secondary px-3 py-1.5 rounded-lg text-xs font-semibold">Aplicar</button>
          </div>
        </div>
      </div>
    `);
  }

  function openIconPicker(anchorEl) {
    if (!st.doc || st.readOnly) return;
    openAnchoredPopover(anchorEl, 310, `
      <div class="space-y-2.5">
        <div class="flex items-center justify-between">
          <span class="text-xs font-bold uppercase tracking-wider" style="color: var(--text-muted);">Ícone da Página</span>
          <div class="flex items-center gap-1">
            ${st.doc.icone ? `<button type="button" onclick="NotionEditor.setIcon('')" class="text-[11px] atelier-btn-ghost px-2 py-0.5 rounded" style="color:var(--crimson);">Remover</button>` : ''}
            <button type="button" onclick="NotionEditor.closePopovers()" class="text-xs atelier-btn-ghost p-1 rounded"><i class="fa-solid fa-xmark"></i></button>
          </div>
        </div>
        <div class="grid grid-cols-6 gap-1">
          ${ICON_PRESETS.map(ic => `<button type="button" onclick="NotionEditor.setIcon('${ic}')" class="h-9 text-xl rounded-lg hover:bg-black/5 flex items-center justify-center">${ic}</button>`).join('')}
        </div>
      </div>
    `);
  }

  function openBlockMenu(blockId, anchorEl) {
    if (!st.doc || st.readOnly) return;
    const quickTransforms = [
      { type: 'paragraph', label: 'Texto' },
      { type: 'heading1', label: 'H1' },
      { type: 'heading2', label: 'H2' },
      { type: 'bullet', label: 'Lista' },
      { type: 'todo', label: 'Checklist' },
      { type: 'toggle', label: 'Toggle' },
      { type: 'callout', label: 'Destaque' },
      { type: 'quote', label: 'Citação' }
    ];
    openAnchoredPopover(anchorEl, 240, `
      <div class="space-y-2 text-xs">
        <div class="text-[10px] font-bold uppercase tracking-wider px-1" style="color: var(--text-muted);">Transformar bloco</div>
        <div class="grid grid-cols-2 gap-1">
          ${quickTransforms.map(t => `<button type="button" onclick="NotionEditor.transformBlock('${blockId}','${t.type}')" class="atelier-btn-ghost text-left px-2 py-1.5 rounded-lg text-[11px] font-medium">${t.label}</button>`).join('')}
        </div>
        <div class="border-t pt-1.5 flex flex-col gap-0.5" style="border-color: var(--border-subtle);">
          <button type="button" onclick="NotionEditor.duplicateBlock('${blockId}')" class="atelier-btn-ghost text-left px-2 py-1.5 rounded-lg flex items-center gap-2"><i class="fa-regular fa-clone w-3.5"></i> Duplicar</button>
          <button type="button" onclick="NotionEditor.moveBlock('${blockId}', -1)" class="atelier-btn-ghost text-left px-2 py-1.5 rounded-lg flex items-center gap-2"><i class="fa-solid fa-arrow-up w-3.5"></i> Mover acima</button>
          <button type="button" onclick="NotionEditor.moveBlock('${blockId}', 1)" class="atelier-btn-ghost text-left px-2 py-1.5 rounded-lg flex items-center gap-2"><i class="fa-solid fa-arrow-down w-3.5"></i> Mover abaixo</button>
          <button type="button" onclick="NotionEditor.deleteBlock('${blockId}')" class="atelier-btn-ghost text-left px-2 py-1.5 rounded-lg flex items-center gap-2" style="color: var(--crimson);"><i class="fa-solid fa-trash-can w-3.5"></i> Excluir bloco</button>
        </div>
      </div>
    `);
  }

  function toggleAIMenu(anchorEl) {
    openAnchoredPopover(anchorEl, 245, `
      <div class="space-y-1 text-xs">
        <div class="text-[10px] font-bold uppercase tracking-wider px-2 py-1" style="color: var(--accent);">Assistente IA Gemini</div>
        <button type="button" onclick="NotionEditor.runAI('resumir')" class="w-full atelier-btn-ghost text-left px-2.5 py-2 rounded-lg flex items-center gap-2.5"><i class="fa-solid fa-align-left w-4" style="color:var(--accent);"></i> Gerar Resumo Executivo</button>
        <button type="button" onclick="NotionEditor.runAI('topicos')" class="w-full atelier-btn-ghost text-left px-2.5 py-2 rounded-lg flex items-center gap-2.5"><i class="fa-solid fa-list-check w-4" style="color:var(--moss);"></i> Extrair Tópicos-Chave</button>
        <button type="button" onclick="NotionEditor.runAI('flashcards')" class="w-full atelier-btn-ghost text-left px-2.5 py-2 rounded-lg flex items-center gap-2.5"><i class="fa-solid fa-layer-group w-4" style="color:var(--ochre);"></i> Criar 4 Flashcards</button>
        <div class="border-t pt-1 mt-1" style="border-color: var(--border-subtle);">
          <button type="button" onclick="NotionEditor.closePopovers(); mudarAba('apis')" class="w-full atelier-btn-ghost text-left px-2.5 py-1.5 rounded-lg text-[11px] flex items-center gap-2" style="color: var(--text-muted);"><i class="fa-solid fa-gear w-4"></i> Configurar Modelo / API</button>
        </div>
      </div>
    `);
  }

  // -------- UPLOAD DE IMAGENS (REUSA ENDPOINT EXISTENTE) --------
  async function uploadImageFile(file, prefix) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = async (ev) => {
        try {
          const dataUrl = typeof global.comprimirImagemBase64 === 'function'
            ? await global.comprimirImagemBase64(ev.target.result, 1600, 0.82)
            : ev.target.result;
          global.google.script.run
            .withSuccessHandler(res => resolve(res && (res.directUrl || res.url)))
            .withFailureHandler(reject)
            .uploadImagemEditor({
              fileName: `${prefix}_${Date.now()}.jpg`,
              mimeType: 'image/jpeg',
              data: dataUrl
            });
        } catch (err) { reject(err); }
      };
      reader.onerror = reject;
      reader.readAsDataURL(file);
    });
  }

  async function uploadPastedImageAfterBlock(blockId, file) {
    if (typeof global.mostrarToast === 'function') global.mostrarToast('Enviando imagem colada...', 'info');
    try {
      const url = await uploadImageFile(file, 'NOTION_IMG');
      if (url) {
        insertBlockAfter(blockId, createEmptyBlock('image', { url }));
        if (typeof global.mostrarToast === 'function') global.mostrarToast('Imagem inserida!', 'sucesso');
      }
    } catch (e) {
      if (typeof global.mostrarToast === 'function') global.mostrarToast('Falha ao enviar imagem.', 'erro');
    }
  }

  // -------- ATALHOS GLOBAIS (Ctrl+S, Ctrl+Z/Y na caneta, click fora) --------
  document.addEventListener('selectionchange', () => {
    if (st.viewMode === 'notion') updateInlineToolbar();
  });

  document.addEventListener('mousedown', (e) => {
    const slashPop = document.getElementById('notionSlashPopover');
    if (slashPop && !slashPop.contains(e.target)) closeSlashMenu();
    const floatPop = document.getElementById('notionFloatingPopover');
    if (floatPop && !floatPop.contains(e.target) && !e.target.closest('button')) {
      floatPop.remove();
    }
  });

  document.addEventListener('keydown', (e) => {
    if (st.viewMode !== 'notion' || !st.doc) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
      const view = document.getElementById('view-anotacoes');
      if (view && !view.classList.contains('view-hidden')) {
        e.preventDefault();
        saveCurrentNotionPage(false);
      }
    }
    if ((e.ctrlKey || e.metaKey) && st.overlayActive && st.overlayInk) {
      if (e.key.toLowerCase() === 'z' && !e.shiftKey) { e.preventDefault(); st.overlayInk.undo(); }
      else if (e.key.toLowerCase() === 'y' || (e.key.toLowerCase() === 'z' && e.shiftKey)) { e.preventDefault(); st.overlayInk.redo(); }
    }
  });

  // -------- API PÚBLICA DO MÓDULO --------
  function toggleOverlayMode(forceVal = null) {
    if (st.readOnly || !st.doc) return;
    st.overlayActive = forceVal !== null ? !!forceVal : !st.overlayActive;
    if (st.overlayActive) st.overlayVisible = true;
    const canvas = document.getElementById('notionOverlayCanvas');
    if (canvas) {
      canvas.style.display = st.overlayVisible ? '' : 'none';
    }
    if (st.overlayInk) {
      st.overlayInk.resize();
      st.overlayInk.setEnabled(st.overlayActive);
    }
    renderTopbar();
    renderInkToolbarSlot();
  }

  global.NotionEditor = {
    init() {
      st.viewMode = getSavedViewMode();
      setDocViewMode(st.viewMode);
    },
    getViewMode() { return st.viewMode; },
    setViewMode: setDocViewMode,
    openNote: openNoteInNotion,
    onNotesLoaded() {
      if (st.viewMode === 'notion') renderNotionWorkspace();
    },
    selectNote: selectNotionNote,
    createPage: createNewNotionPage,
    save: saveCurrentNotionPage,
    closePopovers,
    getCurrentTitle() { return st.doc ? (st.doc.topico || 'Sem título') : ''; },

    toggleSidebar() {
      st.sidebarCollapsed = !st.sidebarCollapsed;
      const sb = document.getElementById('notionSidebar');
      if (sb) sb.classList.toggle('collapsed', st.sidebarCollapsed);
    },
    toggleCat(cat) {
      st.collapsedCats[cat] = !st.collapsedCats[cat];
      renderNotionSidebar();
    },
    setTreeSearch(val) {
      st.treeSearch = val || '';
      renderNotionSidebar();
    },

    onTitleInput(el) {
      if (!st.doc) return;
      st.doc.topico = el.value;
      autoResizeTextarea(el);
      markDirty();
    },
    onTitleKeydown(e) {
      if (e.key === 'Enter' || (e.key === 'ArrowDown' && isCaretAtBoundaryLine(e.target, 'last'))) {
        e.preventDefault();
        if (st.doc && st.doc.blocks.length) {
          const first = document.querySelector(`[data-block-edit="${st.doc.blocks[0].id}"]`) || document.querySelector(`[data-code-block="${st.doc.blocks[0].id}"]`);
          if (first) focusEditable(first, false);
        }
      }
    },
    onPropChange(key, val) {
      if (!st.doc) return;
      st.doc[key] = val;
      if (key === 'materia') {
        st.doc.subcategoria = '';
        renderNotionPageArea();
      }
      markDirty();
    },
    toggleProperties() {
      const el = document.getElementById('notionPropsGrid');
      if (el) el.classList.toggle('hidden');
    },
    togglePageWidth() {
      if (!st.doc) return;
      st.doc.larguraPagina = st.doc.larguraPagina === 'wide' ? 'normal' : 'wide';
      markDirty();
      const sheet = document.getElementById('notionSheet');
      if (sheet) sheet.classList.toggle('compact', st.doc.larguraPagina === 'wide');
      renderTopbar();
      if (st.overlayInk) setTimeout(() => st.overlayInk && st.overlayInk.resize(), 180);
    },

    // Capa e Ícone
    openCoverPicker,
    setCover(val) {
      if (!st.doc) return;
      st.doc.capaUrl = val;
      st.doc.capaPosicao = 50;
      closePopovers();
      markDirty();
      renderNotionPageArea();
    },
    removeCover() {
      if (!st.doc) return;
      st.doc.capaUrl = '';
      st.repositionCover = false;
      markDirty();
      renderNotionPageArea();
    },
    toggleRepositionCover(flag) {
      st.repositionCover = !!flag;
      renderNotionPageArea();
    },
    setCoverPos(val) {
      if (!st.doc) return;
      st.doc.capaPosicao = Math.max(0, Math.min(100, Number(val) || 50));
      const img = document.getElementById('notionCoverImg');
      if (img) img.style.objectPosition = `center ${st.doc.capaPosicao}%`;
      markDirty();
    },
    async uploadCoverFile(input) {
      const file = input && input.files && input.files[0];
      if (!file) return;
      closePopovers();
      if (typeof global.mostrarToast === 'function') global.mostrarToast('Enviando capa...', 'info');
      try {
        const url = await uploadImageFile(file, 'NOTION_COVER');
        if (url && st.doc) {
          st.doc.capaUrl = url;
          st.doc.capaPosicao = 50;
          markDirty();
          renderNotionPageArea();
          if (typeof global.mostrarToast === 'function') global.mostrarToast('Capa aplicada!', 'sucesso');
        }
      } catch (_) {
        if (typeof global.mostrarToast === 'function') global.mostrarToast('Erro ao enviar imagem de capa.', 'erro');
      }
    },
    applyCoverUrlInput() {
      const inp = document.getElementById('notionCoverUrlInput');
      const url = (inp && inp.value || '').trim();
      if (!url) return;
      this.setCover(url);
    },
    openIconPicker,
    setIcon(ic) {
      if (!st.doc) return;
      st.doc.icone = ic;
      closePopovers();
      markDirty();
      renderNotionPageArea();
      renderNotionSidebar();
    },

    // Blocos
    appendBlock(type, focus = false) {
      if (!st.doc || st.readOnly) return;
      const nb = createEmptyBlock(type);
      st.doc.blocks.push(nb);
      markDirty();
      renderAllBlocks(focus ? nb.id : null, true);
      if (type === 'drawing') {
        const card = document.querySelector(`[data-ink-block-card="${nb.id}"]`);
        if (card) card.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
    },
    openSlashBelow(blockId, btnEl) {
      openSlashMenu(blockId, null, '', btnEl.getBoundingClientRect(), true);
    },
    executeSlash: executeSlashCommand,
    openBlockMenu,
    transformBlock(blockId, type) {
      closePopovers();
      transformBlockType(blockId, type, null);
    },
    duplicateBlock(blockId) {
      closePopovers();
      if (!st.doc) return;
      const idx = st.doc.blocks.findIndex(b => b.id === blockId);
      if (idx === -1) return;
      const copy = JSON.parse(JSON.stringify(st.doc.blocks[idx]));
      copy.id = uid('blk');
      st.doc.blocks.splice(idx + 1, 0, copy);
      markDirty();
      renderAllBlocks(copy.id, true);
    },
    moveBlock(blockId, delta) {
      closePopovers();
      if (!st.doc) return;
      const idx = st.doc.blocks.findIndex(b => b.id === blockId);
      const next = idx + delta;
      if (idx === -1 || next < 0 || next >= st.doc.blocks.length) return;
      const [item] = st.doc.blocks.splice(idx, 1);
      st.doc.blocks.splice(next, 0, item);
      markDirty();
      renderAllBlocks();
    },
    deleteBlock(blockId) {
      closePopovers();
      if (!st.doc) return;
      st.doc.blocks = st.doc.blocks.filter(b => b.id !== blockId);
      if (!st.doc.blocks.length) st.doc.blocks.push(createEmptyBlock('paragraph'));
      markDirty();
      renderAllBlocks();
    },

    // Interações específicas por tipo de bloco
    toggleTodo(blockId, checked) {
      const b = findBlockById(blockId);
      if (!b) return;
      b.checked = !!checked;
      markDirty();
      const ed = document.querySelector(`[data-block-edit="${blockId}"]`);
      if (ed) ed.classList.toggle('notion-todo-done', b.checked);
    },
    toggleCollapse(blockId) {
      const b = findBlockById(blockId);
      if (!b) return;
      b.open = !b.open;
      markDirty();
      renderAllBlocks();
    },
    cycleCalloutIcon(blockId) {
      const b = findBlockById(blockId);
      if (!b) return;
      const icons = ['💡', '📌', '⚠️', '✅', '🔥', '🧠', '📖', '🎯'];
      const cur = icons.indexOf(b.icon || '💡');
      b.icon = icons[(cur + 1) % icons.length];
      markDirty();
      renderAllBlocks();
    },
    setCalloutTone(blockId, tone) {
      const b = findBlockById(blockId);
      if (!b) return;
      b.tone = tone;
      markDirty();
      renderAllBlocks();
    },
    setCodeLang(blockId, lang) {
      const b = findBlockById(blockId);
      if (!b) return;
      b.language = lang;
      markDirty();
    },
    onCodeInput(blockId, ta) {
      const b = findBlockById(blockId);
      if (!b) return;
      b.code = ta.value;
      markDirty();
    },
    onCodeKeydown(e, blockId, ta) {
      if (e.key === 'Tab') {
        e.preventDefault();
        const s = ta.selectionStart, end = ta.selectionEnd;
        ta.value = ta.value.slice(0, s) + '  ' + ta.value.slice(end);
        ta.selectionStart = ta.selectionEnd = s + 2;
        this.onCodeInput(blockId, ta);
        return;
      }
      handleAuxiliaryArrowNav(e, ta);
    },
    async copyCodeBlock(blockId) {
      const b = findBlockById(blockId);
      if (!b) return;
      try {
        await navigator.clipboard.writeText(b.code || '');
        if (typeof global.mostrarToast === 'function') global.mostrarToast('Código copiado!', 'sucesso');
      } catch (_) {}
    },
    tableMutate(blockId, action) {
      const b = findBlockById(blockId);
      if (!b || !Array.isArray(b.rows)) return;
      const cols = (b.rows[0] && b.rows[0].length) || 2;
      if (action === 'addRow') b.rows.push(Array(cols).fill(''));
      else if (action === 'delRow' && b.rows.length > 1) b.rows.pop();
      else if (action === 'addCol') b.rows.forEach((r, i) => r.push(i === 0 ? `Coluna ${cols + 1}` : ''));
      else if (action === 'delCol' && cols > 1) b.rows.forEach(r => r.pop());
      markDirty();
      renderAllBlocks();
    },
    async uploadImageForBlock(blockId, input) {
      const file = input && input.files && input.files[0];
      if (!file) return;
      if (typeof global.mostrarToast === 'function') global.mostrarToast('Enviando imagem...', 'info');
      try {
        const url = await uploadImageFile(file, 'NOTION_IMG');
        const b = findBlockById(blockId);
        if (b && url) {
          b.url = url;
          markDirty();
          renderAllBlocks();
        }
      } catch (_) {
        if (typeof global.mostrarToast === 'function') global.mostrarToast('Erro ao enviar imagem.', 'erro');
      }
    },
    promptImageUrl(blockId) {
      const url = prompt('Cole a URL da imagem (https://...):');
      if (!url || !url.trim()) return;
      const b = findBlockById(blockId);
      if (b) { b.url = url.trim(); markDirty(); renderAllBlocks(); }
    },
    setImageCaption(blockId, val) {
      const b = findBlockById(blockId);
      if (b) { b.caption = val; markDirty(); }
    },
    setImageWidth(blockId, pct) {
      const b = findBlockById(blockId);
      if (b) { b.widthPct = pct; markDirty(); renderAllBlocks(); }
    },
    clearImageBlock(blockId) {
      const b = findBlockById(blockId);
      if (b) { b.url = ''; markDirty(); renderAllBlocks(); }
    },
    setColumnsCount(blockId, count) {
      const b = findBlockById(blockId);
      if (!b || !Array.isArray(b.cols)) return;
      while (b.cols.length < count) b.cols.push([createEmptyBlock('paragraph')]);
      while (b.cols.length > count) {
        const removed = b.cols.pop();
        if (removed && removed.length) b.cols[b.cols.length - 1].push(...removed);
      }
      markDirty();
      renderAllBlocks();
    },
    addBlockInColumn(parentId, colIdx) {
      const b = findBlockById(parentId);
      if (!b || !b.cols || !b.cols[colIdx]) return;
      const nb = createEmptyBlock('paragraph');
      b.cols[colIdx].push(nb);
      markDirty();
      renderAllBlocks(nb.id, true);
    },
    deleteColBlock(parentId, colIdx, cbId) {
      const b = findBlockById(parentId);
      if (!b || !b.cols || !b.cols[colIdx]) return;
      b.cols[colIdx] = b.cols[colIdx].filter(x => x.id !== cbId);
      if (!b.cols[colIdx].length) b.cols[colIdx].push(createEmptyBlock('paragraph'));
      markDirty();
      renderAllBlocks();
    },

    // Bloco de desenho Samsung Notes & Overlay
    toggleOverlayMode,
    toggleOverlayVisibility() {
      st.overlayVisible = !st.overlayVisible;
      const canvas = document.getElementById('notionOverlayCanvas');
      if (canvas) canvas.style.display = st.overlayVisible ? '' : 'none';
      if (!st.overlayVisible && st.overlayActive) toggleOverlayMode(false);
      else renderTopbar();
    },
    setDrawingTitle(blockId, val) {
      const b = findBlockById(blockId);
      if (b) { b.title = val; markDirty(); }
    },
    setDrawingPaper(blockId, paper) {
      const b = findBlockById(blockId);
      const inst = st.blockInkMap.get(blockId);
      if (b) {
        if (!b.drawingData) b.drawingData = { baseWidth: 760, paper, height: 360, strokes: [] };
        b.drawingData.paper = paper;
      }
      if (inst) inst.setPaper(paper);
      const stage = document.getElementById(`inkStage_${blockId}`);
      if (stage) {
        stage.classList.remove('ink-paper-ruled', 'ink-paper-grid', 'ink-paper-dots');
        if (paper === 'ruled') stage.classList.add('ink-paper-ruled');
        else if (paper === 'grid') stage.classList.add('ink-paper-grid');
        else if (paper === 'dots') stage.classList.add('ink-paper-dots');
      }
      markDirty();
    },
    resizeDrawingBlock(blockId, delta) {
      const inst = st.blockInkMap.get(blockId);
      if (inst) {
        const cur = (inst.data && inst.data.height) || 360;
        inst.setHeight(cur + delta);
      }
    },
    drawingUndo(blockId) { const i = st.blockInkMap.get(blockId); if (i) i.undo(); },
    drawingRedo(blockId) { const i = st.blockInkMap.get(blockId); if (i) i.redo(); },
    drawingClear(blockId) {
      if (!confirm('Limpar todos os traços deste quadro?')) return;
      const i = st.blockInkMap.get(blockId);
      if (i) i.clear();
    },
    drawingExportPng(blockId) {
      const i = st.blockInkMap.get(blockId);
      const b = findBlockById(blockId);
      if (!i) return;
      const a = document.createElement('a');
      a.href = i.toDataURL();
      a.download = ((b && b.title) || 'desenho').replace(/[^a-zA-Z0-9_-]/g, '_') + '.png';
      a.click();
    },

    // Formatação inline flutuante
    fmt(cmd) {
      document.execCommand(cmd, false, null);
      syncActiveEditableToModel();
    },
    fmtColor(hex) {
      document.execCommand('foreColor', false, hex);
      syncActiveEditableToModel();
    },
    fmtBg(rgba) {
      document.execCommand('hiliteColor', false, rgba);
      syncActiveEditableToModel();
    },
    fmtCode() {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed) return;
      document.execCommand('insertHTML', false, `<code style="font-family:var(--font-mono);background:var(--bg-subtle);padding:1px 5px;border-radius:5px;font-size:0.9em;">${esc(sel.toString())}</code>`);
      syncActiveEditableToModel();
    },
    fmtLink() {
      const url = prompt('Digite a URL do link (https://...):');
      if (!url || !url.trim()) return;
      document.execCommand('createLink', false, url.trim());
      syncActiveEditableToModel();
    },
    fmtBacklink() {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed) return;
      document.execCommand('insertText', false, `[[${sel.toString().trim()}]]`);
      syncActiveEditableToModel();
    },

    // IA, Exportação e Exclusão integradas ao Study Hub
    toggleAIMenu,
    runAI(acao) {
      closePopovers();
      if (!st.doc) return;
      const html = notionBlocksToHtml(st.doc.blocks);
      const tmp = document.createElement('div');
      tmp.innerHTML = html;
      const textoPuro = (tmp.textContent || '').trim();
      if (textoPuro.length < 30) {
        if (typeof global.mostrarToast === 'function') global.mostrarToast('Escreva pelo menos um parágrafo na página para a IA analisar.', 'aviso');
        return;
      }
      if (typeof global.mostrarToast === 'function') global.mostrarToast('Assistente IA Gemini processando...', 'info');
      global.google.script.run
        .withSuccessHandler(function (res) {
          if (!res || !res.success) {
            if (typeof global.mostrarToast === 'function') global.mostrarToast((res && res.message) || 'Erro na IA.', 'erro');
            if (res && res.needKey && typeof global.mudarAba === 'function') global.mudarAba('apis');
            return;
          }
          if (res.isFlashcards) {
            if (typeof global.mostrarToast === 'function') global.mostrarToast(res.message, 'sucesso');
          } else if (res.html) {
            st.doc.blocks.push(createEmptyBlock('divider'));
            st.doc.blocks.push(createEmptyBlock('callout', { icon: '✨', tone: 'accent', html: '<strong>Gerado pelo Assistente IA Gemini</strong>' }));
            st.doc.blocks.push(...htmlToNotionBlocks(res.html));
            markDirty();
            renderAllBlocks();
            if (typeof global.mostrarToast === 'function') global.mostrarToast('Conteúdo IA adicionado ao final da página!', 'sucesso');
          }
        })
        .chamarAssistenteIA(acao, textoPuro, st.doc.materia || 'Geral');
    },
    exportABNT() {
      if (!st.doc || typeof global.exportarDocumentoABNT !== 'function') return;
      global.exportarDocumentoABNT({
        titulo: st.doc.topico || 'Sem título',
        categoria: st.doc.materia || 'Geral',
        subcategoria: st.doc.subcategoria || '',
        autor: 'Estudo Acadêmico / Fichamento',
        data: st.doc.data || '',
        conteudoHtml: notionBlocksToHtml(st.doc.blocks),
        tags: st.doc.tags || '',
        link: st.doc.link || ''
      });
    },
    exportMD() {
      if (!st.doc || typeof global.exportarDocumentoMarkdown !== 'function') return;
      global.exportarDocumentoMarkdown({
        topico: st.doc.topico || 'Sem título',
        materia: st.doc.materia || 'Geral',
        subcategoria: st.doc.subcategoria || '',
        data: st.doc.data || '',
        conteudo: notionBlocksToHtml(st.doc.blocks),
        tags: st.doc.tags || '',
        link: st.doc.link || ''
      });
    },
    deleteCurrentPage() {
      if (!st.doc) return;
      if (!confirm(`Excluir a página "${st.doc.topico || 'Sem título'}" permanentemente?`)) return;
      const idDel = st.doc.id;
      global.google.script.run.withSuccessHandler(function (resp) {
        if (typeof global.mostrarToast === 'function') global.mostrarToast(resp.message, resp.success ? 'sucesso' : 'erro');
        st.activeNoteId = null;
        st.doc = null;
        st.dirty = false;
        if (typeof global.carregarAnotacoes === 'function') global.carregarAnotacoes();
      }).excluirAnotacao(idDel);
    }
  };
})(window);
