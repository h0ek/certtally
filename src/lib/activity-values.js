import { decimalUnits, unitsText } from './template-editor.js';

export function creditPair(amount, unit) {
  const value = decimalUnits(amount, 3);
  const normalized = unit.trim() || null;
  if ((value === null) !== (normalized === null)) throw new Error('Enter both a credit amount and its unit, or leave both blank.');
  return { amount: value, unit: normalized };
}

export function activityDefaults(template) {
  if (template.data.type !== 'activity') throw new Error('Choose an activity template.');
  const data = template.data;
  return {
    title: template.title, provider: template.provider ?? '', kind: data.kind,
    hours: unitsText(data.hours_milli, 3), official: unitsText(data.official_credit_milli, 3),
    officialUnit: data.official_credit_milli == null ? '' : (data.credit_unit ?? ''),
    categoryName: data.category ?? '',
  };
}

export function creditsFromHours(hours, official, claimed, unit) {
  if (String(official).trim() || String(claimed).trim()) throw new Error('Existing credits must be preserved. Clear them explicitly to use hours.');
  const amount = decimalUnits(hours, 3);
  if (amount === null) throw new Error('Enter the duration first.');
  const creditUnit = String(unit).trim();
  if (!creditUnit || creditUnit.length > 120 || /[\x00-\x1f\x7f]/.test(creditUnit)) throw new Error('Enter the credit unit.');
  return { claimed: unitsText(amount, 3), claimedUnit: creditUnit };
}
