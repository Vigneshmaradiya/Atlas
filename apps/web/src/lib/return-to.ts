/** The page a person was on when their session ended (or when they opened a link while signed out), so signing in returns them there.
 * This tab only, cleared once the app is open again. */
const KEY = 'atlas.return_to'

// Same-site paths only ("/x", never "//host" or "/\host"), and never the sign-in pages themselves: no open redirect, no loop.
const safe = (p: string) => /^\/(?![/\\])/.test(p) && !/^\/(sign-in|signup|forgot-password|reset-password)(\/|\?|#|$)/.test(p) && p !== '/'

export const rememberReturnTo = (path: string) => { if (safe(path)) sessionStorage.setItem(KEY, path) }
export const returnTo = () => { const p = sessionStorage.getItem(KEY); return p && safe(p) ? p : null }
export const forgetReturnTo = () => sessionStorage.removeItem(KEY)
