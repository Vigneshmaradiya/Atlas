import type { HelpTopic } from './types'

export const reports: HelpTopic = {
  id: 'reports',
  title: 'Reports',
  path: '/reports',
  purpose: 'Build your own totals from a dataset, then save the report to open it again or share it.',
  how: [
    'You choose what to group by and what to total; you never write queries.',
    'Results show only data you are allowed to read.',
    'A saved report can be shared with colleagues and pinned to your Home page.',
    'Examples are ready-made reports you can open, change and save as your own.',
  ],
  steps: [
    'Open an example, or pick a dataset.',
    'Choose what to group by and what to total.',
    'Run it.',
    'Choose Save report and give it a name.',
  ],
  example: {
    title: 'Spend by supplier',
    text: 'Dataset purchase orders, group by supplier, total the order value. Save it as "Spend by supplier" and pin it to Home.',
  },
  keywords: 'saved reports share pin home dataset group total chart',
}

export const savedViews: HelpTopic = {
  id: 'saved-views',
  title: 'Saved views',
  path: '/purchase-orders',
  purpose: 'Remember which columns you show in a list, so each person keeps the list the way they like it.',
  how: [
    'Hide the columns you do not need in Columns, then choose Views, Save current view.',
    'Views belong to you and follow you between browsers; other people do not see them.',
    'A view remembers the hidden columns only. Saving under an existing name replaces that view.',
  ],
  steps: [
    'Open any list, such as Purchase orders.',
    'Open Columns and untick the ones you do not need.',
    'Choose Views, then Save current view, and name it.',
  ],
  example: {
    title: 'A short order list',
    text: 'On Purchase orders, hide everything except number, supplier, status and total, and save it as "Quick look".',
  },
  notBuilt: 'saving a view does not keep filters, tabs or sorting.',
  keywords: 'columns list view hide',
}
