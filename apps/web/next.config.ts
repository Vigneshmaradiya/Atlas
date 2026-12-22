import type { NextConfig } from 'next'

// Headers for the client-only app (ADR 0024). Framing, sniffing and referrers are enforced. The CSP is Report-Only: the Next dev
// server needs eval and Base UI positions popups with inline styles, so enforcing it blind could break the app. Read the reports
// in the browser console, tighten, then switch the header name to Content-Security-Policy.
const dev = process.env.NODE_ENV !== 'production'
const csp = [
  "default-src 'self'",
  `script-src 'self' 'unsafe-inline'${dev ? " 'unsafe-eval'" : ''}`,
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob:",
  "font-src 'self' data:",
  `connect-src 'self'${dev ? ' ws: wss:' : ''}`,
  "object-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
].join('; ')

// Opt-in static export for Cloudflare Pages (docs/deploy/cloudflare-pages.md). The default build is the Next server and is unchanged.
// Static files cannot rewrite or add headers, so cloudflare/_headers, cloudflare/_redirects and functions/api do that on Pages.
const staticExport = process.env.ATLAS_STATIC_EXPORT === '1'

// Same-origin calls to the Rust API, so the API needs no CORS configuration (what the Vite dev proxy did).
async function headers() {
  return [
    {
      source: '/:path*',
      headers: [
        { key: 'X-Content-Type-Options', value: 'nosniff' },
        { key: 'X-Frame-Options', value: 'DENY' },
        { key: 'Referrer-Policy', value: 'strict-origin-when-cross-origin' },
        { key: 'Content-Security-Policy-Report-Only', value: csp },
      ],
    },
  ]
}

async function rewrites() {
  return [{ source: '/api/:path*', destination: `${process.env.ATLAS_API_URL ?? 'http://localhost:3000'}/:path*` }]
}

const config: NextConfig = {
  distDir: process.env.NEXT_DIST_DIR || undefined, // the e2e script runs its own dev server beside the developer's (scripts/e2e-isolated.sh)
  output: staticExport ? 'export' : process.env.ATLAS_STANDALONE ? 'standalone' : undefined, // the Docker image runs the self-contained server (docs/operations/install.md)
  images: { unoptimized: true }, // no next/image: sharp (and its LGPL libvips binaries) is never loaded, see ADR 0010
  allowedDevOrigins: ['*.localhost'], // `acme.localhost:5173` reaches the dev server (ADR 0022); *.localhost resolves to loopback in browsers
  devIndicators: false, // the floating dev badge is a button over the app and not part of it
  ...(staticExport ? {} : { headers, rewrites }), // `next build` with output 'export' warns about any rewrites/headers, even empty ones
}

export default config
