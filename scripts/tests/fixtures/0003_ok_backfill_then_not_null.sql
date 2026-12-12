ALTER TABLE products ADD COLUMN code text;
UPDATE products SET code = 'x' WHERE code IS NULL;
ALTER TABLE products ALTER COLUMN code SET NOT NULL;
