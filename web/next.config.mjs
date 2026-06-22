/** @type {import('next').NextConfig} */
const nextConfig = {
  // The Stellar SDK and the Neon driver are server-only; keep them out of the
  // client bundle and let the route handlers use the Node runtime.
  serverExternalPackages: ['@stellar/stellar-sdk', '@neondatabase/serverless'],
};

export default nextConfig;
