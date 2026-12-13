import { createContext, useContext } from 'react'

/** The id of the control a surrounding `Field` or `FilterField` labels, so a control placed inside needs no id of its own. */
export const FieldIdContext = createContext<string | undefined>(undefined)
/** An id given to the control wins; otherwise the one from the surrounding field. */
export const useFieldId = (own?: string) => {
  const inherited = useContext(FieldIdContext)
  return own ?? inherited
}
