export function candidateMatches(candidate: { title: string; provider: string | null; kind: string; source: string; evidence_count: number; evidence_required: boolean | null }, filters: { search: string; kind: string; source: string; evidence: string }): boolean;
export function creditsFromHours(hoursMilli: number | null, rateText: string): number;
