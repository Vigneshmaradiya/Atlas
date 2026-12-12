/** A partner invitation waits here while the person signs in or creates their organisation (this tab only, cleared once used). */
const KEY = 'atlas.partner_token'

export const rememberPartnerToken = (token: string) => sessionStorage.setItem(KEY, token)
export const forgetPartnerToken = () => sessionStorage.removeItem(KEY)
export const pendingPartnerToken = () => sessionStorage.getItem(KEY)

/** Where to go after signing in: back to the invitation when one is waiting, otherwise Home. */
export const afterSignIn = () => {
  const t = pendingPartnerToken()
  return t ? `/partner/accept?token=${encodeURIComponent(t)}` : '/'
}
