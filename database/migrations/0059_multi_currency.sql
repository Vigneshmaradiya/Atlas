-- Multi-currency foundation (ADR 0057): global currency catalogue, base currency per company, tenant exchange rates (append-only),
-- the opt-in daily-rate setting, and the frozen exchange rate on documents. No accounting-correctness claim.
-- atlas:contract-ok adds only new tables and columns with defaults; the UPDATE is the one-off backfill of companies.base_currency from the company's own journal currency.

-- Global reference data: no tenant_id, no RLS, read-only to the application role (it changes by migration only).
CREATE TABLE currencies (
  code        text PRIMARY KEY CHECK (code ~ '^[A-Z]{3}$'),
  name        text NOT NULL CHECK (btrim(name) <> ''),
  symbol      text NOT NULL CHECK (btrim(symbol) <> ''),
  -- ISO 4217 minor units: JPY 0, EUR 2, KWD 3.
  minor_units smallint NOT NULL CHECK (minor_units BETWEEN 0 AND 4)
);
GRANT SELECT ON currencies TO atlas_app;

INSERT INTO currencies (code, name, symbol, minor_units) VALUES
  ('AED', 'United Arab Emirates Dirham', 'AED', 2),
  ('AFN', 'Afghan Afghani', '؋', 2),
  ('ALL', 'Albanian Lek', 'ALL', 2),
  ('AMD', 'Armenian Dram', '֏', 2),
  ('AOA', 'Angolan Kwanza', 'Kz', 2),
  ('ARS', 'Argentine Peso', '$', 2),
  ('AUD', 'Australian Dollar', '$', 2),
  ('AWG', 'Aruban Florin', 'AWG', 2),
  ('AZN', 'Azerbaijani Manat', '₼', 2),
  ('BAM', 'Bosnia-Herzegovina Convertible Mark', 'KM', 2),
  ('BBD', 'Barbadian Dollar', '$', 2),
  ('BDT', 'Bangladeshi Taka', '৳', 2),
  ('BHD', 'Bahraini Dinar', 'BHD', 3),
  ('BIF', 'Burundian Franc', 'BIF', 0),
  ('BMD', 'Bermudan Dollar', '$', 2),
  ('BND', 'Brunei Dollar', '$', 2),
  ('BOB', 'Bolivian Boliviano', 'Bs', 2),
  ('BRL', 'Brazilian Real', 'R$', 2),
  ('BSD', 'Bahamian Dollar', '$', 2),
  ('BTN', 'Bhutanese Ngultrum', 'BTN', 2),
  ('BWP', 'Botswanan Pula', 'P', 2),
  ('BYN', 'Belarusian Ruble', 'BYN', 2),
  ('BZD', 'Belize Dollar', '$', 2),
  ('CAD', 'Canadian Dollar', '$', 2),
  ('CDF', 'Congolese Franc', 'CDF', 2),
  ('CHF', 'Swiss Franc', 'CHF', 2),
  ('CLP', 'Chilean Peso', '$', 0),
  ('CNY', 'Chinese Yuan', '¥', 2),
  ('COP', 'Colombian Peso', '$', 2),
  ('CRC', 'Costa Rican Colón', '₡', 2),
  ('CUP', 'Cuban Peso', '$', 2),
  ('CVE', 'Cape Verdean Escudo', 'CVE', 2),
  ('CZK', 'Czech Koruna', 'Kč', 2),
  ('DJF', 'Djiboutian Franc', 'DJF', 0),
  ('DKK', 'Danish Krone', 'kr', 2),
  ('DOP', 'Dominican Peso', '$', 2),
  ('DZD', 'Algerian Dinar', 'DZD', 2),
  ('EGP', 'Egyptian Pound', 'E£', 2),
  ('ERN', 'Eritrean Nakfa', 'ERN', 2),
  ('ETB', 'Ethiopian Birr', 'ETB', 2),
  ('EUR', 'Euro', '€', 2),
  ('FJD', 'Fijian Dollar', '$', 2),
  ('FKP', 'Falkland Islands Pound', '£', 2),
  ('GBP', 'British Pound', '£', 2),
  ('GEL', 'Georgian Lari', '₾', 2),
  ('GHS', 'Ghanaian Cedi', 'GH₵', 2),
  ('GIP', 'Gibraltar Pound', '£', 2),
  ('GMD', 'Gambian Dalasi', 'GMD', 2),
  ('GNF', 'Guinean Franc', 'FG', 0),
  ('GTQ', 'Guatemalan Quetzal', 'Q', 2),
  ('GYD', 'Guyanaese Dollar', '$', 2),
  ('HKD', 'Hong Kong Dollar', '$', 2),
  ('HNL', 'Honduran Lempira', 'L', 2),
  ('HTG', 'Haitian Gourde', 'HTG', 2),
  ('HUF', 'Hungarian Forint', 'Ft', 2),
  ('IDR', 'Indonesian Rupiah', 'Rp', 2),
  ('ILS', 'Israeli New Shekel', '₪', 2),
  ('INR', 'Indian Rupee', '₹', 2),
  ('IQD', 'Iraqi Dinar', 'IQD', 3),
  ('IRR', 'Iranian Rial', 'IRR', 2),
  ('ISK', 'Icelandic Króna', 'kr', 0),
  ('JMD', 'Jamaican Dollar', '$', 2),
  ('JOD', 'Jordanian Dinar', 'JOD', 3),
  ('JPY', 'Japanese Yen', '¥', 0),
  ('KES', 'Kenyan Shilling', 'KES', 2),
  ('KGS', 'Kyrgyz Som', '⃀', 2),
  ('KHR', 'Cambodian Riel', '៛', 2),
  ('KMF', 'Comorian Franc', 'CF', 0),
  ('KPW', 'North Korean Won', '₩', 2),
  ('KRW', 'South Korean Won', '₩', 0),
  ('KWD', 'Kuwaiti Dinar', 'KWD', 3),
  ('KYD', 'Cayman Islands Dollar', '$', 2),
  ('KZT', 'Kazakhstani Tenge', '₸', 2),
  ('LAK', 'Laotian Kip', '₭', 2),
  ('LBP', 'Lebanese Pound', 'L£', 2),
  ('LKR', 'Sri Lankan Rupee', 'Rs', 2),
  ('LRD', 'Liberian Dollar', '$', 2),
  ('LSL', 'Lesotho Loti', 'LSL', 2),
  ('LYD', 'Libyan Dinar', 'LYD', 3),
  ('MAD', 'Moroccan Dirham', 'MAD', 2),
  ('MDL', 'Moldovan Leu', 'MDL', 2),
  ('MGA', 'Malagasy Ariary', 'Ar', 2),
  ('MKD', 'Macedonian Denar', 'MKD', 2),
  ('MMK', 'Myanmar Kyat', 'K', 2),
  ('MNT', 'Mongolian Tugrik', '₮', 2),
  ('MOP', 'Macanese Pataca', 'MOP', 2),
  ('MRU', 'Mauritanian Ouguiya', 'MRU', 2),
  ('MUR', 'Mauritian Rupee', 'Rs', 2),
  ('MVR', 'Maldivian Rufiyaa', 'MVR', 2),
  ('MWK', 'Malawian Kwacha', 'MWK', 2),
  ('MXN', 'Mexican Peso', '$', 2),
  ('MYR', 'Malaysian Ringgit', 'RM', 2),
  ('MZN', 'Mozambican Metical', 'MZN', 2),
  ('NAD', 'Namibian Dollar', '$', 2),
  ('NGN', 'Nigerian Naira', '₦', 2),
  ('NIO', 'Nicaraguan Córdoba', 'C$', 2),
  ('NOK', 'Norwegian Krone', 'kr', 2),
  ('NPR', 'Nepalese Rupee', 'Rs', 2),
  ('NZD', 'New Zealand Dollar', '$', 2),
  ('OMR', 'Omani Rial', 'OMR', 3),
  ('PAB', 'Panamanian Balboa', 'PAB', 2),
  ('PEN', 'Peruvian Sol', 'PEN', 2),
  ('PGK', 'Papua New Guinean Kina', 'PGK', 2),
  ('PHP', 'Philippine Peso', '₱', 2),
  ('PKR', 'Pakistani Rupee', 'Rs', 2),
  ('PLN', 'Polish Zloty', 'zł', 2),
  ('PYG', 'Paraguayan Guarani', '₲', 0),
  ('QAR', 'Qatari Riyal', 'QAR', 2),
  ('RON', 'Romanian Leu', 'lei', 2),
  ('RSD', 'Serbian Dinar', 'RSD', 2),
  ('RUB', 'Russian Ruble', '₽', 2),
  ('RWF', 'Rwandan Franc', 'RF', 0),
  ('SAR', 'Saudi Riyal', 'SAR', 2),
  ('SBD', 'Solomon Islands Dollar', '$', 2),
  ('SCR', 'Seychellois Rupee', 'SCR', 2),
  ('SDG', 'Sudanese Pound', 'SDG', 2),
  ('SEK', 'Swedish Krona', 'kr', 2),
  ('SGD', 'Singapore Dollar', '$', 2),
  ('SHP', 'St. Helena Pound', '£', 2),
  ('SLE', 'Sierra Leonean Leone', 'SLE', 2),
  ('SOS', 'Somali Shilling', 'SOS', 2),
  ('SRD', 'Surinamese Dollar', '$', 2),
  ('SSP', 'South Sudanese Pound', '£', 2),
  ('STN', 'São Tomé & Príncipe Dobra', 'Db', 2),
  ('SVC', 'Salvadoran Colón', 'SVC', 2),
  ('SYP', 'Syrian Pound', '£', 2),
  ('SZL', 'Swazi Lilangeni', 'SZL', 2),
  ('THB', 'Thai Baht', '฿', 2),
  ('TJS', 'Tajikistani Somoni', 'TJS', 2),
  ('TMT', 'Turkmenistani Manat', 'TMT', 2),
  ('TND', 'Tunisian Dinar', 'TND', 3),
  ('TOP', 'Tongan Paʻanga', 'T$', 2),
  ('TRY', 'Turkish Lira', '₺', 2),
  ('TTD', 'Trinidad & Tobago Dollar', '$', 2),
  ('TWD', 'New Taiwan Dollar', '$', 2),
  ('TZS', 'Tanzanian Shilling', 'TZS', 2),
  ('UAH', 'Ukrainian Hryvnia', '₴', 2),
  ('UGX', 'Ugandan Shilling', 'UGX', 0),
  ('USD', 'US Dollar', '$', 2),
  ('UYU', 'Uruguayan Peso', '$', 2),
  ('UZS', 'Uzbekistani Som', 'UZS', 2),
  ('VES', 'Venezuelan Bolívar', 'VES', 2),
  ('VND', 'Vietnamese Dong', '₫', 0),
  ('VUV', 'Vanuatu Vatu', 'VUV', 0),
  ('WST', 'Samoan Tala', 'WST', 2),
  ('XAF', 'Central African CFA Franc', 'FCFA', 0),
  ('XCD', 'East Caribbean Dollar', '$', 2),
  ('XCG', 'Caribbean Guilder', 'Cg.', 2),
  ('XOF', 'West African CFA Franc', 'F CFA', 0),
  ('XPF', 'CFP Franc', 'CFPF', 0),
  ('YER', 'Yemeni Rial', 'YER', 2),
  ('ZAR', 'South African Rand', 'R', 2),
  ('ZMW', 'Zambian Kwacha', 'ZK', 2),
  ('ZWG', 'Zimbabwean Gold', 'ZWG', 2)
