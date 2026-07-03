import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';

// Same-origin proxy for the backend's embeddable solvency badge. Serving it from
// the web app means an embedder (a README, another site) never needs the backend's
// address, and the badge embeds same-origin in this dashboard. The badge is a
// fast, DB-only read on the backend; here we just stream the SVG through.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

function svgHeaders() {
  return {
    'content-type': 'image/svg+xml; charset=utf-8',
    // The badge changes only when a new attestation lands; a short cache keeps
    // embeds cheap without going stale for long.
    'cache-control': 'public, max-age=30',
    // Public asset — embeddable cross-site.
    'access-control-allow-origin': '*',
  };
}

// A real error-state badge: shown only when the backend is unreachable. It is an
// honest "unavailable" state (solid gray, no fabricated solvency claim), so an
// <img> embed degrades gracefully instead of rendering broken.
function unavailableSvg() {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="184" height="20" role="img" aria-label="proof of solvency: unavailable">
<title>The solvency backend is currently unreachable.</title>
<clipPath id="r"><rect width="184" height="20" rx="3"/></clipPath>
<g clip-path="url(#r)">
<rect width="112" height="20" fill="#2b2d33"/>
<rect x="112" width="72" height="20" fill="#71757d"/>
</g>
<g fill="#ffffff" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11">
<text x="56" y="14" text-anchor="middle">proof of solvency</text>
<text x="148" y="14" text-anchor="middle">unavailable</text>
</g>
</svg>`;
}

export async function GET() {
  try {
    const res = await fetch(`${custodianBase()}/badge.svg`, {
      cache: 'no-store',
      signal: AbortSignal.timeout(15_000),
    });
    if (!res.ok) {
      return new NextResponse(unavailableSvg(), { status: 200, headers: svgHeaders() });
    }
    const svg = await res.text();
    return new NextResponse(svg, { status: 200, headers: svgHeaders() });
  } catch (e) {
    console.error('badge: upstream request failed:', errorMessage(e));
    return new NextResponse(unavailableSvg(), { status: 200, headers: svgHeaders() });
  }
}
