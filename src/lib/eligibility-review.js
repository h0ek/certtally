import { decimalUnits } from './template-editor.js';

export function candidateMatches(candidate, filters) {
  const term = filters.search.trim().toLowerCase();
  if (term && ![candidate.title, candidate.provider ?? ''].some(value => value.toLowerCase().includes(term))) return false;
  if (filters.kind && candidate.kind !== filters.kind) return false;
  if (filters.source && candidate.source !== filters.source) return false;
  if (filters.evidence === 'present') return candidate.evidence_count > 0;
  if (filters.evidence === 'none') return candidate.evidence_count === 0;
  if (filters.evidence === 'missing_required') return candidate.evidence_required === true && candidate.evidence_count === 0;
  return true;
}

export function creditsFromHours(hoursMilli, rateText) {
  if (!Number.isSafeInteger(hoursMilli) || hoursMilli < 0) throw new Error('Enter valid recorded hours.');
  const rate = decimalUnits(rateText, 3, 1000000000);
  if (rate === null || rate <= 0) throw new Error('Enter a positive issuer-confirmed credit rate.');
  const product = BigInt(hoursMilli) * BigInt(rate);
  if (product % 1000n !== 0n) throw new Error('The result exceeds three decimal places. Enter the issuer-confirmed amount manually.');
  const result = product / 1000n;
  if (result > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error('Credit amount exceeds supported precision.');
  return Number(result);
}
