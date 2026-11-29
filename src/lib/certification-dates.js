export function suggestedExpiry(issued, months) {
  if (typeof issued !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(issued) || !Number.isInteger(months) || months < 1 || months > 1200) return null;
  const [year, month, day] = issued.split('-').map(Number);
  const original = new Date(`${issued}T00:00:00Z`);
  if (year < 1 || !Number.isFinite(original.getTime()) || original.toISOString().slice(0, 10) !== issued) return null;
  const offset = year * 12 + month - 1 + months;
  const targetYear = Math.floor(offset / 12);
  const targetMonth = offset % 12 + 1;
  if (targetYear > 9999) return null;
  const leap = targetYear % 4 === 0 && (targetYear % 100 !== 0 || targetYear % 400 === 0);
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  return `${String(targetYear).padStart(4, '0')}-${String(targetMonth).padStart(2, '0')}-${String(Math.min(day, days[targetMonth - 1])).padStart(2, '0')}`;
}
