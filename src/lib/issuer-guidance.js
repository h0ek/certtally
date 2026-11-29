import { suggestedExpiry } from './certification-dates.js';

export function renewalDateSuggestion(template, previousEnd, confirmedOn, successorStart) {
  const requirements = template?.data?.type === 'certification' ? template.data.requirements : null;
  const anchor = template?.policy?.renewal_anchor;
  if (!requirements || !['previous_expiry', 'completion_date'].includes(anchor)) return null;
  if (!suggestedExpiry(previousEnd, 1) || (anchor === 'completion_date' && (!confirmedOn || (confirmedOn <= previousEnd && successorStart !== confirmedOn)))) return null;
  return suggestedExpiry(anchor === 'previous_expiry' ? previousEnd : confirmedOn, requirements.cycle_months);
}

export function credentialExpirySuggestion(template, issued) {
  if (template?.data?.type !== 'certification' || template.data.kind === 'lifetime' ||
      template.id === 'eccouncil.ceh' || template.derived_from?.id === 'eccouncil.ceh') return null;
  return suggestedExpiry(issued, template.data.requirements?.cycle_months);
}

const comptiaRenewals = {
  'securityx': ['cysa-plus','pentest-plus','security-plus','network-plus','a-plus'],
  'cysa-plus': ['security-plus','network-plus','a-plus'],
  'pentest-plus': ['security-plus','network-plus','a-plus'],
  'security-plus': ['network-plus','a-plus'],
  'network-plus': ['a-plus'],
  'a-plus': [],
};

export function comptiaRenewalEffect(source, target, event) {
  if (!['earned','renewed'].includes(event) || !source?.startsWith('comptia.') || !target?.startsWith('comptia.')) return null;
  const higher = source.slice(8);
  const lower = target.slice(8);
  if (!Object.hasOwn(comptiaRenewals,higher) || !Object.hasOwn(comptiaRenewals,lower) || higher === lower) return null;
  if (comptiaRenewals[higher].includes(lower)) return 'full';
  if ([higher,lower].every(k=>['cysa-plus','pentest-plus'].includes(k))) return event === 'earned' ? 'initial_exam' : 'manual_credit';
  return 'no_full_renewal';
}

export function feeChoices(template) {
  const requirements = template?.data?.type === 'certification' ? template.data.requirements : null;
  const policy = template?.policy;
  if (!requirements || requirements.fee_cadence === 'none' || policy?.fee_scope === 'none') return [];
  const scope = policy?.fee_scope ?? 'unknown';
  const cadence = requirements.fee_cadence;
  const options = policy?.fee_options ?? [];
  const base = { scope, cadence, cycleLinked: cadence === 'per_cycle' && scope !== 'membership' && scope !== 'unknown' };
  if (options.length) return options.map(option => ({ ...base, condition: option.condition, amount: option.amount }));
  return [{ ...base, condition: requirements.fee ? 'Recorded template amount' : 'Amount not specified — verify with issuer', amount: requirements.fee }];
}

export function annualFeeDates(first, years) {
  if (!Number.isInteger(years) || years < 1 || years > 10 || typeof first !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(first) || first.startsWith('0000')) return [];
  const date = new Date(`${first}T00:00:00Z`);
  if (!Number.isFinite(date.getTime()) || date.toISOString().slice(0, 10) !== first) return [];
  const result = [first];
  for (let i = 1; i < years; i++) {
    const next = suggestedExpiry(first, i * 12);
    if (!next) return [];
    result.push(next);
  }
  return result;
}
