import type { HelpTopic } from './types'

export const customFields: HelpTopic = {
  id: 'custom-fields',
  title: 'Custom fields',
  path: '/custom-fields',
  purpose: 'Keep extra information Atlas does not track out of the box, on suppliers, products, purchase orders and order lines.',
  how: [
    'A new field appears in that record’s form. Turn it on under Columns to see it in the list.',
    'The key and type are fixed once the field exists; the label, order and limits can change.',
    'A pick-list choice that a record still uses cannot be removed.',
    'A required field must be filled when saving a record.',
  ],
  steps: [
    'Choose the record type on the tabs.',
    'Choose Add field and write a label. The key is suggested for you.',
    'Pick the type: text, number, date, yes or no, or pick list.',
    'Save, then open a record of that type to use it.',
  ],
  example: {
    title: 'A date field on suppliers',
    text: 'On Suppliers: label "Preferred since", type Date, not required. It then appears in the supplier form under the key preferred_since.',
  },
  keywords: 'extra attributes extensions fields columns',
}

export const webhooks: HelpTopic = {
  id: 'webhooks',
  title: 'Webhooks',
  path: '/webhooks',
  purpose: 'Tell other systems when something happens in Atlas, such as an approved purchase order.',
  how: [
    'Atlas calls your https address with the event. Each call is signed with a secret.',
    'The secret is shown once, when you create the endpoint or replace the secret. Atlas cannot show it again.',
    'Failed calls are retried. The Delivery log lists each attempt, and Send again retries one by hand.',
    'Your receiver should check the signature and ignore an event id it has already handled.',
  ],
  steps: [
    'Choose Add endpoint and enter the https address.',
    'Tick the events you want.',
    'Save and copy the secret into your receiving system.',
    'After the first event, open Delivery log in the row menu.',
  ],
  example: {
    title: 'Tell the warehouse system',
    text: 'Address https://wms.example.com/hooks/atlas, description "Warehouse system", event: purchase order approved. When an order is approved, the system is called within moments.',
  },
  keywords: 'integration events notify callback api signed signature retry',
}

export const imports: HelpTopic = {
  id: 'imports',
  title: 'Data import',
  path: '/imports',
  purpose: 'Bring suppliers, customers, products, accounts, opening stock and more in from a CSV file.',
  how: [
    'Every row goes through the same rules as adding a record by hand.',
    'If any row fails, nothing is imported. Check file shows every problem first and writes nothing.',
    'A file may have up to 5,000 rows; split larger ones.',
    'An opening-balances file becomes one draft journal entry that a second person must post.',
  ],
  steps: [
    'Choose what to import and read its columns.',
    'Choose your CSV file.',
    'Match your columns to ours.',
    'Choose Check file, fix any problems, then Import.',
  ],
  example: {
    title: 'First suppliers',
    text: 'A file with columns code, name, email: SUP-001, Acme Metals, sales@acme.example. Check file says it would create 1; Import adds it.',
  },
  keywords: 'csv upload migrate load suppliers products customers accounts opening stock balances bom',
}

export const data: HelpTopic = {
  id: 'data',
  title: 'Data export',
  path: '/data',
  purpose: 'Take your data out as CSV, or open the import page to bring data in.',
  how: [
    'Exports run on the server and include only what you may read.',
    'Each export is recorded in the audit log.',
    'A file holds at most 50,000 rows. Over that, narrow the date range and export in parts.',
  ],
  steps: [
    'Find the data you want in the Exports list.',
    'Choose Export as CSV.',
    'Open the downloaded file in a spreadsheet.',
  ],
  example: {
    title: 'A copy for the accountant',
    text: 'Export the supplier invoices for the quarter as CSV and send the file. The audit log records who exported it and when.',
  },
  keywords: 'csv download export backup extract',
}

export const ai: HelpTopic = {
  id: 'ai',
  title: 'AI assistant',
  path: '/ai',
  purpose: 'An optional assistant that answers questions from records each person can already see. It never changes data.',
  how: [
    'It is off by default. Atlas works fully without it.',
    'When on, the question and the records it reads go to the provider you choose.',
    'The key you paste is encrypted before it is saved and is never shown again. Operators can use a server variable instead.',
    'Monthly and hourly limits cap use, and every request is recorded in the audit log.',
  ],
  steps: [
    'Choose a provider, or Custom model for your own server.',
    'Paste the key and press Connect: the models appear.',
    'Pick a model (or type its id) and press Test connection.',
    'Set the limits, switch it on and save.',
  ],
  example: {
    title: 'A cautious start',
    text: '500 requests a month, 20 per person per hour, answers up to 1,024 tokens. Raise the limits later if people use it.',
  },
  keywords: 'artificial intelligence model provider ask llm assistant api key openai anthropic gemini mistral groq ollama',
}

export const email: HelpTopic = {
  id: 'email',
  title: 'E-mail documents',
  path: '/email',
  purpose: 'Send purchase orders, quotations, sales orders and invoices by e-mail from your own mail account.',
  how: [
    'Mail goes out through the server you enter here, from your own account. Atlas does not vouch for delivery or spam filtering.',
    'The e-mail holds your message, a text summary and the document as a PDF attachment, made when you press Send. Untick Attach PDF to leave it out.',
    'A queued e-mail is sent by the worker and retried if the server is down. Sent e-mails shows each status.',
    'The password is stored unencrypted and never shown again: use a dedicated app password.',
  ],
  steps: [
    'Enter the server, port, security, account and from address.',
    'Switch e-mail on and save.',
    'Send a test e-mail to yourself and read the answer.',
    'Open a document and choose Email.',
  ],
  example: {
    title: 'Gmail',
    text: 'Server smtp.gmail.com, port 587, STARTTLS, your address as user name, and an app password (not your normal password).',
  },
  keywords: 'smtp mail email send purchase order invoice quotation gmail outlook app password',
}
