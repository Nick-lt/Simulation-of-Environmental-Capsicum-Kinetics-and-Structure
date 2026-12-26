// Small single-series line chart with a threshold band and a hover readout.
'use strict';

const fmt = (x, digits = 1) => Number(x).toLocaleString('pl-PL', { minimumFractionDigits: 0, maximumFractionDigits: digits });

/**
 * points: [[x, y]]; options: title, note, unit, digits, min/max (forced range),
 * band: [lo, hi] = desirable range, limit: {value, label}, xLabel
 */
function lineChart(parent, points, o) {
  const W = 300, H = 130, L = 34, R = 8, T = 8, B = 20;
  const ys = points.map(p => p[1]);
  const extra = [...(o.band || []), ...(o.limit ? [o.limit.value] : [])];
  let lo = o.min ?? Math.min(...ys, ...extra), hi = o.max ?? Math.max(...ys, ...extra);
  if (hi - lo < 1e-9) hi = lo + 1;
  if (o.max === undefined) hi += (hi - lo) * 0.08;
  const x0 = points[0][0], x1 = points[points.length - 1][0];
  const X = x => L + (x - x0) / Math.max(x1 - x0, 1e-9) * (W - L - R);
  const Y = y => H - B - (Math.min(Math.max(y, lo), hi) - lo) / (hi - lo) * (H - B - T);
  const digits = o.digits ?? 1;
  const text = (x, y, s, anchor = 'start') => `<text x="${x}" y="${y}" text-anchor="${anchor}" font-size="10" fill="var(--muted)">${s}</text>`;

  const el = document.createElement('div');
  el.className = 'chart';
  let svg = '';
  if (o.band) svg += `<rect x="${L}" width="${W - L - R}" y="${Y(o.band[1])}" height="${Math.max(Y(o.band[0]) - Y(o.band[1]), 1)}" fill="var(--band)"/>`;
  svg += `<line x1="${L}" x2="${W - R}" y1="${H - B}" y2="${H - B}" stroke="var(--line)"/>`;
  if (o.limit) svg += `<line x1="${L}" x2="${W - R}" y1="${Y(o.limit.value)}" y2="${Y(o.limit.value)}" stroke="var(--limit)" stroke-dasharray="3 3"/>`;
  svg += `<polyline fill="none" stroke="var(--series)" stroke-width="2" stroke-linejoin="round" points="${points.map(p => `${X(p[0]).toFixed(1)},${Y(p[1]).toFixed(1)}`).join(' ')}"/>`;
  svg += text(L - 5, H - B + 3, fmt(lo, digits), 'end') + text(L - 5, T + 6, fmt(hi, digits), 'end');
  svg += text(L, H - 5, `${o.xLabel || 'dzień'} ${fmt(x0)}`) + text(W - R, H - 5, fmt(x1), 'end');
  svg += '<g class="cursor" visibility="hidden"><line y1="8" y2="110" stroke="var(--muted)"/><circle r="4" fill="var(--series)" stroke="var(--surface)" stroke-width="2"/></g>';
  el.innerHTML = `<h3></h3><p class="hint"></p><svg viewBox="0 0 ${W} ${H}" role="img">${svg}</svg><div class="tip" hidden></div>`;
  const unit = o.unit ? ` ${o.unit}` : '';
  el.querySelector('h3').textContent = o.title + (o.unit ? `, ${o.unit}` : '');
  el.querySelector('.hint').textContent = o.note || '';
  const svgEl = el.querySelector('svg'), cursor = el.querySelector('.cursor'), tip = el.querySelector('.tip');
  svgEl.setAttribute('aria-label', `${o.title}: na końcu ${fmt(ys[ys.length - 1], digits)}${unit}`);

  svgEl.addEventListener('pointermove', e => {
    const m = svgEl.getScreenCTM();
    const x = (e.clientX - m.e) / m.a;
    let best = points[0];
    for (const p of points) if (Math.abs(X(p[0]) - x) < Math.abs(X(best[0]) - x)) best = p;
    cursor.setAttribute('visibility', 'visible');
    cursor.firstChild.setAttribute('x1', X(best[0]));
    cursor.firstChild.setAttribute('x2', X(best[0]));
    cursor.lastChild.setAttribute('cx', X(best[0]));
    cursor.lastChild.setAttribute('cy', Y(best[1]));
    tip.hidden = false;
    tip.textContent = `${o.xLabel || 'dzień'} ${fmt(best[0])}: ${fmt(best[1], digits)}${unit}`;
    const box = el.getBoundingClientRect(), left = X(best[0]) * m.a + m.e - box.left;
    tip.style.left = `${Math.min(Math.max(left - tip.offsetWidth / 2, 0), box.width - tip.offsetWidth)}px`;
  });
  svgEl.addEventListener('pointerleave', () => { cursor.setAttribute('visibility', 'hidden'); tip.hidden = true; });
  parent.appendChild(el);
}
