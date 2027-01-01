// How the last read of a product's saved runs went. An empty list means that there is nothing
// saved, so a page has to say so when the list could not be read, or not all of it.

export const NO_HISTORY_READ = { at: null, failed: false, unreadable: 0 };

const UNREADABLE_ROWS_HEADER = "X-PatchHive-Unreadable-Rows";

export function historyWasRead(response) {
  return { at: new Date(), failed: false, unreadable: Number(response.headers.get(UNREADABLE_ROWS_HEADER)) || 0 };
}

export function historyReadFailed(last) {
  return { ...last, failed: true };
}

/** Nothing was ever read, so a zero would be a guess. */
export function historyUnknown(read) {
  return read.failed && !read.at;
}

export function historyNotice(read) {
  if (historyUnknown(read)) return "Saved runs could not be read, so their number is unknown.";
  if (read.failed) return `Saved runs could not be read just now. The list below is from ${read.at.toLocaleString()}.`;
  if (read.unreadable === 1) return "One saved run could not be read and is left out.";
  if (read.unreadable) return `${read.unreadable} saved runs could not be read and are left out.`;
  return "";
}

function defaultPlural(noun) {
  return /[^aeiou]y$/i.test(noun) ? `${noun.slice(0, -1)}ies` : `${noun}s`;
}

/** A number with its noun. A count that could not be read is null, and not zero. */
export function countLabel(value, noun, plural = defaultPlural(noun)) {
  if (value === null) return `unknown ${plural}`;
  const count = Number(value || 0);
  return `${count} ${count === 1 ? noun : plural}`;
}
