export function normalizeTheme(value) {
  return value === 'light' || value === 'dark' ? value : 'system';
}

export function normalizeStartupCheck(value) {
  return value === 'true';
}

export function normalizeReminders(value) {
  return value !== 'false';
}

export function normalizeRenewalWindow(value) {
  const days = typeof value === 'number' || typeof value === 'string' ? Number(value) : NaN;
  return [30, 60, 90, 120, 180].includes(days) ? days : 90;
}
