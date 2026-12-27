-- Fictional Czech chandlery. Run only through dev-db.sh against harbor_demo.
CREATE TABLE IF NOT EXISTS customers (
    id INT PRIMARY KEY,
    name VARCHAR(80) NOT NULL,
    city VARCHAR(60) NOT NULL,
    email VARCHAR(100) NOT NULL UNIQUE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS products (
    id INT PRIMARY KEY,
    sku VARCHAR(16) NOT NULL UNIQUE,
    name VARCHAR(100) NOT NULL,
    price_czk DECIMAL(10,2) NOT NULL CHECK (price_czk > 0)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS orders (
    id INT PRIMARY KEY,
    customer_id INT NOT NULL,
    ordered_at DATETIME NOT NULL,
    status ENUM('pending','paid','shipped','delivered','cancelled') NOT NULL,
    INDEX (status, ordered_at),
    FOREIGN KEY (customer_id) REFERENCES customers (id)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS order_items (
    order_id INT NOT NULL,
    product_id INT NOT NULL,
    quantity INT NOT NULL CHECK (quantity > 0),
    unit_price_czk DECIMAL(10,2) NOT NULL CHECK (unit_price_czk > 0),
    PRIMARY KEY (order_id, product_id),
    FOREIGN KEY (order_id) REFERENCES orders (id),
    FOREIGN KEY (product_id) REFERENCES products (id)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS payments (
    order_id INT PRIMARY KEY,
    paid_at DATETIME NOT NULL,
    method ENUM('card','transfer','cash') NOT NULL,
    amount_czk DECIMAL(12,2) NOT NULL CHECK (amount_czk > 0),
    FOREIGN KEY (order_id) REFERENCES orders (id)
) ENGINE=InnoDB;

CREATE VIEW IF NOT EXISTS order_summary AS
SELECT o.id, o.ordered_at, o.status, c.name AS customer,
       SUM(i.quantity) AS units, SUM(i.quantity * i.unit_price_czk) AS total_czk
FROM orders o
JOIN customers c ON c.id = o.customer_id
JOIN order_items i ON i.order_id = o.id
GROUP BY o.id, o.ordered_at, o.status, c.name;

-- Fixed keys and no-op duplicate handling keep edits and extra rows on restart.
START TRANSACTION;
INSERT INTO customers (id, name, city, email) VALUES
    (1, 'Modrá kotva', 'Praha', 'kotva@example.test'),
    (2, 'Přístav U tří bójí', 'Brno', 'boje@example.test'),
    (3, 'Veslaři Hvězda', 'Děčín', 'hvezda@example.test'),
    (4, 'Loděnice Jižní vítr', 'Lipno nad Vltavou', 'vitr@example.test'),
    (5, 'Klub Duhová plachta', 'Třeboň', 'plachta@example.test'),
    (6, 'Vodáci Zátočina', 'Olomouc', 'zatocina@example.test'),
    (7, 'Kemp Čajka', 'Doksy', 'cajka@example.test'),
    (8, 'Plavby Po proudu', 'Mělník', 'proud@example.test'),
    (9, 'Půjčovna Ledňáček', 'Český Krumlov', 'lednacek@example.test'),
    (10, 'Červený maják', 'Pardubice', 'majak@example.test'),
    (11, 'Výpravy za obzor', 'Znojmo', 'obzor@example.test'),
    (12, 'Jachtaři Severka', 'Plzeň', 'severka@example.test')
ON DUPLICATE KEY UPDATE id = customers.id;

INSERT INTO products (id, sku, name, price_czk) VALUES
    (1, 'LAN-10', 'Vyvážecí lano 10 m', 355.50),
    (2, 'VST-M', 'Plovací vesta M', 1290.00),
    (3, 'PAD-02', 'Dvoudílné pádlo', 825.00),
    (4, 'VAK-20', 'Lodní vak 20 l', 490.00),
    (5, 'KOT-05', 'Skládací kotva 5 kg', 1850.00),
    (6, 'BOJ-01', 'Oranžová bóje', 625.90),
    (7, 'KAR-08', 'Nerezová karabina 8 mm', 86.50),
    (8, 'SVI-03', 'Vodotěsná svítilna', 739.00),
    (9, 'KOM-01', 'Palubní kompas', 990.00),
    (10, 'PUM-04', 'Ruční pumpa', 385.00)
ON DUPLICATE KEY UPDATE id = products.id;

INSERT INTO orders (id, customer_id, ordered_at, status)
SELECT seq, 1 + MOD(seq * 7 + FLOOR(seq / 12), 12),
       '2026-04-01 08:00:00' + INTERVAL seq DAY + INTERVAL MOD(seq * 41, 540) MINUTE,
       ELT(1 + MOD(seq, 8), 'pending', 'paid', 'shipped', 'delivered',
           'cancelled', 'shipped', 'delivered', 'delivered')
FROM seq_1_to_120
ON DUPLICATE KEY UPDATE id = orders.id;

INSERT INTO order_items (order_id, product_id, quantity, unit_price_czk)
SELECT o.id, p.id, 1 + MOD(o.id + line.seq, 4), p.price_czk
FROM orders o
JOIN seq_1_to_3 line ON line.seq <= 1 + MOD(o.id, 3)
JOIN products p ON p.id = 1 + MOD(o.id * 3 + line.seq, 10)
WHERE o.id BETWEEN 1 AND 120
ON DUPLICATE KEY UPDATE quantity = order_items.quantity;

INSERT INTO payments (order_id, paid_at, method, amount_czk)
SELECT id, ordered_at + INTERVAL (5 + MOD(id, 60)) MINUTE,
       ELT(1 + MOD(id, 3), 'card', 'transfer', 'cash'), total_czk
FROM order_summary
WHERE id BETWEEN 1 AND 120 AND status IN ('paid','shipped','delivered')
ON DUPLICATE KEY UPDATE amount_czk = payments.amount_czk;
COMMIT;
