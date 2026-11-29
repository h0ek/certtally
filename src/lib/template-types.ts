export type Fee = { minor_units: number; currency: string; exponent: number };
export type Requirements = {
  cycle_months: number | null;
  credit_unit: string | null;
  cycle_minimum_milli: number | null;
  annual_minimum_milli: number | null;
  annual_period: string;
  fee_cadence: string;
  fee: Fee | null;
};
export type Policy = {
  fee_scope: string;
  renewal_anchor: string;
  fee_options: { condition: string; amount: Fee }[];
  routes: { kind: string; description: string }[];
  notes: string[];
};
export type Template = {
  id: string;
  revision: number;
  title: string;
  provider: string | null;
  effective_on: string | null;
  sources: { url: string; verified_on: string | null }[];
  description: string | null;
  policy?: Policy | null;
  derived_from?: { id: string; revision: number } | null;
  data: { type: 'certification'; kind: string; requirements: Requirements | null } | {
    type: 'activity'; kind: string; category: string | null;
    hours_milli: number | null; official_credit_milli: number | null; credit_unit: string | null;
  };
};
export type TemplatePack = { schema_version: number; templates: Template[] };
export type Entry = [string, number];

export type OnlineEntry = {
  id: string;
  revision: number;
  title: string;
  provider: string | null;
  kind: 'certification' | 'activity';
  sha256: string;
};
