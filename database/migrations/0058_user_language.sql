-- A person's own display language, kept per user. Only English ('en') exists today; the column lets the choice be stored now.
ALTER TABLE users ADD COLUMN language text NOT NULL DEFAULT 'en' CHECK (language ~ '^[a-z]{2,3}(-[A-Za-z0-9]{2,8})?$');
