import { decimalUnits, unitsText } from './template-editor.js';

export const feeScopes = ['unknown', 'credential', 'membership', 'conditional', 'none'];
export const renewalAnchors = ['unknown', 'previous_expiry', 'completion_date', 'calendar_period'];
export const routeKinds = ['credits', 'exam', 'higher_credential', 'course', 'other'];

export function policyDraft(policy) {
  return {
    enabled: policy != null,
    feeScope: policy?.fee_scope ?? 'unknown',
    renewalAnchor: policy?.renewal_anchor ?? 'unknown',
    options: (policy?.fee_options ?? []).map(({ condition, amount }) => ({ condition, amount: unitsText(amount.minor_units, amount.exponent), currency: amount.currency, exponent: String(amount.exponent) })),
    routes: (policy?.routes ?? []).map(route => ({ ...route })),
    notes: [...(policy?.notes ?? [])],
  };
}

function requiredText(value, max, label) {
  if (typeof value !== 'string' || !value.trim() || Array.from(value).length > max || /[\u0000-\u001f\u007f-\u009f]/u.test(value)) throw new Error(`Invalid ${label} (maximum ${max} characters).`);
  return value;
}

export function buildPolicy(draft, requirements) {
  if (!draft.enabled) return null;
  if (!feeScopes.includes(draft.feeScope) || !renewalAnchors.includes(draft.renewalAnchor)) throw new Error('Invalid provider policy.');
  if ([draft.options, draft.routes, draft.notes].some(rows => rows.length > 16)) throw new Error('At most 16 entries per policy section.');
  if ((draft.feeScope === 'none' || requirements.fee_cadence === 'none') && (draft.options.length || requirements.fee !== null)) throw new Error('A fee conflicts with the no-fee policy.');
  return {
    fee_scope: draft.feeScope,
    renewal_anchor: draft.renewalAnchor,
    fee_options: draft.options.map(option => {
      const exponent = decimalUnits(option.exponent, 0, 4);
      if (exponent === null) throw new Error('Enter currency decimal places.');
      const minor = decimalUnits(option.amount, exponent);
      const currency = option.currency.trim().toUpperCase();
      if (minor === null || !/^[A-Z]{3}$/.test(currency)) throw new Error('Enter a fee amount and three-letter currency.');
      return { condition: requiredText(option.condition, 500, 'fee condition'), amount: { minor_units: minor, currency, exponent } };
    }),
    routes: draft.routes.map(route => {
      if (!routeKinds.includes(route.kind)) throw new Error('Invalid renewal route.');
      return { kind: route.kind, description: requiredText(route.description, 1000, 'renewal route') };
    }),
    notes: draft.notes.map(note => requiredText(note, 1000, 'eligibility or policy note')),
  };
}
