import type { Template, Fee } from './template-types';
export type FeeChoice = {scope:string;cadence:string;cycleLinked:boolean;condition:string;amount:Fee|null};
export function credentialExpirySuggestion(template:Template|null, issued:string):string|null;
export function comptiaRenewalEffect(source:string|null,target:string|null,event:string):string|null;
export function feeChoices(template:Template|null|undefined):FeeChoice[];
export function renewalDateSuggestion(template:Template|null|undefined, previousEnd:string, confirmedOn:string, successorStart?: string):string|null;
export function annualFeeDates(first:string|null, years:number):string[];
