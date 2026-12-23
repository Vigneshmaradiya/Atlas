-- E-mail hardening (ADR 0039 addendum): the SMTP password is stored sealed, and a supplier statement can be e-mailed.
-- Nothing is dropped and no password is rewritten here: an existing password stays as typed (password_sealed = false) and the
-- application seals it the first time it reads or saves the settings with ATLAS_SECRETS_KEY set (a migration cannot encrypt).

-- A sealed value is `v1:` + hex(nonce, ciphertext, tag): 3 + 2 * (28 + bytes) characters. The application allows 256 characters
-- (up to 4 bytes each, so 1024 bytes, 2107 sealed); 2200 leaves room.
ALTER TABLE email_settings DROP CONSTRAINT email_settings_password_check;
ALTER TABLE email_settings ADD CONSTRAINT email_settings_password_check CHECK (length(password) <= 2200);
-- Says which kind the stored text is, so an old password that happens to start with `v1:` is never mistaken for a sealed one.
ALTER TABLE email_settings ADD COLUMN password_sealed boolean NOT NULL DEFAULT false;

-- A supplier statement is the fifth thing that can be mailed (read permission: finance.read, like the statement itself).
ALTER TABLE email_messages ADD COLUMN supplier_id uuid;
ALTER TABLE email_messages ADD FOREIGN KEY (tenant_id, supplier_id) REFERENCES suppliers (tenant_id, id);
ALTER TABLE email_messages DROP CONSTRAINT email_messages_check;
ALTER TABLE email_messages ADD CONSTRAINT email_messages_one_document
  CHECK (num_nonnulls(purchase_order_id, quotation_id, sales_order_id, customer_invoice_id, supplier_id) = 1);
