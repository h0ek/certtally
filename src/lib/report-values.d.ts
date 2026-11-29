export function matchesReportRow(row: (string | null)[], search: string): boolean;
export function progressPercent(accepted: string | null, target: string | null): number | null;
export function learningBars(rows: (string | null)[][]): {year: string; hours: string; percent: number}[];
export function reportPage<T>(rows: T[], requestedPage: number): {page: number; pages: number; from: number; to: number; rows: T[]};
export function minorUnitsDisplay(amount: string | null, precision: string | null): string | null;
