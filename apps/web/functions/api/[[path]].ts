// Cloudflare Pages Function: /api/* -> ${API_ORIGIN}/* (what the Next rewrite in next.config.ts does for the server build).
// Minimal local types so no @cloudflare/workers-types dependency is needed; `fetch`, Request and Headers come from the DOM lib.
interface Context {
  request: Request
  env: { API_ORIGIN?: string }
}

// RFC 9110 hop-by-hop fields, plus `host` (set from the target URL) (set from the target URL).
const HOP_BY_HOP = ['connection', 'keep-alive', 'proxy-authenticate', 'proxy-authorization', 'te', 'trailer', 'transfer-encoding', 'upgrade', 'host']

function strip(headers: Headers): Headers {
  const out = new Headers(headers)
  // Fields named by `Connection` are hop-by-hop too.
  for (const name of (headers.get('connection') ?? '').split(',')) if (name.trim()) out.delete(name.trim())
  for (const name of HOP_BY_HOP) out.delete(name)
  return out
}

export function onRequest({ request, env }: Context): Promise<Response> | Response {
  let origin: URL
  try {
    origin = new URL(env.API_ORIGIN ?? '')
  } catch {
    return new Response('API_ORIGIN is not set', { status: 503 })
  }
  // Loopback may be plain http so `wrangler pages dev` can reach a local API; on Cloudflare's edge a loopback address leads nowhere.
  const loopback = origin.hostname === 'localhost' || origin.hostname === '127.0.0.1'
  if (origin.protocol !== 'https:' && !(loopback && origin.protocol === 'http:')) return new Response('API_ORIGIN must be an https:// address', { status: 503 })

  const url = new URL(request.url)
  const target = new URL(url.pathname.replace(/^\/api/, '') + url.search, origin)
  // A path like /api//evil.com or /api/../x must not leave the API's origin or its path prefix.
  if (target.origin !== origin.origin) return new Response('Bad path', { status: 400 })

  const hasBody = request.method !== 'GET' && request.method !== 'HEAD'
  return fetch(target, {
    method: request.method,
    headers: strip(request.headers),
    body: hasBody ? request.body : undefined,
    redirect: 'manual', // a 3xx goes back to the browser untouched, so a redirect can never be followed into another host
    duplex: 'half', // required to stream a request body
  } as RequestInit).then((upstream) => new Response(upstream.body, { status: upstream.status, statusText: upstream.statusText, headers: strip(upstream.headers) }))
}
