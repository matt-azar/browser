export function resolveInput(raw: string): string | null {
  const query = raw.trim();
  if (!query) {
    return null;
  }

  if (/^[a-zA-Z][a-zA-Z+\-.]*:\/\//.test(query) || query.startsWith("about:")) {
    return query;
  }

  if (query.startsWith("localhost") || /^\d{1,3}(\.\d{1,3}){3}(:\d+)?(\/.*)?$/.test(query)) {
    return `http://${query}`;
  }

  const looksLikeHost =
    !query.includes(" ") &&
    /^[\w-]+(\.[\w-]+)+(:\d+)?(\/.*)?$/.test(query);

  if (looksLikeHost) {
    return `https://${query}`;
  }

  return `https://duckduckgo.com/?q=${encodeURIComponent(query)}`;
}
