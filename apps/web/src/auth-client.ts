import { UserManager } from 'oidc-client-ts'

// Authorization-code flow with PKCE against the identity provider (Keycloak in dev).
export const userManager = new UserManager({
  authority: process.env.NEXT_PUBLIC_OIDC_AUTHORITY ?? 'http://localhost:8080/realms/atlas',
  client_id: process.env.NEXT_PUBLIC_OIDC_CLIENT_ID ?? 'atlas-web',
  redirect_uri: `${window.location.origin}/callback`,
  post_logout_redirect_uri: window.location.origin,
  scope: 'openid profile email',
})
