-- Seed for the online-order suite (e2e/real-binary/online_orders.test.mjs):
-- a manager with a PIN (1234), who accepts, rejects and hands over the
-- orders, exports the menu and marks a product sold out. The menu is
-- the fake pili-api's seed catalog (`pos-pili-api-mock seed-menu`), the
-- products its template orders carry.
INSERT OR IGNORE INTO users (insz, name, role, pin_hash, active) VALUES
  ('94060242576', 'Gerant E2E', 'admin', '$2y$10$B.uGSApY8BU1alj3OYiFBeu3yXs8YO3e6/MtGAg7DFTX93jdKUpj2', 1);
