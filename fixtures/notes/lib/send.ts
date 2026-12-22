export async function send(url: string, options: { method: string; body?: unknown }) {
  return fetch(url, { ...options, body: JSON.stringify(options.body) });
}
