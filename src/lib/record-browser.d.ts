export type BrowsableRecord = {
  id: string; title: string; provider: string | null; kind: string; archived: boolean;
  category_id: number | null; status?: string; reference?: string | null;
  credential_id?: string | null; certificate_number?: string | null;
  issued_on?: string | null; expires_on?: string | null;
  started_on?: string | null; completed_on?: string | null;
};
export type RecordKind = 'certification' | 'activity';
export type BrowserOptions = { query?: string; archive?: string; type?: string; status?: string; provider?: string; category?: string; from?: string; to?: string; sort?: string };
export function providerOptions(records: {provider: string | null}[]): string[];
export function browseRecords<T extends BrowsableRecord>(records: T[], kind: RecordKind, options: BrowserOptions): T[];
export function possibleDuplicates<T extends BrowsableRecord>(records: T[], kind: RecordKind, candidate: BrowsableRecord): T[];
