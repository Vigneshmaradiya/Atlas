# Data import and export

**Who:** administrators and people with the import or export permission.

## Import from CSV

**Administration > Data import**. You can bring in: suppliers, products, customers, unit conversions, chart of accounts, cost
centres, opening stock, bills of materials and opening balances (a journal).

1. Under **Data** choose what to import and read its columns; **Download template** gives you a starting file.
2. Choose your CSV file (up to 5,000 rows; split larger ones).
3. Match your columns to Atlas's fields (choose *Ignore this column* for extras).
4. **Check file**. This writes nothing and lists every problem (**Problems found**).
5. Fix the file and check again until it says no problems, then **Import**.

If any row fails, nothing is imported. Every row goes through the same rules as typing a record. An opening-balances file becomes
one **draft** journal entry that a second person must post. The page's **History** lists earlier imports.

## Export to CSV

**Administration > Data export**: find the data under **Exports** and choose **Export as CSV**. Exports include only what you may
read, are recorded in the audit log, and hold at most 50,000 rows (narrow the dates and export in parts). Lists elsewhere also have
an **Export** button. Cells starting with formula characters are defused so a spreadsheet will not run them.

## Backup is not export

CSV is for working with data elsewhere. A full backup and restore of the database is in the
[install guide](../operations/install.md#backup-and-restore-postgres).

## Common mistakes

- **Importing before the prerequisites exist.** Opening stock needs products and a warehouse; BOMs need products.
- **Duplicate codes.** The check reports conflicts with existing records.
- **Excel changed the file.** Save as CSV (UTF-8) and keep codes as text.
