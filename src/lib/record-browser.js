function normalized(value) {
  return String(value ?? '').trim().normalize('NFC').toLowerCase();
}

function compareText(a, b) {
  return a.localeCompare(b, 'en', { sensitivity: 'base', numeric: true }) || a.localeCompare(b, 'en');
}

export function providerOptions(records) {
  const values = new Map();
  for (const record of records) {
    const value = (record.provider ?? '').trim();
    const key = normalized(value);
    if (key && !values.has(key)) values.set(key, value);
  }
  return [...values.values()].sort(compareText);
}

function dateOf(record, kind) {
  return kind === 'certification' ? record.expires_on ?? null : record.completed_on ?? record.started_on ?? null;
}

export function browseRecords(records, kind, options) {
  const { query = '', archive = 'active', type = 'all', status = 'all', provider = '', category = '', from = '', to = '', sort = 'date_desc' } = options;
  if (from && to && from > to) return [];
  const search = normalized(query);
  const result = records.filter(record => {
    if (archive !== 'all' && record.archived !== (archive === 'archived')) return false;
    if (type !== 'all' && record.kind !== type) return false;
    if (status !== 'all' && record.status !== status) return false;
    if (provider === 'missing' && normalized(record.provider)) return false;
    if (provider.startsWith('provider:') && normalized(record.provider) !== normalized(provider.slice(9))) return false;
    if (category === '__none__' ? record.category_id != null : category && String(record.category_id) !== category) return false;
    const date = dateOf(record, kind);
    if ((from || to) && (!date || (from && date < from) || (to && date > to))) return false;
    return [record.title, record.provider, record.reference, record.credential_id, record.certificate_number].map(normalized).filter(Boolean).join(' ').includes(search);
  });
  return result.sort((a, b) => {
    const title = compareText(a.title, b.title) || compareText(a.id, b.id);
    if (sort === 'name_asc') return title;
    if (sort === 'name_desc') return -title;
    const ad = dateOf(a, kind), bd = dateOf(b, kind);
    if (ad === bd) return title;
    if (!ad) return 1;
    if (!bd) return -1;
    return (ad < bd ? -1 : 1) * (sort === 'date_asc' ? 1 : -1);
  });
}

export function possibleDuplicates(records, kind, candidate) {
  if (!normalized(candidate.title)) return [];
  return records.filter(record => {
    if (record.id === candidate.id) return false;
    const provider = normalized(candidate.provider);
    if (provider !== normalized(record.provider)) return false;
    if (kind === 'certification' && provider && ['credential_id', 'certificate_number'].some(field => normalized(candidate[field]) && normalized(candidate[field]) === normalized(record[field]))) return true;
    if (normalized(record.title) !== normalized(candidate.title) || record.kind !== candidate.kind) return false;
    if (kind === 'certification') return (record.issued_on ?? '') === (candidate.issued_on ?? '');
    return (record.completed_on ?? record.started_on ?? '') === (candidate.completed_on ?? candidate.started_on ?? '');
  });
}
