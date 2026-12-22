INSERT INTO customers (id, name) VALUES (1, 'Ada'), (2, 'Grace'), (3, 'Linus');
INSERT INTO orders (customer_id, quantity, total_cents, created_at) VALUES
  (1, 2, 2000, '2026-10-03'), (2, 12, 10800, '2026-10-19'),
  (3, 1, 1000, '2026-11-02'), (1, 20, 18000, '2026-11-21'),
  (2, 3, 3000, '2026-12-05');
