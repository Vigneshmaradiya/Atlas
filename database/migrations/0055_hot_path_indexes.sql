-- 0055: indexes the load test showed to be missing (ADR 0054, docs/operations/capacity.md).
-- atlas:contract-ok index builds on existing tables take a short write lock (migrations run in a transaction, so CONCURRENTLY is impossible); measured at the large size (333,000 orders, 1,000,000 order lines): 0.58 s for both indexes at 333,000 orders and 1,000,000 lines with no other traffic, ADR 0054
-- The default purchase order list (newest first, with or without a status tab) sorted every order of the tenant: 83 ms at 333,000 orders; 0.8 ms with this index.
CREATE INDEX purchase_orders_recent ON purchase_orders (tenant_id, created_at DESC, number DESC);
-- Order totals (list, search hint, approvals) summed line_total + tax_amount through the heap; the index answers them alone.
CREATE INDEX purchase_order_lines_po_total ON purchase_order_lines (tenant_id, purchase_order_id) INCLUDE (line_total, tax_amount);
