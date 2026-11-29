export function matchesReportRow(row, search) {
  const needle = search.trim().toLowerCase();
  return !needle || row.some(value => value !== null && value.toLowerCase().includes(needle));
}

export function progressPercent(accepted, target) {
  if (accepted === null || target === null) return null;
  const a = Number(accepted), t = Number(target);
  if (!Number.isFinite(a) || !Number.isFinite(t) || a < 0 || t <= 0) return null;
  return Math.min(100, a / t * 100);
}

export function learningBars(rows) {
  const known = rows.slice(0, 20).filter(row => row[0] !== null && row[2] !== null && row[2] !== '' && Number.isFinite(Number(row[2])) && Number(row[2]) >= 0);
  const max = Math.max(0, ...known.map(row => Number(row[2])));
  return known.map(row => ({year: row[0], hours: row[2], percent: max === 0 ? 0 : Number(row[2]) / max * 100}));
}

export function reportPage(rows, requestedPage) {
  const size = 100;
  const pages = Math.max(1, Math.ceil(rows.length / size));
  const page = Math.min(pages, Math.max(1, Number.isSafeInteger(requestedPage) ? requestedPage : 1));
  const start = (page - 1) * size;
  const visible = rows.slice(start, start + size);
  return {page, pages, from: visible.length ? start + 1 : 0, to: start + visible.length, rows: visible};
}

export function minorUnitsDisplay(amount, precision) {
  if (typeof amount !== 'string' || !/^\d+$/.test(amount) || typeof precision !== 'string' || !/^[0-4]$/.test(precision)) return null;
  const scale = Number(precision);
  const digits = amount.replace(/^0+(?=\d)/, '').padStart(scale + 1, '0');
  return scale === 0 ? digits : `${digits.slice(0, -scale)}.${digits.slice(-scale)}`;
}
