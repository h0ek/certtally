export function expiryReminder(expires: string | null, today: string, window?: number): {days: number; severity: 'urgent' | 'warning' | 'normal'; label: string} | null;
export function dashboardReminders(rows: (string | null)[][]): {metric: string; label: string; severity: string; count: number}[];
export function certificationReminders(records: {archived: boolean; issued_on: string | null; expires_on: string | null; kind: string}[], today: string, window: number): {metric: string; label: string; severity: string; count: number}[];
