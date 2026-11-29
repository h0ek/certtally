import { normalizeRenewalWindow } from "./preferences.js";

function civilDay(value) {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value) || value.startsWith('0000')) return null;
  const date = new Date(`${value}T00:00:00Z`);
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value ? date.getTime() / 86400000 : null;
}

export function expiryReminder(expires, today, window = 90) {
  const end = civilDay(expires), start = civilDay(today);
  if (end === null || start === null) return null;
  const days = end - start;
  if (days < 0) return {days, severity: 'urgent', label: `Expired ${-days} day(s) ago`};
  if (days === 0) return {days, severity: 'urgent', label: 'Expires today'};
  return {days, severity: days <= 30 ? 'urgent' : days <= normalizeRenewalWindow(window) ? 'warning' : 'normal', label: `Expires in ${days} day(s)`};
}

const kinds = [
  ['Expired certifications', 'expired certification(s)', 'urgent'],
  ['Expiring within 90 days', 'certification(s) expiring within 90 days', 'warning'],
  ['Fees overdue or due within 30 days', 'fee obligation(s) needing review within 30 days or overdue', 'warning'],
  ['Pending claims', 'pending CPE claim(s)', 'warning'],
  ['Required evidence missing', 'completed activity record(s) missing required evidence', 'warning'],
];

export function dashboardReminders(rows) {
  return kinds.flatMap(([metric, label, severity]) => {
    const raw = rows.find(row => row[0] === metric)?.[1];
    if (typeof raw !== 'string' || !/^\d+$/.test(raw)) return [];
    const count = Number(raw);
    return Number.isSafeInteger(count) && count > 0 ? [{metric, label, severity, count}] : [];
  });
}

export function certificationReminders(records, today, window) {
  const limit = normalizeRenewalWindow(window);
  let expired = 0, urgent = 0, upcoming = 0;
  for (const record of records) {
    if (record.archived || (record.issued_on && record.issued_on > today) || record.kind === 'lifetime') continue;
    const reminder = expiryReminder(record.expires_on, today, limit);
    if (!reminder) continue;
    if (reminder.days < 0) expired++;
    else if (reminder.days <= 30) urgent++;
    else if (reminder.days <= limit) upcoming++;
  }
  return [
    {metric: 'Expired certifications', label: 'expired certification(s)', severity: 'urgent', count: expired},
    {metric: 'Urgent certifications', label: 'certification(s) expiring within 30 days', severity: 'urgent', count: urgent},
    {metric: 'Upcoming certifications', label: `certification(s) expiring in 31–${limit} days`, severity: 'warning', count: upcoming},
  ].filter(item => item.count > 0);
}
