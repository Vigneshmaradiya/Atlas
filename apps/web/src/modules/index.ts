import { administration } from './administration/manifest'
import { controlling } from './controlling/manifest'
import { finance } from './finance/manifest'
import { inventory } from './inventory/manifest'
import { manufacturing } from './manufacturing/manifest'
import { masterData } from './master-data/manifest'
import { procurement } from './procurement/manifest'
import { reports } from './reports/manifest'
import { sales } from './sales/manifest'
import type { ModuleManifest } from './types'

/** Every module the app ships, in navigation order. A tenant's enabled subset comes from the server (ADR 0016, step 3). */
export const MODULES: ModuleManifest[] = [procurement, sales, inventory, finance, controlling, manufacturing, reports, masterData, administration]
