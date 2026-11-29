export function quantity(milli, unit) {
  if (milli === null) return 'Unknown';
  return `${milli / 1000}${unit ? ` ${unit}` : ''}`;
}

export function feeLabel(fee) {
  if (fee === null) return 'Unknown';
  return `${(fee.minor_units / 10 ** fee.exponent).toFixed(fee.exponent)} ${fee.currency}`;
}
