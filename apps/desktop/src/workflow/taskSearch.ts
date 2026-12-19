export function matchesTask(query: string, fields: readonly string[]): boolean {
  // A keyword can end with Σ where the field continues, so fold final ς into σ.
  const normalize = (value: string) => value.normalize("NFKC").toLowerCase().replace(/ς/g, "σ");
  // Split first because NFKC can introduce spaces inside a keyword (e.g. U+FFE3).
  const keywords = query.match(/[^\p{White_Space}\uFEFF]+/gu);
  if (!keywords) return true;

  const normalizedFields = fields.map(normalize);
  return keywords
    .map(normalize)
    .every((keyword) => normalizedFields.some((field) => field.includes(keyword)));
}
