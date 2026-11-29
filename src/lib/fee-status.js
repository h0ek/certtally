export function feeStatus(fee, paid, today) {
  if (fee.waived) return 'Waived';
  if (fee.amount_minor === null) return paid ? 'Paid amount recorded; requirement unknown' : 'Amount unknown';
  if (paid > fee.amount_minor) return 'Overpaid';
  if (paid === fee.amount_minor) return 'Paid';
  if (fee.due_on && fee.due_on < today) return paid ? 'Partially paid · Overdue' : 'Overdue';
  if (fee.due_on && (Date.parse(fee.due_on) - Date.parse(today)) / 86400000 <= 30) return paid ? 'Partially paid · Due soon' : 'Due soon';
  return paid ? 'Partially paid' : 'Unpaid';
}