;

-- The ledger currency of a company. 'INR' is what every screen assumed until now; companies that already posted keep the
-- currency their entries use (the most common one).
ALTER TABLE companies ADD COLUMN base_currency text NOT NULL DEFAULT 'INR' REFERENCES currencies (code);
UPDATE companies co SET base_currency = x.currency
  FROM (SELECT DISTINCT ON (company_id) company_id, currency
          FROM (SELECT company_id, currency, count(*) AS n FROM journal_entries GROUP BY company_id, currency) t
         WHERE EXISTS (SELECT 1 FROM currencies c WHERE c.code = t.currency)
         ORDER BY company_id, n DESC) x
 WHERE co.id = x.company_id;

-- Rates. 1 unit of from_currency = rate units of to_currency. Append-only: the newest row for a pair and a date wins.
CREATE TABLE exchange_rates (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  from_currency text NOT NULL REFERENCES currencies (code),
  to_currency   text NOT NULL REFERENCES currencies (code),
  rate          numeric(20, 10) NOT NULL CHECK (rate > 0),
  rate_date     date NOT NULL,
  source        text NOT NULL CHECK (source IN ('manual', 'ecb')),
  -- Null for the automatic fetch (nobody typed it).
  created_by    uuid,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  CHECK (from_currency <> to_currency),
  CHECK ((source = 'manual') = (created_by IS NOT NULL)),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX exchange_rates_lookup ON exchange_rates (tenant_id, from_currency, to_currency, rate_date DESC, created_at DESC);
ALTER TABLE exchange_rates ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON exchange_rates
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON exchange_rates TO atlas_app;
CREATE FUNCTION exchange_rates_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'exchange rates are append-only; add a newer rate instead';
END $$;
CREATE TRIGGER exchange_rates_append_only BEFORE UPDATE OR DELETE ON exchange_rates
  FOR EACH ROW EXECUTE FUNCTION exchange_rates_append_only();

-- One row per organisation: the opt-in for the daily ECB reference rates and what the last attempt did. Default OFF.
CREATE TABLE currency_settings (
  tenant_id       uuid PRIMARY KEY REFERENCES tenants (id),
  auto_update     boolean NOT NULL DEFAULT false,
  last_attempt_at timestamptz,
  last_success_at timestamptz,
  last_status     text CHECK (last_status IN ('ok', 'error')),
  last_message    text CHECK (length(last_message) <= 500),
  last_rate_date  date,
  updated_by      uuid,
  updated_at      timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE currency_settings ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON currency_settings
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE ON currency_settings TO atlas_app;

-- The rate of a document: 1 document-currency unit in company base-currency units. 1 for the existing (single-currency) rows.
ALTER TABLE purchase_orders  ADD COLUMN exchange_rate numeric(20, 10) NOT NULL DEFAULT 1 CHECK (exchange_rate > 0);
ALTER TABLE quotations       ADD COLUMN exchange_rate numeric(20, 10) NOT NULL DEFAULT 1 CHECK (exchange_rate > 0);
ALTER TABLE sales_orders     ADD COLUMN exchange_rate numeric(20, 10) NOT NULL DEFAULT 1 CHECK (exchange_rate > 0);
ALTER TABLE customer_invoices ADD COLUMN exchange_rate numeric(20, 10) NOT NULL DEFAULT 1 CHECK (exchange_rate > 0);
ALTER TABLE supplier_invoices ADD COLUMN exchange_rate numeric(20, 10) NOT NULL DEFAULT 1 CHECK (exchange_rate > 0);
GRANT UPDATE (exchange_rate) ON customer_invoices, supplier_invoices TO atlas_app;

-- The rate is frozen once a document leaves draft.
CREATE FUNCTION document_rate_freeze() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.exchange_rate IS DISTINCT FROM OLD.exchange_rate AND OLD.status <> 'draft' THEN
    RAISE EXCEPTION 'the exchange rate of a document is frozen once it is no longer a draft';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER document_rate_freeze BEFORE UPDATE ON purchase_orders   FOR EACH ROW EXECUTE FUNCTION document_rate_freeze();
CREATE TRIGGER document_rate_freeze BEFORE UPDATE ON quotations        FOR EACH ROW EXECUTE FUNCTION document_rate_freeze();
CREATE TRIGGER document_rate_freeze BEFORE UPDATE ON sales_orders      FOR EACH ROW EXECUTE FUNCTION document_rate_freeze();
CREATE TRIGGER document_rate_freeze BEFORE UPDATE ON customer_invoices FOR EACH ROW EXECUTE FUNCTION document_rate_freeze();
CREATE TRIGGER document_rate_freeze BEFORE UPDATE ON supplier_invoices FOR EACH ROW EXECUTE FUNCTION document_rate_freeze();

INSERT INTO permissions (code) VALUES ('currency.read'), ('currency.write') ON CONFLICT DO NOTHING;

-- Same seed as 0056 (audit.read stays out of @read), with currency.write for the accountant; currency.read comes through @read.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write', 'report.write', 'partner.write', 'partner_message.send']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve', 'stock.post_count', 'report.write']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write', 'report.write']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write',
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write', 'tax_code.write', 'audit.read', 'currency.write']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write', 'report.write', 'partner.write', 'partner_message.send']),
    ('production_planner', ARRAY['@read', 'bom.write', 'production_order.write', 'production_order.release', 'production_order.complete', 'report.write']),
    ('viewer',      ARRAY['@read'])
  ) AS t(name, grants) LOOP
    INSERT INTO roles (tenant_id, name, standard) VALUES (p_tenant, r.name, true) ON CONFLICT (tenant_id, name) DO NOTHING;
    SELECT id INTO v_role FROM roles WHERE tenant_id = p_tenant AND name = r.name AND standard;
    CONTINUE WHEN v_role IS NULL;
    INSERT INTO role_permissions (tenant_id, role_id, permission_code)
    SELECT p_tenant, v_role, p.code FROM permissions p
    WHERE '*' = ANY (r.grants)
       OR p.code = ANY (r.grants)
       OR ('@read' = ANY (r.grants) AND p.code LIKE '%.read' AND p.code NOT IN ('user.read', 'role.read', 'audit.read'))
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;
SELECT atlas_seed_standard_roles(id) FROM tenants;
