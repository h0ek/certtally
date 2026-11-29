export function decimalUnits(value, exponent, max = 1000000000000) {
  const raw = String(value).trim();
  if (!raw) return null;
  const match = /^(\d+)(?:\.(\d+))?$/.exec(raw);
  if (!match || (match[2]?.length ?? 0) > exponent) throw new Error(`Enter a nonnegative number with up to ${exponent} decimal places.`);
  const units = BigInt(match[1]) * 10n ** BigInt(exponent) + BigInt((match[2] ?? '').padEnd(exponent, '0') || '0');
  if (units > BigInt(max)) throw new Error('Number exceeds the supported limit.');
  return Number(units);
}

export function unitsText(value, exponent) {
  return value == null ? '' : (value / 10 ** exponent).toFixed(exponent).replace(/(\.\d*?)0+$/, '$1').replace(/\.$/, '');
}

export function customId() {
  return `custom.t-${Array.from(crypto.getRandomValues(new Uint8Array(16)), n => n.toString(16).padStart(2, '0')).join('')}`;
}
