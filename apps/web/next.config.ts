import type { NextConfig } from 'next'

const config: NextConfig = {
  output: process.env.ATLAS_STANDALONE ? 'standalone' : undefined, // the Docker image runs the self-contained server (docs/operations/install.md)
  images: { unoptimized: true }, // no next/image: sharp (and its LGPL libvips binaries) is never loaded, see ADR 0018
  allowedDevOrigins: ['*.localhost'], // `acme.localhost:5173` reaches the dev server (ADR 0047); *.localhost resolves to loopback in browsers
  devIndicators: false, // the floating dev badge is a button over the app and not part of it
  // Same-origin calls to the Rust API, so the API needs no CORS configuration (what the Vite dev proxy did).
  async rewrites() {
    return [{ source: '/api/:path*', destination: `${process.env.ATLAS_API_URL ?? 'http://localhost:3000'}/:path*` }]
  },
}

export default config
