import type { HelpTopic } from './types'

export const roles: HelpTopic = {
  id: 'roles',
  title: 'Roles',
  path: '/roles',
  purpose: 'A role is a named set of permissions. People get access through the roles you give them.',
  how: [
    'Built-in roles cannot be edited or deleted. Duplicate one to make your own version.',
    'You can only include permissions you hold yourself.',
    'A role that people still hold cannot be deleted.',
    'The box under the table shows what a role can open.',
  ],
  steps: [
    'Open the menu on a built-in role and choose Duplicate.',
    'Name the copy and untick what it should not do.',
    'Save, then give the role to people on the Users page.',
  ],
  example: {
    title: 'A buyer who also receives goods',
    text: 'Duplicate Buyer, name it "Buyer who receives goods", tick the goods receipt write permission, save. Give it to Priya on the Users page.',
  },
  keywords: 'permissions access custom built in standard',
}

export const users: HelpTopic = {
  id: 'users',
  title: 'Users',
  path: '/users',
  purpose: 'The people in your organisation and what each may do. Changes apply at once.',
  how: [
    'Add user creates the account and shows a temporary password once. The person chooses their own at first sign-in.',
    'Roles decide access. You can only grant roles whose permissions you hold.',
    'Deactivate signs the person out and blocks sign-in; their history stays. Reactivate brings them back.',
    'Atlas sends no email: you pass the password or link on yourself.',
  ],
  steps: [
    'Choose Add user, type the name and email.',
    'Tick at least one role.',
    'Create the user and copy the temporary password.',
    'Send it to them by a safe route.',
  ],
  example: {
    title: 'A new storekeeper',
    text: 'Add "Marta Keller", marta@acme.example, role Storekeeper. Copy the password shown, send it to her, and she picks her own on first sign-in.',
  },
  keywords: 'people accounts invite password reset deactivate join requests',
}
