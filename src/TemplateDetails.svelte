<script lang="ts">
  import type { Template } from './lib/template-types';
  import { quantity, feeLabel } from './lib/template-display.js';
  let { template }: { template: Template } = $props();
</script>
<div class="template-detail">
  <h3>{template.title}</h3>
  <p class="muted">{template.provider ?? 'Unknown provider'} · {template.id} · Revision {template.revision}</p>
  <p>{template.description ?? 'No description.'}</p>
  <dl>
    <dt>Type</dt><dd>{template.data.type} / {template.data.kind.replaceAll('_', ' ')}</dd>
    <dt>Effective date</dt><dd>{template.effective_on ?? 'Unknown'}</dd>
    {#if template.data.type === 'certification' && template.data.requirements}
      {@const requirements = template.data.requirements}
      <dt>Renewal cycle</dt><dd>{requirements.cycle_months === null ? 'Unknown' : `${requirements.cycle_months} months`}</dd>
      <dt>Cycle credits</dt><dd>{quantity(requirements.cycle_minimum_milli, requirements.credit_unit)}</dd>
      <dt>Annual credits</dt><dd>{quantity(requirements.annual_minimum_milli, requirements.credit_unit)} ({requirements.annual_period.replaceAll('_', ' ')})</dd>
      <dt>Fee</dt><dd>{feeLabel(requirements.fee)} ({requirements.fee_cadence.replaceAll('_', ' ')})</dd>
    {:else if template.data.type === 'activity'}
      <dt>Category</dt><dd>{template.data.category ?? 'Unspecified'}</dd>
      <dt>Duration</dt><dd>{quantity(template.data.hours_milli, 'h')}</dd>
      <dt>Official credits</dt><dd>{quantity(template.data.official_credit_milli, template.data.credit_unit)}</dd>
    {/if}
  </dl>
  {#if template.derived_from}<p class="muted">Derived from {template.derived_from.id} · r{template.derived_from.revision}. Custom changes are not verified.</p>{/if}
  {#if template.policy}
    <details class="record-more"><summary>Additional renewal rules</summary>
    <dl><dt>Fee scope</dt><dd>{template.policy.fee_scope.replaceAll('_', ' ')}</dd><dt>Renewal anchor</dt><dd>{template.policy.renewal_anchor.replaceAll('_', ' ')}</dd></dl>
    {#each template.policy.fee_options as option}<p>{feeLabel(option.amount)} · {option.condition}</p>{/each}
    {#each template.policy.routes as route}<p>{route.kind.replaceAll('_', ' ')}: {route.description}</p>{/each}
    {#each template.policy.notes as note}<p class="muted">{note}</p>{/each}
    </details>
  {/if}
  <p class="muted">Source claims (not independently authenticated)</p>
  {#each template.sources as source}
    <p class="template-source">{source.url} · Checked: {source.verified_on ?? 'Unknown'}</p>
  {:else}
    <p class="muted">No source provided.</p>
  {/each}
</div>
