'use strict';
const esc = value => String(value ?? '').replace(/[&<>"']/g, ch => ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'}[ch]));
const valid = n => Number.isSafeInteger(n);
const off = n => !valid(n) ? '—' : n === 0 ? '0x0' : `${n < 0 ? '−' : '+'}0x${Math.abs(n).toString(16)}`;
const decimal = n => valid(n) ? ` (${n >= 0 ? '+' : ''}${n})` : '';
const addr = a => a && valid(a.offset) ? `${String(a.base).toUpperCase()} ${off(a.offset)}` : 'unknown';
const size = n => valid(n) && n >= 0 ? `${n} B` : 'unknown';
const code = v => `<code>${esc(v)}</code>`;
const offsetCell = n => valid(n) ? `<code title="${esc(String(n) + ' bytes')}">${esc(off(n))}</code><small>${esc(decimal(n))}</small>` : '<span class="muted">—</span>';
const shell = (csp, css, body) => `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${esc(csp)}; base-uri 'none'; form-action 'none'"><link rel="stylesheet" href="${esc(css)}"><title>StackScope</title></head><body>${body}</body></html>`;
function messagePage(csp, css, title, text, details = '') {
  return shell(csp, css, `<main><div class="eyebrow">STACKSCOPE / STATIC ANALYSIS</div><h1>${esc(title)}</h1><p>${esc(text)}</p>${details ? `<pre>${esc(details)}</pre>` : ''}</main>`);
}
function category(x) { return x.kind === 'saved' ? 'saved' : x.kind === 'parameter' ? 'parameter' : 'local'; }
function scale(n) { return n <= 1 ? 's1' : n <= 4 ? 's4' : n <= 8 ? 's8' : n <= 16 ? 's16' : n <= 32 ? 's32' : 's64'; }
// Intervals are half-open [offset, offset + size). No implied allocation or padding.
function layout(items, base) {
  const rows = items.filter(x => valid(x[base]) && valid(x.size) && x.size > 0 && valid(x[base] + x.size) && x.scope !== 'outside lexical range').map((x,i) => ({...x, order:i, start:x[base], end:x[base]+x.size})).sort((a,b) => b.end-a.end || b.start-a.start || a.order-b.order);
  return rows.map((r, i) => {
    const overlap = rows.some((q,j) => i !== j && r.start < q.end && q.start < r.end);
    // Gap below the union of all preceding rows, not just the previous row.
    const priorLow = i ? Math.min(...rows.slice(0,i).map(q => q.start)) : undefined;
    const gap = i && priorLow > r.end ? priorLow-r.end : 0;
    return {...r, overlap, gap};
  });
}
function mapGroup(title, rows, base) {
  const sorted = layout(rows,base);
  if (!sorted.length) return '';
  const extent = Math.max(...sorted.map(r=>r.end))-Math.min(...sorted.map(r=>r.start));
  return `<section class="stack"><div class="sectionhead"><h2>${esc(title)}</h2><span class="muted">${esc(extent)} B known span · schematic</span></div><div class="direction">↑ Higher addresses</div><div class="slots">${sorted.map(r=>`${r.gap?`<div class="slot gap"><div class="offset"></div><div class="cell">${esc(r.gap)} B not described by displayed entries</div></div>`:''}<div class="slot"><div class="offset">${code(off(r.start))}<small>to ${esc(off(r.end-1))}</small></div><div class="cell ${category(r)} ${scale(r.size)}"><div class="cellname"><strong>${esc(r.name)}</strong><span>${esc(size(r.size))}</span></div>${r.type ? `<small>${esc(r.type)}</small>`:''}${r.overlap?'<small class="overlap">Overlapping reported range</small>':''}</div></div>`).join('')}</div><div class="direction bottom">↓ Lower addresses / typical stack growth (x86-64)</div></section>`;
}
function membersHtml(members, prefix='') {
  if (!Array.isArray(members) || !members.length) return '';
  return `<div class="members"><table><thead><tr><th>Member</th><th>In object</th><th>Bytes</th><th>CFA</th><th>RBP</th><th>RSP</th></tr></thead><tbody>${members.map(m=>`<tr><td>${code(prefix+m.name)}<small>${esc(m.type)}</small></td><td>${offsetCell(m.memberOffset)}</td><td>${esc(size(m.size))}</td><td>${offsetCell(m.cfa)}</td><td>${offsetCell(m.rbp)}</td><td>${offsetCell(m.rsp)}</td></tr>${m.members?.length ? `<tr><td colspan="6">${membersHtml(m.members,prefix+m.name+'.')}</td></tr>`:''}`).join('')}</tbody></table></div>`;
}
function render(frame, opts) {
  const vars = Array.isArray(frame.variables) ? frame.variables : [];
  const saved = Array.isArray(frame.saved) ? frame.saved : [];
  const items = [...vars,...saved];
  const groups = [
    mapGroup('CFA-relative stack layout',items,'cfa'),
    mapGroup('RBP-relative locations without known CFA conversion',items.filter(x=>!valid(x.cfa)),'rbp'),
    mapGroup('RSP-relative locations without known CFA conversion',items.filter(x=>!valid(x.cfa)&&!valid(x.rbp)),'rsp')
  ].filter(Boolean).join('');
  const rule = frame.cfaRule ? `CFA = ${addr(frame.cfaRule)}` : 'CFA rule unavailable';
  const coverage = Array.isArray(frame.cfiRange) ? `${frame.cfiRange[0]} – ${frame.cfiRange[1]} (end exclusive)` : 'No explicit CFI row available';
  const body = `<main><header><div class="eyebrow">STACKSCOPE / STATIC ANALYSIS</div><h1>${esc(frame.name)}<span class="muted">()</span></h1><p class="path" title="${esc(opts.binary)}">${esc(opts.binary)}</p><p class="notice">${esc(opts.label || 'Static compiler metadata, not live memory')}</p></header>
  <div class="metrics"><div><label>Instruction PC (ELF)</label>${code(frame.pc)}</div><div><label>Unwind rule</label>${code(rule)}</div><div><label>DWARF frame base</label>${code(addr(frame.frameBase))}</div><div><label>CFI coverage</label>${code(coverage)}</div></div>
  <div class="legend"><span class="legendlocal">Local</span><span class="legendparameter">Parameter</span><span class="legendsaved">Unwind slot</span></div>
  ${groups || '<p class="notice">No fixed, sized stack slots can be mapped for this function. See the table below.</p>'}
  <section><div class="sectionhead"><h2>Variables &amp; unwind slots</h2><span class="muted">${vars.length} variables · ${saved.length} saved slots</span></div><p class="hint">All offsets are signed byte offsets, shown in hex and decimal. A dash means not established by the available metadata.</p><div class="tablewrap"><table><thead><tr><th>Name / type</th><th>Size</th><th>CFA</th><th>RBP</th><th>RSP</th><th>Location / scope</th></tr></thead><tbody>${items.map(x=>`<tr><td><span class="dot ${category(x)}"></span>${code(x.name)}<small>${esc(x.type || x.kind)}${x.line ? ' · line '+esc(x.line):''}</small></td><td>${esc(size(x.size))}</td><td>${offsetCell(x.cfa)}</td><td>${offsetCell(x.rbp)}</td><td>${offsetCell(x.rsp)}</td><td><span>${esc(x.status || 'CFI memory rule')}</span><small>${esc(x.scope || '')}</small>${x.location ? `<details><summary>DWARF expression</summary><pre>${esc(x.location)}</pre></details>`:''}</td></tr>${x.members?.length ? `<tr><td colspan="6"><details><summary>Expand ${esc(x.name)} members (${x.members.length})</summary>${membersHtml(x.members)}</details></td></tr>`:''}`).join('') || '<tr><td colspan="6">No described variables or saved slots.</td></tr>'}</tbody></table></div></section>
  <section class="notes"><h2>How to read this</h2><p>CFA is the Canonical Frame Address from unwind metadata. It is not necessarily RBP or RSP. A register-relative offset is converted only when the selected CFI rule proves the relationship.</p><p>The diagram is a schematic of reported locations, not the complete allocation, not variable liveness, and not a memory dump. Gaps may contain padding, spills, a stack protector, or other unreported data. Overlap can reflect reused storage. Optimized location lists and complex expressions remain unknown.</p>${frame.memberLimitReached?'<p>Nested member display reached its safety limit.</p>':''}<p>Rebuild and refresh after editing source. Use StackScope: Show Stack at Cursor for the first recorded PC on a source line, or Choose Function for a representative unwind row.</p></section></main>`;
  return shell(opts.csp,opts.css,body);
}
module.exports = { render, messagePage, layout, off, esc };
