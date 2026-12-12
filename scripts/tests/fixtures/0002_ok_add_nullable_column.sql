ALTER TABLE products ADD COLUMN note text;
ALTER TABLE products ADD COLUMN flag boolean NOT NULL DEFAULT false;
CREATE TABLE things (id uuid PRIMARY KEY, x int);
CREATE INDEX things_x ON things (x);
