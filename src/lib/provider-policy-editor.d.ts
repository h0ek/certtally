import type { Policy, Requirements } from './template-types';
export type PolicyDraft = { enabled: boolean; feeScope: string; renewalAnchor: string; options: { condition: string; amount: string; currency: string; exponent: string }[]; routes: { kind: string; description: string }[]; notes: string[] };
export const feeScopes: string[];
export const renewalAnchors: string[];
export const routeKinds: string[];
export function policyDraft(policy: Policy | null | undefined): PolicyDraft;
export function buildPolicy(draft: PolicyDraft, requirements: Requirements): Policy | null;
