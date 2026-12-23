export const REPO = 'https://github.com/Vigneshmaradiya/atlas'
export const INSTALL_DOC = `${REPO}/blob/main/docs/operations/install.md`
export const INSTALL_CMD = './scripts/install.sh --admin "Your Org" you@example.com'
/** A page under docs/ on GitHub, the way every public-site doc link is made (scripts/check-public-site.mjs checks each one exists). */
export const doc = (path: string) => `${REPO}/blob/main/docs/${path}`
export const USER_GUIDE = doc('user-guide/README.md')
